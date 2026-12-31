//! helm's Claude Code hooks (conversation.md §3): every hook runs `helm hook`,
//! which forwards the hook's input to the running app. helm's plugin declares
//! them; earlier builds' copies in the user settings are cleared once.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::terminal::pty::shell_single_quote;

pub const SUBCOMMAND: &str = "hook";

/// Earlier builds' handlers in the user settings ran `helm hook --typed`.
pub const TYPED_FLAG: &str = "--typed";

/// helm's binary, whichever build: what a hook runs, and the app it reports to.
pub const HELM_PROGRAM: &str = "helm";

/// What earlier builds wrote beside the plugin, under the support dir.
const EARLIER_DIR: &str = "hooks";

/// A Claude config dir's user settings.
const USER_SETTINGS: &str = "settings.json";

/// Where an installed app's binary sits: unlike a dev build's, it outlives any worktree.
const BUNDLED_BINARY: &str = ".app/Contents/MacOS/";

/// Hooks fired for every tool: they take a matcher.
const TOOL_EVENTS: [&str; 4] = [
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
];

/// The hook that waits for the phone; its dialog shows meanwhile, so a long
/// timeout only bounds an abandoned wait.
const WAITING_EVENT: &str = "PermissionRequest";
const WAIT_TIMEOUT_S: u64 = 86_400;

const SESSION_EVENTS: [&str; 10] = [
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "MessageDisplay",
    "Stop",
    "Notification",
    "PreCompact",
    "PostCompact",
    "SubagentStart",
    "TeammateIdle",
];

/// helm's own binary as every hook's command, so no `PATH` lookup and a dev build
/// answers to itself.
pub fn hooks_by_event(helm_exe: &Path) -> Map<String, Value> {
    let command = format!(
        "{} {SUBCOMMAND}",
        shell_single_quote(&helm_exe.to_string_lossy())
    );
    let handler = serde_json::json!({ "type": "command", "command": command });
    let mut hooks = Map::new();
    for event in TOOL_EVENTS {
        let mut handler = handler.clone();
        if event == WAITING_EVENT {
            handler["timeout"] = WAIT_TIMEOUT_S.into();
        }
        hooks.insert(
            event.to_owned(),
            serde_json::json!([{ "matcher": "*", "hooks": [handler] }]),
        );
    }
    for event in SESSION_EVENTS {
        hooks.insert(
            event.to_owned(),
            serde_json::json!([{ "hooks": [handler.clone()] }]),
        );
    }
    hooks
}

/// Overrides the settings' effort; a hook inherits it from its session.
pub const EFFORT_VAR: &str = "CLAUDE_CODE_EFFORT_LEVEL";

/// `input` with the session's `effort` where Claude Code left it out, as it does on
/// `SessionStart`.
pub fn with_effort(mut input: Value, level: Option<String>) -> Value {
    if let (Some(fields), Some(level)) = (input.as_object_mut(), level) {
        fields
            .entry("effort")
            .or_insert_with(|| serde_json::json!({ "level": level }));
    }
    input
}

/// The Claude Code processes a hook runs under, nearest first, as their argv.
pub struct HookCaller {
    pub claudes: Vec<Vec<String>>,
}

impl HookCaller {
    /// Only the pane's own session reaches helm: not a `claude -p` another session
    /// ran from a tool, which inherits the pane's plugin.
    pub fn reaches_helm(&self) -> bool {
        self.claudes.len() <= 1
    }
}

/// Earlier builds' hooks out of the user settings of each config dir in `dirs`.
/// The dirs that refused, each with its error.
pub fn clear_earlier_hooks(dirs: &[PathBuf], helm_exe: &Path) -> Vec<(PathBuf, io::Error)> {
    dirs.iter()
        .filter_map(|dir| {
            remove_from_config(dir, helm_exe)
                .err()
                .map(|err| (dir.clone(), err))
        })
        .collect()
}

/// Earlier builds' files beside the plugin: their settings file and mod folder.
pub fn remove_earlier_files() {
    if let Some(earlier) = crate::support_dir::support_file(EARLIER_DIR) {
        let _ = std::fs::remove_dir_all(earlier);
    }
}

