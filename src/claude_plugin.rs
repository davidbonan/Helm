//! helm's Claude Code plugin (conversation.md §3): every pane names its folder in
//! `CLAUDE_CODE_PLUGIN_DIRS`, so any Claude run there loads it — launched by helm,
//! a workflow or typed by hand, whatever its config dir. It declares helm's hooks,
//! a mod for what reaches no hook, the prompt Claude Code suggests after a turn
//! (§14), and the skills that teach `helm run` and `helm spawn` (cli.md §10). A second
//! plugin in its folder forwards the account's usage limits (§15): Claude Code takes
//! one module per plugin, and drops it whole for one event it does not know.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

use crate::claude_hooks::{hooks_by_event, SUBCOMMAND};
use crate::persistence::write_changed;
use crate::terminal::pty::shell_single_quote;

/// The plugin folders Claude Code loads besides its installed plugins.
pub const PLUGIN_DIRS_ENV: &str = "CLAUDE_CODE_PLUGIN_DIRS";

/// The `hook_event_name`s the mod gives `helm hook`.
pub const SUGGESTION_EVENT: &str = "PromptSuggestion";
pub const LIMITS_EVENT: &str = "UsageLimits";

/// The hook whose output Claude Code adds to the session's context.
pub const CONTEXT_EVENT: &str = "SessionStart";

const FOLDER: &str = "claude-plugin";

/// As `hooks.json` names it.
const MODULE: &str = "./register.ts";

const MANIFEST: &str = r#"{ "name": "helm", "version": "1.0.0", "description": "Feeds helm's chat with Claude Code's hooks and the prompt it suggests; teaches `helm run` and `helm spawn`." }"#;

const LIMITS_FOLDER: &str = "limits";

const LIMITS_MANIFEST: &str = r#"{ "name": "helm-limits", "version": "1.0.0", "description": "Feeds helm's chat with the account's usage limits." }"#;

/// Baked in like the release notes: a skill ships with the commands it describes.
const SKILLS: [(&str, &str); 2] = [
    (
        "skills/dev-server/SKILL.md",
        include_str!("../claude-plugin/skills/dev-server/SKILL.md"),
    ),
    (
        "skills/child-session/SKILL.md",
        include_str!("../claude-plugin/skills/child-session/SKILL.md"),
    ),
];

/// `<support>/claude-plugin`; a temp path when the support dir is unknown.
pub fn dir() -> PathBuf {
    crate::persistence::support_file(FOLDER)
        .unwrap_or_else(|| std::env::temp_dir().join("helm").join(FOLDER))
}

/// `CLAUDE_CODE_PLUGIN_DIRS` for a pane: helm's two plugins, then the user's own.
pub fn plugin_dirs(inherited: Option<&OsStr>, dir: &Path) -> OsString {
    let helms = [dir.to_path_buf(), dir.join(LIMITS_FOLDER)];
    let own = inherited
        .map(std::env::split_paths)
        .into_iter()
        .flatten()
        .filter(|path| !helms.contains(path));
    std::env::join_paths(helms.iter().cloned().chain(own))
        .unwrap_or_else(|_| dir.as_os_str().to_owned())
}

/// Writes the plugins' files that differ: a session reads them as it starts.
pub fn install(dir: &Path, helm_exe: &Path) -> io::Result<()> {
    write_changed(&dir.join(".claude-plugin/plugin.json"), MANIFEST)?;
    write_changed(&dir.join("hooks/hooks.json"), &hooks_json(helm_exe))?;
    write_changed(&dir.join("hooks/register.ts"), &suggestion_module(helm_exe))?;
    for (path, skill) in SKILLS {
        write_changed(&dir.join(path), skill)?;
    }
    install_limits(&dir.join(LIMITS_FOLDER), helm_exe)
}

fn install_limits(dir: &Path, helm_exe: &Path) -> io::Result<()> {
    let hooks = serde_json::json!({ "modules": [MODULE] }).to_string();
    write_changed(&dir.join(".claude-plugin/plugin.json"), LIMITS_MANIFEST)?;
    write_changed(&dir.join("hooks/hooks.json"), &hooks)?;
    write_changed(&dir.join("hooks/register.ts"), &limits_module(helm_exe))
}

/// `SessionStart`'s output: one line on every session, the rules left to the skill.
/// Names helm's binary, which a pane's `PATH` may not hold.
pub fn session_context(helm_exe: &Path) -> String {
    let helm = shell_single_quote(&helm_exe.to_string_lossy());
    let context = format!(
        "This terminal is a helm pane. helm runs one dev server per worktree: before \
         starting one yourself, ask helm (`helm run status`); its rules are in the \
         `helm:dev-server` skill. To hand a task to a new Claude, Codex or \
         opencode session in its own helm tab, which reports back to you: the \
         `helm:child-session` skill. helm's CLI \
         here: {helm}."
    );
    serde_json::json!({
        "hookSpecificOutput": { "hookEventName": CONTEXT_EVENT, "additionalContext": context }
    })
    .to_string()
}

