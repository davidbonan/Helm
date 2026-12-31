//! A Claude Code process's session, read from the files Claude keeps under its
//! config dir (specs/agents.md §6): `sessions/<pid>.json` names the session and its
//! cwd and tells a dialog open in the TUI, `projects/<cwd>/<session>.jsonl` is its
//! transcript. Claude's own internal format: anything missing or unparsable reads
//! as unknown.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::claude_status::{model_label, SessionStatus};
use super::probe;

/// Tail of the transcript read first: the `last-prompt` entry is re-appended at
/// every turn, so the end of the file holds it.
const TAIL_BYTES: u64 = 64 * 1024;
/// Read when the first tail holds no answer: a big tool result pushes it further up.
const LONG_TAIL_BYTES: u64 = 1024 * 1024;
/// The `api-request` of the conversation itself, not of a side query.
const MAIN_THREAD: &str = "repl_main_thread";
/// Answers Claude writes itself (an interrupt, an error) carry no usage worth reading.
const SYNTHETIC_MODEL: &str = "<synthetic>";
pub const COMPACT_WINDOW_VAR: &str = "CLAUDE_CODE_AUTO_COMPACT_WINDOW";
const BUSY: &str = "busy";
/// What Claude's session file says while the TUI shows a dialog no hook reports.
const WAITING: &str = "waiting";
const DIALOG_OPEN: &str = "dialog open";
/// Title of the dialog a second `Ctrl+C` opens over background work, under a rule:
/// the session file does not tell it.
const EXIT_DIALOG: &str = "Background work is running";
/// `/model <alias>` waits as a dialog while it switches: a shorter wait is no dialog.
const DIALOG_SETTLE: Duration = Duration::from_millis(500);
/// How `/model` reports the model it set, or kept when its dialog was declined.
const MODEL_OUTCOMES: [&str; 2] = [
    "<local-command-stdout>Set model to ",
    "<local-command-stdout>Kept model as ",
];
/// How `/effort <level>` reports the level it set.
const EFFORT_OUTCOME: &str = "<local-command-stdout>Set effort level to ";

/// What Claude's session file says of its turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnStatus {
    /// Working, or waiting on the user in the middle of a turn.
    Running,
    /// At rest, a background shell maybe still running (`shell`).
    IdleSince(SystemTime),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub session_id: String,
    pub cwd: PathBuf,
    /// `None` from a Claude Code that does not write its status.
    pub turn: Option<TurnStatus>,
    /// Since when the TUI shows a dialog only the terminal answers.
    dialog_since: Option<SystemTime>,
}

impl Session {
    /// `file` is Claude Code's own `sessions/<pid>.json`.
    pub fn told_by(file: &Value) -> Option<Self> {
        let status = file.get("status").and_then(Value::as_str);
        let dialog_open = status == Some(WAITING)
            && file.get("waitingFor").and_then(Value::as_str) == Some(DIALOG_OPEN);
        let since = file
            .get("statusUpdatedAt")
            .and_then(Value::as_u64)
            .map(|since| UNIX_EPOCH + Duration::from_millis(since));
        Some(Self {
            session_id: file.get("sessionId")?.as_str()?.to_owned(),
            cwd: PathBuf::from(file.get("cwd")?.as_str()?),
            turn: match status {
                Some(BUSY | WAITING) => Some(TurnStatus::Running),
                Some(_) => since.map(TurnStatus::IdleSince),
                None => None,
            },
            dialog_since: dialog_open.then(|| since.unwrap_or(UNIX_EPOCH)),
        })
    }

    /// A dialog open long enough not to be `/model`'s switch passing through.
    pub fn shows_dialog(&self, now: SystemTime) -> bool {
        self.dialog_since
            .is_some_and(|since| now.duration_since(since).unwrap_or_default() >= DIALOG_SETTLE)
    }
}

/// Claude's config dir: `CLAUDE_CONFIG_DIR` as the process sees it, else `~/.claude`.
pub fn config_dir(config_env: Option<String>, home: &Path) -> PathBuf {
    match config_env.filter(|dir| !dir.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => home.join(".claude"),
    }
}

