//! The sessions `/resume` picks from (specs/conversation.md §14): the transcripts
//! Claude Code keeps for a folder, newest first, titled as its own picker titles them.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use crate::agent_watch::claude_session::{project_dir_name, read_tail};
use crate::conversation::agent::Agent;
use crate::pull_requests::model::age_label;

/// The picker lists this many sessions at most.
const LISTED: usize = 50;
/// Claude re-appends the title and the last prompt every turn: the tail holds them.
const TAIL_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct PastSession {
    pub id: String,
    pub title: String,
    pub branch: Option<String>,
    pub modified: SystemTime,
}

/// `/resume` alone: helm offers its own picker instead of Claude Code's.
pub fn asks_for_the_picker(agent: Agent, message: &str) -> bool {
    agent == Agent::Claude && message.trim() == "/resume"
}

impl PastSession {
    /// `4m ago · main`: when it last moved, on which branch.
    pub fn age_and_branch(&self, now: SystemTime) -> String {
        let age = now
            .duration_since(self.modified)
            .map_or(0, |elapsed| elapsed.as_secs() as i64);
        let age = age_label(age);
        match &self.branch {
            Some(branch) => format!("{age} · {branch}"),
            None => age,
        }
    }

    /// Its title or branch holds `query`, case aside.
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        self.title.to_lowercase().contains(&query)
            || self
                .branch
                .as_ref()
                .is_some_and(|branch| branch.to_lowercase().contains(&query))
    }
}

/// The message that resumes `session`.
pub fn resume_command(session: &PastSession) -> String {
    format!("/resume {}", session.id)
}

/// The sessions of `cwd` under the config dir, newest first, but `current`; one
/// with nothing typed yet is left out.
pub fn past_sessions(config: &Path, cwd: &Path, current: &str) -> Vec<PastSession> {
    let dir = config.join("projects").join(project_dir_name(cwd));
    let Ok(files) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut transcripts: Vec<(SystemTime, PathBuf)> = files
        .flatten()
        .map(|file| file.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .filter(|path| path.file_stem().is_some_and(|stem| stem != current))
        .filter_map(|path| Some((path.metadata().ok()?.modified().ok()?, path)))
        .collect();
    transcripts.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    transcripts
        .into_iter()
        .filter_map(|(modified, path)| past_session(&path, modified))
        .take(LISTED)
        .collect()
}

fn past_session(path: &Path, modified: SystemTime) -> Option<PastSession> {
    let (tail, len) = read_tail(path, TAIL_BYTES)?;
    let mut heading = Heading::of(&tail);
    if heading.title().is_none() && len > TAIL_BYTES {
        heading = Heading::of(&std::fs::read_to_string(path).ok()?);
    }
    Some(PastSession {
        id: path.file_stem()?.to_string_lossy().into_owned(),
        title: heading.title()?,
        branch: heading.branch,
        modified,
    })
}

/// What titles a session, as of its last entries.
#[derive(Default)]
struct Heading {
    custom_title: Option<String>,
    ai_title: Option<String>,
    last_prompt: Option<String>,
    branch: Option<String>,
}

impl Heading {
    fn of(text: &str) -> Self {
        let mut heading = Self::default();
        let entries = text
            .lines()
            .rev()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok());
        for entry in entries {
            let field = |key: &str| {
                entry
                    .get(key)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .map(str::to_owned)
            };
            heading.branch = heading.branch.or_else(|| field("gitBranch"));
            match entry.get("type").and_then(Value::as_str) {
                Some("custom-title") => {
                    heading.custom_title = heading.custom_title.or_else(|| field("customTitle"));
                }
                Some("ai-title") => {
                    heading.ai_title = heading.ai_title.or_else(|| field("aiTitle"))
                }
                Some("last-prompt") => {
                    heading.last_prompt = heading.last_prompt.or_else(|| field("lastPrompt"));
                }
                _ => {}
            }
        }
        heading
    }

    /// The user's name for it, else Claude's, else the last thing typed.
    fn title(&self) -> Option<String> {
        self.custom_title
            .clone()
            .or_else(|| self.ai_title.clone())
            .or_else(|| self.last_prompt.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write_session(dir: &Path, id: &str, entries: &[Value]) {
        let text: String = entries.iter().map(|entry| format!("{entry}\n")).collect();
        std::fs::write(dir.join(format!("{id}.jsonl")), text).unwrap();
    }

    #[test]
    fn sessions_list_newest_first_titled_by_the_user_then_claude_then_the_prompt() {
        let config = tempfile::tempdir().unwrap();
        let cwd = Path::new("/repo/helm");
        let dir = config.path().join("projects").join(project_dir_name(cwd));
        std::fs::create_dir_all(&dir).unwrap();
        write_session(
            &dir,
            "old",
            &[json!({"type": "last-prompt", "lastPrompt": "fix it", "gitBranch": "main"})],
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
        write_session(
            &dir,
            "titled",
            &[
                json!({"type": "ai-title", "aiTitle": "Pager fix"}),
                json!({"type": "custom-title", "customTitle": "My pager"}),
            ],
        );
        write_session(&dir, "empty", &[json!({"type": "permission-mode"})]);
        write_session(
            &dir,
            "current",
            &[json!({"type": "ai-title", "aiTitle": "This one"})],
        );

        let sessions = past_sessions(config.path(), cwd, "current");

        let listed: Vec<(&str, &str, Option<&str>)> = sessions
            .iter()
            .map(|session| {
                (
                    session.id.as_str(),
                    session.title.as_str(),
                    session.branch.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            listed,
            [
                ("titled", "My pager", None),
                ("old", "fix it", Some("main"))
            ]
        );
        assert_eq!(resume_command(&sessions[0]), "/resume titled");
    }
}
