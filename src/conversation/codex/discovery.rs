//! The fallback binding (specs/conversation-agents.md §4.1): each Codex TUI on the
//! daemon serves its own MCP server and adds it, as `codex_tui`, to every thread
//! it starts or resumes; the process listening on its port is that TUI.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};

use super::client::CodexPanes;
use crate::agent_watch::probe::listens_on;

/// The server a TUI adds to its threads.
const TUI_SERVER: &str = "codex_tui";
const TUI_ORIGINATOR: &str = "codex-tui";
/// How long before the loaded threads are read again while a pane running Codex
/// is bound to none: its TUI's thread may have started before helm connected, or
/// before its server was added to it. Doubled at each read that binds nothing,
/// up to [`MAX_REDISCOVERY`]: a TUI in tmux never binds.
const REDISCOVERY: Duration = Duration::from_secs(3);
const MAX_REDISCOVERY: Duration = Duration::from_secs(60);

/// A request to the daemon, and what its answer tells.
pub struct Question {
    pub method: &'static str,
    pub params: Value,
    pub about: About,
}

pub enum About {
    /// The threads loaded before helm connected.
    Loaded,
    /// What one of them is: maybe a TUI's.
    Described,
    /// Which TUI serves the candidate.
    Owner(Candidate),
}

impl Question {
    fn loaded() -> Self {
        Self {
            method: "thread/loaded/list",
            params: json!({}),
            about: About::Loaded,
        }
    }

    fn described(thread: &Value) -> Self {
        Self {
            method: "thread/read",
            params: json!({"threadId": thread, "includeTurns": false}),
            about: About::Described,
        }
    }

    fn owner(candidate: Candidate) -> Self {
        Self {
            method: "mcpServerStatus/list",
            params: json!({"threadId": candidate.thread, "serverName": TUI_SERVER,
                           "detail": "toolsAndAuthOnly"}),
            about: About::Owner(candidate),
        }
    }
}

/// The threads found for the panes whose TUI reports none, by asking the daemon.
pub struct Discovery {
    owners: Owners,
    /// When the loaded threads were last asked for on this connection.
    asked_at: Option<Instant>,
    /// How long after that they are asked for again.
    wait: Duration,
}

impl Default for Discovery {
    fn default() -> Self {
        Self {
            owners: Owners::default(),
            asked_at: None,
            wait: REDISCOVERY,
        }
    }
}

impl Discovery {
    pub fn thread_of(&self, pane: u64) -> Option<&str> {
        self.owners.thread_of(pane)
    }

    /// Only `panes` still run Codex.
    pub fn retain(&mut self, panes: &CodexPanes) {
        self.owners.retain(|pane| panes.contains_key(&pane));
    }

    /// The connection is gone: the next one is asked from the start.
    pub fn disconnected(&mut self) {
        self.asked_at = None;
        self.wait = REDISCOVERY;
    }

    /// The loaded threads, asked for on a new connection, then again, less and less
    /// often, while a pane running Codex on the daemon is bound to none.
    pub fn next(&mut self, panes: &CodexPanes) -> Option<Question> {
        let unbound = panes.iter().any(|(pane, codex)| {
            codex.reported.is_none()
                && !codex.runs_thread_itself()
                && self.thread_of(*pane).is_none()
        });
        if !unbound {
            self.wait = REDISCOVERY;
        }
        if let Some(at) = self.asked_at {
            if !unbound || at.elapsed() < self.wait {
                return None;
            }
            self.wait = (self.wait * 2).min(MAX_REDISCOVERY);
        }
        self.asked_at = Some(Instant::now());
        Some(Question::loaded())
    }

    /// A thread started or resumed on the daemon: which TUI serves it is asked.
    pub fn started(&mut self, thread: &Value) -> Option<Question> {
        self.wait = REDISCOVERY;
        Candidate::of(thread, now_secs()).map(Question::owner)
    }

    /// The daemon unloaded `thread`: its TUI left it.
    pub fn closed(&mut self, thread: &str) {
        self.owners.closed(thread);
    }

    /// The daemon's answer to a question, and what to ask next.
    pub fn answered(&mut self, about: About, result: &Value, panes: &CodexPanes) -> Vec<Question> {
        match about {
            About::Loaded => {
                let loaded = result["data"].as_array().into_iter().flatten();
                loaded.map(Question::described).collect()
            }
            About::Described => {
                let thread = &result["thread"];
                let since = thread["updatedAt"].as_u64().unwrap_or_default();
                let candidate = Candidate::of(thread, since);
                candidate.map(Question::owner).into_iter().collect()
            }
            About::Owner(candidate) => {
                self.locate(candidate, result, panes);
                Vec::new()
            }
        }
    }

