//! What the chat can do with a session (specs/plan/agent-chat-native.md §4): its
//! agent's adapter declares it, the Mac and the phone read it instead of the
//! agent's name.

/// How the chat's Stop reaches the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// Typed into the pane.
    Keys(&'static [u8]),
    /// Sent through the agent's connection: its TUI needs `Esc` twice.
    Command,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub stop: Stop,
    /// The composer offers the agent's slash commands.
    pub slash_commands: bool,
    /// The status line shows the model and effort, and switches them.
    pub model_picker: bool,
    /// A command typed in the agent's shell mode is reported by no event: the
    /// chat records it.
    pub shell_mode: bool,
}

const ESC: &[u8] = b"\x1b";

impl Capabilities {
    pub const CLAUDE_CODE: Self = Self {
        stop: Stop::Keys(ESC),
        slash_commands: true,
        model_picker: true,
        shell_mode: true,
    };

    pub const CODEX: Self = Self {
        stop: Stop::Keys(ESC),
        slash_commands: false,
        model_picker: false,
        shell_mode: false,
    };

    pub const OPENCODE: Self = Self {
        stop: Stop::Command,
        slash_commands: false,
        model_picker: false,
        shell_mode: false,
    };
}
