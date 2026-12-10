//! A Claude Code session started by another from its pane, in a new tab of the same
//! worktree, that reports back to it through Claude Code's own session messaging
//! (specs/cli.md §11).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::agents::Preset;
use crate::terminal::pty::shell_single_quote;

/// The config dir of the session asking: the child must share its account and
/// settings to reach it by name.
pub const CONFIG_DIR_ENV: &str = "CLAUDE_CONFIG_DIR";

pub const TAB_NAME: &str = "Child session";

/// What `helm spawn` asks of the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spawn {
    /// `HELM_PANE` of the parent: the child opens in that pane's worktree.
    pub pane: u64,
    /// The parent's session name, as its peers address it.
    pub parent: String,
    pub task: String,
    pub config_dir: Option<PathBuf>,
}

/// The child's first prompt: the task, behind the duty to report to `parent`.
pub fn prompt(parent: &str, task: &str) -> String {
    format!(
        "You are a child session: the Claude Code session \"{parent}\" started you to do \
         the task below and waits for your report. When the task is done, or as soon as \
         you are blocked or need a decision, report to it with SendMessage, addressed to \
         \"{parent}\" exactly: what you did, what you found, the files you changed, the \
         open questions. Never end your work without that report.\n\nTask:\n{task}"
    )
}

/// Typed into the tab's login shell, the prompt in `$HELM_PROMPT`.
pub fn command(config_dir: Option<&Path>) -> String {
    let claude = Preset::ClaudeCode.agent().prompt_command;
    match config_dir {
        Some(dir) => format!(
            "{CONFIG_DIR_ENV}={} {claude}",
            shell_single_quote(&dir.to_string_lossy())
        ),
        None => claude,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_makes_the_child_report_to_its_parent_by_name() {
        let prompt = prompt("Fix the build [a1b2c3]", "Run the tests");
        assert!(prompt.contains("SendMessage, addressed to \"Fix the build [a1b2c3]\""));
        assert!(prompt.ends_with("Task:\nRun the tests"));
    }

    #[test]
    fn the_child_runs_claude_in_the_parents_config_dir() {
        assert_eq!(command(None), "claude \"$HELM_PROMPT\"");
        assert_eq!(
            command(Some(Path::new("/Users/me/.claude perso"))),
            "CLAUDE_CONFIG_DIR='/Users/me/.claude perso' claude \"$HELM_PROMPT\""
        );
    }
}