/// What a Claude Code process's own environment sets.
pub struct ClaudeProcess {
    pub config: PathBuf,
    pub home: PathBuf,
    pub compact_window: Option<u64>,
}

impl ClaudeProcess {
    pub fn read(pid: i32) -> Option<Self> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let [config, window] = probe::env_vars(pid, ["CLAUDE_CONFIG_DIR", COMPACT_WINDOW_VAR]);
        Some(Self {
            config: config_dir(config, &home),
            compact_window: window.and_then(|window| window.parse().ok()),
            home,
        })
    }
}

/// The session process `pid` runs, from `<config>/sessions/<pid>.json`.
pub fn read_session(config: &Path, pid: i32) -> Option<Session> {
    Session::told_by(&read_session_file(config, pid)?)
}

pub fn read_session_file(config: &Path, pid: i32) -> Option<Value> {
    let text = std::fs::read_to_string(config.join("sessions").join(format!("{pid}.json"))).ok()?;
    serde_json::from_str(&text).ok()
}

/// Claude Code's `screen` asks what becomes of its background work before it exits.
pub fn asks_before_exit(screen: &[String]) -> bool {
    let is_rule = |line: &str| !line.is_empty() && line.chars().all(|c| c == '─');
    screen
        .windows(2)
        .any(|rows| is_rule(rows[0].trim()) && rows[1].trim() == EXIT_DIALOG)
}

/// Folder Claude files a cwd's transcripts under: every non-alphanumeric → `-`.
pub fn project_dir_name(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// The session's transcript: under its cwd's folder, else found by name among the
/// project folders (Claude shortens the folder of a very long cwd).
pub fn transcript_path(config: &Path, session: &Session) -> Option<PathBuf> {
    transcript_of(config, (session.session_id.as_str(), session.cwd.as_path()))
}

/// That of the session `id`, which works in `cwd`.
pub fn transcript_of(config: &Path, (id, cwd): (&str, &Path)) -> Option<PathBuf> {
    let projects = config.join("projects");
    let file = format!("{id}.jsonl");
    let direct = projects.join(project_dir_name(cwd)).join(&file);
    if direct.is_file() {
        return Some(direct);
    }
    std::fs::read_dir(&projects)
        .ok()?
        .flatten()
        .map(|dir| dir.path().join(&file))
        .find(|path| path.is_file())
}

/// What a transcript tells of its session, as of its last entries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Glance {
    pub last_prompt: Option<String>,
    /// All but the config dir's account and the process's own window.
    pub status: SessionStatus,
}

/// The newest entries of a transcript tail (JSON lines; a cut first line simply
/// fails to parse). The context is the last answer's, unless a compaction came after;
/// the model the last answer's, unless `/model` switched it after; the effort the
/// last request's, unless `/effort` set it after.
pub fn glance(tail: &str) -> Glance {
    let mut glance = Glance::default();
    let mut context_read = false;
    let entries = tail
        .lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok());
    for entry in entries {
        let status = &mut glance.status;
        match entry.get("type").and_then(Value::as_str) {
            Some("last-prompt") if glance.last_prompt.is_none() => {
                glance.last_prompt = text(&entry, "/lastPrompt")
                    .map(|prompt| prompt.trim().to_owned())
                    .filter(|prompt| !prompt.is_empty());
            }
            Some("api-request") if status.effort.is_none() && is_main_thread(&entry) => {
                status.effort = text(&entry, "/params/output_config/effort");
            }
            Some("system") if !context_read && is_compaction(&entry) => {
                status.context = entry
                    .pointer("/compactMetadata/postTokens")
                    .and_then(Value::as_u64);
                context_read = true;
            }
            Some("user") => {
                if status.model.is_none() {
                    status.model = switched_model(&entry);
                }
                if status.effort.is_none() {
                    status.effort = set_effort(&entry);
                }
            }
            Some("assistant") => {
                let Some((model, context)) = answer(&entry) else {
                    continue;
                };
                status.model.get_or_insert_with(|| model_label(&model));
                if !context_read {
                    status.context = Some(context);
                    context_read = true;
                }
            }
            _ => {}
        }
    }
    glance
}

