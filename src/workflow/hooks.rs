//! The Claude Code side of a run (workflows.md §6): the launch command, and the
//! hook inputs a run tracks, parsed back. The hooks file itself is helm's shared
//! one ([`crate::claude_hooks`]).

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::run::RunEvent;
use crate::claude_hooks;
use crate::terminal::pty::shell_single_quote;

/// Set on the Claude process, inherited by its hooks: which run an event is for.
pub const RUN_ENV: &str = "HELM_WORKFLOW_RUN";

/// A hook event as a run sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "hook", rename_all = "snake_case")]
pub enum Hook {
    Stop {
        turn: String,
        last_message: Option<String>,
    },
    PermissionPrompt,
    /// `/compact` or `/clear` done: the session starts over.
    SessionReset,
}

impl Hook {
    pub fn into_event(self) -> RunEvent {
        match self {
            Self::Stop { turn, last_message } => RunEvent::TurnEnded { turn, last_message },
            Self::PermissionPrompt => RunEvent::PermissionPrompt,
            Self::SessionReset => RunEvent::SessionReset,
        }
    }
}

#[derive(Deserialize)]
struct HookInput {
    hook_event_name: String,
    #[serde(default)]
    prompt_id: String,
    last_assistant_message: Option<String>,
    notification_type: Option<String>,
    source: Option<String>,
}

/// `None` for what the run does not track (a malformed input, another hook, a
/// notification other than a permission prompt, a session start other than a
/// compact or a clear).
pub fn parse_hook_input(input: &serde_json::Value) -> Option<Hook> {
    let input = HookInput::deserialize(input).ok()?;
    match input.hook_event_name.as_str() {
        "Stop" => Some(Hook::Stop {
            turn: input.prompt_id,
            last_message: input.last_assistant_message,
        }),
        "Notification" => (input.notification_type.as_deref() == Some("permission_prompt"))
            .then_some(Hook::PermissionPrompt),
        "SessionStart" => matches!(input.source.as_deref(), Some("compact" | "clear"))
            .then_some(Hook::SessionReset),
        _ => None,
    }
}

/// Run through the login shell; the first step travels as Claude's initial prompt.
pub fn launch_command(claude: &str, hooks_file: &Path, prompt: Option<&str>) -> String {
    let mut command = format!("{claude} {}", claude_hooks::settings_option(hooks_file));
    if let Some(prompt) = prompt {
        command.push(' ');
        command.push_str(&shell_single_quote(prompt));
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(input: &str) -> Option<Hook> {
        parse_hook_input(&serde_json::from_str(input).unwrap())
    }

    #[test]
    fn a_stop_input_carries_the_turn_and_the_last_message() {
        let input = r#"{"hook_event_name":"Stop","prompt_id":"p1",
            "last_assistant_message":"PONG\n\n[[STEP_DONE]]","stop_hook_active":false}"#;
        assert_eq!(
            parse(input),
            Some(Hook::Stop {
                turn: "p1".to_owned(),
                last_message: Some("PONG\n\n[[STEP_DONE]]".to_owned()),
            })
        );
    }

    #[test]
    fn only_a_permission_notification_is_tracked() {
        let notification = |kind: &str| {
            parse(&format!(
                r#"{{"hook_event_name":"Notification","notification_type":"{kind}"}}"#
            ))
        };
        assert_eq!(
            notification("permission_prompt"),
            Some(Hook::PermissionPrompt)
        );
        assert_eq!(notification("idle_prompt"), None);
        assert_eq!(parse(r#"{"hook_event_name":"PreToolUse"}"#), None);
        assert_eq!(parse(r#"{"prompt_id":"p1"}"#), None);
    }

    #[test]
    fn only_a_compact_or_clear_session_start_is_tracked() {
        let start = |source: &str| {
            parse(&format!(
                r#"{{"hook_event_name":"SessionStart","source":"{source}"}}"#
            ))
        };
        assert_eq!(start("compact"), Some(Hook::SessionReset));
        assert_eq!(start("clear"), Some(Hook::SessionReset));
        assert_eq!(start("startup"), None);
        assert_eq!(start("resume"), None);
    }

    #[test]
    fn the_launch_command_quotes_the_prompt_and_omits_it_on_a_gate() {
        let hooks = Path::new("/s/hooks dir/claude.json");
        assert_eq!(
            launch_command("claude", hooks, Some("Fix it's bug")),
            r"claude --settings '/s/hooks dir/claude.json' 'Fix it'\''s bug'"
        );
        assert_eq!(
            launch_command("claude", hooks, None),
            "claude --settings '/s/hooks dir/claude.json'"
        );
    }
}
