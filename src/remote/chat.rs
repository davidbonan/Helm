//! One phone following one pane's conversation (specs/conversation.md §8): the
//! entries the hooks built, what Claude waits on, and the phone's answers passed
//! to the waiting hook. Never claims the phone's size: the Mac keeps its own.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Map, Value};

use crate::agent_watch::claude_status::SessionStatus;
use crate::agent_watch::usage_limit::UsageLimit;
use crate::conversation::agent::Agent;
use crate::conversation::background::BackgroundWork;
use crate::conversation::capabilities::Capabilities;
use crate::conversation::commands::{slash_commands, SlashCommand};
use crate::conversation::entry::{Entry, ToolCall};
use crate::conversation::render::{is_image, Renderer, Scope};
use crate::conversation::resume::past_sessions;
use crate::conversation::store::{AnswerRefused, Conversation};
use crate::conversation::wait::{Button, Wait};
use crate::remote::links::Tapped;
use crate::remote::protocol::{ShownSession, ToPhone, WireEntry, WirePrompt, WireStatus};
use crate::remote::registry::Registry;
use crate::terminal::pane::PaneUid;

/// The store read at most this often: `chat_prompt` stays ≤ 10/s.
const REFRESH: Duration = Duration::from_millis(100);
/// Entries sent when the phone starts following.
const FIRST_ENTRIES: usize = 40;
const MAX_HISTORY_PAGE: usize = 100;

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
    sent_suggestion: Option<ToPhone>,
    sent_status: Option<ToPhone>,
    sent_background: Option<ToPhone>,
    sent_queued: Option<ToPhone>,
    /// The request this phone answered last, until the agent takes or refuses it.
    answered: Option<u64>,
    refreshed: Option<Instant>,
}

