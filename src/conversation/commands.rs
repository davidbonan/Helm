//! The slash commands the phone's `/` list offers (specs/conversation.md §7):
//! Claude Code's built-ins, then the commands and skills of the session's project
//! and of the Claude config directory.

use std::path::Path;

use crate::conversation::agent::Agent;

const BUILTIN_COMMANDS: [(&str, &str); 11] = [
    ("clear", "Start a new conversation"),
    ("compact", "Summarize the conversation to free up context"),
    ("context", "Show how full the context is"),
    ("cost", "Show this session's cost"),
    ("effort", "Set the effort level"),
    ("help", "Show help"),
    ("init", "Write a CLAUDE.md for this project"),
    ("memory", "Edit memory files"),
    ("model", "Switch model"),
    ("resume", "Resume an earlier conversation"),
    ("review", "Review a pull request"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCommand {
    pub name: String,
    pub description: String,
}

/// Built-ins by name, then `.claude/commands/*.md` and `.claude/skills/*/SKILL.md`
/// of `cwd` and of `config` by name; a name already listed keeps its first entry.
pub fn slash_commands(cwd: &Path, config: &Path) -> Vec<SlashCommand> {
    let mut custom = Vec::new();
    for root in [cwd.join(".claude"), config.to_path_buf()] {
        custom.extend(command_files(&root.join("commands")));
        custom.extend(skill_dirs(&root.join("skills")));
    }
    custom.sort_by(|a, b| a.name.cmp(&b.name));
    let builtins = BUILTIN_COMMANDS
        .iter()
        .map(|(name, description)| SlashCommand {
            name: (*name).to_owned(),
            description: (*description).to_owned(),
        });
    let mut listed: Vec<SlashCommand> = Vec::new();
    for command in builtins.chain(custom) {
        if !listed.iter().any(|seen| seen.name == command.name) {
            listed.push(command);
        }
    }
    listed
}

fn command_files(dir: &Path) -> Vec<SlashCommand> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "md") && path.is_file())
        .filter_map(|path| {
            Some(SlashCommand {
                name: path.file_stem()?.to_string_lossy().into_owned(),
                description: frontmatter_description(&path),
            })
        })
        .collect()
}

fn skill_dirs(dir: &Path) -> Vec<SlashCommand> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path().join("SKILL.md"))
        .filter(|skill| skill.is_file())
        .filter_map(|skill| {
            Some(SlashCommand {
                name: skill.parent()?.file_name()?.to_string_lossy().into_owned(),
                description: frontmatter_description(&skill),
            })
        })
        .collect()
}

/// The `description:` of the file's `---` frontmatter, empty without one.
fn frontmatter_description(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return String::new();
    }
    let mut frontmatter = lines.take_while(|line| line.trim_end() != "---");
    let Some(value) = frontmatter.find_map(|line| line.strip_prefix("description:")) else {
        return String::new();
    };
    let continuation: Vec<&str> = frontmatter
        .take_while(|line| line.trim().is_empty() || line.starts_with([' ', '\t']))
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    yaml_scalar(value.trim(), &continuation)
}

/// A YAML scalar from its first line and its indented continuation lines: a
/// literal block (`|`) keeps its line breaks, a folded one (`>`) or a plain or
/// quoted value spanning lines joins them with spaces.
fn yaml_scalar(first: &str, continuation: &[&str]) -> String {
    if first.starts_with('|') {
        return continuation.join("\n");
    }
    if first.starts_with('>') {
        return continuation.join(" ");
    }
    let joined = std::iter::once(first)
        .chain(continuation.iter().copied())
        .collect::<Vec<_>>()
        .join(" ");
    unquoted(&joined).to_owned()
}

/// The commands a `/word` names: a word of their name, or the name itself,
/// starts with `query`.
pub fn matching_commands<'a>(commands: &'a [SlashCommand], query: &str) -> Vec<&'a SlashCommand> {
    let query = query.to_lowercase();
    commands
        .iter()
        .filter(|command| {
            let name = command.name.to_lowercase();
            name.starts_with(&query)
                || name
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|word| word.starts_with(&query))
        })
        .collect()
}

/// A model `/model <alias>` switches to without opening Claude Code's menu.
pub struct ModelChoice {
    pub alias: &'static str,
    /// How the model's name starts (`Opus` for `Opus 5.5`).
    pub label: &'static str,
    pub description: &'static str,
}

