//! A Claude Code process's session, read from the files Claude keeps under its
//! config dir (specs/agents.md §6): `sessions/<pid>.json` names the session and its
//! cwd, `projects/<cwd>/<session>.jsonl` is its transcript. Claude's own internal
//! format: anything missing or unparsable reads as unknown.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use super::claude_status::ClaudeStatus;

/// Tail of the transcript read first: the `last-prompt` and `permission-mode`
/// entries are re-appended at every turn, so the end of the file holds them.
const TAIL_BYTES: u64 = 64 * 1024;
/// Read when the first tail holds no answer: a big tool result pushes it further up.
const LONG_TAIL_BYTES: u64 = 1024 * 1024;
/// The `api-request` of the conversation itself, not of a side query.
const MAIN_THREAD: &str = "repl_main_thread";
/// Answers Claude writes itself (an interrupt, an error) carry no usage worth reading.
const SYNTHETIC_MODEL: &str = "<synthetic>";
pub const COMPACT_WINDOW_VAR: &str = "CLAUDE_CODE_AUTO_COMPACT_WINDOW";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub session_id: String,
    pub cwd: PathBuf,
}

/// Claude's config dir: `CLAUDE_CONFIG_DIR` as the process sees it, else `~/.claude`.
pub fn config_dir(config_env: Option<String>, home: &Path) -> PathBuf {
    match config_env.filter(|dir| !dir.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => home.join(".claude"),
    }
}

/// The session process `pid` runs, from `<config>/sessions/<pid>.json`.
pub fn read_session(config: &Path, pid: i32) -> Option<Session> {
    let text = std::fs::read_to_string(config.join("sessions").join(format!("{pid}.json"))).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some(Session {
        session_id: value.get("sessionId")?.as_str()?.to_owned(),
        cwd: PathBuf::from(value.get("cwd")?.as_str()?),
    })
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
    let projects = config.join("projects");
    let file = format!("{}.jsonl", session.session_id);
    let direct = projects.join(project_dir_name(&session.cwd)).join(&file);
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
    pub status: ClaudeStatus,
}

/// The newest entries of a transcript tail (JSON lines; a cut first line simply
/// fails to parse). The context is the last answer's, unless a compaction came after.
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
            Some("permission-mode") if status.permission_mode.is_none() => {
                status.permission_mode = text(&entry, "/permissionMode");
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
            Some("assistant") if status.model.is_none() => {
                let Some((model, context)) = answer(&entry) else {
                    continue;
                };
                status.model = Some(model);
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

fn read_tail(path: &Path, bytes: u64) -> Option<(String, u64)> {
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
    let text = std::fs::read_to_string(config.join("settings.json")).ok()?;
    let settings: Value = serde_json::from_str(&text).ok()?;
    settings
        .pointer(&format!("/env/{COMPACT_WINDOW_VAR}"))
        .and_then(|window| window.as_str()?.parse().ok())
        .or_else(|| settings.get("autoCompactWindow")?.as_u64())
}

/// Glances of live Claude processes, each transcript re-read only when its mtime
/// moves (the watcher asks every second).
#[derive(Default)]
pub struct SessionReader {
    cache: HashMap<PathBuf, (SystemTime, Glance)>,
}

impl SessionReader {
    pub fn glance(&mut self, config: &Path, pid: i32) -> Option<Glance> {
        let session = read_session(config, pid)?;
        let path = transcript_path(config, &session)?;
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

    fn turn_end(prompt: &str, mode: &str) -> String {
        line(serde_json::json!({"type": "permission-mode", "permissionMode": mode}))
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
            turn_end("first ask", "default"),
            request("repl_main_thread", "high"),
            answer("claude-opus-5-5", 2, 200_000),
            request("compact", "low"),
            answer("<synthetic>", 0, 0),
            turn_end("fix the pager", "auto"),
        ]
        .concat();

        let glance = glance(&tail);

        assert_eq!(glance.last_prompt.as_deref(), Some("fix the pager"));
        assert_eq!(
            glance.status,
            ClaudeStatus {
                model: Some("claude-opus-5-5".into()),
                effort: Some("high".into()),
                context: Some(201_002),
                permission_mode: Some("auto".into()),
                ..ClaudeStatus::default()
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
        assert_eq!(status.model.as_deref(), Some("claude-opus-5-5"));
    }

    #[test]
    fn reader_follows_pid_to_session_to_transcript() {
        let config = claude_config(
            "/tmp/repo.wt/feat_x",
            "-tmp-repo-wt-feat-x",
            &turn_end("add the chevron", "plan"),
        );
        let mut reader = SessionReader::default();
        let glance = reader.glance(config.path(), 42).unwrap();
        assert_eq!(glance.last_prompt.as_deref(), Some("add the chevron"));
        assert_eq!(glance.status.permission_mode.as_deref(), Some("plan"));
        assert_eq!(reader.glance(config.path(), 7), None, "no session file");
    }

    #[test]
    fn an_answer_pushed_up_by_a_big_tool_result_is_still_read() {
        let result = line(serde_json::json!({
            "type": "user",
            "content": "x".repeat(200 * 1024),
        }));
        let transcript =
            answer("claude-opus-5-5", 2, 150_000) + &result + &turn_end("read it all", "auto");
        let config = claude_config("/tmp/x", "-tmp-x", &transcript);

        let glance = SessionReader::default().glance(config.path(), 42).unwrap();

        assert_eq!(glance.status.context, Some(151_002));
    }

    #[test]
    fn the_compact_window_comes_from_the_config_dirs_settings() {
        let config = claude_config("/tmp/x", "-tmp-x", &turn_end("go", "auto"));
        let settings = config.path().join("settings.json");
        let window = |text: &str| {
            write(&settings, text);
            SessionReader::default()
                .glance(config.path(), 42)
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