/// What the phone holds of one session.
struct FollowedSession {
    agent: Agent,
    capabilities: Capabilities,
    /// The agent's connection dropped, as the last refresh read it.
    reconnecting: bool,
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
    /// The phone holds nothing of this feed yet.
    starts_over: bool,
    agent: Agent,
    capabilities: Capabilities,
    reconnecting: bool,
    session_id: String,
    cwd: PathBuf,
    config: PathBuf,
    revision: u64,
    total: usize,
    entries: Vec<(usize, Entry)>,
    working_since: Option<SystemTime>,
    wait: Option<(Wait, Option<ToolCall>)>,
    terminal_dialog: bool,
    suggestion: Option<String>,
    told_status: Option<SessionStatus>,
    background: BackgroundWork,
    queued: Vec<Entry>,
    late_refusal: Option<u64>,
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
            sent_suggestion: None,
            sent_status: None,
            sent_background: None,
            sent_queued: None,
            answered: None,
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
        let dialog = self.registry.shows_dialog(self.uid);
        let snapshot = self
            .registry
            .conversations()
            .and_then(|conversations| {
                conversations.read(self.id, |conversation| self.snapshot(conversation, dialog))
            })
            .filter(|snapshot| !self.registry.agent_replaced(self.uid, snapshot.agent));
        let Some(snapshot) = snapshot else {
            return self
                .left_session()
                .into_iter()
                .chain(self.changed_meta())
                .collect();
        };
        let mut messages = Vec::new();
        messages.extend(self.follow_session(&snapshot));
        if let Some(session) = &mut self.session {
            session.reconnecting = snapshot.reconnecting;
        }
        messages.extend(self.new_entries(&snapshot));
        messages.extend(self.changed_meta());
        messages.extend(self.changed_activity(&snapshot));
        messages.extend(self.changed_prompt(&snapshot));
        messages.extend(self.changed_suggestion(&snapshot));
        messages.extend(self.changed_status(&snapshot));
        messages.extend(self.changed_background(&snapshot));
        messages.extend(self.changed_queued(&snapshot));
        messages.extend(self.late_refusal(&snapshot));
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
        let answered = match self.registry.conversations() {
            Some(conversations) => conversations.answer(self.id, request, button, answers, message),
            None => Err(AnswerRefused::Gone),
        };
        let Err(refused) = answered else {
            self.answered = Some(request);
            return None;
        };
        Some(ToPhone::ChooseFailed {
            id: self.id,
            reason: refused.reason(),
        })
    }

    /// The session's folder's other sessions, for the phone's `/resume` picker.
    pub fn past_sessions(&self) -> Option<ToPhone> {
        let (config, cwd, current) =
            self.registry
                .conversations()?
                .read(self.id, |conversation| {
                    (
                        conversation.config_dir(&self.home),
                        conversation.cwd.clone(),
                        conversation.session_id.clone(),
                    )
                })?;
        Some(ToPhone::sessions(
            self.id,
            &past_sessions(&config, &cwd, &current),
            SystemTime::now(),
        ))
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
    fn snapshot(&self, conversation: &Conversation, dialog: bool) -> Snapshot {
        let feed = &conversation.feed;
        let all = feed.entries();
        let held = self.session.as_ref().filter(|session| {
            session.session_id == conversation.session_id && feed.has_revision(session.seen)
        });
        let indices: Vec<usize> = match held {
            Some(session) => feed
                .changed_since(session.seen)
                .into_iter()
                .filter(|&index| index >= session.first_held)
                .collect(),
            None => (all.len().saturating_sub(FIRST_ENTRIES)..all.len()).collect(),
        };
        Snapshot {
            starts_over: held.is_none(),
            agent: conversation.agent,
            capabilities: conversation.capabilities,
            reconnecting: conversation.reconnecting,
            session_id: conversation.session_id.clone(),
            cwd: conversation.cwd.clone(),
            config: conversation.config_dir(&self.home),
            revision: feed.revision(),
            total: all.len(),
            entries: indices.into_iter().map(|i| (i, all[i].clone())).collect(),
            working_since: conversation.feed.working_since(),
            wait: conversation.asked(),
            terminal_dialog: conversation.asks_in_terminal(dialog),
            suggestion: conversation.suggestion.clone(),
            told_status: conversation.told_status.clone(),
            background: feed.background_work(),
            queued: feed.queued().to_vec(),
            late_refusal: conversation.late_refusal,
        }
    }

    /// The agent whose session the phone was last shown.
    pub fn agent(&self) -> Option<Agent> {
        self.session.as_ref().map(|session| session.agent)
    }

    /// The session the phone was last shown.
    pub fn session_id(&self) -> Option<String> {
        self.session
            .as_ref()
            .map(|session| session.session_id.clone())
    }

    /// The pane's session is no longer its chat: another agent runs there.
    fn left_session(&mut self) -> Option<ToPhone> {
        self.session.take()?;
        Some(ToPhone::ChatReset { id: self.id })
    }

    /// A new session in the pane, or its session opened again, starts the phone's
    /// feed over.
    fn follow_session(&mut self, snapshot: &Snapshot) -> Option<ToPhone> {
        if !snapshot.starts_over {
            return None;
        }
        let replaced = self.session.is_some();
        let scope = Scope {
            pane: self.id,
            worktree: self.worktree.clone(),
            cwd: snapshot.cwd.clone(),
            home: self.home.clone(),
        };
        let commands = if snapshot.capabilities.slash_commands {
            slash_commands(&snapshot.cwd, &snapshot.config)
        } else {
            Vec::new()
        };
        self.session = Some(FollowedSession {
            agent: snapshot.agent,
            capabilities: snapshot.capabilities,
            reconnecting: snapshot.reconnecting,
            session_id: snapshot.session_id.clone(),
            renderer: Renderer::new(scope),
            commands,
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
        let session = match &self.session {
            Some(session) => Ok(ShownSession {
                agent: session.agent,
                capabilities: session.capabilities,
                reconnecting: session.reconnecting,
                commands: &session.commands,
            }),
            None => Err(self.registry.no_chat(self.uid)?),
        };
        let meta = ToPhone::chat_meta(self.id, session, self.registry.is_writable(self.id));
        if self.sent_meta.as_ref() == Some(&meta) {
            return None;
        }
        self.sent_meta = Some(meta.clone());
        Some(meta)
    }

    /// Working from the user's message to the end of the turn; an interrupt sends
    /// no hook, so the agent watcher's reading ends it too.
    fn changed_activity(&mut self, snapshot: &Snapshot) -> Option<ToPhone> {
        let working = snapshot.working_since.is_some_and(|since| {
            snapshot.capabilities.reports_turn_end || !self.reads_turn_ended(since)
        });
        if self.sent_activity == Some(working) {
            return None;
        }
        self.sent_activity = Some(working);
        Some(ToPhone::ChatActivity {
            id: self.id,
            working,
        })
    }

    fn reads_turn_ended(&self, since: SystemTime) -> bool {
        self.registry
            .agents()
            .into_iter()
            .find(|agent| agent.pane.uid == self.uid)
            .is_some_and(|agent| agent.reading.ends_turn(since))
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

    fn changed_suggestion(&mut self, snapshot: &Snapshot) -> Option<ToPhone> {
        let message = ToPhone::ChatSuggestion {
            id: self.id,
            text: snapshot.suggestion.clone(),
        };
        if self.sent_suggestion.as_ref() == Some(&message) {
            return None;
        }
        self.sent_suggestion = Some(message.clone());
        Some(message)
    }

    fn changed_background(&mut self, snapshot: &Snapshot) -> Option<ToPhone> {
        let message = ToPhone::chat_background(self.id, &snapshot.background);
        if self.sent_background.as_ref() == Some(&message) {
            return None;
        }
        self.sent_background = Some(message.clone());
        Some(message)
    }

    /// The agent refused this phone's answer: its terminal had answered first.
    fn late_refusal(&mut self, snapshot: &Snapshot) -> Option<ToPhone> {
        self.answered
            .take_if(|answered| snapshot.late_refusal == Some(*answered))?;
        Some(ToPhone::ChooseFailed {
            id: self.id,
            reason: AnswerRefused::Over(snapshot.agent).reason(),
        })
    }

    fn changed_queued(&mut self, snapshot: &Snapshot) -> Option<ToPhone> {
        let message = ToPhone::chat_queued(self.id, &snapshot.queued);
        if self.sent_queued.as_ref() == Some(&message) {
            return None;
        }
        self.sent_queued = Some(message.clone());
        Some(message)
    }

    fn usage_limits(&self) -> Vec<UsageLimit> {
        self.registry
            .conversations()
            .map(|conversations| conversations.usage_limits(self.id))
            .unwrap_or_default()
    }

    fn changed_status(&mut self, snapshot: &Snapshot) -> Option<ToPhone> {
        let read = self.registry.claude_status(self.uid);
        let told = snapshot.told_status.as_ref();
        let status = SessionStatus::shown(read, told, self.usage_limits());
        let message = ToPhone::ChatStatus {
            id: self.id,
            status: status.as_ref().map(WireStatus::of),
        };
        if self.sent_status.as_ref() == Some(&message) {
            return None;
        }
        self.sent_status = Some(message.clone());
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