/// In the order of Claude Code's menu, described as it describes them.
pub const MODEL_CHOICES: [ModelChoice; 5] = [
    ModelChoice {
        alias: "default",
        label: "Default",
        description: "Recommended for your plan",
    },
    ModelChoice {
        alias: "opus",
        label: "Opus",
        description: "For complex work and everyday tasks",
    },
    ModelChoice {
        alias: "fable",
        label: "Fable",
        description: "For your toughest challenges",
    },
    ModelChoice {
        alias: "sonnet",
        label: "Sonnet",
        description: "Most efficient for simpler tasks",
    },
    ModelChoice {
        alias: "haiku",
        label: "Haiku",
        description: "Fastest for quick answers",
    },
];

/// The message that switches the session to the model `alias` names.
pub fn model_command(alias: &str) -> String {
    format!("/model {alias}")
}

/// An effort level `/effort <level>` sets, named as Claude names it.
pub struct EffortChoice {
    pub level: &'static str,
    pub description: &'static str,
}

/// From the lightest, described as Claude Code describes them.
pub const EFFORT_CHOICES: [EffortChoice; 5] = [
    EffortChoice {
        level: "low",
        description: "Quick, straightforward implementation with minimal overhead",
    },
    EffortChoice {
        level: "medium",
        description: "Balanced approach with standard implementation and testing",
    },
    EffortChoice {
        level: "high",
        description: "Comprehensive implementation with extensive testing and documentation",
    },
    EffortChoice {
        level: "xhigh",
        description: "Deeper reasoning than high, just below maximum (on supported models)",
    },
    EffortChoice {
        level: "max",
        description: "Maximum capability with deepest reasoning",
    },
];

/// The message that sets the session's effort to `level`.
pub fn effort_command(level: &str) -> String {
    format!("/effort {level}")
}

/// An agent's built-ins that answer in its TUI alone.
struct TerminalCommands {
    /// Whatever their argument.
    always: &'static [&'static str],
    /// An argument picks from their menu at once: `/resume <id>`.
    without_argument: &'static [&'static str],
}

impl TerminalCommands {
    const CLAUDE: Self = Self {
        always: &["context", "cost", "help", "memory"],
        without_argument: &["model", "effort", "resume"],
    };

    const CODEX: Self = Self {
        always: &[
            "agents",
            "approve",
            "apps",
            "archive",
            "config",
            "copy",
            "daemon",
            "debug-config",
            "delete",
            "diff",
            "experimental",
            "feedback",
            "fork",
            "hooks",
            "import",
            "keymap",
            "mcp",
            "memories",
            "new",
            "plugins",
            "presets",
            "ps",
            "pwd",
            "rc",
            "remote",
            "rollout",
            "skills",
            "status",
            "subagents",
            "theme",
            "tui",
            "usage",
            "warnings",
            "worktree",
        ],
        without_argument: &[
            "export",
            "goal",
            "model",
            "permissions",
            "pet",
            "pets",
            "rename",
            "resume",
            "review",
            "statusline",
            "title",
        ],
    };

    const OPENCODE: Self = Self {
        always: &[
            "agents",
            "auth",
            "btw",
            "connect",
            "continue",
            "debug",
            "diff",
            "editor",
            "effort",
            "export",
            "find",
            "fork",
            "help",
            "highlights",
            "login",
            "mcps",
            "models",
            "open",
            "pair",
            "plugins",
            "project",
            "projects",
            "resume",
            "sessions",
            "settings",
            "skills",
            "stats",
            "status",
            "terminal",
            "themes",
            "thinking",
            "timeline",
            "update",
            "usage",
            "variants",
            "web",
            "worktrees",
        ],
        without_argument: &["rename"],
    };

    fn of(agent: Agent) -> Self {
        match agent {
            Agent::Claude => Self::CLAUDE,
            Agent::Codex => Self::CODEX,
            Agent::Opencode => Self::OPENCODE,
        }
    }
}