    /// The pane whose process listens on the candidate's server owns it; a port
    /// nobody listens on is an exited TUI's.
    fn locate(&mut self, candidate: Candidate, status: &Value, panes: &CodexPanes) {
        let Some(port) = tui_port(status) else {
            return;
        };
        let owner = panes.iter().find(|(_, codex)| {
            let mut processes = codex.processes.iter();
            processes.any(|process| listens_on(*process, port))
        });
        if let Some((pane, _)) = owner {
            self.owners.owned(*pane, candidate);
        }
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// A thread a TUI may show: started by one, not a throwaway (a title's).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub thread: String,
    /// When it was started or resumed, in seconds: the latest is the TUI's current.
    pub since: u64,
}

impl Candidate {
    /// `thread` as the daemon describes it, started or resumed at `since`.
    fn of(thread: &Value, since: u64) -> Option<Self> {
        let by_a_tui = thread["originator"] == TUI_ORIGINATOR;
        let kept = thread["ephemeral"] != true;
        (by_a_tui && kept).then(|| Self {
            thread: thread["id"].as_str().unwrap_or_default().to_owned(),
            since,
        })
    }
}

/// The local port the TUI's server listens on, from `mcpServerStatus/list`.
fn tui_port(status: &Value) -> Option<u16> {
    let servers = status["data"].as_array()?;
    let server = servers.iter().find(|server| server["name"] == TUI_SERVER)?;
    let url = server["httpUrl"].as_str()?;
    let authority = url.split("://").nth(1)?.split('/').next()?;
    authority.rsplit_once(':')?.1.parse().ok()
}

/// The thread each pane's TUI owns, the latest it started or resumed.
#[derive(Default)]
struct Owners {
    threads: HashMap<u64, Candidate>,
}

impl Owners {
    /// Pane `pane`'s TUI serves `candidate`: its current thread, unless it
    /// started a later one.
    fn owned(&mut self, pane: u64, candidate: Candidate) {
        let later = self
            .threads
            .get(&pane)
            .is_none_or(|current| candidate.since >= current.since);
        if later {
            self.threads.insert(pane, candidate);
        }
    }

    /// The daemon unloaded `thread`: its TUI left it.
    fn closed(&mut self, thread: &str) {
        self.threads.retain(|_, owned| owned.thread != thread);
    }

    /// Only the panes `runs_codex` keeps still own a thread.
    fn retain(&mut self, runs_codex: impl Fn(u64) -> bool) {
        self.threads.retain(|pane, _| runs_codex(*pane));
    }

    fn thread_of(&self, pane: u64) -> Option<&str> {
        self.threads.get(&pane).map(|owned| owned.thread.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANE: u64 = 3;

    fn candidate(thread: &str, since: u64) -> Candidate {
        Candidate {
            thread: thread.to_owned(),
            since,
        }
    }

    #[test]
    fn only_a_tui_s_kept_threads_are_candidates() {
        let started = |originator: &str, ephemeral: bool| json!({"id": "t", "originator": originator, "ephemeral": ephemeral});

        assert!(Candidate::of(&started("codex-tui", false), 1).is_some());
        assert!(
            Candidate::of(&started("codex-tui", true), 1).is_none(),
            "a title's"
        );
        assert!(Candidate::of(&started("codex_exec", false), 1).is_none());
    }

    #[test]
    fn the_tui_s_port_is_read_off_its_server_s_url() {
        let status = json!({"data": [
            {"name": "other", "httpUrl": "http://127.0.0.1:1/mcp"},
            {"name": "codex_tui", "httpUrl": "http://127.0.0.1:63544/mcp"},
        ]});

        assert_eq!(tui_port(&status), Some(63544));
        assert_eq!(tui_port(&json!({"data": []})), None);
    }

    #[test]
    fn a_pane_shows_the_latest_thread_its_tui_started() {
        let mut owners = Owners::default();

        owners.owned(PANE, candidate("new", 20));
        owners.owned(PANE, candidate("loaded-before", 10));

        assert_eq!(owners.thread_of(PANE), Some("new"));
    }

    #[test]
    fn a_closed_thread_or_a_pane_without_codex_owns_nothing() {
        let mut owners = Owners::default();
        owners.owned(PANE, candidate("t", 1));
        owners.owned(PANE + 1, candidate("u", 1));

        owners.closed("t");
        owners.retain(|pane| pane != PANE + 1);

        assert_eq!(owners.thread_of(PANE), None);
        assert_eq!(owners.thread_of(PANE + 1), None);
    }
}