fn text(entry: &Value, pointer: &str) -> Option<String> {
    entry.pointer(pointer)?.as_str().map(str::to_owned)
}

fn is_main_thread(entry: &Value) -> bool {
    entry
        .get("querySource")
        .and_then(Value::as_str)
        .is_none_or(|source| source == MAIN_THREAD)
}

fn is_compaction(entry: &Value) -> bool {
    entry.get("subtype").and_then(Value::as_str) == Some("compact_boundary")
}

/// The model `/model` set or kept, as it names it: `Opus 5.5` of
/// ``Set model to `Opus 5.5 (1M context)` and saved…``.
fn switched_model(entry: &Value) -> Option<String> {
    let content = entry.pointer("/message/content")?.as_str()?;
    let named = MODEL_OUTCOMES
        .iter()
        .find_map(|outcome| content.strip_prefix(outcome))?;
    let (name, _) = named.strip_prefix('`')?.split_once('`')?;
    let label = name.split_once(" (").map_or(name, |(label, _)| label);
    Some(label.to_owned())
}

/// The level `/effort` set: `high` of `Set effort level to high (saved as…`.
fn set_effort(entry: &Value) -> Option<String> {
    let content = entry.pointer("/message/content")?.as_str()?;
    let level = content
        .strip_prefix(EFFORT_OUTCOME)?
        .split_whitespace()
        .next()?;
    Some(level.to_owned())
}

/// The model of an answer of the main conversation, and the tokens it was sent.
fn answer(entry: &Value) -> Option<(String, u64)> {
    if entry.get("isSidechain").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let message = entry.get("message")?;
    let model = message.get("model")?.as_str()?;
    if model == SYNTHETIC_MODEL {
        return None;
    }
    let usage = message.get("usage")?;
    let tokens = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0);
    let context = tokens("input_tokens")
        + tokens("cache_creation_input_tokens")
        + tokens("cache_read_input_tokens");
    Some((model.to_owned(), context))
}

pub(crate) fn read_tail(path: &Path, bytes: u64) -> Option<(String, u64)> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(bytes))).ok()?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail).ok()?;
    Some((String::from_utf8_lossy(&tail).into_owned(), len))
}

/// The tail's glance, read further up when the first tail holds no answer.
fn read_glance(path: &Path) -> Option<Glance> {
    let (tail, len) = read_tail(path, TAIL_BYTES)?;
    let first = glance(&tail);
    if first.status.context.is_some() || len <= TAIL_BYTES {
        return Some(first);
    }
    let (tail, _) = read_tail(path, LONG_TAIL_BYTES)?;
    Some(glance(&tail))
}

/// The auto-compact window the config dir's settings set, as Claude reads it:
/// their `env` first, then `autoCompactWindow`.
fn compact_window_setting(config: &Path) -> Option<u64> {
    let settings = read_settings(&config.join("settings.json"))?;
    settings
        .pointer(&format!("/env/{COMPACT_WINDOW_VAR}"))
        .and_then(|window| window.as_str()?.parse().ok())
        .or_else(|| settings.get("autoCompactWindow")?.as_u64())
}

/// The effort a session on `model` starts with in `cwd`, as Claude reads it: the
/// project's settings before the config dir's, in each the model's own level first.
pub fn effort_setting(config: &Path, cwd: &Path, model: &str) -> Option<String> {
    let project = cwd.join(".claude");
    [
        project.join("settings.local.json"),
        project.join("settings.json"),
        config.join("settings.json"),
    ]
    .iter()
    .filter_map(|path| read_settings(path))
    .find_map(|settings| {
        settings
            .get("modelSettings")
            .and_then(|models| models.get(model)?.get("effortLevel"))
            .or_else(|| settings.get("effortLevel"))?
            .as_str()
            .map(str::to_owned)
    })
}

