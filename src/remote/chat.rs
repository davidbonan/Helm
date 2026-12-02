//! One phone following one pane's conversation (specs/conversation.md §8): the
//! entries the hooks built, what Claude waits on, and the phone's answers passed
//! to the waiting hook. Never claims the phone's size: the Mac keeps its own.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use crate::agent_watch::AgentBadge;
use crate::conversation::commands::{slash_commands, SlashCommand};
use crate::conversation::entry::{Entry, ToolCall};
use crate::conversation::render::{is_image, Renderer, Scope};
use crate::conversation::store::{AnswerRefused, Conversation};
use crate::conversation::wait::{Button, Refused, Wait};
use crate::remote::links::Tapped;
use crate::remote::protocol::{ToPhone, WireEntry, WirePrompt};
use crate::remote::registry::Registry;
use crate::terminal::pane::PaneUid;

/// The store read at most this often: `chat_prompt` stays ≤ 10/s.
const REFRESH: Duration = Duration::from_millis(100);
/// Entries sent when the phone starts following.
const FIRST_ENTRIES: usize = 40;
const MAX_HISTORY_PAGE: usize = 100;

const OVER: &str = "Claude moved on: it was answered in the terminal";
const INCOMPLETE: &str = "Answer every question, or write your note";
const NOT_OFFERED: &str = "This answer is not offered";

pub struct ChatFollow {
    id: u64,
    uid: PaneUid,
    worktree: PathBuf,
    home: PathBuf,
    registry: Registry,
    session: Option<FollowedSession>,
    sent_meta: Option<ToPhone>,
    sent_activity: Option<bool>,
    sent_prompt: Option<ToPhone>,
    refreshed: Option<Instant>,
}

/// What the phone holds of one session.
struct FollowedSession {
    session_id: String,
    renderer: Renderer,
    commands: Vec<SlashCommand>,
    /// The phone holds the entries from this index on: the first ones sent, then
    /// the pages of history above them.
    first_held: usize,
    /// The feed's revision the phone is up to date with.
    seen: u64,
}

/// The pane's conversation as one refresh reads it, the store's lock released.
struct Snapshot {
    session_id: String,
    cwd: PathBuf,
    config: Option<PathBuf>,
    revision: u64,
    total: usize,
    entries: Vec<(usize, Entry)>,
    working: Option<Duration>,
    wait: Option<(Wait, Option<ToolCall>)>,
    terminal_dialog: bool,
}

