//! Work that outlives the call that started it (specs/conversation.md §4.4): the
//! tasks still running and the prompts Claude Code scheduled.

use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

/// What a call's result says it launched.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spawned {
    /// The task left running in the background.
    pub background_task: Option<String>,
    /// The subagent an `Agent` call ran.
    pub agent_id: Option<String>,
    /// Its calls, once the subagent is over.
    pub agent_calls: Option<u64>,
}

impl Spawned {
    pub fn is_nothing(&self) -> bool {
        *self == Self::default()
    }
}

/// The prompt Claude Code submits when a background task ends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskNotice {
    pub task_id: String,
    pub status: String,
    pub summary: String,
}

/// What a `Stop` says still runs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StillRunning {
    pub tasks: Vec<RunningTask>,
    pub scheduled: Vec<ScheduledPrompt>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunningTask {
    pub id: String,
    /// Claude Code's `type`: `shell`, `subagent`, `monitor`…
    pub kind: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledPrompt {
    /// A cron expression.
    pub schedule: String,
    pub prompt: String,
}

/// A task still running, as the chat lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveTask {
    pub id: String,
    pub label: String,
    pub description: String,
    /// An agent's calls so far.
    pub actions: Option<u64>,
    pub opened_at: SystemTime,
}

/// What a session's background holds, as the chat's strip lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackgroundWork {
    /// Oldest first.
    pub tasks: Vec<LiveTask>,
    pub scheduled: Vec<ScheduledPrompt>,
}

impl BackgroundWork {
    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty() && self.scheduled.is_empty()
    }

    /// *2 running in background · 1 scheduled*, either part alone.
    pub fn headline(&self) -> String {
        let running =
            (!self.tasks.is_empty()).then(|| format!("{} running in background", self.tasks.len()));
        let scheduled =
            (!self.scheduled.is_empty()).then(|| format!("{} scheduled", self.scheduled.len()));
        [running, scheduled]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// Under the last entry once the turn is over with tasks alive.
    pub fn waiting_label(&self) -> Option<String> {
        match self.tasks.len() {
            0 => None,
            1 => Some("Waiting on 1 background task".to_owned()),
            tasks => Some(format!("Waiting on {tasks} background tasks")),
        }
    }
}

impl ScheduledPrompt {
    pub fn first_line(&self) -> &str {
        self.prompt.lines().next().unwrap_or_default()
    }
}

/// `58s`, `1m 42s`, `1h 03m`: how long a task has run.
pub fn elapsed_label(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
        (0, 0, seconds) => format!("{seconds}s"),
        (0, minutes, seconds) => format!("{minutes}m {seconds:02}s"),
        (hours, minutes, _) => format!("{hours}h {minutes:02}m"),
    }
}

/// *1 action*, *9 actions*: the calls of a subagent.
pub fn actions_label(calls: u64) -> String {
    format!("{calls} action{}", if calls == 1 { "" } else { "s" })
}

/// The row of a task that ended.
pub const TASK_END: &str = "Background";
/// The row of an event a monitor reported.
pub const MONITOR_EVENT: &str = "Monitor";
/// The tag of a call that left a task in the background.
pub const BACKGROUND_TAG: &str = "background";
pub const SHELL: &str = "Shell";
pub const AGENT: &str = "Agent";

impl RunningTask {
    /// *Shell*, *Agent*, else the type capitalised.
    pub fn label(&self) -> String {
        match self.kind.as_str() {
            "shell" => SHELL.to_owned(),
            "subagent" => AGENT.to_owned(),
            kind => {
                let mut letters = kind.chars();
                letters.next().map_or_else(String::new, |first| {
                    first.to_uppercase().chain(letters).collect()
                })
            }
        }
    }
}
