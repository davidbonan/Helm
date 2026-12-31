//! The rollout a Codex thread is written to (specs/conversation-agents.md §4.6):
//! `sessions/YYYY/MM/DD/rollout-<time>-<thread>[_<rollout>].jsonl`, one JSON line
//! each time something ends, told here in the app-server's terms.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Take};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{json, Value};

use super::settings::{SETTINGS_UPDATED, TOKEN_USAGE_UPDATED};

const PREFIX: &str = "rollout-";
const SUFFIX: &str = ".jsonl";
/// The `YYYY/MM/DD/<file>` a rollout is at, under the sessions' folder.
const DEPTH_IN_SESSIONS: usize = 4;
/// The history mode whose lines hold whole items; an older one only holds what the
/// model was sent.
const WHOLE_ITEMS: &str = "paginated";
const USER: &str = "user";

/// The ids a rollout is named by, its thread's first; `None` for another file.
fn ids(path: &Path) -> Option<&str> {
    let name = path.file_name()?.to_str()?;
    name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)
}

pub fn is_rollout(path: &Path) -> bool {
    ids(path).is_some()
}

/// The first line of a rollout: how its thread is written.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct Header {
    #[serde(rename = "id")]
    pub thread: String,
    /// Who began it: the user, unless a subagent's or a reviewer's.
    thread_source: Option<String>,
    pub cwd: PathBuf,
    #[serde(default)]
    history_mode: String,
    history_base: Option<Base>,
}

/// Where the thread's history begins, before its own rollout: a fork's parent, or
/// what a revert kept.
#[derive(Debug, Clone, Deserialize)]
struct Base {
    #[serde(rename = "thread_id")]
    rollout: String,
    end_byte_offset: u64,
}

impl Header {
    pub fn read(rollout: &Path) -> Option<Self> {
        #[derive(Deserialize)]
        struct Line {
            payload: Header,
        }
        let mut line = String::new();
        BufReader::new(File::open(rollout).ok()?)
            .read_line(&mut line)
            .ok()?;
        serde_json::from_str::<Line>(&line)
            .ok()
            .map(|line| line.payload)
    }

    pub fn is_the_user_s(&self) -> bool {
        self.thread_source.as_deref().is_none_or(|by| by == USER)
    }

    pub fn holds_whole_items(&self) -> bool {
        self.history_mode == WHOLE_ITEMS
    }
}

/// A notification as the app-server would have sent it.
pub(super) struct Told {
    pub method: &'static str,
    pub params: Value,
}

/// A rollout read as it grows.
pub(super) struct Rollout {
    file: BufReader<Take<File>>,
    /// The line being written, until its end comes.
    line: Vec<u8>,
}

impl Rollout {
    pub fn open(path: &Path) -> std::io::Result<Self> {
        Self::open_until(path, u64::MAX)
    }

    fn open_until(path: &Path, end: u64) -> std::io::Result<Self> {
        Ok(Self {
            file: BufReader::new(File::open(path)?.take(end)),
            line: Vec::new(),
        })
    }

    /// What the next line that says something says; `None` once all is read, more
    /// may come.
    pub fn next_told(&mut self) -> Option<Told> {
        loop {
            self.file.read_until(b'\n', &mut self.line).ok()?;
            if !self.line.ends_with(b"\n") {
                return None;
            }
            let told = told(&self.line);
            self.line.clear();
            if told.is_some() {
                return told;
            }
        }
    }
}

/// The rollouts that hold the start of `header`'s thread, written at `rollout`, the
/// oldest first; `None` when one is gone.
pub(super) fn earlier(rollout: &Path, header: &Header) -> Option<Vec<Rollout>> {
    let sessions = rollout.ancestors().nth(DEPTH_IN_SESSIONS)?;
    let mut earlier = Vec::new();
    let mut seen = vec![rollout.to_owned()];
    let mut base = header.history_base.clone();
    while let Some(Base {
        rollout: id,
        end_byte_offset,
    }) = base
    {
        let path = rollout_of(sessions, &id).filter(|path| !seen.contains(path))?;
        earlier.push(Rollout::open_until(&path, end_byte_offset).ok()?);
        base = Header::read(&path)?.history_base;
        seen.push(path);
    }
    earlier.reverse();
    Some(earlier)
}

