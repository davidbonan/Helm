//! helm's Claude Code plugin (conversation.md §3): every pane names its folder in
//! `CLAUDE_CODE_PLUGIN_DIRS`, so any Claude run there loads it — launched by helm,
//! a workflow or typed by hand, whatever its config dir. It declares helm's hooks,
//! and a mod for the prompt Claude Code suggests after a turn, which reaches no
//! hook: the mod hooks `prompt.suggest` and runs `helm hook` with it (§14).

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

use crate::claude_hooks::{hooks_by_event, SUBCOMMAND};

/// The plugin folders Claude Code loads besides its installed plugins.
pub const PLUGIN_DIRS_ENV: &str = "CLAUDE_CODE_PLUGIN_DIRS";

/// The `hook_event_name` the mod gives `helm hook`.
pub const SUGGESTION_EVENT: &str = "PromptSuggestion";

const FOLDER: &str = "claude-plugin";

const MANIFEST: &str = r#"{ "name": "helm", "version": "1.0.0", "description": "Feeds helm's chat: Claude Code's hooks and the prompt it suggests." }"#;

/// `<support>/claude-plugin`; a temp path when the support dir is unknown.
pub fn dir() -> PathBuf {
    crate::persistence::support_file(FOLDER)
        .unwrap_or_else(|| std::env::temp_dir().join("helm").join(FOLDER))
}

/// `CLAUDE_CODE_PLUGIN_DIRS` for a pane: the plugin's folder, then the user's own.
pub fn plugin_dirs(inherited: Option<&OsStr>, dir: &Path) -> OsString {
    let own = inherited
        .map(std::env::split_paths)
        .into_iter()
        .flatten()
        .filter(|path| path != dir);
    std::env::join_paths(std::iter::once(dir.to_path_buf()).chain(own))
        .unwrap_or_else(|_| dir.as_os_str().to_owned())
}

/// Writes the plugin's files that differ: a session reads them as it starts.
pub fn install(dir: &Path, helm_exe: &Path) -> io::Result<()> {
    write_changed(&dir.join(".claude-plugin/plugin.json"), MANIFEST)?;
    write_changed(&dir.join("hooks/hooks.json"), &hooks_json(helm_exe))?;
    write_changed(&dir.join("hooks/register.ts"), &module(helm_exe))
}

fn hooks_json(helm_exe: &Path) -> String {
    serde_json::json!({
        "hooks": hooks_by_event(helm_exe),
        "modules": ["./register.ts"],
    })
    .to_string()
}

/// Leaves a file already holding `content` untouched.
fn write_changed(path: &Path, content: &str) -> io::Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|current| current == content) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, content)
}

/// Only Claude Code's own suggestion, once shown: another mod's is not the turn's.
fn module(helm_exe: &Path) -> String {
    let helm = serde_json::Value::from(helm_exe.to_string_lossy()).to_string();
    let hook = serde_json::Value::from(SUBCOMMAND).to_string();
    let event = serde_json::Value::from(SUGGESTION_EVENT).to_string();
    format!(
        r#"import type {{ Register }} from 'claude-code'

export const register: Register = on => {{
  on('prompt.suggest', async ($, e, next) => {{
    const shown = await next(e)
    if (shown.isShown && e.origin.kind === 'suggestion') {{
      const input = {{ hook_event_name: {event}, session_id: await $.session.id(), text: e.text }}
      void $.process.run([{helm}, {hook}], {{ stdin: JSON.stringify(input) }}).catch(() => undefined)
    }}
    return shown
  }})
}}
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pane_loads_the_plugin_and_keeps_the_users_own_plugin_dirs() {
        let dir = Path::new("/S/claude-plugin");

        assert_eq!(plugin_dirs(None, dir), "/S/claude-plugin");
        assert_eq!(
            plugin_dirs(Some(OsStr::new("/mine:/S/claude-plugin")), dir),
            "/S/claude-plugin:/mine"
        );
    }

    #[test]
    fn the_hooks_file_holds_helms_hooks_beside_the_mod() {
        let json: serde_json::Value =
            serde_json::from_str(&hooks_json(Path::new("/a/helm"))).unwrap();

        assert_eq!(json["modules"], serde_json::json!(["./register.ts"]));
        assert_eq!(
            json["hooks"]["SessionStart"][0]["hooks"][0]["command"],
            "'/a/helm' hook"
        );
    }

    #[test]
    fn install_rewrites_only_a_changed_file() {
        let tmp = tempfile::tempdir().unwrap();
        let hooks = tmp.path().join("hooks/hooks.json");
        install(tmp.path(), Path::new("/a/helm")).unwrap();
        let written = std::fs::metadata(&hooks).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));

        install(tmp.path(), Path::new("/a/helm")).unwrap();
        assert_eq!(
            std::fs::metadata(&hooks).unwrap().modified().unwrap(),
            written
        );

        install(tmp.path(), Path::new("/b/helm")).unwrap();
        assert!(std::fs::read_to_string(&hooks)
            .unwrap()
            .contains("'/b/helm' hook"));
    }

    #[test]
    fn the_module_runs_the_quoted_helm_binary() {
        let module = module(Path::new("/Apps/my \"helm\"/helm"));

        assert!(module.contains(r#"$.process.run(["/Apps/my \"helm\"/helm", "hook"]"#));
        assert!(module.contains(r#"hook_event_name: "PromptSuggestion""#));
    }
}
