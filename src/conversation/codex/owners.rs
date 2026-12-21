//! The fallback binding (specs/conversation-agents.md §4.1): each Codex TUI on the
//! daemon serves its own MCP server and adds it, as `codex_tui`, to every thread
//! it starts or resumes; the process listening on its port is that TUI.

use std::collections::HashMap;

use serde_json::Value;

/// The server a TUI adds to its threads.
pub const TUI_SERVER: &str = "codex_tui";
const TUI_ORIGINATOR: &str = "codex-tui";

/// A thread a TUI may show: started by one, not a throwaway (a title's).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub thread: String,
    /// When it was started or resumed, in seconds: the latest is the TUI's current.
    pub since: u64,
}

impl Candidate {
    /// `thread` as the daemon describes it, started or resumed at `since`.
    pub fn of(thread: &Value, since: u64) -> Option<Self> {
        let by_a_tui = thread["originator"] == TUI_ORIGINATOR;
        let kept = thread["ephemeral"] != true;
        (by_a_tui && kept).then(|| Self {
            thread: thread["id"].as_str().unwrap_or_default().to_owned(),
            since,
        })
    }
}

/// The local port the TUI's server listens on, from `mcpServerStatus/list`.
pub fn tui_port(status: &Value) -> Option<u16> {
    let servers = status["data"].as_array()?;
    let server = servers.iter().find(|server| server["name"] == TUI_SERVER)?;
    let url = server["httpUrl"].as_str()?;
    let authority = url.split("://").nth(1)?.split('/').next()?;
    authority.rsplit_once(':')?.1.parse().ok()
}

/// The thread each pane's TUI owns, the latest it started or resumed.
#[derive(Default)]
pub struct Owners {
    threads: HashMap<u64, Candidate>,
}

impl Owners {
    /// Pane `pane`'s TUI serves `candidate`: its current thread, unless it
    /// started a later one.
    pub fn owned(&mut self, pane: u64, candidate: Candidate) {
        let later = self
            .threads
            .get(&pane)
            .is_none_or(|current| candidate.since >= current.since);
        if later {
            self.threads.insert(pane, candidate);
        }
    }

    /// The daemon unloaded `thread`: its TUI left it.
    pub fn closed(&mut self, thread: &str) {
        self.threads.retain(|_, owned| owned.thread != thread);
    }

    /// Only the panes `runs_codex` keeps still own a thread.
    pub fn retain(&mut self, runs_codex: impl Fn(u64) -> bool) {
        self.threads.retain(|pane, _| runs_codex(*pane));
    }

    pub fn thread_of(&self, pane: u64) -> Option<&str> {
        self.threads.get(&pane).map(|owned| owned.thread.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
