//! helm's own record of each session's events (specs/conversation.md §4.3): hooks
//! only report what happens live, so a resumed session replays its journal.
//! `<support>/conversations/<session id>.jsonl`, one event per line.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::conversation::event::HookEvent;

const RETENTION: Duration = Duration::from_secs(30 * 24 * 60 * 60);

#[derive(Debug, Clone)]
pub struct Journal {
    dir: PathBuf,
}

/// One event of a session, with the turn it came in (`HookInput::turn`).
#[derive(Serialize, Deserialize)]
pub struct JournalLine {
    /// Milliseconds since the epoch.
    at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    pub event: HookEvent,
}

impl Journal {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Best effort: a journal that cannot be written only costs a resume its history.
    pub fn append(&self, session_id: &str, turn: Option<&str>, event: &HookEvent) {
        let Some(path) = self.path(session_id) else {
            return;
        };
        let line = JournalLine {
            at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_millis() as u64),
            turn: turn.map(str::to_owned),
            event: event.clone(),
        };
        let Ok(text) = serde_json::to_string(&line) else {
            return;
        };
        let _ = std::fs::create_dir_all(&self.dir);
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{text}");
        }
    }

    /// The session's events in order; `None` without a journal. A line that does
    /// not read is skipped.
    pub fn events(&self, session_id: &str) -> Option<Vec<JournalLine>> {
        let text = std::fs::read_to_string(self.path(session_id)?).ok()?;
        Some(
            text.lines()
                .filter_map(|line| serde_json::from_str(line).ok())
                .collect(),
        )
    }

    /// Deletes the journals of sessions untouched for 30 days.
    pub fn purge(&self) {
        let Ok(files) = std::fs::read_dir(&self.dir) else {
            return;
        };
        for file in files.flatten() {
            let stale = file
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|modified| modified.elapsed().ok())
                .is_some_and(|age| age > RETENTION);
            if stale {
                let _ = std::fs::remove_file(file.path());
            }
        }
    }

    /// A session id is a UUID: anything else could name a path elsewhere.
    fn path(&self, session_id: &str) -> Option<PathBuf> {
        let safe = !session_id.is_empty()
            && session_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-');
        safe.then(|| self.dir.join(format!("{session_id}.jsonl")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_come_back_in_order_and_a_strange_id_writes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::new(tmp.path().join("conversations"));
        let prompt = HookEvent::UserPrompt {
            prompt: "hi".to_owned(),
            images: Vec::new(),
        };
        journal.append("s-1", Some("p-1"), &prompt);
        journal.append("s-1", None, &HookEvent::Stop);
        journal.append("../escape", None, &HookEvent::Stop);

        let read: Vec<(Option<String>, HookEvent)> = journal
            .events("s-1")
            .unwrap()
            .into_iter()
            .map(|line| (line.turn, line.event))
            .collect();
        assert_eq!(
            read,
            [(Some("p-1".to_owned()), prompt), (None, HookEvent::Stop)]
        );
        assert!(journal.events("s-2").is_none());
        assert_eq!(
            std::fs::read_dir(tmp.path().join("conversations"))
                .unwrap()
                .count(),
            1
        );
    }
}