fn hooks_json(helm_exe: &Path) -> String {
    serde_json::json!({
        "hooks": hooks_by_event(helm_exe),
        "modules": [MODULE],
    })
    .to_string()
}

/// Only Claude Code's own suggestion, once shown: another mod's is not the turn's.
fn suggestion_module(helm_exe: &Path) -> String {
    let tell_helm = tell_helm(helm_exe, SUGGESTION_EVENT);
    format!(
        r#"{tell_helm}
export const register: Register = on => {{
  on('prompt.suggest', async ($, e, next) => {{
    const shown = await next(e)
    if (shown.isShown && e.origin.kind === 'suggestion') {{
      void tellHelm($, {{ text: e.text }}).catch(() => undefined)
    }}
    return shown
  }})
}}
"#
    )
}

/// At every measure, not only when a window moved: one that starts over at the share
/// it ended on moves nothing.
fn limits_module(helm_exe: &Path) -> String {
    let tell_helm = tell_helm(helm_exe, LIMITS_EVENT);
    format!(
        r#"{tell_helm}
export const register: Register = on => {{
  on('session.measure', ($, e, next) => {{
    const limits = e.rateLimits.map(limit => ({{
      window: limit.kind,
      used_percent: limit.percentUsed,
      resets_at_ms: limit.resetsAt ? Date.parse(limit.resetsAt) : null,
    }}))
    void tellHelm($, {{ limits }}).catch(() => undefined)
    return next(e)
  }})
}}
"#
    )
}

/// A module's `tellHelm`: runs `helm hook` with `event` and its fields.
fn tell_helm(helm_exe: &Path, event: &str) -> String {
    let helm = serde_json::Value::from(helm_exe.to_string_lossy()).to_string();
    let hook = serde_json::Value::from(SUBCOMMAND).to_string();
    let event = serde_json::Value::from(event).to_string();
    format!(
        r#"import type {{ EngineInterface, Register }} from 'claude-code'

const tellHelm = async ($: EngineInterface, fields: object) => {{
  const input = {{ hook_event_name: {event}, session_id: await $.session.id(), ...fields }}
  await $.process.run([{helm}, {hook}], {{ stdin: JSON.stringify(input) }})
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

        assert_eq!(
            plugin_dirs(None, dir),
            "/S/claude-plugin:/S/claude-plugin/limits"
        );
        assert_eq!(
            plugin_dirs(
                Some(OsStr::new("/mine:/S/claude-plugin:/S/claude-plugin/limits")),
                dir
            ),
            "/S/claude-plugin:/S/claude-plugin/limits:/mine"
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
    fn install_writes_the_skills() {
        let tmp = tempfile::tempdir().unwrap();

        install(tmp.path(), Path::new("/a/helm")).unwrap();

        for (path, skill) in SKILLS {
            assert_eq!(
                std::fs::read_to_string(tmp.path().join(path)).unwrap(),
                skill
            );
        }
    }

    #[test]
    fn each_skill_teaches_its_commands() {
        let taught = [
            (
                "dev-server",
                &["helm run status", "helm run list", "helm run logs"][..],
            ),
            (
                "child-session",
                &[
                    "helm spawn --parent",
                    "ListAgents",
                    "SendMessage",
                    "helm spawn --agent codex",
                    "helm send",
                    "helm wait",
                ][..],
            ),
        ];
        for ((_, skill), (name, commands)) in SKILLS.iter().zip(taught) {
            assert!(skill.starts_with(&format!("---\nname: {name}\ndescription: ")));
            for command in commands {
                assert!(skill.contains(command), "{name} must name `{command}`");
            }
        }
    }

    #[test]
    fn the_session_context_points_at_the_skill_and_the_quoted_binary() {
        let output: serde_json::Value =
            serde_json::from_str(&session_context(Path::new("/Apps/my helm/helm"))).unwrap();

        assert_eq!(
            output["hookSpecificOutput"]["hookEventName"],
            "SessionStart"
        );
        let context = output["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        assert!(context.contains("`helm:dev-server` skill"));
        assert!(context.contains("`helm:child-session` skill"));
        assert!(context.contains("'/Apps/my helm/helm'"));
    }

    #[test]
    fn each_module_tells_its_event_to_the_quoted_helm_binary() {
        let helm = Path::new("/Apps/my \"helm\"/helm");
        for (module, event) in [
            (suggestion_module(helm), "PromptSuggestion"),
            (limits_module(helm), "UsageLimits"),
        ] {
            assert!(module.contains(r#"$.process.run(["/Apps/my \"helm\"/helm", "hook"]"#));
            assert!(module.contains(&format!(r#"hook_event_name: "{event}""#)));
        }
    }
}