/// The file of rollout `id`: the last id of its name.
fn rollout_of(sessions: &Path, id: &str) -> Option<PathBuf> {
    let mut folders = vec![sessions.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if ids(&path).is_some_and(|ids| ids.ends_with(id)) {
                return Some(path);
            }
        }
    }
    None
}

fn told(line: &[u8]) -> Option<Told> {
    /// Read first: most lines, the biggest, are what the model was sent.
    #[derive(Deserialize)]
    struct Kind<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
    }
    let kind = serde_json::from_slice::<Kind>(line).ok()?.kind;
    if !matches!(kind, "event_msg" | "turn_context") {
        return None;
    }
    let is_context = kind == "turn_context";
    let line: Value = serde_json::from_slice(line).ok()?;
    let event = &line["payload"];
    if is_context {
        let settings = json!({"model": event["model"], "effort": event["effort"]});
        return Some(Told {
            method: SETTINGS_UPDATED,
            params: json!({"threadSettings": settings}),
        });
    }
    let turn = |status: &str| {
        json!({"turn": {"id": event["turn_id"], "status": status,
                        "startedAt": event["started_at"]}})
    };
    let (method, params) = match event["type"].as_str()? {
        "task_started" => ("turn/started", turn("inProgress")),
        "task_complete" => ("turn/completed", turn("completed")),
        "turn_aborted" => ("turn/completed", turn("interrupted")),
        "item_completed" => ("item/completed", json!({"item": item(&event["item"])?})),
        "token_count" => (TOKEN_USAGE_UPDATED, token_usage(&event["info"])?),
        _ => return None,
    };
    Some(Told { method, params })
}

/// A rollout's item as the app-server shows it
/// (Codex's `app-server-protocol/src/protocol/v2/item.rs`).
fn item(written: &Value) -> Option<Value> {
    let mut item = written.clone();
    item["type"] = json!(item_type(written)?);
    match written["type"].as_str()? {
        "AgentMessage" => item["text"] = json!(texts(&written["content"])),
        "CommandExecution" => {
            item["commandActions"] = actions(&written["parsed_cmd"]);
            item["exitCode"] = written["exit_code"].clone();
        }
        "FileChange" => item["changes"] = changes(&written["changes"]),
        "SubAgentActivity" => {
            item["agentThreadId"] = written["agent_thread_id"].clone();
            item["agentPath"] = written["agent_path"].clone();
        }
        _ => {}
    }
    Some(item)
}

fn item_type(written: &Value) -> Option<String> {
    let core = match (written["type"].as_str()?, written["kind"].as_str()) {
        ("Extension", Some("web.search")) => "WebSearch",
        ("Extension", Some("image_gen.generation")) => "ImageGeneration",
        ("Extension", Some("clock.sleep")) => "Sleep",
        (core, _) => core,
    };
    let (first, rest) = core.split_at_checked(1)?;
    Some(first.to_ascii_lowercase() + rest)
}

/// `None` before the model's first answer.
fn token_usage(info: &Value) -> Option<Value> {
    let last = info["last_token_usage"]["total_tokens"].as_u64()?;
    let window = &info["model_context_window"];
    Some(json!({"tokenUsage": {"last": {"totalTokens": last}, "modelContextWindow": window}}))
}

fn texts(content: &Value) -> String {
    let parts = content.as_array().into_iter().flatten();
    parts.filter_map(|part| part["text"].as_str()).collect()
}

fn actions(parsed: &Value) -> Value {
    let commands = parsed.as_array().into_iter().flatten();
    commands
        .map(|parsed| json!({"command": parsed["cmd"]}))
        .collect()
}

/// By path, as the app-server sorts them.
fn changes(written: &Value) -> Value {
    let mut files: Vec<(&String, &Value)> = written.as_object().into_iter().flatten().collect();
    files.sort_by_key(|(path, _)| *path);
    files
        .into_iter()
        .map(|(path, change)| {
            let diff = change.get("content").or(change.get("unified_diff"));
            json!({"path": path, "kind": {"type": change["type"]}, "diff": diff})
        })
        .collect()
}
