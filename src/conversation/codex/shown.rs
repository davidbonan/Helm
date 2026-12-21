//! A pane's Codex thread as its conversation shows it: opened on its history,
//! then told each notification and approval about it.

use serde_json::Value;
use std::sync::mpsc::Sender;

use super::app_server::Incoming;
use super::events::Translator;
use crate::conversation::agent::Agent;
use crate::conversation::capabilities::Capabilities;
use crate::conversation::store::{Conversations, Opened};
use crate::conversation::wait::Asker;

/// The TUI or another client answered the request.
const RESOLVED: &str = "serverRequest/resolved";

const IN_PROGRESS: &str = "inProgress";

pub(super) struct Shown {
    pub thread: String,
    translator: Translator,
    opened: bool,
    /// What came before the thread's history: `None` once read.
    held: Option<Vec<Incoming>>,
}

impl Shown {
    pub fn new(thread: &str) -> Self {
        Self {
            thread: thread.to_owned(),
            translator: Translator::default(),
            opened: false,
            held: Some(Vec::new()),
        }
    }

    /// Its history asked for again: what comes meanwhile waits for it.
    pub fn hold(&mut self) {
        self.held.get_or_insert_with(Vec::new);
    }

    /// The thread's history: pane `pane`'s conversation opened on it, or what the
    /// pane missed added, then what came meanwhile.
    pub fn read(
        &mut self,
        (pane, conversations): (u64, &Conversations),
        thread: &Value,
        answers: &Sender<Value>,
    ) {
        let history = self.translator.history(thread);
        if self.opened {
            conversations.mark_connected(pane, &self.thread);
            for event in &history {
                conversations.apply(pane, &self.thread, event);
            }
        } else {
            conversations.open_session(
                pane,
                Opened {
                    agent: Agent::Codex,
                    capabilities: Capabilities::CODEX,
                    session_id: self.thread.clone(),
                    cwd: thread["cwd"].as_str().unwrap_or_default().into(),
                    history: Some(history),
                    running: is_running(thread),
                    link: answers.clone(),
                },
            );
            self.opened = true;
        }
        for message in self.held.take().unwrap_or_default() {
            self.tell(pane, conversations, &message);
        }
    }

    /// A notification or request about the thread, held until its history is read.
    pub fn receive(&mut self, pane: u64, conversations: &Conversations, message: &Incoming) {
        match self.held.as_mut() {
            Some(held) => held.push(message.clone()),
            None => self.tell(pane, conversations, message),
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

/// The thread's last turn is not over.
fn is_running(thread: &Value) -> bool {
    let last = thread["turns"].as_array().and_then(|turns| turns.last());
    last.is_some_and(|turn| turn["status"] == IN_PROGRESS)
}