/// Takes helm's hooks out of the user settings of the config dir `dir`, unless
/// [`defers_to_installed_app`]. False when the file is left as it was.
fn remove_from_config(dir: &Path, helm_exe: &Path) -> io::Result<bool> {
    rewrite_user_settings(dir, |settings| {
        if defers_to_installed_app(&settings, helm_exe) {
            return settings;
        }
        without_helm_hooks(settings, helm_exe)
    })
}

/// A dev build leaves an installed app's hooks in place: that app clears its own,
/// and its binary outlives any worktree.
fn defers_to_installed_app(settings: &Map<String, Value>, helm_exe: &Path) -> bool {
    if is_bundled(helm_exe) {
        return false;
    }
    let Some(hooks) = settings.get("hooks").and_then(Value::as_object) else {
        return false;
    };
    hooks
        .values()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|group| group["hooks"].as_array())
        .flatten()
        .filter_map(helm_handler_program)
        .any(|program| {
            program.file_name() == Some(HELM_PROGRAM.as_ref())
                && is_bundled(&program)
                && program.exists()
        })
}

fn is_bundled(helm_exe: &Path) -> bool {
    helm_exe.to_string_lossy().contains(BUNDLED_BINARY)
}

/// Writes the file only when `change` changed it: a missing file is left missing,
/// one that is not a JSON object is left alone.
fn rewrite_user_settings(
    dir: &Path,
    change: impl FnOnce(Map<String, Value>) -> Map<String, Value>,
) -> io::Result<bool> {
    let path = dir.join(USER_SETTINGS);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err),
    };
    let settings: Map<String, Value> = serde_json::from_str(&text)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    let changed = change(settings.clone());
    if changed == settings {
        return Ok(false);
    }
    std::fs::write(&path, serde_json::to_string_pretty(&changed)? + "\n")?;
    Ok(true)
}

/// Drops helm's handlers, then the groups, events and `hooks` they leave empty.
fn without_helm_hooks(mut settings: Map<String, Value>, helm_exe: &Path) -> Map<String, Value> {
    let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) else {
        return settings;
    };
    for groups in hooks.values_mut().filter_map(Value::as_array_mut) {
        groups.retain_mut(|group| keeps_a_handler_once_helm_leaves(group, helm_exe));
    }
    hooks.retain(|_, groups| groups.as_array().is_none_or(|groups| !groups.is_empty()));
    if hooks.is_empty() {
        settings.remove("hooks");
    }
    settings
}

fn keeps_a_handler_once_helm_leaves(group: &mut Value, helm_exe: &Path) -> bool {
    let Some(handlers) = group.get_mut("hooks").and_then(Value::as_array_mut) else {
        return true;
    };
    let before = handlers.len();
    handlers.retain(|handler| {
        helm_handler_program(handler).is_none_or(|program| {
            program != helm_exe && program.file_name() != Some(HELM_PROGRAM.as_ref())
        })
    });
    handlers.len() == before || !handlers.is_empty()
}

