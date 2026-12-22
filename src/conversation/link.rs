//! An agent's own connection as the store uses it (specs/plan/agent-chat-native.md
//! §4): what the user answers, stops or sends in a session goes through it when the
//! agent takes it there, else into the pane's terminal.

use serde_json::Value;

use crate::conversation::message::Message;

pub trait AgentLink: Send + Sync {
    /// Passes on the answer to one of the agent's waits; `false` once the
    /// connection is gone.
    fn answer(&self, decision: Value) -> bool;

    /// Ends the turn of `session`.
    fn interrupt(&self, session: &str);

    /// Sends `message` to `session`; handed back when only the agent's terminal
    /// takes it.
    fn send(&self, session: &str, message: Message) -> Option<Message>;
}

/// An agent helm only reads: its terminal takes everything.
pub struct TerminalOnly;

impl AgentLink for TerminalOnly {
    fn answer(&self, _decision: Value) -> bool {
        false
    }

    fn interrupt(&self, _session: &str) {}

    fn send(&self, _session: &str, message: Message) -> Option<Message> {
        Some(message)
    }
}

#[cfg(test)]
pub mod fake {
    use std::sync::mpsc::Sender;

    use serde_json::json;

    use super::*;

    /// An agent's connection that tells the test what it is handed.
    pub struct FakeLink(pub Sender<Value>);

    impl AgentLink for FakeLink {
        fn answer(&self, decision: Value) -> bool {
            self.0.send(decision).is_ok()
        }

        fn interrupt(&self, session: &str) {
            let _ = self.0.send(json!({"interrupt": session}));
        }

        fn send(&self, session: &str, message: Message) -> Option<Message> {
            let _ = self.0.send(json!({"send": message.text, "to": session}));
            None
        }
    }
}
