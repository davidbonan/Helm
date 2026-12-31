//! A pane's Codex thread as its conversation shows it: opened on its history,
//! then told each notification and approval about it.

use serde_json::Value;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use super::app_server::Incoming;
use super::commands::{Command, PaneLink};
use super::events::Translator;
use super::settings::{resumed_status, updated_status};
use crate::agent_watch::claude_status::SessionStatus;
use crate::conversation::agent::Agent;
use crate::conversation::capabilities::Capabilities;
use crate::conversation::store::{Conversations, Opened};
use crate::conversation::wait::Asker;

/// The TUI or another client answered the request.
const RESOLVED: &str = "serverRequest/resolved";

const IN_PROGRESS: &str = "inProgress";

/// Where the pane's conversation stands with the thread's history.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Chat {
    Unopened,
    Opened,
    /// Messages it shows were taken back: the next history replaces it.
    Outdated,
}

pub(super) struct Shown {
    pub thread: String,
    translator: Translator,
    chat: Chat,
    /// The model it runs and its context, told before its history may be read.
    status: Option<SessionStatus>,
    /// The turn that runs, by its id.
    turn: Option<String>,
    /// What came before the thread's history: `None` once read.
    held: Option<Vec<Incoming>>,
}

impl Shown {
    pub fn new(thread: &str) -> Self {
        Self {
            thread: thread.to_owned(),
            translator: Translator::default(),
            chat: Chat::Unopened,
            status: None,
            turn: None,
            held: Some(Vec::new()),
        }
    }

    /// Its history asked for again: what comes meanwhile waits for it.
    pub fn hold(&mut self) {
        self.held.get_or_insert_with(Vec::new);
    }

    /// Messages were taken back: the history asked for again starts the chat over.
    pub fn start_over(&mut self) {
        self.translator = Translator::default();
        if self.chat == Chat::Opened {
            self.chat = Chat::Outdated;
        }
        self.hold();
    }

    /// The thread's history: pane `pane`'s conversation opened on it, or what the
    /// pane missed added, then what came meanwhile.
    pub fn read(
        &mut self,
        (pane, conversations): (u64, &Conversations),
        thread: &Value,
        commands: &Sender<Command>,
    ) {
        self.turn = running_turn(thread);
        let history = self.translator.history(thread);
        if self.chat == Chat::Opened {
            conversations.mark_connected(pane, &self.thread);
            for event in &history {
                conversations.apply(pane, &self.thread, event);
            }
        } else {
            let opened = Opened {
                agent: Agent::Codex,
                capabilities: Capabilities::CODEX,
                session_id: self.thread.clone(),
                cwd: thread["cwd"].as_str().unwrap_or_default().into(),
                history: Some(history),
                running: self.turn.is_some(),
                link: Arc::new(PaneLink {
                    pane,
                    commands: commands.clone(),
                }),
            };
            match self.chat {
                Chat::Outdated => conversations.reopen_session(pane, opened),
                Chat::Unopened | Chat::Opened => conversations.open_session(pane, opened),
            }
            self.chat = Chat::Opened;
        }
        if let Some(status) = self.status.clone() {
            conversations.tell_status(pane, &self.thread, status);
        }
        for message in self.held.take().unwrap_or_default() {
            self.tell(pane, conversations, &message);
        }
    }

    /// The daemon's answer to `thread/resume`: the model it runs.
    pub fn resumed(&mut self, pane: u64, conversations: &Conversations, resumed: &Value) {
        if let Some(status) = resumed_status(self.status.as_ref(), resumed) {
            self.tell_status(pane, conversations, status);
        }
    }

    fn tell_status(&mut self, pane: u64, conversations: &Conversations, status: SessionStatus) {
        conversations.tell_status(pane, &self.thread, status.clone());
        self.status = Some(status);
    }

    /// A notification or request about the thread, held until its history is read.
    pub fn receive(&mut self, pane: u64, conversations: &Conversations, message: &Incoming) {
        match self.held.as_mut() {
            Some(held) => held.push(message.clone()),
            None => self.tell(pane, conversations, message),
        }
    }

    /// The turn an interrupt would end; `None` between turns.
    pub fn turn(&self) -> Option<&str> {
        self.turn.as_deref()
    }

    fn follow_turn(&mut self, method: &str, turn: &Value) {
        let id = turn["id"].as_str();
        match method {
            "turn/started" => self.turn = id.map(str::to_owned),
            "turn/completed" if self.turn() == id => self.turn = None,
            _ => {}
        }
    }

    fn tell(&mut self, pane: u64, conversations: &Conversations, message: &Incoming) {
        match message {
            Incoming::Notification { method, params } if method == RESOLVED => {
                let resolved = &params["requestId"];
                conversations.close_wait(
                    pane,
                    |asker| matches!(asker, Asker::Codex { rpc_id, .. } if rpc_id == resolved),
                );
            }
            Incoming::Notification { method, params } => {
                self.follow_turn(method, &params["turn"]);
                if let Some(status) = updated_status(self.status.as_ref(), method, params) {
                    self.tell_status(pane, conversations, status);
                }
                for event in self.translator.notification(method, params) {
                    conversations.apply(pane, &self.thread, &event);
                }
            }
            Incoming::Request { id, method, params } => {
                if let Some(asked) = self.translator.approval(id, method, params) {
                    conversations.ask(pane, &self.thread, asked);
                }
            }
            Incoming::Response { .. } => {}
        }
    }
}

/// The thread's last turn, unless it is over.
fn running_turn(thread: &Value) -> Option<String> {
    let last = thread["turns"].as_array()?.last()?;
    let running = last["status"] == IN_PROGRESS;
    running.then(|| last["id"].as_str().map(str::to_owned))?
}
