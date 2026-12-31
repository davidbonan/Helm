//! The sessions the agents keep on this Mac (specs/onboarding.md §4): of each, only its
//! folder, its date and its account are read, never what was said.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;

use crate::agents::{Preset, ShellAliases};
use crate::child_session::CONFIG_DIR_ENV;
use crate::conversation::codex::rollout::{is_rollout, Header};

pub const CLAUDE_DIR: &str = ".claude";
const CLAUDE_TRANSCRIPTS: &str = "projects";
const CODEX_ROLLOUTS: [&str; 2] = [".codex/sessions", ".codex/archived_sessions"];
const OPENCODE_DATABASE: &str = ".local/share/opencode/opencode.db";
/// opencode 2 copied its sessions to a table of its own and left the first one behind.
const OPENCODE_TABLES: [&str; 2] = ["session", "session_v2"];

/// How far into a transcript its folder is looked for: it stands on the first lines,
/// one of which may hold a pasted image.
const TRANSCRIPT_HEAD: u64 = 1024 * 1024;

/// Who ran a session, and on which account.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Account {
    Claude { config_dir: PathBuf },
    Codex,
    Opencode,
}

impl Account {
    pub fn preset(&self) -> Preset {
        match self {
            Account::Claude { .. } => Preset::ClaudeCode,
            Account::Codex => Preset::Codex,
            Account::Opencode => Preset::Opencode,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub folder: PathBuf,
    pub last_used: SystemTime,
    pub account: Account,
}

/// The sessions the user began with any of the three agents. A history that is missing
/// or unreadable counts for none.
pub fn sessions(home: &Path, aliases: &ShellAliases) -> Vec<Session> {
    claude_config_dirs(home, aliases)
        .into_iter()
        .flat_map(claude_sessions)
        .chain(codex_sessions(home))
        .chain(opencode_sessions(&home.join(OPENCODE_DATABASE)).unwrap_or_default())
        .collect()
}

/// The config dirs that hold transcripts: `~/.claude*`, and those the user's aliases name.
pub fn claude_config_dirs(home: &Path, aliases: &ShellAliases) -> Vec<PathBuf> {
    let beside_the_default = entries(home).into_iter().filter(|path| {
        path.file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with(CLAUDE_DIR))
    });
    let named_by_aliases = aliases
        .names()
        .into_iter()
        .filter_map(|alias| config_dir_of(&alias, home, aliases));
    let mut dirs: Vec<PathBuf> = beside_the_default
        .chain(named_by_aliases)
        .filter(|dir| dir.join(CLAUDE_TRANSCRIPTS).is_dir())
        .filter_map(|dir| dir.canonicalize().ok())
        .collect();
    dirs.sort();
    dirs.dedup();
    dirs
}

/// The config dir `command` gives Claude Code, when it names one.
pub fn config_dir_of(command: &str, home: &Path, aliases: &ShellAliases) -> Option<PathBuf> {
    let dir = expand_home(&aliases.assigned_value(command, CONFIG_DIR_ENV)?, home);
    Some(dir.canonicalize().unwrap_or(dir))
}

fn expand_home(dir: &str, home: &Path) -> PathBuf {
    ["~", "$HOME", "${HOME}"]
        .into_iter()
        .find_map(|alias| dir.strip_prefix(alias))
        .map_or_else(
            || PathBuf::from(dir),
            |below| home.join(below.trim_start_matches('/')),
        )
}

fn claude_sessions(config_dir: PathBuf) -> Vec<Session> {
    entries(&config_dir.join(CLAUDE_TRANSCRIPTS))
        .iter()
        .flat_map(|project| entries(project))
        .filter(|path| is_user_transcript(path))
        .filter_map(|transcript| {
            Some(Session {
                folder: transcript_folder(&transcript)?,
                last_used: modified(&transcript)?,
                account: Account::Claude {
                    config_dir: config_dir.clone(),
                },
            })
        })
        .collect()
}

/// Earlier versions of Claude Code filed a subagent's transcript, `agent-….jsonl`,
/// beside the user's.
fn is_user_transcript(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "jsonl")
        && !path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("agent-"))
}

fn transcript_folder(transcript: &Path) -> Option<PathBuf> {
    #[derive(Deserialize)]
    struct Line {
        cwd: Option<PathBuf>,
    }
    BufReader::new(File::open(transcript).ok()?.take(TRANSCRIPT_HEAD))
        .lines()
        .map_while(Result::ok)
        .find_map(|line| serde_json::from_str::<Line>(&line).ok()?.cwd)
}

fn codex_sessions(home: &Path) -> Vec<Session> {
    CODEX_ROLLOUTS
        .into_iter()
        .flat_map(|dir| rollouts_under(&home.join(dir)))
        .filter_map(|rollout| {
            let header = Header::read(&rollout).filter(Header::is_the_user_s)?;
            Some(Session {
                folder: header.cwd,
                last_used: modified(&rollout)?,
                account: Account::Codex,
            })
        })
        .collect()
}

fn rollouts_under(dir: &Path) -> Vec<PathBuf> {
    let (dirs, files): (Vec<_>, Vec<_>) = entries(dir).into_iter().partition(|path| path.is_dir());
    files
        .into_iter()
        .filter(|path| is_rollout(path))
        .chain(dirs.iter().flat_map(|dir| rollouts_under(dir)))
        .collect()
}

fn opencode_sessions(database: &Path) -> rusqlite::Result<Vec<Session>> {
    let connection = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut by_id = HashMap::new();
    for table in OPENCODE_TABLES {
        // Each version of opencode has its own tables.
        by_id.extend(opencode_table(&connection, table).unwrap_or_default());
    }
    Ok(by_id.into_values().collect())
}

fn opencode_table(
    connection: &Connection,
    table: &str,
) -> rusqlite::Result<HashMap<String, Session>> {
    connection
        .prepare(&format!(
            "SELECT id, directory, time_updated FROM {table} WHERE parent_id IS NULL"
        ))?
        .query_map([], |row| {
            let milliseconds: i64 = row.get(2)?;
            let since_epoch = Duration::from_millis(milliseconds.unsigned_abs());
            Ok((
                row.get(0)?,
                Session {
                    folder: PathBuf::from(row.get::<_, String>(1)?),
                    last_used: SystemTime::UNIX_EPOCH + since_epoch,
                    account: Account::Opencode,
                },
            ))
        })?
        .collect()
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .collect()
}

fn modified(path: &Path) -> Option<SystemTime> {
    path.metadata().ok()?.modified().ok()
}
