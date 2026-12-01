//! The slash commands the phone's `/` list offers (specs/conversation.md §7):
//! Claude Code's built-ins, then the commands and skills of the session's project
//! and of the Claude config directory.

use std::path::Path;

const BUILTIN_COMMANDS: [(&str, &str); 10] = [
    ("clear", "Start a new conversation"),
    ("compact", "Summarize the conversation to free up context"),
    ("context", "Show how full the context is"),
    ("cost", "Show this session's cost"),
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

fn unquoted(value: &str) -> &str {
    ['"', '\'']
        .into_iter()
        .find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote))
        .unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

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
