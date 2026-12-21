//! The agent a conversation runs (specs/conversation-agents.md §1): how the chat
//! names it, and how its turn is stopped.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Agent {
    Claude,
    Codex,
    Opencode,
}

/// How the chat's Stop reaches the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// Typed into the pane.
    Keys(&'static [u8]),
    /// Sent through the agent's connection: its TUI needs `Esc` twice.
    Command,
}

impl Agent {
    /// As the chat's sentences name it: *Claude is working*, *Message Codex*.
    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude",
            Agent::Codex => "Codex",
            Agent::Opencode => "opencode",
        }
    }

    /// The program, as the agent watcher names the one in a pane's foreground.
    pub fn program(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Opencode => "opencode",
        }
    }

    /// What the chat offers when the agent left the pane's foreground.
    pub fn not_running(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code is not running in this pane",
            Agent::Codex => "Codex is not running in this pane",
            Agent::Opencode => "opencode is not running in this pane",
        }
    }

    pub fn stop(self) -> Stop {
        match self {
            Agent::Claude | Agent::Codex => Stop::Keys(b"\x1b"),
            Agent::Opencode => Stop::Command,
        }
    }

    /// Only Claude Code has the composer's extras: slash commands, `@` files,
    /// images, shell mode, the model and effort pickers, the queue.
    pub fn has_composer_extras(self) -> bool {
        self == Agent::Claude
    }
}
