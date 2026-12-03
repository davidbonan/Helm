//! helm's Claude Code hooks (conversation.md §3): one settings file, given with
//! `--settings` to every Claude session helm launches, whose hooks all run
//! `helm hook` — which forwards the hook's input to the running app. The same
//! hooks can join the user's own settings, for Claude typed by hand in a pane.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::terminal::pty::shell_single_quote;

pub const SUBCOMMAND: &str = "hook";

const FILE: &str = "hooks/claude.json";

/// A Claude config dir's user settings.
const USER_SETTINGS: &str = "settings.json";

/// helm's binary, whichever build: what a hook runs, and the app it reports to.
pub const HELM_PROGRAM: &str = "helm";

/// `helm hook --typed`: the hooks a config dir's user settings run.
pub const TYPED_FLAG: &str = "--typed";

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

const SESSION_EVENTS: [&str; 8] = [
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "MessageDisplay",
    "Stop",
    "Notification",
    "PostCompact",
    "SubagentStart",
];

/// `<support>/hooks/claude.json`; a temp path when the support dir is unknown.
pub fn file_path() -> PathBuf {
    crate::persistence::support_file(FILE)
        .unwrap_or_else(|| std::env::temp_dir().join("helm").join(FILE))
}

/// helm's own binary as every hook's command, so no `PATH` lookup and a dev build
/// answers to itself.
pub fn settings_json(helm_exe: &Path) -> String {
    serde_json::json!({ "hooks": hooks_by_event(&hook_command(helm_exe)) }).to_string()
}

fn hook_command(helm_exe: &Path) -> String {
    format!(
        "{} {SUBCOMMAND}",
        shell_single_quote(&helm_exe.to_string_lossy())
    )
}

fn typed_hook_command(helm_exe: &Path) -> String {
    format!("{} {TYPED_FLAG}", hook_command(helm_exe))
}

fn hooks_by_event(command: &str) -> Map<String, Value> {
    let handler = serde_json::json!({ "type": "command", "command": command });
    let mut hooks = serde_json::Map::new();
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

/// Adds helm's hooks to the user settings of the config dir `dir`, beside the
/// user's own; a helm hook already there, from another build, gives way unless
/// [`defers_to_installed_app`]. False when the file is left as it was.
pub fn add_to_config(dir: &Path, helm_exe: &Path) -> io::Result<bool> {
    rewrite_user_settings(dir, |settings| {
        if defers_to_installed_app(&settings, helm_exe) {
            return settings;
        }
        with_helm_hooks(
            without_helm_hooks(settings, helm_exe),
            &typed_hook_command(helm_exe),
        )
    })
}

/// Takes helm's hooks out of the user settings of the config dir `dir`, unless
/// [`defers_to_installed_app`].
pub fn remove_from_config(dir: &Path, helm_exe: &Path) -> io::Result<bool> {
    rewrite_user_settings(dir, |settings| {
        if defers_to_installed_app(&settings, helm_exe) {
            return settings;
        }
        without_helm_hooks(settings, helm_exe)
    })
}

/// A dev build leaves an installed app's hooks in place: they route each pane's
/// hooks to the app that owns it, and their binary outlives any worktree.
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

/// Writes the file only when `change` changed it: a missing file reads as `{}`,
/// one that is not a JSON object is left alone.
fn rewrite_user_settings(
    dir: &Path,
    change: impl FnOnce(Map<String, Value>) -> Map<String, Value>,
) -> io::Result<bool> {
    let path = dir.join(USER_SETTINGS);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => "{}".to_owned(),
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

fn with_helm_hooks(mut settings: Map<String, Value>, command: &str) -> Map<String, Value> {
    let hooks = settings
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(hooks) = hooks.as_object_mut() else {
        return settings;
    };
    for (event, groups) in hooks_by_event(command) {
        let theirs = hooks
            .entry(event)
            .or_insert_with(|| Value::Array(Vec::new()));
        if let (Some(theirs), Value::Array(ours)) = (theirs.as_array_mut(), groups) {
            theirs.extend(ours);
        }
    }
    settings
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

/// Writes the settings file and helm's mod beside it when they differ: launches
/// read them, never helm.
pub fn install(path: &Path, helm_exe: &Path) -> std::io::Result<()> {
    write_changed(path, &settings_json(helm_exe))?;
    crate::claude_mod::install(&crate::claude_mod::dir(path), helm_exe)
}

/// Leaves a file already holding `content` untouched.
pub(crate) fn write_changed(path: &Path, content: &str) -> io::Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|current| current == content) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, content)
}

