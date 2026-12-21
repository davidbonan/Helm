//! helm's opencode TUI plugin (specs/conversation-agents.md §3): named in every
//! pane's `OPENCODE_CLI_CONFIG_CONTENT`, which opencode merges into its CLI config
//! without writing it — so any opencode v2 run there loads it.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::persistence::write_changed;

/// The CLI config opencode merges over its `cli.json`.
pub const CLI_CONFIG_ENV: &str = "OPENCODE_CLI_CONFIG_CONTENT";

const PLUGINS: &str = "plugins";
const FOLDER: &str = "opencode-plugin";

/// opencode loads a folder whose `package.json` makes `tui.js` an ES module.
const PACKAGE: &str = r#"{"type":"module"}"#;
const TUI: &str = include_str!("tui.js");

/// `<support>/opencode-plugin`; a temp path when the support dir is unknown.
pub fn dir() -> PathBuf {
    crate::persistence::support_file(FOLDER)
        .unwrap_or_else(|| std::env::temp_dir().join("helm").join(FOLDER))
}

/// Writes the plugin's files that differ: running TUIs reload it.
pub fn install(dir: &Path) -> io::Result<()> {
    write_changed(&dir.join("package.json"), PACKAGE)?;
    write_changed(&dir.join("tui.js"), TUI)
}

/// The user's `cli.json`, as opencode finds it.
pub fn user_cli_config() -> Option<String> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    std::fs::read_to_string(config.join("opencode").join("cli.json")).ok()
}

/// `OPENCODE_CLI_CONFIG_CONTENT` for a pane: helm's plugin first in `plugins`.
/// opencode replaces an array it merges, so the plugins the user listed follow:
/// those of `inherited` — the value helm itself was started with, its other keys
/// kept — else those of the user's `cli.json`.
pub fn cli_config_content(inherited: Option<&str>, user_cli: Option<&str>, dir: &Path) -> String {
    let mut config = inherited.and_then(object).unwrap_or_default();
    let user_plugins = match config.get(PLUGINS) {
        Some(plugins) => plugins.as_array().cloned().unwrap_or_default(),
        None => user_cli
            .and_then(object)
            .and_then(|cli| cli.get(PLUGINS)?.as_array().cloned())
            .unwrap_or_default(),
    };
    let helm = Value::from(dir.to_string_lossy());
    let plugins: Vec<Value> = std::iter::once(helm.clone())
        .chain(user_plugins.into_iter().filter(|plugin| *plugin != helm))
        .collect();
    config.insert(PLUGINS.to_owned(), Value::Array(plugins));
    Value::Object(config).to_string()
}

/// A JSON object, written as opencode reads its config: comments and trailing
/// commas allowed.
fn object(text: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str(&strict_json(text)).ok()? {
        Value::Object(fields) => Some(fields),
        _ => None,
    }
}

/// `text` without its comments and the commas before a closing bracket.
fn strict_json(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                kept.push(c);
                while let Some(c) = chars.next() {
                    kept.push(c);
                    match c {
                        '\\' => kept.extend(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '/' if chars.peek() == Some(&'/') => {
                chars.by_ref().find(|&c| c == '\n');
                kept.push('\n');
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                chars
                    .by_ref()
                    .find(|&c| std::mem::replace(&mut last, c) == '*' && c == '/');
            }
            ']' | '}' => {
                let comma = kept.trim_end().len().checked_sub(1);
                if let Some(at) = comma.filter(|&at| kept.as_bytes()[at] == b',') {
                    kept.remove(at);
                }
                kept.push(c);
            }
            _ => kept.push(c),
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const DIR: &str = "/support/opencode-plugin";

    fn content(inherited: Option<&str>, user_cli: Option<&str>) -> Value {
        serde_json::from_str(&cli_config_content(inherited, user_cli, Path::new(DIR))).unwrap()
    }

    #[test]
    fn install_writes_the_plugin_and_restores_an_edited_file() {
        let dir = tempfile::tempdir().unwrap();
        install(dir.path()).unwrap();
        std::fs::write(dir.path().join("tui.js"), "edited").unwrap();

        install(dir.path()).unwrap();

        let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(read("package.json"), PACKAGE);
        assert_eq!(read("tui.js"), TUI);
    }

    #[test]
    fn the_plugin_speaks_helm_s_protocol() {
        let protocol = crate::conversation::opencode::connection::PROTOCOL;
        assert!(TUI.contains(&format!("const PROTOCOL = {protocol};")));
    }

    #[test]
    fn alone_it_names_helm_s_plugin() {
        assert_eq!(content(None, None), json!({"plugins": [DIR]}));
    }

    #[test]
    fn the_user_s_cli_json_plugins_follow_helm_s() {
        let cli = r#"{
          // mine
          "theme": "dark",
          "plugins": ["/a", /* the second */ "/b",],
        }"#;
        assert_eq!(
            content(None, Some(cli)),
            json!({"plugins": [DIR, "/a", "/b"]})
        );
    }

    #[test]
    fn an_inherited_value_keeps_its_keys_and_hides_cli_json_s_plugins() {
        let inherited =
            r#"{"plugins": ["/mine", "/support/opencode-plugin"], "diffs": {"wrap": true}}"#;
        let cli = r#"{"plugins": ["/hidden"]}"#;
        assert_eq!(
            content(Some(inherited), Some(cli)),
            json!({"plugins": [DIR, "/mine"], "diffs": {"wrap": true}})
        );
    }

    #[test]
    fn an_unreadable_value_or_file_is_left_out() {
        assert_eq!(
            content(Some("{nope"), Some("[1]")),
            json!({"plugins": [DIR]})
        );
    }

    #[test]
    fn a_comment_marker_inside_a_string_stays() {
        let cli = r#"{"plugins": ["https://x.test/p", "/a/*b*/c"]}"#;
        assert_eq!(
            content(None, Some(cli)),
            json!({"plugins": [DIR, "https://x.test/p", "/a/*b*/c"]})
        );
    }
}
