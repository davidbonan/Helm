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

/// The prompt Claude Code submits when background tasks end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskNotice {
    pub task_id: String,
    /// The other tasks one notice ends: those an earlier process left unfinished.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grouped_with: Vec<String>,
    pub status: String,
    pub summary: String,
}

impl TaskNotice {
    pub fn task_ids(&self) -> impl Iterator<Item = &str> {
        std::iter::once(&self.task_id)
            .chain(&self.grouped_with)
            .map(String::as_str)
    }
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

/// A task that ended while others ran on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedTask {
    pub task: LiveTask,
    pub ended_at: SystemTime,
    pub has_failed: bool,
}

/// What a session's background holds, as the chat lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackgroundWork {
    /// Oldest first.
    pub tasks: Vec<LiveTask>,
    /// In the order they ended; none once nothing runs.
    pub finished: Vec<FinishedTask>,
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
        self.beside_scheduled(running)
    }

    /// The headline once the turn is over: the agent goes on when a task ends.
    pub fn headline_at_rest(&self) -> String {
        let waiting = match self.tasks.len() {
            0 => None,
            1 => Some("Waiting on 1 background task".to_owned()),
            tasks => Some(format!("Waiting on {tasks} background tasks")),
        };
        self.beside_scheduled(waiting)
    }

    fn beside_scheduled(&self, tasks: Option<String>) -> String {
        let scheduled =
            (!self.scheduled.is_empty()).then(|| format!("{} scheduled", self.scheduled.len()));
        [tasks, scheduled]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

impl ScheduledPrompt {
    pub fn first_line(&self) -> &str {
        self.prompt.lines().next().unwrap_or_default()
    }

    /// *every 30 min*, *weekdays at 09:00*, *24 Dec at 15:05*; the cron expression
    /// itself when it says anything finer.
    pub fn when(&self) -> String {
        spelled_schedule(&self.schedule).unwrap_or_else(|| self.schedule.clone())
    }
}

const ANY: &str = "*";
const WEEKDAYS: [&str; 7] = [
    "Sundays",
    "Mondays",
    "Tuesdays",
    "Wednesdays",
    "Thursdays",
    "Fridays",
    "Saturdays",
];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn spelled_schedule(cron: &str) -> Option<String> {
    let fields: Vec<&str> = cron.split_whitespace().collect();
    let &[minute, hour, day, month, weekday] = fields.as_slice() else {
        return None;
    };
    let every = |field: &str| field.strip_prefix("*/")?.parse::<u32>().ok();
    if (hour, day, month, weekday) == (ANY, ANY, ANY, ANY) {
        return match (every(minute), minute.parse::<u32>()) {
            (Some(1), _) => Some("every minute".to_owned()),
            (Some(minutes), _) => Some(format!("every {minutes} min")),
            (None, Ok(minute)) => Some(format!("hourly at :{minute:02}")),
            (None, Err(_)) => (minute == ANY).then(|| "every minute".to_owned()),
        };
    }
    let minute: u32 = minute.parse().ok()?;
    if let (Some(hours), (ANY, ANY, ANY)) = (every(hour), (day, month, weekday)) {
        return (minute == 0).then(|| format!("every {hours} h"));
    }
    let hour: u32 = hour.parse().ok()?;
    let on = match (day, month, weekday) {
        (ANY, ANY, ANY) => "daily".to_owned(),
        (ANY, ANY, "1-5") => "weekdays".to_owned(),
        (ANY, ANY, weekday) => {
            let weekday: usize = weekday.parse().ok()?;
            (*WEEKDAYS.get(weekday % 7)?).to_owned()
        }
        (day, month, ANY) => {
            let (day, month): (u32, usize) = (day.parse().ok()?, month.parse().ok()?);
            format!("{day} {}", MONTHS.get(month.checked_sub(1)?)?)
        }
        _ => return None,
    };
    Some(format!("{on} at {hour:02}:{minute:02}"))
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

/// *just now*, *46m ago*, *2h ago*: when a task ended.
pub fn ended_label(since: Duration) -> String {
    match since.as_secs() / 60 {
        0 => "just now".to_owned(),
        minutes @ 1..60 => format!("{minutes}m ago"),
        minutes => format!("{}h ago", minutes / 60),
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

/// Claude Code's `type` for a teammate, which it lists for as long as the team lives.
const TEAMMATE: &str = "teammate";

impl RunningTask {
    pub fn is_teammate(&self) -> bool {
        self.kind == TEAMMATE
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_schedule_is_spelled_out_unless_finer_than_that() {
        let when = |schedule: &str| {
            ScheduledPrompt {
                schedule: schedule.to_owned(),
                prompt: String::new(),
            }
            .when()
        };
        for (cron, spelled) in [
            ("*/30 * * * *", "every 30 min"),
            ("*/1 * * * *", "every minute"),
            ("7 * * * *", "hourly at :07"),
            ("0 */2 * * *", "every 2 h"),
            ("57 8 * * *", "daily at 08:57"),
            ("0 9 * * 1-5", "weekdays at 09:00"),
            ("0 9 * * 7", "Sundays at 09:00"),
            ("5 15 24 12 *", "24 Dec at 15:05"),
            ("0,30 9 * * *", "0,30 9 * * *"),
            ("0 9 1 13 *", "0 9 1 13 *"),
        ] {
            assert_eq!(when(cron), spelled, "{cron}");
        }
    }
}
