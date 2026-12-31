//! The threads Codex TUIs run themselves, off the daemon
//! (specs/conversation-agents.md §4.6): each shown in its pane's chat from the
//! rollout its TUI holds open. Read only: what the chat sends or stops is typed.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::client::{CodexPane, CodexPanes};
use super::events::Translator;
use super::rollout::{self, Header, Rollout, Told};
use super::settings::updated_status;
use crate::agent_watch::claude_status::SessionStatus;
use crate::conversation::agent::Agent;
use crate::conversation::capabilities::Capabilities;
use crate::conversation::event::FeedEvent;
use crate::conversation::link::TerminalOnly;
use crate::conversation::store::{Conversations, Opened};

/// The transcript each pane shows, by pane.
#[derive(Default)]
pub(super) struct Transcripts {
    shown: HashMap<u64, Transcript>,
    /// The headers of the rollouts panes hold open, by path.
    headers: HashMap<PathBuf, Header>,
}

struct Transcript {
    path: PathBuf,
    thread: String,
    rollout: Rollout,
    translator: Translator,
    /// The model of its last turn.
    status: Option<SessionStatus>,
}

impl Transcripts {
    /// Each pane's chat brought up to date with the rollout its TUI writes.
    pub fn follow(&mut self, panes: &CodexPanes, conversations: &Conversations) {
        self.read_headers(panes);
        self.forget_left(panes, conversations);
        for (pane, codex) in panes {
            let written = self.written_thread(codex).cloned();
            let shown = self.shown.get_mut(pane);
            match (written, shown) {
                (Some(path), Some(shown)) if shown.path == path => {
                    shown.read_on(*pane, conversations);
                }
                (Some(path), _) => self.open((path, codex.started), (*pane, conversations)),
                (None, Some(shown)) => shown.read_on(*pane, conversations),
                (None, None) => {}
            }
        }
    }

    fn read_headers(&mut self, panes: &CodexPanes) {
        let held = |path: &PathBuf| panes.values().any(|codex| codex.rollouts.contains(path));
        self.headers.retain(|path, _| held(path));
        for path in panes.values().flat_map(|codex| &codex.rollouts) {
            if self.headers.contains_key(path) {
                continue;
            }
            if let Some(header) = Header::read(path) {
                self.headers.insert(path.clone(), header);
            }
        }
    }

    /// The chats of panes that show another thread or none end.
    fn forget_left(&mut self, panes: &CodexPanes, conversations: &Conversations) {
        self.shown.retain(|pane, shown| {
            let stays = panes.get(pane).is_some_and(|codex| shown.is_of(codex));
            if !stays {
                conversations.end_session(*pane, &shown.thread);
            }
            stays
        });
    }

    /// The rollout of the thread `codex` shows and runs itself, the last one it
    /// began: the thread it reports, or the user's when a launch option keeps it
    /// from reporting.
    fn written_thread<'a>(&self, codex: &'a CodexPane) -> Option<&'a PathBuf> {
        if !codex.runs_thread_itself() {
            return None;
        }
        let is_shown_there = |header: &Header| match &codex.reported {
            Some(reported) => header.thread == reported.thread_id,
            None => header.is_the_user_s(),
        };
        let written = codex.rollouts.iter().filter(|path| {
            self.headers
                .get(*path)
                .is_some_and(|header| header.holds_whole_items() && is_shown_there(header))
        });
        written.max_by_key(|path| path.file_name())
    }

    /// The pane's chat opened on the thread of `path`, anew when a revert began it.
    fn open(
        &mut self,
        (path, tui_started): (PathBuf, Option<SystemTime>),
        (pane, conversations): (u64, &Conversations),
    ) {
        let (Some(header), Ok(rollout)) = (self.headers.get(&path), Rollout::open(&path)) else {
            return;
        };
        if let Some(left) = self.shown.remove(&pane) {
            conversations.end_session(pane, &left.thread);
        }
        let mut transcript = Transcript {
            path,
            thread: header.thread.clone(),
            rollout,
            translator: Translator::default(),
            status: None,
        };
        conversations.open_session(pane, transcript.opened(header, tui_started));
        if let Some(status) = transcript.status.clone() {
            conversations.tell_status(pane, &transcript.thread, status);
        }
        self.shown.insert(pane, transcript);
    }
}

impl Transcript {
    fn is_of(&self, codex: &CodexPane) -> bool {
        codex.runs_thread_itself()
            && match &codex.reported {
                Some(reported) => reported.thread_id == self.thread,
                None => codex.rollouts.contains(&self.path),
            }
    }

    /// The session as its rollouts hold it so far.
    fn opened(&mut self, header: &Header, tui_started: Option<SystemTime>) -> Opened {
        let mut history = Vec::new();
        let mut running = false;
        let mut earlier = rollout::earlier(&self.path, header);
        if earlier.is_none() {
            history.push(FeedEvent::EarlierInTerminal);
        }
        for part in earlier.iter_mut().flatten().chain([&mut self.rollout]) {
            while let Some(Told { method, params }) = part.next_told() {
                match method {
                    "turn/started" => running = began_since(&params["turn"], tui_started),
                    "turn/completed" => running = false,
                    _ => {}
                }
                if let Some(status) = updated_status(self.status.as_ref(), method, &params) {
                    self.status = Some(status);
                }
                history.extend(self.translator.notification(method, &params));
            }
        }
        Opened {
            agent: Agent::Codex,
            capabilities: Capabilities::CODEX_OFF_DAEMON,
            session_id: self.thread.clone(),
            cwd: header.cwd.clone(),
            history: Some(history),
            running,
            link: Arc::new(TerminalOnly),
        }
    }

    fn read_on(&mut self, pane: u64, conversations: &Conversations) {
        while let Some(Told { method, params }) = self.rollout.next_told() {
            if let Some(status) = updated_status(self.status.as_ref(), method, &params) {
                conversations.tell_status(pane, &self.thread, status.clone());
                self.status = Some(status);
            }
            for event in self.translator.notification(method, &params) {
                conversations.apply(pane, &self.thread, &event);
            }
        }
    }
}

/// `turn` began under the TUI started then: one an earlier TUI left unfinished, killed,
/// runs no more. The rollout counts in whole seconds.
fn began_since(turn: &Value, tui_started: Option<SystemTime>) -> bool {
    let (Some(began), Some(tui_started)) = (turn["startedAt"].as_u64(), tui_started) else {
        return true;
    };
    UNIX_EPOCH + Duration::from_secs(began + 1) > tui_started
}