impl ChatFollow {
    pub fn new(registry: Registry, uid: PaneUid, worktree: PathBuf) -> Self {
        Self {
            id: uid.get(),
            uid,
            worktree,
            home: std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default(),
            registry,
            session: None,
            sent_meta: None,
            sent_activity: None,
            sent_prompt: None,
            refreshed: None,
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    /// What changed since the last refresh, at most every [`REFRESH`].
    pub fn refresh(&mut self) -> Vec<ToPhone> {
        if self.refreshed.is_some_and(|at| at.elapsed() < REFRESH) {
            return Vec::new();
        }
        self.refreshed = Some(Instant::now());
        let snapshot = self.registry.conversations().and_then(|conversations| {
            conversations.read(self.id, |conversation| self.snapshot(conversation))
        });
        let Some(snapshot) = snapshot else {
            return self.changed_meta().into_iter().collect();
        };
        let mut messages = Vec::new();
        messages.extend(self.follow_session(&snapshot));
        messages.extend(self.new_entries(&snapshot));
        messages.extend(self.changed_meta());
        messages.extend(self.changed_activity(&snapshot));
        messages.extend(self.changed_prompt(&snapshot));
        messages
    }

    /// A page of `count` entries before index `before`.
    pub fn history(&mut self, before: usize, count: usize) -> Option<ToPhone> {
        let conversations = self.registry.conversations()?;
        let (total, entries) = conversations.read(self.id, |conversation| {
            let all = conversation.feed.entries();
            let end = before.min(all.len());
            let start = end.saturating_sub(count.min(MAX_HISTORY_PAGE));
            let page: Vec<(usize, Entry)> = (start..end).map(|i| (i, all[i].clone())).collect();
            (all.len(), page)
        })?;
        let session = self.session.as_mut()?;
        if let Some((start, _)) = entries.first() {
            session.first_held = session.first_held.min(*start);
        }
        Some(session.entries_message(self.id, total, &entries))
    }

    /// Passes the phone's answer to the waiting hook; a refusal says why.
    pub fn answer(
        &mut self,
        request: u64,
        button: Button,
        answers: Option<&Map<String, Value>>,
        message: Option<&str>,
    ) -> Option<ToPhone> {
        let refused = match self.registry.conversations() {
            Some(conversations) => conversations
                .answer(self.id, request, button, answers, message)
                .err()?,
            None => AnswerRefused::Over,
        };
        let reason = match refused {
            AnswerRefused::Over => OVER,
            AnswerRefused::Invalid(Refused::Incomplete) => INCOMPLETE,
            AnswerRefused::Invalid(Refused::NotOffered) => NOT_OFFERED,
        };
        Some(ToPhone::ChooseFailed {
            id: self.id,
            reason,
        })
    }

    /// The file a chat link outside the worktree names, opened by a grant minted now.
    pub fn open_link(&self, link: usize) -> Option<ToPhone> {
        let tapped = self.session.as_ref()?.renderer.outside_link(link)?.clone();
        ToPhone::link(self.id, tapped, |file| self.registry.grant(self.uid, file))
    }

    /// The grant a thumbnail outside the worktree loads its image by.
    pub fn thumb(&self, link: usize) -> Option<ToPhone> {
        let tapped = self.session.as_ref()?.renderer.outside_link(link)?;
        let Tapped::Elsewhere(file) = &tapped.target else {
            return None;
        };
        if !is_image(file) {
            return None;
        }
        Some(ToPhone::ChatThumb {
            id: self.id,
            link,
            grant: self.registry.grant(self.uid, file.clone()),
        })
    }

    /// The entries the phone lacks: the last ones of a session it does not hold
    /// yet, else those that changed since it last looked.
    fn snapshot(&self, conversation: &Conversation) -> Snapshot {
        let feed = &conversation.feed;
        let all = feed.entries();
        let held = self
            .session
            .as_ref()
            .filter(|session| session.session_id == conversation.session_id);
        let indices: Vec<usize> = match held {
            Some(session) => feed
                .changed_since(session.seen)
                .into_iter()
                .filter(|&index| index >= session.first_held)
                .collect(),
            None => (all.len().saturating_sub(FIRST_ENTRIES)..all.len()).collect(),
        };
        let wait = conversation.wait().map(|wait| {
            let call = wait
                .tool_use_id
                .as_ref()
                .and_then(|id| feed.call(id))
                .cloned();
            (wait.clone(), call)
        });
        Snapshot {
            session_id: conversation.session_id.clone(),
            cwd: conversation.cwd.clone(),
            config: conversation.config.clone(),
            revision: feed.revision(),
            total: all.len(),
            entries: indices.into_iter().map(|i| (i, all[i].clone())).collect(),
            working: conversation.working_since.map(|since| since.elapsed()),
            wait,
            terminal_dialog: conversation.terminal_dialog,
        }
    }

    /// A new session in the pane starts the phone's feed over.
    fn follow_session(&mut self, snapshot: &Snapshot) -> Option<ToPhone> {
        if self
            .session
            .as_ref()
            .is_some_and(|session| session.session_id == snapshot.session_id)
        {
            return None;
        }
        let replaced = self.session.is_some();
        let scope = Scope {
            pane: self.id,
            worktree: self.worktree.clone(),
            cwd: snapshot.cwd.clone(),
            home: self.home.clone(),
        };
        let config = snapshot
            .config
            .clone()
            .unwrap_or_else(|| self.home.join(".claude"));
        self.session = Some(FollowedSession {
            session_id: snapshot.session_id.clone(),
            renderer: Renderer::new(scope),
            commands: slash_commands(&snapshot.cwd, &config),
            first_held: snapshot.entries.first().map_or(snapshot.total, |(i, _)| *i),
            seen: 0,
        });
        replaced.then_some(ToPhone::ChatReset { id: self.id })
    }

    fn new_entries(&mut self, snapshot: &Snapshot) -> Option<ToPhone> {
        let session = self.session.as_mut()?;
        let first = session.seen == 0;
        session.seen = snapshot.revision;
        if snapshot.entries.is_empty() && !first {
            return None;
        }
        Some(session.entries_message(self.id, snapshot.total, &snapshot.entries))
    }

    fn changed_meta(&mut self) -> Option<ToPhone> {
        let commands = self.session.as_ref().map(|session| &session.commands[..]);
        let meta = ToPhone::chat_meta(self.id, commands);
        if self.sent_meta.as_ref() == Some(&meta) {
            return None;
        }
        self.sent_meta = Some(meta.clone());
        Some(meta)
    }

    /// Working from the user's message to the end of the turn; an interrupt sends
    /// no hook, so a pane gone quiet ends it too.
    fn changed_activity(&mut self, snapshot: &Snapshot) -> Option<ToPhone> {
        let elapsed = snapshot.working.filter(|_| !self.is_quiet());
        let working = elapsed.is_some();
        if self.sent_activity == Some(working) {
            return None;
        }
        self.sent_activity = Some(working);
        Some(ToPhone::ChatActivity {
            id: self.id,
            working,
            elapsed_ms: elapsed.map_or(0, |elapsed| elapsed.as_millis() as u64),
        })
    }

    fn is_quiet(&self) -> bool {
        self.registry
            .agents()
            .into_iter()
            .find(|agent| agent.pane.uid == self.uid)
            .is_some_and(|agent| agent.reading.badge != AgentBadge::Working)
    }

    fn changed_prompt(&mut self, snapshot: &Snapshot) -> Option<ToPhone> {
        let session = self.session.as_mut()?;
        let prompt = match &snapshot.wait {
            Some((wait, call)) => Some(WirePrompt::of(
                wait,
                session.renderer.wait_head(wait, call.as_ref()),
            )),
            None => snapshot.terminal_dialog.then(WirePrompt::in_terminal),
        };
        let message = ToPhone::ChatPrompt {
            id: self.id,
            prompt,
        };
        if self.sent_prompt.as_ref() == Some(&message) {
            return None;
        }
        self.sent_prompt = Some(message.clone());
        Some(message)
    }
}

impl FollowedSession {
    fn entries_message(&mut self, id: u64, total: usize, entries: &[(usize, Entry)]) -> ToPhone {
        let entries = entries
            .iter()
            .map(|(index, entry)| WireEntry::of(*index, self.renderer.entry(entry)))
            .collect();
        ToPhone::ChatEntries { id, total, entries }
    }
}
