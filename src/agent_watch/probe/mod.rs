//! Process probe: a pane's foreground group, and what its processes run with. The rest
//! of `agent_watch` is portable and pure.

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;

use std::collections::BTreeMap;

use super::classify;
pub use system::{argv, group_comms, name, parent, started};
#[cfg(target_os = "macos")]
pub use system::{helm_is_frontmost, listens_on, open_files};

/// `true` if a watchlist agent is a member of group `pgid`.
pub fn agent_in_group(pgid: i32) -> bool {
    foreground_agent(pgid).is_some()
}

/// Watchlist name of the agent running in group `pgid` (the first member that
/// classifies), for the completion notification and the cross-repo dashboard
/// (specs/agents.md). `None` when no agent is present.
pub fn foreground_agent(pgid: i32) -> Option<&'static str> {
    foreground_agent_pid(pgid).map(|(_, agent)| agent)
}

/// Pid and watchlist name of the agent running in group `pgid`.
pub fn foreground_agent_pid(pgid: i32) -> Option<(i32, &'static str)> {
    group_comms(pgid).into_iter().find_map(|(pid, comm)| {
        // argv disambiguates interpreters (launched script) and versioned
        // binaries (invoked name); unnecessary if the comm matches alone.
        let argv = if super::WATCHLIST.contains(&comm.as_str()) {
            Vec::new()
        } else {
            argv(pid)
        };
        classify(&comm, &argv).map(|agent| (pid, agent))
    })
}

/// Name of the activity in the foreground of group `pgid`, for tab
/// auto-naming (terminal.md §4): a recognized agent (`classify`), otherwise
/// the first non-shell command in the group. `None` at an idle shell prompt.
pub fn foreground_name(pgid: i32) -> Option<String> {
    let comms = group_comms(pgid);
    for (pid, comm) in &comms {
        // argv only needed to disambiguate interpreters / versioned binaries.
        let argv = if super::WATCHLIST.contains(&comm.as_str()) {
            Vec::new()
        } else {
            argv(*pid)
        };
        if let Some(name) = classify(comm, &argv) {
            return Some(name.to_string());
        }
    }
    comms
        .iter()
        .map(|(_, comm)| comm.as_str())
        .find(|comm| !super::is_shell(comm))
        .map(str::to_owned)
}

/// `pid` is `ancestor` or one of its descendants.
pub fn descends_from(pid: i32, ancestor: i32) -> bool {
    let mut current = pid;
    while current > 1 {
        if current == ancestor {
            return true;
        }
        let Some(next) = parent(current) else {
            return false;
        };
        current = next;
    }
    false
}

/// The argv of each Claude Code process from `pid` up, nearest first, until a
/// process named `stop` or the top.
pub fn claude_ancestors(pid: i32, stop: &str) -> Vec<Vec<String>> {
    let mut claudes = Vec::new();
    let mut current = pid;
    while current > 1 {
        let Some(comm) = name(current) else {
            break;
        };
        if comm == stop {
            break;
        }
        let argv = argv(current);
        if classify(&comm, &argv) == Some("claude") {
            claudes.push(argv);
        }
        let Some(next) = parent(current) else {
            break;
        };
        current = next;
    }
    claudes
}

/// Every environment variable of process `pid`.
pub fn environment(pid: i32) -> BTreeMap<String, String> {
    let entries = system::environ(pid).into_iter();
    entries
        .filter_map(|entry| {
            let (name, value) = entry.split_once('=')?;
            Some((name.to_owned(), value.to_owned()))
        })
        .collect()
}

/// Values of environment variables `names` in process `pid`, read at once.
pub fn env_vars<const N: usize>(pid: i32, names: [&str; N]) -> [Option<String>; N] {
    let environ = system::environ(pid);
    names.map(|name| {
        environ.iter().find_map(|entry| {
            entry
                .strip_prefix(name)
                .and_then(|rest| rest.strip_prefix('='))
                .map(str::to_owned)
        })
    })
}
