//! The slash commands the phone's `/` list offers (specs/conversation.md §7):
//! Claude Code's built-ins, then the commands and skills of the session's project
//! and of the Claude config directory.

use std::ops::Range;
use std::path::Path;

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

/// A `/word` of a draft, at its start or after whitespace.
#[derive(Debug, PartialEq, Eq)]
pub struct SlashWord<'a> {
    /// Byte range in the draft, slash included.
    pub range: Range<usize>,
    /// The word after its slash.
    pub query: &'a str,
}

/// The `/word` the caret (a byte offset) stands in, past its slash.
pub fn slash_word_at(draft: &str, caret: usize) -> Option<SlashWord<'_>> {
    let start = draft[..caret]
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(index, c)| index + c.len_utf8());
    if start == caret {
        return None;
    }
    let end = draft[caret..]
        .find(char::is_whitespace)
        .map_or(draft.len(), |offset| caret + offset);
    let query = draft[start..end].strip_prefix('/')?;
    Some(SlashWord {
        range: start..end,
        query,
    })
}

/// Replaces the `/word` at `word` with `/name` and a space; returns the caret
/// (a byte offset) after that space.
pub fn complete_slash_word(draft: &mut String, word: Range<usize>, name: &str) -> usize {
    let completion = format!("/{name}");
    let spaced = draft[word.end..].starts_with(' ');
    let caret = word.start + completion.len() + 1;
    draft.replace_range(word, &completion);
    if !spaced {
        draft.insert(caret - 1, ' ');
    }
    caret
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

/// The message runs a built-in that answers in the TUI alone, a menu or a
/// panel no hook reports: the chat would show nothing. `/resume <id>` resumes
/// at once.
pub fn answers_in_terminal(message: &str) -> bool {
    let Some(command) = message.trim().strip_prefix('/') else {
        return false;
    };
    let (name, argument) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    match name {
        "model" | "effort" | "resume" => argument.trim().is_empty(),
        "context" | "cost" | "help" | "memory" => true,
        _ => false,
    }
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
    fn the_slash_word_is_the_one_under_the_caret_anywhere_in_the_draft() {
        let query = |draft: &'static str, caret| slash_word_at(draft, caret).map(|w| w.query);
        assert_eq!(query("/pr", 3), Some("pr"));
        assert_eq!(query("fix it then /rev now", 15), Some("rev"));
        assert_eq!(query("fix it then /rev now", 14), Some("rev"));
        assert_eq!(query("fix it then /rev now", 20), None);
        assert_eq!(query("open src/main.rs", 10), None);
        assert_eq!(query("/compact ", 9), None);
    }

    #[test]
    fn completing_a_slash_word_replaces_it_and_puts_the_caret_after_a_space() {
        let mut draft = "fix it then /rev now".to_owned();
        let caret = complete_slash_word(&mut draft, 12..16, "review-pr");
        assert_eq!(draft, "fix it then /review-pr now");
        assert_eq!(&draft[..caret], "fix it then /review-pr ");

        let mut draft = "/co".to_owned();
        let caret = complete_slash_word(&mut draft, 0..3, "compact");
        assert_eq!(draft, "/compact ");
        assert_eq!(caret, draft.len());
    }

    #[test]
    fn a_built_in_menu_answers_in_the_terminal_unless_its_argument_skips_it() {
        assert!(answers_in_terminal("/resume"));
        assert!(answers_in_terminal("/model"));
        assert!(!answers_in_terminal(&model_command("sonnet")));
        assert!(answers_in_terminal("/effort"));
        assert!(!answers_in_terminal(&effort_command("high")));
        assert!(!answers_in_terminal("/compact"));
        assert!(!answers_in_terminal("resume the work"));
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
