//! Claude Code's own state file, `.claude.json` (specs/hosts.md §6): what the user
//! chose goes along, what identifies a Mac or an account stays where it is.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

const FILE: &str = ".claude.json";
const PROJECTS: &str = "projects";
/// Besides every yes or no: servers, and what would open the onboarding again.
const CHOICES: [&str; 5] = [
    "mcpServers",
    "theme",
    "lastOnboardingVersion",
    "migrationVersion",
    "autoCompactWindowsBeforeAuto",
];
/// Read from a server for an account.
const CACHED: &str = "cached";
const PROJECT_CHOICES: [&str; 10] = [
    "allowedTools",
    "disabledMcpServers",
    "disabledMcpjsonServers",
    "enabledMcpServers",
    "enabledMcpjsonServers",
    "hasClaudeMdExternalIncludesApproved",
    "hasClaudeMdExternalIncludesWarningShown",
    "hasTrustDialogAccepted",
    "mcpContextUris",
    "mcpServers",
];

/// Beside `~/.claude`, in any other config dir.
pub fn file(config: &Path, home: &Path) -> PathBuf {
    if config == home.join(".claude") {
        home.join(FILE)
    } else {
        config.join(FILE)
    }
}

/// What a session in `root` needs of it; `None` without a readable file.
pub fn shared(file: &Path, root: &Path) -> Option<Value> {
    let state: Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    let state = state.as_object()?;
    let mut shared: Map<String, Value> = state
        .iter()
        .filter(|(key, value)| is_choice(key, value))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let projects = state.get(PROJECTS).and_then(Value::as_object);
    // A folder trusted here makes those under it trusted.
    let projects = projects.into_iter().flatten();
    let projects = projects.filter(|(path, _)| root.starts_with(path));
    let projects = projects.map(|(path, project)| (path.clone(), project_choices(project)));
    shared.insert(PROJECTS.to_owned(), Value::Object(projects.collect()));
    Some(Value::Object(shared))
}

fn is_choice(key: &str, value: &Value) -> bool {
    CHOICES.contains(&key) || (value.is_boolean() && !key.starts_with(CACHED))
}

fn project_choices(project: &Value) -> Value {
    let choices = project.as_object().into_iter().flatten();
    let choices = choices.filter(|(key, _)| PROJECT_CHOICES.contains(&key.as_str()));
    Value::Object(
        choices
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

/// Puts `shared` in the state file of this Mac; the rest of it stays.
pub fn merge(file: &Path, shared: Value) -> io::Result<()> {
    let state = std::fs::read_to_string(file).unwrap_or_else(|_| "{}".to_owned());
    let state: Value = serde_json::from_str(&state)?;
    let merged = with(state.clone(), shared);
    if merged == state {
        return Ok(());
    }
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let next = file.with_extension("json.helm");
    std::fs::write(&next, serde_json::to_vec_pretty(&merged)?)?;
    std::fs::rename(&next, file)
}

/// Objects are merged down to a project's own choices, never deeper.
fn with(state: Value, shared: Value) -> Value {
    let (Value::Object(mut state), Value::Object(shared)) = (state, shared) else {
        return Value::Null;
    };
    for (key, value) in shared {
        let current = state.remove(&key).unwrap_or(Value::Null);
        let value = match (key.as_str(), current, value) {
            (PROJECTS, Value::Object(mut current), Value::Object(projects)) => {
                for (path, choices) in projects {
                    let project = current.remove(&path);
                    let project = project.unwrap_or_else(|| Value::Object(Map::new()));
                    current.insert(path, with(project, choices));
                }
                Value::Object(current)
            }
            (_, _, value) => value,
        };
        state.insert(key, value);
    }
    Value::Object(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn choices_and_trust_go_along_while_each_mac_keeps_its_identity() {
        let tmp = tempfile::tempdir().unwrap();
        let (here, there) = (tmp.path().join("here"), tmp.path().join("there"));
        let state = json!({
            "userID": "here", "oauthAccount": { "emailAddress": "me" }, "machineID": "m4",
            "hasCompletedOnboarding": true, "cachedChromeExtensionInstalled": true,
            "mcpServers": { "jira": { "command": "jira-mcp" } },
            "projects": {
                "/w/app": { "hasTrustDialogAccepted": true, "lastCost": 3 },
                "/w/other": { "hasTrustDialogAccepted": true },
            },
        });
        std::fs::write(&here, state.to_string()).unwrap();
        let own = json!({
            "userID": "there",
            "projects": { "/w/app": { "lastCost": 1 }, "/w/old": { "lastCost": 2 } },
        });
        std::fs::write(&there, own.to_string()).unwrap();

        let shared = shared(&here, Path::new("/w/app/sub")).unwrap();
        merge(&there, shared).unwrap();

        let merged: Value =
            serde_json::from_str(&std::fs::read_to_string(&there).unwrap()).unwrap();
        let expected = json!({
            "userID": "there",
            "hasCompletedOnboarding": true,
            "mcpServers": { "jira": { "command": "jira-mcp" } },
            "projects": {
                "/w/app": { "lastCost": 1, "hasTrustDialogAccepted": true },
                "/w/old": { "lastCost": 2 },
            },
        });
        assert_eq!(merged, expected);
    }
}
