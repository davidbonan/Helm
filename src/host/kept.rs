//! The sessions hosts run for this Mac, kept on disk: helm finds them again once it ended,
//! whatever ended it (specs/hosts.md §9.3). No variable of theirs is in it.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::departure::Departure;
use super::following::SessionFiles;
use super::setup::environment::Environment;
use super::setup::AgentSetup;
use super::ssh::LinkError;
use super::{Host, HOST_ENV};
use crate::agent_watch::claude_session::project_dir_name;
use crate::support_dir::support_file;

const FILE: &str = "host/sessions.json";
/// A session closed while its host is out of reach is stopped once it answers.
pub const STOP_AGAIN: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptSession {
    pub host: Host,
    /// The host's name for it.
    pub name: String,
    /// The entry of the sidebar its tab is in.
    pub entry: PathBuf,
    /// The worktree it works in.
    pub root: PathBuf,
    pub cwd: PathBuf,
    /// Its Claude config dir.
    pub config: PathBuf,
    pub argv: Vec<String>,
    /// Claude Code's own id of it, once told.
    pub claude: Option<String>,
    /// Why it is to be stopped, once it is.
    pub ending: Option<Ending>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ending {
    /// The user is done with it.
    Closed,
    /// It goes on on this Mac: what it did there since is no part of the project.
    LeftBehind,
}

impl KeptSession {
    pub fn of(host: &Host, name: String, (departure, entry): (&Departure, PathBuf)) -> Self {
        Self {
            host: host.clone(),
            name,
            entry,
            root: departure.setup.root.clone(),
            cwd: departure.cwd.clone(),
            config: departure.setup.config.clone(),
            argv: departure.argv.clone(),
            claude: None,
            ending: None,
        }
    }

    pub fn files(&self) -> Option<SessionFiles> {
        Some(SessionFiles {
            config: self.config.clone(),
            session: self.claude.clone()?,
        })
    }

    /// As far as it is known without its host: the variables of this Mac's shell are not in
    /// it, nor those only its agent had.
    pub fn departure(&self) -> Departure {
        let config = self.config.to_string_lossy().into_owned();
        let variables = BTreeMap::from([("CLAUDE_CONFIG_DIR".to_owned(), config)]);
        let is_usual = self.config == self.host.home.join(".claude");
        Departure::known(
            (self.cwd.clone(), self.argv.clone()),
            Environment {
                variables: if is_usual { BTreeMap::new() } else { variables },
                path: Vec::new(),
            },
            AgentSetup {
                config: self.config.clone(),
                program: None,
                root: self.root.clone(),
                extra_paths: Vec::new(),
            },
        )
    }

    /// What Claude Code would tell of it, were it to start again.
    pub fn hook(&self) -> Option<Value> {
        let session = self.claude.as_ref()?;
        let project = project_dir_name(&self.cwd);
        let transcript = self.config.join("projects").join(project);
        Some(json!({
            "hook_event_name": "SessionStart",
            "source": "resume",
            "session_id": session,
            "cwd": self.cwd,
            "transcript_path": transcript.join(format!("{session}.jsonl")),
        }))
    }

    /// Shows it in a pane whose shell has [`Self::variables`].
    pub fn command_line(&self) -> String {
        self.host.attach_line(&self.name)
    }

    pub fn variables(&self) -> serde_json::Result<BTreeMap<String, String>> {
        let home = self.host.home.to_string_lossy().into_owned();
        let host = serde_json::to_string(&self.host)?;
        Ok(BTreeMap::from([
            (HOST_ENV.to_owned(), host),
            ("HOME".to_owned(), home),
        ]))
    }
}

/// Returns once `session` no longer runs, however long its host is out of reach.
pub fn stop(host: &Host, session: &str) {
    while let Err(LinkError::OutOfReach(_)) = host.stop(session) {
        std::thread::sleep(STOP_AGAIN);
    }
}

/// By name. Without a file, they are forgotten with helm.
#[derive(Clone, Default)]
pub struct KeptSessions(Arc<Mutex<Kept>>);

#[derive(Default)]
struct Kept {
    file: Option<PathBuf>,
    sessions: BTreeMap<String, KeptSession>,
}

impl KeptSessions {
    pub fn of_this_mac() -> Self {
        support_file(FILE).map(Self::in_file).unwrap_or_default()
    }

    pub fn in_file(file: PathBuf) -> Self {
        let read = std::fs::read(&file).unwrap_or_default();
        let sessions = serde_json::from_slice(&read).unwrap_or_default();
        Self(Arc::new(Mutex::new(Kept {
            file: Some(file),
            sessions,
        })))
    }

    pub fn all(&self) -> Vec<KeptSession> {
        self.kept().sessions.values().cloned().collect()
    }

    pub fn keep(&self, session: KeptSession) {
        self.change(|sessions| {
            sessions.insert(session.name.clone(), session);
        });
    }

    pub fn end(&self, name: &str, ending: Ending) {
        self.change(|sessions| {
            if let Some(session) = sessions.get_mut(name) {
                session.ending = Some(ending);
            }
        });
    }

    /// Claude Code's own id of the session `name`, which `/clear` changes.
    pub fn identify(&self, name: &str, claude: &str) {
        let kept = self.kept().sessions.get(name).cloned();
        let Some(session) = kept.filter(|session| session.claude.as_deref() != Some(claude)) else {
            return;
        };
        self.keep(KeptSession {
            claude: Some(claude.to_owned()),
            ..session
        });
    }

    pub fn forget(&self, name: &str) {
        self.change(|sessions| {
            sessions.remove(name);
        });
    }

    fn change(&self, change: impl FnOnce(&mut BTreeMap<String, KeptSession>)) {
        let mut kept = self.kept();
        change(&mut kept.sessions);
        let Kept { file, sessions } = &*kept;
        let Some(file) = file else {
            return;
        };
        if let Err(err) = write(file, sessions) {
            eprintln!("helm: cannot keep the sessions of its hosts: {err}");
        }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Whole or not at all, for this user alone.
fn write(file: &Path, sessions: &BTreeMap<String, KeptSession>) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let next = file.with_extension("next");
    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(true).write(true).mode(0o600);
    let mut written = options.open(&next)?;
    written.write_all(&serde_json::to_vec_pretty(sessions)?)?;
    std::fs::rename(&next, file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::ssh::Ssh;

    fn session(name: &str) -> KeptSession {
        KeptSession {
            host: Host {
                name: "M1".to_owned(),
                ssh: Ssh::to("me@m1"),
                home: "/Users/me".into(),
                folder: "/Users/me/helm".into(),
                program: "/helm".into(),
            },
            name: name.to_owned(),
            entry: "/dev/app".into(),
            root: "/dev/app".into(),
            cwd: "/dev/app".into(),
            config: "/Users/me/.claude".into(),
            argv: vec!["claude".to_owned()],
            claude: Some("s1".to_owned()),
            ending: None,
        }
    }

    #[test]
    fn a_helm_that_starts_finds_the_sessions_of_the_one_before() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("host/sessions.json");
        let kept = KeptSessions::in_file(file.clone());
        for name in ["a", "b", "c"] {
            kept.keep(session(name));
        }
        kept.end("b", Ending::Closed);
        kept.forget("c");

        let closed = KeptSession {
            ending: Some(Ending::Closed),
            ..session("b")
        };
        assert_eq!(KeptSessions::in_file(file).all(), [session("a"), closed]);
    }
}
