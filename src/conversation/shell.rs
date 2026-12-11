//! Claude Code's shell mode (specs/conversation.md §14): a message opening on `!`
//! runs as a command in the session's shell. No hook reports it, so helm records
//! the command it typed.

const SIGIL: char = '!';

/// The draft puts Claude Code in shell mode: `Enter` runs it as a command.
pub fn is_shell_mode(draft: &str) -> bool {
    draft.starts_with(SIGIL)
}

/// The command a message runs in shell mode; `None` for any other message.
pub fn shell_command(message: &str) -> Option<&str> {
    let command = message.strip_prefix(SIGIL)?.trim();
    (!command.is_empty()).then_some(command)
}

/// The command as typed in Claude Code's field: after its `!`.
pub fn typed_command(command: &str) -> String {
    format!("{SIGIL}{command}")
}

/// The command as the chat shows it: `! command`.
pub fn shown_line(command: &str) -> String {
    format!("{SIGIL} {command}")
}

/// [`shown_line`] as markdown: a code block, its fence longer than any backtick
/// run inside, so no line of the command ends the block.
pub fn shown_command(command: &str) -> String {
    let longest_run = command.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest_run.max(2) + 1);
    format!("{fence}\n{}\n{fence}", shown_line(command))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_message_opening_on_a_bang_runs_a_command() {
        assert_eq!(shell_command("!git status "), Some("git status"));
        assert_eq!(shell_command("! ls"), Some("ls"));
        assert_eq!(shell_command("!"), None);
        assert_eq!(shell_command("fix it!"), None);
    }
}
