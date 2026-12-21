//! What a pane's chat asks of its Codex thread, on its way to the daemon
//! (specs/conversation-agents.md §4.4): as the TUI's own requests, without any
//! setting, so the thread keeps the user's.

use std::sync::mpsc::Sender;

use serde_json::{json, Value};

use crate::conversation::link::AgentLink;
use crate::conversation::message::Message;

/// What opens a line only the TUI understands: its commands, its shell mode.
const FOR_THE_TUI: [char; 2] = ['/', '!'];

/// The thread a pane showed when it was asked something: the pane may show
/// another since.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Follow {
    pub pane: u64,
    pub thread: String,
}

pub(super) enum Command {
    /// The response to one of the daemon's requests, its id included.
    Answer(Value),
    Interrupt(Follow),
    Send(Follow, Message),
}

/// Pane `pane`'s end of the client's connection.
pub(super) struct PaneLink {
    pub pane: u64,
    pub commands: Sender<Command>,
}

impl PaneLink {
    fn follow(&self, session: &str) -> Follow {
        Follow {
            pane: self.pane,
            thread: session.to_owned(),
        }
    }
}

impl AgentLink for PaneLink {
    fn answer(&self, decision: Value) -> bool {
        self.commands.send(Command::Answer(decision)).is_ok()
    }

    fn interrupt(&self, session: &str) {
        let _ = self.commands.send(Command::Interrupt(self.follow(session)));
    }

    fn send(&self, session: &str, message: Message) -> Option<Message> {
        if message.text.starts_with(FOR_THE_TUI) {
            return Some(message);
        }
        let _ = self
            .commands
            .send(Command::Send(self.follow(session), message));
        None
    }
}

/// `turn/start`: a new turn, or more input for the one running, as the daemon finds
/// the thread. The images' tags stay in the text, as in the TUI's own message.
pub(super) fn turn_start(thread: &str, message: &Message) -> Value {
    let images = message.images.iter();
    let mut input: Vec<Value> = images
        .map(|path| json!({"type": "localImage", "path": path}))
        .collect();
    input.push(json!({"type": "text", "text": message.text}));
    json!({"threadId": thread, "input": input})
}
