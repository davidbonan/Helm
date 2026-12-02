//! What a Claude Code session's status line shows (specs/conversation.md §15): its
//! model and effort, permission mode, context used, and the config dir it runs
//! with — read from Claude's own files, labelled here for the Mac and the phone.

use std::path::Path;

/// Past this share of the window, the context reads as nearly full.
const HIGH_CONTEXT_PERCENT: u64 = 80;
const DEFAULT_CONFIG: &str = ".claude";
const NAMED_CONFIG_PREFIX: &str = ".claude-";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClaudeStatus {
    /// Model id of the last answer (`claude-opus-5-5`).
    pub model: Option<String>,
    pub effort: Option<String>,
    /// Tokens the conversation holds, as of the last answer or compaction.
    pub context: Option<u64>,
    /// The window auto-compact works against, when the user set one.
    pub compact_window: Option<u64>,
    /// Claude's own name for it (`acceptEdits`).
    pub permission_mode: Option<String>,
    /// Label of a config dir other than `~/.claude` (`PERSO`).
    pub account: Option<String>,
}

impl ClaudeStatus {
    /// `Opus 5.5`.
    pub fn model_label(&self) -> Option<String> {
        self.model.as_deref().map(model_label)
    }

    pub fn mode_label(&self) -> Option<&str> {
        Some(match self.permission_mode.as_deref()? {
            "acceptEdits" => "accept edits",
            "bypassPermissions" => "bypass",
            other => other,
        })
    }

    pub fn context_percent(&self) -> Option<u64> {
        let window = self.compact_window.filter(|&window| window > 0)?;
        Some(self.context? * 100 / window)
    }

    /// `226k / 450k`, or `226k` without a known window.
    pub fn context_label(&self) -> Option<String> {
        let used = tokens_label(self.context?);
        Some(match self.compact_window {
            Some(window) => format!("{used} / {}", tokens_label(window)),
            None => used,
        })
    }

    pub fn is_context_high(&self) -> bool {
        self.context_percent()
            .is_some_and(|percent| percent >= HIGH_CONTEXT_PERCENT)
    }
}

/// `claude-opus-5-5` → `Opus 5.5`, `claude-3-5-haiku-20241022` → `Haiku 3.5`; an id
/// of another shape as it is.
fn model_label(id: &str) -> String {
    let Some(rest) = id.strip_prefix("claude-") else {
        return id.to_owned();
    };
    let parts: Vec<&str> = rest.split('-').filter(|part| part.len() < 8).collect();
    let (version, names): (Vec<&str>, Vec<&str>) = parts
        .iter()
        .partition(|part| part.chars().all(|c| c.is_ascii_digit()));
    let names: Vec<String> = names.iter().map(|name| capitalized(name)).collect();
    [names.join(" "), version.join(".")]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn tokens_label(tokens: u64) -> String {
    match tokens {
        0..1_000 => tokens.to_string(),
        1_000..1_000_000 => format!("{}k", tokens / 1_000),
        _ => format!("{:.1}M", tokens as f64 / 1_000_000.0),
    }
}

/// `~/.claude-perso` → `PERSO`, another dir by its name; nothing for `~/.claude`.
pub fn account_label(config: &Path, home: &Path) -> Option<String> {
    if config == home.join(DEFAULT_CONFIG) {
        return None;
    }
    let name = config.file_name()?.to_str()?;
    Some(match name.strip_prefix(NAMED_CONFIG_PREFIX) {
        Some(account) if !account.is_empty() => account.to_uppercase(),
        _ => name.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status() -> ClaudeStatus {
        ClaudeStatus {
            model: Some("claude-opus-5-5".into()),
            effort: Some("high".into()),
            context: Some(226_400),
            compact_window: Some(450_000),
            permission_mode: Some("auto".into()),
            account: None,
        }
    }

    #[test]
    fn model_ids_read_as_claude_names_them() {
        let label = |id: &str| {
            ClaudeStatus {
                model: Some(id.into()),
                ..ClaudeStatus::default()
            }
            .model_label()
            .unwrap()
        };
        assert_eq!(label("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(label("claude-sonnet-4-5-20250929"), "Sonnet 4.5");
        assert_eq!(label("claude-3-5-haiku-20241022"), "Haiku 3.5");
        assert_eq!(label("claude-fable-5-2"), "Fable 5.2");
        assert_eq!(label("gpt-5"), "gpt-5");
    }

    #[test]
    fn context_reads_against_the_compact_window() {
        let status = status();
        assert_eq!(status.context_percent(), Some(50));
        assert_eq!(status.context_label().as_deref(), Some("226k / 450k"));
        assert!(!status.is_context_high());

        let full = ClaudeStatus {
            context: Some(387_000),
            ..status
        };
        assert!(full.is_context_high());
    }

    #[test]
    fn without_a_window_the_context_shows_its_tokens_alone() {
        let status = ClaudeStatus {
            compact_window: None,
            context: Some(1_250_000),
            ..status()
        };
        assert_eq!(status.context_percent(), None);
        assert_eq!(status.context_label().as_deref(), Some("1.2M"));
        assert!(!status.is_context_high());
    }

    #[test]
    fn permission_modes_read_as_words() {
        let mode = |mode: &str| {
            ClaudeStatus {
                permission_mode: Some(mode.into()),
                ..status()
            }
            .mode_label()
            .map(str::to_owned)
        };
        assert_eq!(mode("default").as_deref(), Some("default"));
        assert_eq!(mode("acceptEdits").as_deref(), Some("accept edits"));
        assert_eq!(mode("plan").as_deref(), Some("plan"));
        assert_eq!(mode("auto").as_deref(), Some("auto"));
        assert_eq!(mode("bypassPermissions").as_deref(), Some("bypass"));
    }

    #[test]
    fn only_a_config_dir_other_than_the_default_names_an_account() {
        let home = Path::new("/Users/me");
        let account = |dir: &str| account_label(Path::new(dir), home);
        assert_eq!(account("/Users/me/.claude"), None);
        assert_eq!(account("/Users/me/.claude-perso").as_deref(), Some("PERSO"));
        assert_eq!(
            account("/work/claude-config").as_deref(),
            Some("claude-config")
        );
    }
}