fn read_settings(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// Glances of live Claude processes, each transcript re-read only when its mtime
/// moves (the watcher asks every second).
#[derive(Default)]
pub struct SessionReader {
    cache: HashMap<PathBuf, (SystemTime, Glance)>,
}

impl SessionReader {
    pub fn glance(&mut self, config: &Path, session: &Session) -> Option<Glance> {
        let path = transcript_path(config, session)?;
        let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
        if let Some((seen, glance)) = self.cache.get(&path) {
            if *seen == modified {
                return Some(glance.clone());
            }
        }
        let mut glance = read_glance(&path)?;
        glance.status.compact_window = compact_window_setting(config);
        self.cache.insert(path, (modified, glance.clone()));
        Some(glance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// Claude's files for pid 42 running session `s-1` in `cwd`, its transcript filed
    /// under `project_dir` as Claude names it.
    fn claude_config(cwd: &str, project_dir: &str, transcript: &str) -> tempfile::TempDir {
        let config = tempfile::tempdir().unwrap();
        write(
            &config.path().join("sessions/42.json"),
            &format!(r#"{{"pid":42,"sessionId":"s-1","cwd":"{cwd}","status":"idle"}}"#),
        );
        write(
            &config
                .path()
                .join("projects")
                .join(project_dir)
                .join("s-1.jsonl"),
            transcript,
        );
        config
    }

    #[test]
    fn config_dir_follows_the_process_env_else_home() {
        let home = Path::new("/Users/me");
        assert_eq!(
            config_dir(Some("/Users/me/.claude-perso".into()), home),
            PathBuf::from("/Users/me/.claude-perso")
        );
        assert_eq!(config_dir(None, home), PathBuf::from("/Users/me/.claude"));
    }

    fn line(entry: serde_json::Value) -> String {
        format!("{entry}\n")
    }

    fn answer(model: &str, input: u64, cache_read: u64) -> String {
        line(serde_json::json!({
            "type": "assistant",
            "isSidechain": false,
            "message": {"model": model, "usage": {
                "input_tokens": input,
                "cache_creation_input_tokens": 1000,
                "cache_read_input_tokens": cache_read,
                "output_tokens": 900,
            }},
        }))
    }

    fn turn_end(prompt: &str) -> String {
        line(serde_json::json!({"type": "permission-mode", "permissionMode": "auto"}))
            + &line(serde_json::json!({"type": "last-prompt", "lastPrompt": prompt}))
    }

    fn request(source: &str, effort: &str) -> String {
        line(serde_json::json!({
            "type": "api-request",
            "querySource": source,
            "params": {"model": "claude-opus-5-5", "output_config": {"effort": effort}},
        }))
    }

    #[test]
    fn glance_reads_the_newest_turn_past_a_cut_first_line() {
        let tail = [
            "ated\":true}\n".to_owned(),
            turn_end("first ask"),
            request("repl_main_thread", "high"),
            answer("claude-opus-5-5", 2, 200_000),
            request("compact", "low"),
            answer("<synthetic>", 0, 0),
            turn_end("fix the pager"),
        ]
        .concat();

        let glance = glance(&tail);

        assert_eq!(glance.last_prompt.as_deref(), Some("fix the pager"));
        assert_eq!(
            glance.status,
            SessionStatus {
                model: Some("Opus 5.5".into()),
                effort: Some("high".into()),
                context: Some(201_002),
                ..SessionStatus::default()
            }
        );
    }

    #[test]
    fn a_compaction_after_the_last_answer_sets_the_context() {
        let tail = answer("claude-opus-5-5", 2, 300_000)
            + &line(serde_json::json!({
                "type": "system",
                "subtype": "compact_boundary",
                "compactMetadata": {"preTokens": 301_002, "postTokens": 19_600},
            }));

        let status = glance(&tail).status;

        assert_eq!(status.context, Some(19_600));
        assert_eq!(status.model.as_deref(), Some("Opus 5.5"));
    }

    fn command_output(text: &str) -> String {
        line(serde_json::json!({
            "type": "user",
            "message": {"role": "user", "content": format!("<local-command-stdout>{text}</local-command-stdout>")},
        }))
    }

    #[test]
    fn a_model_set_after_the_last_answer_is_the_sessions_model() {
        let switched = answer("claude-opus-5-5", 2, 300_000)
            + &command_output("Set model to `Fable 5.2 (1M context)` and saved as your default");

        let status = glance(&switched).status;

        assert_eq!(status.model.as_deref(), Some("Fable 5.2"));
        assert_eq!(status.context, Some(301_002));

        let answered = switched + &answer("claude-fable-5-2", 2, 1_000);
        assert_eq!(glance(&answered).status.model.as_deref(), Some("Fable 5.2"));
    }

    #[test]
    fn a_declined_switch_keeps_the_model_it_names() {
        let tail =
            answer("claude-opus-5-5", 2, 300_000) + &command_output("Kept model as `Haiku 5.5`");

        assert_eq!(glance(&tail).status.model.as_deref(), Some("Haiku 5.5"));
    }

    #[test]
    fn an_effort_set_after_the_last_request_is_the_sessions_effort() {
        let set = request("repl_main_thread", "high")
            + &command_output("Set effort level to max (saved as your default for new sessions): Maximum capability");

        assert_eq!(glance(&set).status.effort.as_deref(), Some("max"));

        let requested = set + &request("repl_main_thread", "low");
        assert_eq!(glance(&requested).status.effort.as_deref(), Some("low"));
    }

    #[test]
    fn reader_follows_pid_to_session_to_transcript() {
        let config = claude_config(
            "/tmp/repo.wt/feat_x",
            "-tmp-repo-wt-feat-x",
            &turn_end("add the chevron"),
        );
        let session = read_session(config.path(), 42).unwrap();
        let glance = SessionReader::default()
            .glance(config.path(), &session)
            .unwrap();
        assert_eq!(glance.last_prompt.as_deref(), Some("add the chevron"));
        assert_eq!(read_session(config.path(), 7), None, "no session file");
    }

    #[test]
    fn a_turn_runs_until_claude_says_it_is_idle() {
        let config = claude_config("/tmp/x", "-tmp-x", "");
        let turn = |status: serde_json::Value| {
            let mut session = serde_json::json!({ "sessionId": "s-1", "cwd": "/tmp/x" });
            session
                .as_object_mut()
                .unwrap()
                .extend(status.as_object().unwrap().clone());
            write(
                &config.path().join("sessions/42.json"),
                &session.to_string(),
            );
            read_session(config.path(), 42).unwrap().turn
        };

        assert_eq!(
            turn(serde_json::json!({ "status": "busy", "statusUpdatedAt": 5_000 })),
            Some(TurnStatus::Running)
        );
        assert_eq!(
            turn(serde_json::json!({ "status": "waiting", "waitingFor": "permission prompt" })),
            Some(TurnStatus::Running)
        );
        assert_eq!(
            turn(serde_json::json!({ "status": "idle", "statusUpdatedAt": 5_000 })),
            Some(TurnStatus::IdleSince(UNIX_EPOCH + Duration::from_secs(5)))
        );
        assert_eq!(
            turn(serde_json::json!({ "status": "shell", "statusUpdatedAt": 5_000 })),
            Some(TurnStatus::IdleSince(UNIX_EPOCH + Duration::from_secs(5))),
            "a background shell outlives the turn"
        );
        assert_eq!(turn(serde_json::json!({})), None);
    }

    #[test]
    fn the_exit_dialog_is_told_from_a_message_quoting_it() {
        let screen = |rows: &[&str]| rows.iter().map(|row| row.to_string()).collect::<Vec<_>>();

        assert!(asks_before_exit(&screen(&[
            "✻ Cogitated for 2s · 1 shell still running",
            "────────────────────────",
            "  Background work is running",
            "  The following will stop when you exit:",
        ])));
        assert!(!asks_before_exit(&screen(&[
            "⏺ The dialog says:",
            "  Background work is running",
            "────────────────────────",
            "❯",
        ])));
    }

    #[test]
    fn a_dialog_waiting_past_the_switch_shows_in_the_session() {
        let config = claude_config("/tmp/x", "-tmp-x", "");
        let opened_at = 1_796_324_810_000;
        let opened = UNIX_EPOCH + Duration::from_millis(opened_at);
        let waiting = |status: &str, waiting_for: &str| {
            write(
                &config.path().join("sessions/42.json"),
                &serde_json::json!({
                    "sessionId": "s-1", "cwd": "/tmp/x", "status": status,
                    "waitingFor": waiting_for, "statusUpdatedAt": opened_at,
                })
                .to_string(),
            );
            read_session(config.path(), 42).unwrap()
        };

        let dialog = waiting("waiting", "dialog open");
        assert!(dialog.shows_dialog(opened + Duration::from_secs(1)));
        assert!(
            !dialog.shows_dialog(opened + Duration::from_millis(100)),
            "switching"
        );
        let hooked = waiting("waiting", "permission prompt");
        assert!(!hooked.shows_dialog(opened + Duration::from_secs(1)));
        assert!(!waiting("busy", "").shows_dialog(opened + Duration::from_secs(1)));
    }

    #[test]
    fn an_answer_pushed_up_by_a_big_tool_result_is_still_read() {
        let result = line(serde_json::json!({
            "type": "user",
            "content": "x".repeat(200 * 1024),
        }));
        let transcript = answer("claude-opus-5-5", 2, 150_000) + &result + &turn_end("read it all");
        let config = claude_config("/tmp/x", "-tmp-x", &transcript);

        let session = read_session(config.path(), 42).unwrap();
        let glance = SessionReader::default()
            .glance(config.path(), &session)
            .unwrap();

        assert_eq!(glance.status.context, Some(151_002));
    }

    #[test]
    fn the_compact_window_comes_from_the_config_dirs_settings() {
        let config = claude_config("/tmp/x", "-tmp-x", &turn_end("go"));
        let settings = config.path().join("settings.json");
        let window = |text: &str| {
            write(&settings, text);
            SessionReader::default()
                .glance(config.path(), &read_session(config.path(), 42).unwrap())
                .unwrap()
                .status
                .compact_window
        };
        assert_eq!(window(r#"{"autoCompactWindow": 450000}"#), Some(450_000));
        assert_eq!(
            window(
                r#"{"autoCompactWindow": 450000, "env": {"CLAUDE_CODE_AUTO_COMPACT_WINDOW": "300000"}}"#
            ),
            Some(300_000)
        );
        assert_eq!(window("{}"), None);
    }

    #[test]
    fn the_starting_effort_is_the_models_own_then_the_settings_level() {
        let config = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        let effort = |model: &str| effort_setting(config.path(), repo.path(), model);
        assert_eq!(effort("claude-opus-5-5"), None);

        write(
            &config.path().join("settings.json"),
            r#"{"effortLevel": "high", "modelSettings": {"claude-opus-5-5": {"effortLevel": "low"}}}"#,
        );
        assert_eq!(effort("claude-opus-5-5").as_deref(), Some("low"));
        assert_eq!(effort("claude-haiku-5-5").as_deref(), Some("high"));

        write(
            &repo.path().join(".claude/settings.json"),
            r#"{"effortLevel": "max"}"#,
        );
        assert_eq!(effort("claude-opus-5-5").as_deref(), Some("max"));
    }

    #[test]
    fn transcript_found_by_name_when_its_folder_is_shortened() {
        let config = claude_config("/tmp/x", "-tmp-x", "");
        let moved = config.path().join("projects/-tmp-x-ab12cd/s-1.jsonl");
        write(
            &moved,
            "{\"type\":\"last-prompt\",\"lastPrompt\":\"long cwd\"}\n",
        );
        std::fs::remove_file(config.path().join("projects/-tmp-x/s-1.jsonl")).unwrap();

        let session = read_session(config.path(), 42).unwrap();
        assert_eq!(transcript_path(config.path(), &session), Some(moved));
    }
}
