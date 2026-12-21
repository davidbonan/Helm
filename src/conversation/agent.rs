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

const AGENTS: [Agent; 3] = [Agent::Claude, Agent::Codex, Agent::Opencode];

/// Why a pane running an agent offers no chat (conversation.md §6,
/// conversation-agents.md §4.5, §5.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoChat {
    /// A Claude Code that did not load helm's plugin.
    ClaudeWithoutHooks,
    /// Codex runs its thread itself, not on its daemon.
    CodexInProcess,
    /// Neither its report nor its server binds the pane to a thread.
    CodexUnbound,
    /// An opencode without the plugin API helm's plugin uses.
    OpencodeOutdated,
    /// No plugin of helm's said hello: an older opencode, or its config overwritten.
    OpencodeWithoutPlugin,
}

impl NoChat {
    /// What an agent offering no chat lacks, when nothing more is known.
    pub fn of(agent: Agent) -> Self {
        match agent {
            Agent::Claude => NoChat::ClaudeWithoutHooks,
            Agent::Codex => NoChat::CodexUnbound,
            Agent::Opencode => NoChat::OpencodeWithoutPlugin,
        }
    }

    pub fn reason(self) -> &'static str {
        match self {
            NoChat::ClaudeWithoutHooks => {
                "This Claude session has no chat — restart Claude in this pane"
            }
            NoChat::CodexInProcess => {
                "This Codex session has no chat — start `codex` without `-c` or `--profile`"
            }
            NoChat::CodexUnbound => {
                "This Codex session has no chat — start `codex` in this pane, outside tmux, screen or ssh"
            }
            NoChat::OpencodeOutdated => "This opencode has no chat — update opencode",
            NoChat::OpencodeWithoutPlugin => {
                "This opencode has no chat — restart opencode in this pane"
            }
        }
    }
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
    /// The agent a pane runs, by the agent watcher's name for its program.
    pub fn of_program(program: &str) -> Option<Self> {
        AGENTS.into_iter().find(|agent| agent.program() == program)
    }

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