/// The binary of a `'<…>' hook` or `'<…>' hook --typed` handler.
fn helm_handler_program(handler: &Value) -> Option<PathBuf> {
    let command = handler["command"].as_str()?;
    let program = command
        .strip_suffix(&format!(" {TYPED_FLAG}"))
        .unwrap_or(command)
        .strip_suffix(&format!(" {SUBCOMMAND}"))?;
    Some(PathBuf::from(program.trim_matches('\'')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_environments_effort_fills_in_only_what_the_hook_lacks() {
        let level = || Some("max".to_owned());
        let start = with_effort(serde_json::json!({}), level());
        assert_eq!(start["effort"]["level"], "max");

        let tool = serde_json::json!({"effort": {"level": "low"}});
        assert_eq!(with_effort(tool.clone(), level()), tool);
    }

    #[test]
    fn every_hook_runs_the_quoted_helm_binary_tool_hooks_on_every_tool() {
        let hooks = hooks_by_event(Path::new("/Apps/my helm/helm"));
        for event in TOOL_EVENTS.iter().chain(&SESSION_EVENTS) {
            let group = &hooks[*event][0];
            assert_eq!(group["hooks"][0]["command"], "'/Apps/my helm/helm' hook");
            let matcher = TOOL_EVENTS.contains(event).then_some("*");
            assert_eq!(group["matcher"].as_str(), matcher, "{event}");
        }
        assert_eq!(hooks["PermissionRequest"][0]["hooks"][0]["timeout"], 86_400);
        assert!(hooks["PreToolUse"][0]["hooks"][0].get("timeout").is_none());
    }

    #[test]
    fn a_nested_claude_does_not_reach_helm() {
        let caller = |claudes: &[&[&str]]| HookCaller {
            claudes: claudes
                .iter()
                .map(|argv| argv.iter().map(|arg| arg.to_string()).collect())
                .collect(),
        };
        assert!(caller(&[&["claude"]]).reaches_helm());
        assert!(!caller(&[&["claude", "-p", "summarize"], &["claude"]]).reaches_helm());
    }

    const USER_OWN: &str = r#"{
  "model": "opus",
  "hooks": {
    "Stop": [{ "hooks": [{ "type": "command", "command": "say done" }] }]
  },
  "permissions": { "allow": ["Bash(ls)"] }
}"#;

    /// [`USER_OWN`] plus an earlier build's handlers, `program` running them.
    fn with_earlier_hooks(program: &str) -> String {
        let mut settings: Value = serde_json::from_str(USER_OWN).unwrap();
        let group = serde_json::json!({ "hooks": [{
            "type": "command",
            "command": format!("'{program}' hook --typed"),
        }] });
        let hooks = &mut settings["hooks"];
        hooks["Stop"].as_array_mut().unwrap().push(group.clone());
        hooks["SessionStart"] = serde_json::json!([group]);
        settings.to_string()
    }

    fn config_holding(settings: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(USER_SETTINGS), settings).unwrap();
        dir
    }

    fn read_settings(dir: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(dir.join(USER_SETTINGS)).unwrap()).unwrap()
    }

    #[test]
    fn clearing_gives_back_the_users_settings_from_any_build() {
        let config = config_holding(&with_earlier_hooks("/old/build/helm"));

        let refused = clear_earlier_hooks(
            &[config.path().to_owned()],
            Path::new("/Apps/helm.app/Contents/MacOS/helm"),
        );

        assert!(refused.is_empty());
        assert_eq!(
            read_settings(config.path()),
            serde_json::from_str::<Value>(USER_OWN).unwrap()
        );
    }

    #[test]
    fn a_dev_build_leaves_an_installed_apps_hooks_to_it() {
        let apps = tempfile::tempdir().unwrap();
        let installed = apps.path().join("helm.app/Contents/MacOS/helm");
        std::fs::create_dir_all(installed.parent().unwrap()).unwrap();
        std::fs::write(&installed, "").unwrap();
        let settings = with_earlier_hooks(&installed.display().to_string());
        let config = config_holding(&settings);

        assert!(!remove_from_config(config.path(), Path::new("/wt/target/debug/helm")).unwrap());
        assert!(remove_from_config(config.path(), &installed).unwrap());
    }

    #[test]
    fn a_dir_without_settings_or_with_broken_ones_is_left_alone() {
        let empty = tempfile::tempdir().unwrap();
        let broken = config_holding("{ \"model\": ");
        let dirs = [empty.path().to_owned(), broken.path().to_owned()];

        let refused = clear_earlier_hooks(&dirs, Path::new("/a/helm"));

        assert!(!empty.path().join(USER_SETTINGS).exists());
        assert_eq!(refused.len(), 1);
        assert_eq!(refused[0].0, broken.path());
        assert_eq!(refused[0].1.kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            std::fs::read_to_string(broken.path().join(USER_SETTINGS)).unwrap(),
            "{ \"model\": "
        );
    }
}