/// The message runs a built-in of `agent` that answers in the TUI alone, a menu or
/// a panel: the chat would show nothing.
pub fn answers_in_terminal(agent: Agent, message: &str) -> bool {
    let Some(command) = message.trim().strip_prefix('/') else {
        return false;
    };
    let (name, argument) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    let commands = TerminalCommands::of(agent);
    commands.always.contains(&name)
        || (argument.trim().is_empty() && commands.without_argument.contains(&name))
}

fn unquoted(value: &str) -> &str {
    ['"', '\'']
        .into_iter()
        .find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote))
        .unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slash_word_matches_the_start_of_a_word_of_a_name() {
        let commands: Vec<SlashCommand> = ["compact", "review-pr", "model"]
            .into_iter()
            .map(|name| SlashCommand {
                name: name.to_owned(),
                description: String::new(),
            })
            .collect();
        let names = |query| -> Vec<&str> {
            matching_commands(&commands, query)
                .iter()
                .map(|command| command.name.as_str())
                .collect()
        };
        assert_eq!(names("pr"), ["review-pr"]);
        assert_eq!(names(""), ["compact", "review-pr", "model"]);
        assert!(names("Users/me").is_empty());
    }

    #[test]
    fn a_built_in_menu_answers_in_the_terminal_unless_its_argument_skips_it() {
        let claude = |message: &str| answers_in_terminal(Agent::Claude, message);

        assert!(claude("/resume"));
        assert!(claude("/model"));
        assert!(!claude(&model_command("sonnet")));
        assert!(claude("/effort"));
        assert!(!claude(&effort_command("high")));
        assert!(!claude("/compact"));
        assert!(!claude("resume the work"));
    }

    #[test]
    fn a_command_goes_to_the_terminal_only_for_the_agent_that_opens_a_menu_there() {
        assert!(answers_in_terminal(Agent::Codex, "/new"));
        assert!(answers_in_terminal(Agent::Codex, "/new Login fix"));
        assert!(!answers_in_terminal(Agent::Claude, "/new"));
        assert!(!answers_in_terminal(Agent::Opencode, "/new"));
        assert!(answers_in_terminal(Agent::Opencode, "/models"));
        assert!(!answers_in_terminal(Agent::Codex, "/models"));
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn project_and_config_commands_and_skills_follow_the_builtins_by_name() {
        let cwd = tempfile::tempdir().unwrap();
        let config = tempfile::tempdir().unwrap();
        write(
            &cwd.path().join(".claude/commands/ship.md"),
            "---\ndescription: \"Ship it\"\n---\nbody",
        );
        write(
            &config.path().join("skills/grill/SKILL.md"),
            "---\nname: grill\ndescription: Grill the plan\n---\n",
        );
        write(&config.path().join("skills/empty/notes.md"), "");

        let commands = slash_commands(cwd.path(), config.path());

        let custom = &commands[BUILTIN_COMMANDS.len()..];
        assert_eq!(
            custom,
            [
                SlashCommand {
                    name: "grill".into(),
                    description: "Grill the plan".into()
                },
                SlashCommand {
                    name: "ship".into(),
                    description: "Ship it".into()
                },
            ]
        );
    }

    #[test]
    fn a_block_description_reads_its_indented_lines() {
        let config = tempfile::tempdir().unwrap();
        write(
            &config.path().join("skills/release/SKILL.md"),
            "---\nname: release\ndescription: >-\n  Deploys a new\n  helm version\nmodel: x\n---\n",
        );
        write(
            &config.path().join("commands/notes.md"),
            "---\ndescription: |\n  First line\n  Second line\n---\n",
        );

        let commands = slash_commands(Path::new("/nonexistent"), config.path());

        let description = |name: &str| {
            let command = commands.iter().find(|c| c.name == name).unwrap();
            command.description.clone()
        };
        assert_eq!(description("release"), "Deploys a new helm version");
        assert_eq!(description("notes"), "First line\nSecond line");
    }

    #[test]
    fn a_project_command_named_like_a_builtin_is_listed_once() {
        let cwd = tempfile::tempdir().unwrap();
        write(
            &cwd.path().join(".claude/commands/review.md"),
            "---\ndescription: Ours\n---\n",
        );

        let commands = slash_commands(cwd.path(), Path::new("/nonexistent"));

        let reviews: Vec<_> = commands.iter().filter(|c| c.name == "review").collect();
        assert_eq!(reviews.len(), 1);
    }
}