/// [`install`] again before a launch: the file may have gone since helm started.
pub fn reinstall(path: &Path) -> io::Result<()> {
    install(path, &std::env::current_exe()?)
}

/// Which settings ran a hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookOrigin {
    /// helm's hooks file, given to a session helm launched.
    Launch,
    /// A config dir's user settings, for Claude typed by hand.
    Typed,
}

/// The Claude Code processes a hook runs under, nearest first, as their argv.
pub struct HookCaller {
    pub claudes: Vec<Vec<String>>,
}

impl HookCaller {
    /// Only the pane's own session reaches helm, once: not a `claude -p` another
    /// session ran from a tool, nor the user settings' copy of the hooks in a
    /// session launched with helm's file.
    pub fn reaches_helm(&self, origin: HookOrigin) -> bool {
        let nested = self.claudes.len() > 1;
        let launched = self.claudes.first().is_some_and(|argv| {
            argv.windows(2)
                .any(|pair| pair[0] == "--settings" && pair[1].ends_with(FILE))
        });
        !nested && !(origin == HookOrigin::Typed && launched)
    }
}

/// The option that hands Claude Code the settings file.
pub fn settings_option(file: &Path) -> String {
    format!("--settings {}", shell_single_quote(&file.to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hook_runs_the_quoted_helm_binary_tool_hooks_on_every_tool() {
        let json: serde_json::Value =
            serde_json::from_str(&settings_json(Path::new("/Apps/my helm/helm"))).unwrap();
        for event in TOOL_EVENTS.iter().chain(&SESSION_EVENTS) {
            let group = &json["hooks"][event][0];
            assert_eq!(group["hooks"][0]["command"], "'/Apps/my helm/helm' hook");
            let matcher = TOOL_EVENTS.contains(event).then_some("*");
            assert_eq!(group["matcher"].as_str(), matcher, "{event}");
        }
        assert_eq!(
            json["hooks"]["PermissionRequest"][0]["hooks"][0]["timeout"],
            86_400
        );
        assert!(json["hooks"]["PreToolUse"][0]["hooks"][0]
            .get("timeout")
            .is_none());
    }

    #[test]
    fn install_writes_only_a_changed_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("hooks/claude.json");
        install(&path, Path::new("/a/helm")).unwrap();
        let written = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        install(&path, Path::new("/a/helm")).unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            written
        );
        install(&path, Path::new("/b/helm")).unwrap();
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("'/b/helm' hook"));
    }

    const USER_OWN: &str = r#"{
  "model": "opus",
  "hooks": {
    "Stop": [{ "hooks": [{ "type": "command", "command": "say done" }] }]
  },
  "permissions": { "allow": ["Bash(ls)"] }
}"#;

    fn config_holding(settings: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(USER_SETTINGS), settings).unwrap();
        dir
    }

    fn read_settings(dir: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(dir.join(USER_SETTINGS)).unwrap()).unwrap()
    }

    fn commands_of(settings: &Value, event: &str) -> Vec<String> {
        settings["hooks"][event]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|group| group["hooks"].as_array().cloned().unwrap_or_default())
            .map(|handler| handler["command"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    #[test]
    fn helm_hooks_join_the_users_settings_in_place_of_an_older_builds() {
        let config = config_holding(USER_OWN);
        add_to_config(config.path(), Path::new("/old/helm")).unwrap();
        assert!(add_to_config(config.path(), Path::new("/Apps/helm.app/helm")).unwrap());
        let settings = read_settings(config.path());
        assert_eq!(
            commands_of(&settings, "Stop"),
            ["say done", "'/Apps/helm.app/helm' hook --typed"]
        );
        assert_eq!(
            commands_of(&settings, "PermissionRequest"),
            ["'/Apps/helm.app/helm' hook --typed"]
        );
        let keys: Vec<&String> = settings.as_object().unwrap().keys().collect();
        assert_eq!(
            keys,
            ["model", "hooks", "permissions"],
            "the user's order stays"
        );
        assert!(!add_to_config(config.path(), Path::new("/Apps/helm.app/helm")).unwrap());
    }

    #[test]
    fn a_dev_build_leaves_an_installed_apps_hooks_in_place() {
        let apps = tempfile::tempdir().unwrap();
        let installed = apps.path().join("helm.app/Contents/MacOS/helm");
        std::fs::create_dir_all(installed.parent().unwrap()).unwrap();
        std::fs::write(&installed, "").unwrap();
        let config = config_holding(USER_OWN);
        add_to_config(config.path(), &installed).unwrap();
        let installed_hook = format!("'{}' hook --typed", installed.display());

        assert!(!add_to_config(config.path(), Path::new("/wt/target/debug/helm")).unwrap());
        assert!(!remove_from_config(config.path(), Path::new("/wt/target/debug/helm")).unwrap());
        assert_eq!(
            commands_of(&read_settings(config.path()), "Stop"),
            ["say done", installed_hook.as_str()]
        );

        std::fs::remove_file(&installed).unwrap();
        add_to_config(config.path(), Path::new("/wt/target/debug/helm")).unwrap();
        assert_eq!(
            commands_of(&read_settings(config.path()), "Stop"),
            ["say done", "'/wt/target/debug/helm' hook --typed"]
        );
    }

    fn caller(claudes: &[&[&str]]) -> HookCaller {
        HookCaller {
            claudes: claudes
                .iter()
                .map(|argv| argv.iter().map(|arg| arg.to_string()).collect())
                .collect(),
        }
    }

    #[test]
    fn only_the_panes_own_session_reaches_helm_once() {
        let typed = caller(&[&["claude"]]);
        assert!(typed.reaches_helm(HookOrigin::Typed));
        assert!(typed.reaches_helm(HookOrigin::Launch));

        let launched = caller(&[&["claude", "--settings", "/sup/helm/hooks/claude.json"]]);
        assert!(launched.reaches_helm(HookOrigin::Launch));
        assert!(!launched.reaches_helm(HookOrigin::Typed));

        let nested = caller(&[&["claude", "-p", "summarize"], &["claude"]]);
        assert!(!nested.reaches_helm(HookOrigin::Typed));
        assert!(!nested.reaches_helm(HookOrigin::Launch));
    }

    #[test]
    fn removing_helm_hooks_gives_back_the_users_settings() {
        let config = config_holding(USER_OWN);
        add_to_config(config.path(), Path::new("/a/helm")).unwrap();
        assert!(remove_from_config(config.path(), Path::new("/a/helm")).unwrap());
        assert_eq!(
            read_settings(config.path()),
            serde_json::from_str::<Value>(USER_OWN).unwrap()
        );
    }

    #[test]
    fn a_config_without_settings_gets_a_file_of_helm_hooks_only() {
        let config = tempfile::tempdir().unwrap();
        assert!(!remove_from_config(config.path(), Path::new("/a/helm")).unwrap());
        assert!(!config.path().join(USER_SETTINGS).exists());
        add_to_config(config.path(), Path::new("/a/helm")).unwrap();
        remove_from_config(config.path(), Path::new("/a/helm")).unwrap();
        assert_eq!(read_settings(config.path()), serde_json::json!({}));
    }

    #[test]
    fn settings_that_are_not_json_are_left_alone() {
        let config = config_holding("{ \"model\": ");
        let err = add_to_config(config.path(), Path::new("/a/helm")).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            std::fs::read_to_string(config.path().join(USER_SETTINGS)).unwrap(),
            "{ \"model\": "
        );
    }
}
