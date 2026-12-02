//! helm's Claude Code hooks (conversation.md §3): one settings file, given with
//! `--settings` to every Claude session helm launches, whose hooks all run
//! `helm hook` — which forwards the hook's input to the running app.

use std::path::{Path, PathBuf};

use crate::terminal::pty::shell_single_quote;

pub const SUBCOMMAND: &str = "hook";

const FILE: &str = "hooks/claude.json";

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

const SESSION_EVENTS: [&str; 7] = [
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "MessageDisplay",
    "Stop",
    "Notification",
    "PostCompact",
];

/// `<support>/hooks/claude.json`; a temp path when the support dir is unknown.
pub fn file_path() -> PathBuf {
    crate::persistence::support_file(FILE)
        .unwrap_or_else(|| std::env::temp_dir().join("helm").join(FILE))
}

/// helm's own binary as every hook's command, so no `PATH` lookup and a dev build
/// answers to itself.
pub fn settings_json(helm_exe: &Path) -> String {
    let command = format!(
        "{} {SUBCOMMAND}",
        shell_single_quote(&helm_exe.to_string_lossy())
    );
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
    serde_json::json!({ "hooks": hooks }).to_string()
}

/// Writes the settings file when its content differs: launches read it, never helm.
pub fn install(path: &Path, helm_exe: &Path) -> std::io::Result<()> {
    let content = settings_json(helm_exe);
    if std::fs::read_to_string(path).is_ok_and(|current| current == content) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, content)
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
}
