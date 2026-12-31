//! `/proc`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Its fields after the name, which may hold spaces, counted from the state's.
const PARENT: usize = 1;
const GROUP: usize = 2;
const STARTED: usize = 19;

/// `(pid, name)` of the members of group `pgid`.
pub fn group_comms(pgid: i32) -> Vec<(i32, String)> {
    let processes = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    let pids = processes.filter_map(|process| process.file_name().to_str()?.parse().ok());
    pids.filter(|&pid| stat(pid, GROUP) == Some(pgid as u64))
        .filter_map(|pid| name(pid).map(|name| (pid, name)))
        .collect()
}

pub fn name(pid: i32) -> Option<String> {
    let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    Some(name.trim_end().to_owned())
}

/// The pid of a process's parent.
pub fn parent(pid: i32) -> Option<i32> {
    i32::try_from(stat(pid, PARENT)?).ok()
}

/// When a process started.
pub fn started(pid: i32) -> Option<SystemTime> {
    let system = std::fs::read_to_string("/proc/stat").ok()?;
    let booted = system
        .lines()
        .find_map(|line| line.strip_prefix("btime "))?;
    let ticks_per_second = u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).ok()?;
    let since_boot = stat(pid, STARTED)? * 1000 / ticks_per_second.max(1);
    let booted = Duration::from_secs(booted.trim().parse().ok()?);
    Some(UNIX_EPOCH + booted + Duration::from_millis(since_boot))
}

/// Empty when unreadable (another user's process, race with its death).
pub fn argv(pid: i32) -> Vec<String> {
    strings(pid, "cmdline")
}

/// The environment of process `pid`, `NAME=value` each.
pub fn environ(pid: i32) -> Vec<String> {
    strings(pid, "environ")
}

fn stat(pid: i32, field: usize) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, after_name) = stat.rsplit_once(')')?;
    after_name.split_whitespace().nth(field)?.parse().ok()
}

fn strings(pid: i32, file: &str) -> Vec<String> {
    let read = std::fs::read(format!("/proc/{pid}/{file}")).unwrap_or_default();
    let strings = read.split(|&byte| byte == 0);
    strings
        .filter(|string| !string.is_empty())
        .map(|string| String::from_utf8_lossy(string).into_owned())
        .collect()
}
