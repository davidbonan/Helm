//! An agent session started by a Claude Code session from its pane, in a new tab of
//! the same worktree (specs/cli.md §11). A Claude Code child reports by itself,
//! through Claude Code's session messaging; helm reads a Codex or opencode child's
//! report in its chat and hands it to the parent.

pub mod children;
pub mod report;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::agents::Preset;
use crate::terminal::pty::shell_single_quote;

/// The config dir of the session asking: the child must share its account and
/// settings to reach it by name.
pub const CONFIG_DIR_ENV: &str = "CLAUDE_CONFIG_DIR";

pub const TAB_NAME: &str = "Child session";

/// What opens a line an agent's TUI takes as a command of its own.
const TUI_COMMANDS: [char; 2] = ['/', '!'];

/// What `helm spawn` asks of the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spawn {
    /// `HELM_PANE` of the parent: the child opens in that pane's worktree.
    pub pane: u64,
    pub agent: ChildAgent,
    pub task: String,
}

/// What `helm send` asks of the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowUp {
    #[serde(flatten)]
    pub child: ChildRef,
    pub message: String,
}

/// A child as its parent names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildRef {
    /// `HELM_PANE` of the parent.
    pub pane: u64,
    /// The child's own.
    pub child: u64,
}

impl ChildRef {
    pub fn not_found(self) -> String {
        format!(
            "no child {} of this pane: its tab was closed, or another pane started it",
            self.child
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "program", rename_all = "snake_case")]
pub enum ChildAgent {
    Claude {
        /// The parent's session name, as its peers address it.
        parent: String,
        config_dir: Option<PathBuf>,
    },
    Codex,
    Opencode,
}

impl ChildAgent {
    pub fn preset(&self) -> Preset {
        match self {
            ChildAgent::Claude { .. } => Preset::ClaudeCode,
            ChildAgent::Codex => Preset::Codex,
            ChildAgent::Opencode => Preset::Opencode,
        }
    }

    /// Its report goes to the parent without helm.
    pub fn reports_itself(&self) -> bool {
        matches!(self, ChildAgent::Claude { .. })
    }

    /// The child's first prompt: the task, behind the duty to report.
    pub fn prompt(&self, task: &str) -> String {
        let duty = match self {
            ChildAgent::Claude { parent, .. } => format!(
                "You are a child session: the Claude Code session \"{parent}\" started you to do \
                 the task below and waits for your report. When the task is done, or as soon as \
                 you are blocked or need a decision, report to it with SendMessage, addressed to \
                 \"{parent}\" exactly: what you did, what you found, the files you changed, the \
                 open questions. Never end your work without that report."
            ),
            ChildAgent::Codex | ChildAgent::Opencode => {
                "You are a child session: a Claude Code session started you to do the task below \
                 and waits for your report. The last message of your turn is that report, handed \
                 to it word for word: what you did, what you found, the files you changed, the \
                 open questions. When you are blocked or need a decision, end your turn with the \
                 question: the answer comes as your next message."
                    .to_owned()
            }
        };
        format!("{duty}\n\nTask:\n{task}")
    }

    /// Typed into the tab's login shell, the prompt in `$HELM_PROMPT`.
    pub fn command(&self) -> String {
        let command = self.preset().agent().prompt_command;
        match self {
            ChildAgent::Claude {
                config_dir: Some(dir),
                ..
            } => format!(
                "{CONFIG_DIR_ENV}={} {command}",
                shell_single_quote(&dir.to_string_lossy())
            ),
            _ => command,
        }
    }
}

/// The child's TUI would run `message` instead of handing it to the agent.
pub fn is_tui_command(message: &str) -> bool {
    message.trim_start().starts_with(TUI_COMMANDS)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn claude(config_dir: Option<&Path>) -> ChildAgent {
        ChildAgent::Claude {
            parent: "Fix the build [a1b2c3]".to_owned(),
            config_dir: config_dir.map(Path::to_owned),
        }
    }

    #[test]
    fn the_prompt_makes_a_claude_child_report_to_its_parent_by_name() {
        let prompt = claude(None).prompt("Run the tests");
        assert!(prompt.contains("SendMessage, addressed to \"Fix the build [a1b2c3]\""));
        assert!(prompt.ends_with("Task:\nRun the tests"));
    }

    #[test]
    fn the_prompt_of_a_child_helm_reads_asks_for_no_tool_it_lacks() {
        for agent in [ChildAgent::Codex, ChildAgent::Opencode] {
            let prompt = agent.prompt("Run the tests");
            assert!(prompt.contains("The last message of your turn is that report"));
            assert!(!prompt.contains("SendMessage"));
            assert!(prompt.ends_with("Task:\nRun the tests"));
        }
    }

    #[test]
    fn a_claude_child_runs_in_the_parents_config_dir() {
        assert_eq!(claude(None).command(), "claude \"$HELM_PROMPT\"");
        assert_eq!(
            claude(Some(Path::new("/Users/me/.claude perso"))).command(),
            "CLAUDE_CONFIG_DIR='/Users/me/.claude perso' claude \"$HELM_PROMPT\""
        );
    }

    #[test]
    fn a_child_runs_its_own_agent() {
        assert_eq!(ChildAgent::Codex.command(), "codex \"$HELM_PROMPT\"");
        assert_eq!(
            ChildAgent::Opencode.command(),
            "opencode --prompt \"$HELM_PROMPT\""
        );
    }
}
