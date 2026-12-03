//! helm's Claude Code mod (conversation.md §14): the prompt Claude Code suggests
//! after a turn reaches no hook, so a mod hooks its `prompt.suggest` event and runs
//! `helm hook` with it, as a hook would. It lives beside the hooks file; every
//! pane names it in `CLAUDE_CODE_PLUGIN_DIRS`, so any Claude run there loads it,
//! launched by helm or typed by hand.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

use crate::claude_hooks::{write_changed, SUBCOMMAND};

/// The plugin folders Claude Code loads besides its installed plugins.
pub const PLUGIN_DIRS_ENV: &str = "CLAUDE_CODE_PLUGIN_DIRS";

/// The `hook_event_name` the mod gives `helm hook`.
pub const SUGGESTION_EVENT: &str = "PromptSuggestion";

const FOLDER: &str = "claude-mod";

const MANIFEST: &str = r#"{ "name": "helm", "version": "1.0.0", "description": "Forwards the prompt Claude Code suggests to helm's chat." }"#;

const HOOKS: &str = r#"{ "modules": ["./register.ts"] }"#;

/// The mod's folder, beside the hooks file.
pub fn dir(hooks_file: &Path) -> PathBuf {
    hooks_file.with_file_name(FOLDER)
}

/// `CLAUDE_CODE_PLUGIN_DIRS` for a pane: the mod's folder, then the user's own.
pub fn plugin_dirs(inherited: Option<&OsStr>, dir: &Path) -> OsString {
    let own = inherited
        .map(std::env::split_paths)
        .into_iter()
        .flatten()
        .filter(|path| path != dir);
    std::env::join_paths(std::iter::once(dir.to_path_buf()).chain(own))
        .unwrap_or_else(|_| dir.as_os_str().to_owned())
}

/// Writes the mod's files that differ: a session reads them as it starts.
pub fn install(dir: &Path, helm_exe: &Path) -> io::Result<()> {
    write_changed(&dir.join(".claude-plugin/plugin.json"), MANIFEST)?;
    write_changed(&dir.join("hooks/hooks.json"), HOOKS)?;
    write_changed(&dir.join("hooks/register.ts"), &module(helm_exe))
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
    fn a_pane_loads_the_mod_and_keeps_the_users_own_plugin_dirs() {
        let dir = Path::new("/S/hooks/claude-mod");

        assert_eq!(plugin_dirs(None, dir), "/S/hooks/claude-mod");
        assert_eq!(
            plugin_dirs(Some(OsStr::new("/mine:/S/hooks/claude-mod")), dir),
            "/S/hooks/claude-mod:/mine"
        );
    }

    #[test]
    fn the_module_runs_the_quoted_helm_binary() {
        let module = module(Path::new("/Apps/my \"helm\"/helm"));

        assert!(module.contains(r#"$.process.run(["/Apps/my \"helm\"/helm", "hook"]"#));
        assert!(module.contains(r#"hook_event_name: "PromptSuggestion""#));
    }
}
