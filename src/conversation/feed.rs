//! One session's entries, built from its hook events (specs/conversation.md §4.1).
//! A result updates the entry it closes in place. Every change bumps a revision,
//! so each reader asks for what changed since its own last look.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::conversation::background::{
    BackgroundWork, FinishedTask, LiveTask, ScheduledPrompt, Spawned, StillRunning, TaskNotice,
    AGENT, SHELL,
};
use crate::conversation::entry::{
    shortened_path, shown_tool_name, BackgroundRun, Entry, Image, LineCount, Question, Subagent,
    Subject, TaskEnd, ToolCall, ToolStatus, TASK_STOP,
};
use crate::conversation::event::{without_paste_tags, without_spans, FeedEvent};
use crate::conversation::message::IMAGE_TAG;
use crate::conversation::render::is_image;
use crate::conversation::wait::asked_questions;

const HIDDEN_TOOLS: [&str; 1] = ["ToolSearch"];
const AGENT_TOOLS: [&str; 2] = ["Task", "Agent"];
/// The `SessionStart` of another Claude Code process: its background work is gone.
const RESUMED: &str = "resume";

/// How a turn ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnEnd {
    Completed,
    Interrupted,
    /// With what the agent said of it.
    Failed(String),
}

pub struct Feed {
    cwd: PathBuf,
    home: PathBuf,
    entries: Vec<Entry>,
    /// Revision of each entry's last change.
    changed_at: Vec<u64>,
    revision: u64,
    /// Its revision when it started: those below are the feed's it replaced.
    first_revision: u64,
    /// Entry of each call still waiting for its result, by `tool_use_id`.
    open_calls: HashMap<String, usize>,
    /// Entry of each message and its pieces so far, by `message_id`.
    messages: HashMap<String, (usize, BTreeMap<u64, String>)>,
    /// Since when a turn runs, until its `Stop`: an interrupt sends none.
    turn_since: Option<SystemTime>,
    /// How the last turn ended, until the next opens.
    turn_end: Option<TurnEnd>,
    /// From `PreCompact` to the next hook, `PostCompact` or the turn's `Stop`: a `/compact` starts no turn.
    compacting_since: Option<SystemTime>,
    /// The `Agent` row of each subagent, by `agent_id`.
    agents: HashMap<String, usize>,
    /// A subagent's calls still waiting for their result, by `tool_use_id`.
    subagent_calls: HashMap<String, SubagentCall>,
    /// The row of each call that left a task in the background, by task id.
    task_rows: HashMap<String, usize>,
    /// The task each `TaskStop` still waiting for its result ends, by `tool_use_id`.
    stopping: HashMap<String, String>,
    /// Running tasks no row started, as the last `Stop` listed them.
    other_tasks: Vec<LiveTask>,
    /// The tasks that ended since something last started to run, until nothing does.
    finished: Vec<FinishedTask>,
    scheduled: Vec<ScheduledPrompt>,
    /// Prompts typed while a turn ran, as their messages: Claude Code hands them
    /// over with the results of the turn's calls, else runs them as a turn of their own.
    queued: Vec<Entry>,
    /// The turns seen (`prompt_id`): a prompt that comes in one of them is queued.
    turns: HashSet<String>,
}

struct SubagentCall {
    agent_id: String,
    tool: String,
}

impl Feed {
    /// `cwd` is the session's, `home` the user's: both shorten the paths shown.
    pub fn new(cwd: PathBuf, home: PathBuf) -> Self {
        Self {
            cwd,
            home,
            entries: Vec::new(),
            changed_at: Vec::new(),
            revision: 0,
            first_revision: 0,
            open_calls: HashMap::new(),
            messages: HashMap::new(),
            turn_since: None,
            turn_end: None,
            compacting_since: None,
            agents: HashMap::new(),
            subagent_calls: HashMap::new(),
            task_rows: HashMap::new(),
            stopping: HashMap::new(),
            other_tasks: Vec::new(),
            finished: Vec::new(),
            scheduled: Vec::new(),
            queued: Vec::new(),
            turns: HashSet::new(),
        }
    }

    /// Started over in place of `replaced`: whoever read that one reads this one whole.
    pub fn in_place_of(mut self, replaced: &Feed) -> Self {
        self.first_revision = replaced.revision + 1;
        self.revision = self.first_revision;
        self
    }

    /// `revision` was read on this feed, not on the one it replaced.
    pub fn has_revision(&self, revision: u64) -> bool {
        revision >= self.first_revision
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Entries added or changed after `revision`, ascending.
    pub fn changed_since(&self, revision: u64) -> Vec<usize> {
        (0..self.entries.len())
            .filter(|&index| self.changed_at[index] > revision)
            .collect()
    }

    /// Between the user's message and the end of Claude's turn, or while it compacts.
    pub fn is_working(&self) -> bool {
        self.working_since().is_some()
    }

    /// When the turn, or the compaction, that runs began.
    pub fn working_since(&self) -> Option<SystemTime> {
        self.compacting_since.or(self.turn_since)
    }

    /// `None` before the first turn ends, while one runs, or when its end was not told.
    pub fn turn_end(&self) -> Option<&TurnEnd> {
        self.turn_end.as_ref()
    }

    /// The turn a replayed session left open died with the Claude Code that ran it.
    pub fn end_replay(&mut self) {
        self.turn_since = None;
    }

    /// The replayed session's agent still runs its turn.
    pub fn resume_turn(&mut self) {
        self.turn_since.get_or_insert_with(SystemTime::now);
    }

    pub fn is_compacting(&self) -> bool {
        self.compacting_since.is_some()
    }

    /// The prompts Claude Code holds until it is ready for them, oldest first.
    pub fn queued(&self) -> &[Entry] {
        &self.queued
    }

    /// The queued prompts left Claude Code's queue: taken back, or its process ended.
    pub fn withdraw_queued(&mut self) -> Vec<Entry> {
        if !self.queued.is_empty() {
            self.revision += 1;
        }
        std::mem::take(&mut self.queued)
    }

    /// The pending call the main thread's permission request is about: the latest of that
    /// tool, else a subagent's, which older Claude Codes do not name.
    pub fn pending_call(&self, tool_name: &str) -> Option<&str> {
        self.open_calls
            .iter()
            .filter(|(_, &index)| self.call_name(index) == Some(tool_name))
            .max_by_key(|(_, &index)| index)
            .map(|(id, _)| id.as_str())
            .or_else(|| {
                self.subagent_calls
                    .iter()
                    .find(|(_, call)| call.tool == tool_name)
                    .map(|(id, _)| id.as_str())
            })
    }

    /// The pending call the permission request of subagent `agent_id` is about.
    pub fn pending_subagent_call(&self, agent_id: &str, tool_name: &str) -> Option<&str> {
        self.subagent_calls
            .iter()
            .find(|(_, call)| call.agent_id == agent_id && call.tool == tool_name)
            .map(|(id, _)| id.as_str())
    }

    /// The subagent that made a call still waiting for its result.
    pub fn caller(&self, tool_use_id: &str) -> Option<&str> {
        let call = self.subagent_calls.get(tool_use_id)?;
        Some(&call.agent_id)
    }

    pub fn background_work(&self) -> BackgroundWork {
        BackgroundWork {
            tasks: self.live_tasks(),
            finished: self.finished.clone(),
            scheduled: self.scheduled.clone(),
        }
    }

    /// A subagent's end opens a further turn; a shell left running may never end.
    pub fn has_running_subagent(&self) -> bool {
        self.live_tasks().iter().any(|task| task.label == AGENT)
    }

    /// The tasks still running in the background, oldest first.
    fn live_tasks(&self) -> Vec<LiveTask> {
        let mut tasks: Vec<LiveTask> = self
            .task_rows
            .iter()
            .filter_map(|(id, &index)| self.live_row_task(id, index))
            .chain(self.other_tasks.iter().cloned())
            .collect();
        tasks.sort_by(|a, b| (a.opened_at, &a.id).cmp(&(b.opened_at, &b.id)));
        tasks
    }

    /// The task `id` of the row at `index`, while it runs.
    fn live_row_task(&self, id: &str, index: usize) -> Option<LiveTask> {
        let Entry::Tool(call) = &self.entries[index] else {
            return None;
        };
        let run = call.background.filter(|run| run.running)?;
        let label = if is_agent(&call.name) { AGENT } else { SHELL };
        Some(LiveTask {
            id: id.to_owned(),
            label: label.to_owned(),
            description: call
                .subject
                .as_ref()
                .map(Subject::text)
                .unwrap_or_default()
                .to_owned(),
            actions: call.subagent.as_ref().map(|subagent| subagent.calls),
            opened_at: run.opened_at,
        })
    }

    /// A task the `Stop` no longer lists is over; one the feed did not know joins the list.
    /// A teammate is listed at work or at rest, under an id no other hook gives: its
    /// description tells its row, `TeammateIdle` its end.
    pub fn reconcile(&mut self, still: &StillRunning) {
        let is_listed = |live: &LiveTask| {
            still.tasks.iter().any(|task| {
                task.id == live.id || (task.is_teammate() && task.description == live.description)
            })
        };
        let over: Vec<LiveTask> = self
            .live_tasks()
            .into_iter()
            .filter(|live| !is_listed(live))
            .collect();
        for live in over {
            self.end_task(&live.id, ToolStatus::Done);
        }
        for task in &still.tasks {
            self.resume_background_run(&task.id);
        }
        let now = SystemTime::now();
        let others: Vec<LiveTask> = still
            .tasks
            .iter()
            .filter(|task| !task.is_teammate() && !self.task_rows.contains_key(&task.id))
            .map(|task| LiveTask {
                id: task.id.clone(),
                label: task.label(),
                description: task.description.clone(),
                actions: None,
                opened_at: self
                    .other_tasks
                    .iter()
                    .find(|known| known.id == task.id)
                    .map_or(now, |known| known.opened_at),
            })
            .collect();
        if others != self.other_tasks || still.scheduled != self.scheduled {
            self.other_tasks = others;
            self.scheduled = still.scheduled.clone();
            self.revision += 1;
        }
        self.forget_finished_once_nothing_runs();
    }

    /// The row of a call still waiting for its result.
    pub fn call(&self, tool_use_id: &str) -> Option<&ToolCall> {
        match &self.entries[*self.open_calls.get(tool_use_id)?] {
            Entry::Tool(call) => Some(call),
            _ => None,
        }
    }

    /// Helm denied the call from the phone: no hook will close it.
    pub fn decline(&mut self, tool_use_id: &str) {
        self.close_call(tool_use_id, ToolStatus::Declined);
    }

    pub fn push_earlier_in_terminal(&mut self) {
        self.push(Entry::EarlierInTerminal);
    }

    /// Claude answers in a turn no prompt opened, queued ones included: its
    /// `UserPromptSubmit` hook was lost.
    pub fn misses_prompt(&self, event: &FeedEvent, turn: &str) -> bool {
        let is_answer = matches!(
            event,
            FeedEvent::Message { .. } | FeedEvent::ToolStart { .. } | FeedEvent::Stop
        );
        is_answer && self.queued.is_empty() && !self.turns.contains(turn)
    }

    /// `turn`: the event's `prompt_id`, when Claude Code gives one.
    pub fn apply(&mut self, event: &FeedEvent, turn: Option<&str>) {
        let opens_turn = turn.is_some_and(|turn| self.turns.insert(turn.to_owned()));
        if let (FeedEvent::UserPrompt { prompt, images }, Some(_), false) =
            (event, turn, opens_turn)
        {
            self.queue(prompt, images);
            return;
        }
        if opens_turn {
            self.open_turn(event);
        }
        self.compacting_since = match event {
            FeedEvent::Compacting => Some(SystemTime::now()),
            FeedEvent::Notification { .. } => self.compacting_since,
            _ => None,
        };
        match event {
            FeedEvent::UserPrompt { prompt, images } => {
                self.close_open_calls();
                if let Some(message) = user_message(prompt, images) {
                    self.push(message);
                }
                self.begin_turn();
            }
            FeedEvent::Message {
                message_id,
                index,
                delta,
            } => self.add_text(message_id, *index, delta),
            FeedEvent::Text { message_id, text } => self.set_text(message_id, text),
            FeedEvent::ToolStart {
                tool_use_id,
                tool_name,
                tool_input,
                lines,
            } => self.open_call(tool_use_id, (tool_name, tool_input), *lines),
            FeedEvent::SubagentStart { agent_id } => {
                if self.task_rows.contains_key(agent_id) {
                    self.resume_background_run(agent_id);
                } else {
                    self.bind_subagent(agent_id);
                }
            }
            FeedEvent::TeammateIdle { agent_id } => {
                self.end_task(agent_id, ToolStatus::Done);
            }
            FeedEvent::SubagentCall {
                agent_id,
                tool_use_id,
                tool_name,
                tool_input,
            } => {
                let call = SubagentCall {
                    agent_id: agent_id.clone(),
                    tool: tool_name.clone(),
                };
                self.subagent_calls.insert(tool_use_id.clone(), call);
                self.count_subagent_call(agent_id, tool_name, tool_input);
            }
            FeedEvent::ToolDone {
                tool_use_id,
                answers,
                spawned,
            } => {
                let own_call = self.open_calls.contains_key(tool_use_id);
                self.complete_call(tool_use_id, answers.as_ref(), spawned);
                if own_call {
                    self.deliver_once_calls_are_over();
                }
            }
            FeedEvent::TaskNotice(notice) => {
                self.push_task_end(notice);
                self.begin_turn();
            }
            FeedEvent::MonitorEvent { event } => {
                let line = event.lines().next().unwrap_or_default().trim();
                self.push(Entry::MonitorEvent(line.to_owned()));
                self.begin_turn();
            }
            FeedEvent::ToolFailed {
                tool_use_id,
                interrupted,
            } => {
                let outcome = if *interrupted {
                    ToolStatus::Interrupted
                } else {
                    ToolStatus::Error
                };
                let own_call = self.open_calls.contains_key(tool_use_id);
                self.close_call(tool_use_id, outcome);
                if own_call {
                    self.deliver_once_calls_are_over();
                }
            }
            FeedEvent::ToolDeclined { tool_use_id } => {
                self.close_call(tool_use_id, ToolStatus::Declined);
            }
            FeedEvent::TurnStarted => {
                self.resume_turn();
                self.turn_end = None;
            }
            FeedEvent::Stop => {
                self.close_open_calls();
                self.end_turn(TurnEnd::Completed);
            }
            FeedEvent::TurnFailed { error } => {
                self.close_open_calls();
                self.end_turn(TurnEnd::Failed(error.clone()));
            }
            FeedEvent::TurnInterrupted => {
                let open: Vec<String> = self.open_calls.keys().cloned().collect();
                for id in open {
                    self.close_call(&id, ToolStatus::Interrupted);
                }
                self.end_turn(TurnEnd::Interrupted);
            }
            FeedEvent::SessionEnd { .. } => {
                self.close_open_calls();
                self.turn_since = None;
                self.end_background_work();
                self.withdraw_queued();
            }
            FeedEvent::Compacted => {
                self.push(Entry::Compacted);
            }
            FeedEvent::Choices { options } => {
                self.push(Entry::Choices(options.clone()));
            }
            FeedEvent::ShellCommand { command } => self.run_shell_command(command),
            FeedEvent::EarlierInTerminal => self.push_earlier_in_terminal(),
            FeedEvent::MessageRefused { text, images } => {
                if let Some(entry) = user_message(text, images) {
                    self.push(entry);
                }
                self.turn_end = None;
            }
            FeedEvent::CommandFailed { said } => {
                self.push(Entry::CommandFailed(said.clone()));
            }
            FeedEvent::SessionStart { source } => {
                if source == RESUMED {
                    self.end_background_work();
                }
                self.withdraw_queued();
            }
            FeedEvent::PermissionRequest { .. }
            | FeedEvent::Notification { .. }
            | FeedEvent::Suggestion { .. }
            | FeedEvent::UsageLimits { .. }
            | FeedEvent::Compacting => {}
        }
        self.forget_finished_once_nothing_runs();
    }

    fn begin_turn(&mut self) {
        self.turn_since = Some(SystemTime::now());
        self.turn_end = None;
    }

    fn end_turn(&mut self, end: TurnEnd) {
        self.turn_since = None;
        self.turn_end = Some(end);
    }

    /// Claude Code runs a shell command at once at rest; typed while it works, the
    /// command waits in its queue for the turn's end.
    fn run_shell_command(&mut self, command: &str) {
        let entry = Entry::Shell(command.to_owned());
        if self.turn_since.is_none() {
            self.push(entry);
            return;
        }
        self.queued.push(entry);
        self.revision += 1;
    }

    fn queue(&mut self, prompt: &str, images: &[PathBuf]) {
        if let Some(message) = user_message(prompt, images) {
            self.queued.push(message);
            self.revision += 1;
        }
    }

    /// A turn Claude Code opens with no prompt runs the queued ones; one opened by
    /// a prompt of its own means they were taken back in the terminal.
    fn open_turn(&mut self, event: &FeedEvent) {
        match event {
            _ if event.is_prompt() => {
                self.withdraw_queued();
            }
            FeedEvent::SessionStart { .. }
            | FeedEvent::SessionEnd { .. }
            | FeedEvent::PermissionRequest { .. }
            | FeedEvent::Notification { .. }
            | FeedEvent::Suggestion { .. }
            | FeedEvent::UsageLimits { .. } => {}
            _ if !self.queued.is_empty() => {
                self.close_open_calls();
                self.deliver_queued();
                self.begin_turn();
            }
            _ => {}
        }
    }

    /// Claude Code hands the queued prompts over with its calls' results; a shell
    /// command waits for the turn's end.
    fn deliver_once_calls_are_over(&mut self) {
        if !self.open_calls.is_empty() {
            return;
        }
        let (shell_commands, prompts): (Vec<Entry>, Vec<Entry>) = std::mem::take(&mut self.queued)
            .into_iter()
            .partition(|message| matches!(message, Entry::Shell(_)));
        self.queued = shell_commands;
        for message in prompts {
            self.push(message);
        }
    }

    fn deliver_queued(&mut self) {
        for message in std::mem::take(&mut self.queued) {
            self.push(message);
        }
    }

    fn push(&mut self, entry: Entry) -> usize {
        self.revision += 1;
        self.entries.push(entry);
        self.changed_at.push(self.revision);
        self.entries.len() - 1
    }

    /// Entries from `at` move down one, and count as changed.
    fn insert(&mut self, at: usize, entry: Entry) -> usize {
        self.revision += 1;
        self.entries.insert(at, entry);
        self.changed_at.insert(at, self.revision);
        for index in &mut self.changed_at[at..] {
            *index = self.revision;
        }
        let moved = |index: &mut usize| {
            if *index >= at {
                *index += 1;
            }
        };
        self.open_calls.values_mut().for_each(moved);
        self.agents.values_mut().for_each(moved);
        self.task_rows.values_mut().for_each(moved);
        self.messages
            .values_mut()
            .for_each(|(index, _)| moved(index));
        at
    }

    /// Claude's text and the calls of the same response: their hooks fire before
    /// it shows, and no later response starts while they run.
    fn new_message_slot(&self) -> usize {
        let running = self
            .entries
            .iter()
            .rev()
            .take_while(|entry| entry.status() == Some(ToolStatus::Pending))
            .count();
        self.entries.len() - running
    }

    fn touch(&mut self, index: usize) {
        self.revision += 1;
        self.changed_at[index] = self.revision;
    }

    fn call_name(&self, index: usize) -> Option<&str> {
        match &self.entries[index] {
            Entry::Tool(call) => Some(call.name.as_str()),
            Entry::Questions { .. } => Some("AskUserQuestion"),
            Entry::Plan { .. } => Some("ExitPlanMode"),
            _ => None,
        }
    }

    fn add_text(&mut self, message_id: &str, index: u64, delta: &str) {
        let entry = match self.messages.get(message_id) {
            Some((entry, _)) => *entry,
            None => self.insert(self.new_message_slot(), Entry::Assistant(String::new())),
        };
        let (_, pieces) = self
            .messages
            .entry(message_id.to_owned())
            .or_insert_with(|| (entry, BTreeMap::new()));
        pieces.insert(index, delta.to_owned());
        let text: String = pieces.values().map(String::as_str).collect();
        self.entries[entry] = Entry::Assistant(text);
        self.touch(entry);
    }

    /// A message's whole text replaces the pieces it streamed in.
    fn set_text(&mut self, message_id: &str, text: &str) {
        let entry = match self.messages.get(message_id) {
            Some((entry, _)) => *entry,
            None => self.insert(self.new_message_slot(), Entry::Assistant(String::new())),
        };
        let pieces = BTreeMap::from([(0, text.to_owned())]);
        self.messages.insert(message_id.to_owned(), (entry, pieces));
        self.entries[entry] = Entry::Assistant(text.to_owned());
        self.touch(entry);
    }

    /// The row of a call of tool `name` with `input`, not in the feed yet.
    pub fn call_of(&self, name: &str, input: &Value) -> ToolCall {
        ToolCall {
            name: name.to_owned(),
            subject: self.subject(name, input),
            detail: (name == "Bash")
                .then(|| str_field(input, "command").map(str::to_owned))
                .flatten(),
            lines: None,
            status: ToolStatus::Pending,
            image: None,
            subagent: None,
            background: None,
        }
    }

    fn open_call(&mut self, id: &str, (name, input): (&str, &Value), lines: Option<LineCount>) {
        if HIDDEN_TOOLS.contains(&name) || writes_plan_file(name, input) {
            return;
        }
        let entry = match name {
            "AskUserQuestion" => Entry::Questions {
                questions: questions(input),
                status: ToolStatus::Pending,
            },
            "ExitPlanMode" => Entry::Plan {
                markdown: str_field(input, "plan").unwrap_or_default().to_owned(),
                status: ToolStatus::Pending,
            },
            _ => Entry::Tool(ToolCall {
                lines,
                ..self.call_of(name, input)
            }),
        };
        let index = self.push(entry);
        self.open_calls.insert(id.to_owned(), index);
        if let (TASK_STOP, Some(task)) = (name, str_field(input, "task_id")) {
            self.stopping.insert(id.to_owned(), task.to_owned());
        }
    }

    fn complete_call(&mut self, id: &str, answers: Option<&Map<String, Value>>, spawned: &Spawned) {
        let Some(&index) = self.open_calls.get(id) else {
            self.subagent_calls.remove(id);
            return;
        };
        match &mut self.entries[index] {
            Entry::Tool(call) => {
                call.image = read_image(call);
            }
            Entry::Questions { questions, .. } => record_answers(questions, answers),
            _ => {}
        }
        self.record_spawned(index, spawned);
        if let Some(task) = self.stopping.remove(id) {
            self.end_task(&task, ToolStatus::Interrupted);
        }
        self.close_call(id, ToolStatus::Done);
    }

    fn close_call(&mut self, id: &str, outcome: ToolStatus) {
        self.stopping.remove(id);
        let Some(index) = self.open_calls.remove(id) else {
            self.subagent_calls.remove(id);
            return;
        };
        if !self.entries[index].close(outcome) {
            return;
        }
        if let Entry::Tool(call) = &mut self.entries[index] {
            forget_latest_unless_in_background(call);
        }
        self.touch(index);
    }

    /// The subagent starts under the oldest pending `Agent` call that has none yet.
    fn bind_subagent(&mut self, agent_id: &str) {
        let unbound = self
            .open_calls
            .values()
            .copied()
            .filter(|&index| {
                matches!(&self.entries[index], Entry::Tool(call)
                    if is_agent(&call.name) && call.subagent.is_none())
            })
            .min();
        if let Some(index) = unbound {
            self.set_subagent(agent_id, index);
        }
    }

    fn set_subagent(&mut self, agent_id: &str, index: usize) {
        if let Entry::Tool(call) = &mut self.entries[index] {
            call.subagent.get_or_insert_with(Subagent::default);
        }
        self.agents.insert(agent_id.to_owned(), index);
    }

    fn count_subagent_call(&mut self, agent_id: &str, tool_name: &str, tool_input: &Value) {
        let Some(&index) = self.agents.get(agent_id) else {
            return;
        };
        let latest = match self.subject(tool_name, tool_input) {
            Some(subject) => format!("{} {}", shown_tool_name(tool_name), subject.text()),
            None => shown_tool_name(tool_name),
        };
        let Entry::Tool(call) = &mut self.entries[index] else {
            return;
        };
        let runs = call.is_at_work();
        let Some(subagent) = &mut call.subagent else {
            return;
        };
        subagent.calls += 1;
        subagent.latest = runs.then_some(latest);
        self.touch(index);
    }

    fn record_spawned(&mut self, index: usize, spawned: &Spawned) {
        if let Some(agent_id) = &spawned.agent_id {
            self.set_subagent(agent_id, index);
        }
        let Entry::Tool(call) = &mut self.entries[index] else {
            return;
        };
        if let (Some(subagent), Some(calls)) = (&mut call.subagent, spawned.agent_calls) {
            subagent.calls = calls;
        }
        if let Some(task) = &spawned.background_task {
            call.background = Some(BackgroundRun {
                opened_at: SystemTime::now(),
                running: true,
            });
            self.task_rows.insert(task.clone(), index);
        }
    }

    /// Claude Code notified a task's end; an agent notifies each time it stops.
    fn push_task_end(&mut self, notice: &TaskNotice) {
        let mut end = TaskEnd {
            subject: None,
            status: notice.status.clone(),
        };
        let subjects: Vec<Option<Subject>> = notice
            .task_ids()
            .map(|task| self.end_task(task, end.outcome()))
            .collect();
        end.subject = match subjects.as_slice() {
            [Some(subject)] => Some(subject.clone()),
            _ => Some(Subject::Prose(notice.summary.clone())),
        };
        self.push(Entry::Background(end));
    }

    /// The subject of the row that started the task, `None` when no row did.
    fn end_task(&mut self, task: &str, outcome: ToolStatus) -> Option<Subject> {
        if let Some(at) = self.other_tasks.iter().position(|other| other.id == task) {
            let other = self.other_tasks.remove(at);
            self.record_finished(other, outcome);
            self.revision += 1;
        }
        let index = *self.task_rows.get(task)?;
        if let Some(live) = self.live_row_task(task, index) {
            self.end_background_run(index, outcome);
            self.record_finished(live, outcome);
        }
        self.row_subject(index).cloned()
    }

    fn record_finished(&mut self, task: LiveTask, outcome: ToolStatus) {
        self.finished.push(FinishedTask {
            task,
            ended_at: SystemTime::now(),
            has_failed: outcome == ToolStatus::Error,
        });
    }

    fn forget_finished_once_nothing_runs(&mut self) {
        if !self.finished.is_empty() && self.live_tasks().is_empty() {
            self.finished.clear();
        }
    }

    fn row_subject(&self, index: usize) -> Option<&Subject> {
        match &self.entries[index] {
            Entry::Tool(call) => call.subject.as_ref(),
            _ => None,
        }
    }

    /// What `task` does, as its row or the last `Stop` says.
    fn task_subject(&self, task: &str) -> Option<Subject> {
        let row = self.task_rows.get(task);
        row.and_then(|&index| self.row_subject(index).cloned())
            .or_else(|| {
                let other = self.other_tasks.iter().find(|other| other.id == task)?;
                Some(Subject::Prose(other.description.clone()))
            })
    }

    /// A subagent that was over runs again: Claude sent it another message.
    fn resume_background_run(&mut self, task: &str) {
        let row = self.task_rows.get(task).or_else(|| self.agents.get(task));
        let Some(&index) = row else {
            return;
        };
        self.task_rows.insert(task.to_owned(), index);
        let Entry::Tool(call) = &mut self.entries[index] else {
            return;
        };
        if call.runs_in_background() {
            return;
        }
        call.status = ToolStatus::Done;
        call.background = Some(BackgroundRun {
            opened_at: SystemTime::now(),
            running: true,
        });
        self.finished.retain(|finished| finished.task.id != task);
        self.touch(index);
    }

    fn end_background_run(&mut self, index: usize, outcome: ToolStatus) {
        let Entry::Tool(call) = &mut self.entries[index] else {
            return;
        };
        let Some(run) = call.background.as_mut().filter(|run| run.running) else {
            return;
        };
        run.running = false;
        call.status = outcome;
        if let Some(subagent) = &mut call.subagent {
            subagent.latest = None;
        }
        self.touch(index);
    }

    /// The process is gone, its tasks and scheduled prompts with it.
    fn end_background_work(&mut self) {
        let rows: Vec<usize> = self.task_rows.values().copied().collect();
        for index in rows {
            self.end_background_run(index, ToolStatus::Done);
        }
        if !self.other_tasks.is_empty() || !self.scheduled.is_empty() {
            self.other_tasks.clear();
            self.scheduled.clear();
            self.revision += 1;
        }
    }

    fn close_open_calls(&mut self) {
        let open: Vec<String> = self.open_calls.keys().cloned().collect();
        for id in open {
            self.close_call(&id, ToolStatus::NotRun);
        }
    }

    fn subject(&self, tool: &str, input: &Value) -> Option<Subject> {
        let field = |key: &str| str_field(input, key).map(str::to_owned);
        match tool {
            "Bash" | "Monitor" => field("description")
                .map(Subject::Prose)
                .or_else(|| field("command").map(|command| Subject::Code(first_line(&command)))),
            "Read" | "Edit" | "Write" => field("file_path").map(|path| self.file_subject(path)),
            "NotebookEdit" => field("notebook_path").map(|path| self.file_subject(path)),
            "Grep" | "Glob" => field("pattern").map(Subject::Code),
            "WebFetch" => field("url").map(Subject::Code),
            "WebSearch" => field("query").map(Subject::Prose),
            tool if is_agent(tool) => field("description").map(Subject::Prose),
            TASK_STOP => {
                field("task_id").map(|task| self.task_subject(&task).unwrap_or(Subject::Code(task)))
            }
            // serde_json keeps object keys sorted: `args` would come first.
            "Skill" => field("skill").map(Subject::Code),
            _ => input
                .as_object()
                .and_then(|fields| fields.values().find_map(Value::as_str))
                .map(|text| Subject::Prose(text.to_owned())),
        }
    }

    fn file_subject(&self, path: String) -> Subject {
        let path = PathBuf::from(path);
        let shown = match path.strip_prefix(&self.cwd) {
            Ok(inside) => inside.display().to_string(),
            Err(_) => shortened_path(&path, &self.home),
        };
        Subject::File { path, shown }
    }
}

/// The user's message for `prompt`; `None` when it holds nothing. `[Image #n]`
/// tags stand for the images helm pasted, in order; past them, for images pasted
/// on the Mac without a path.
fn user_message(prompt: &str, pasted_files: &[PathBuf]) -> Option<Entry> {
    let mut files = pasted_files.iter();
    let images: Vec<Image> = (0..prompt.matches(IMAGE_TAG.0).count())
        .map(|_| {
            files
                .next()
                .map_or(Image::Pasted, |path| Image::File(path.clone()))
        })
        .collect();
    let text = without_spans(&without_paste_tags(prompt), IMAGE_TAG)
        .trim()
        .to_owned();
    (!text.is_empty() || !images.is_empty()).then_some(Entry::User { text, images })
}

fn is_agent(tool: &str) -> bool {
    AGENT_TOOLS.contains(&tool)
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn read_image(call: &ToolCall) -> Option<Image> {
    match &call.subject {
        Some(Subject::File { path, .. }) if call.name == "Read" && is_image(path) => {
            Some(Image::File(path.clone()))
        }
        _ => None,
    }
}

/// A subagent's last call stays on its row only while the agent runs on, in background.
fn forget_latest_unless_in_background(call: &mut ToolCall) {
    if call.runs_in_background() {
        return;
    }
    if let Some(subagent) = &mut call.subagent {
        subagent.latest = None;
    }
}

/// A multiSelect's labels arrive joined by `", "`, a free answer as typed.
fn record_answers(questions: &mut [Question], answers: Option<&Map<String, Value>>) {
    let Some(answers) = answers else {
        return;
    };
    for question in questions {
        question.answer = answers
            .get(&question.text)
            .and_then(Value::as_str)
            .map(str::to_owned);
    }
}

fn questions(input: &Value) -> Vec<Question> {
    asked_questions(input)
        .into_iter()
        .map(|asked| Question {
            header: asked.header,
            text: asked.text,
            options: asked
                .options
                .into_iter()
                .map(|choice| choice.label)
                .filter(|label| !label.is_empty())
                .collect(),
            multi_select: asked.multi_select,
            answer: None,
        })
        .collect()
}

/// Plan mode drafts its plan into `<config>/plans/*.md`: the Plan entry shows it.
fn writes_plan_file(tool: &str, input: &Value) -> bool {
    if !matches!(tool, "Write" | "Edit") {
        return false;
    }
    let Some(path) = str_field(input, "file_path").map(Path::new) else {
        return false;
    };
    path.parent().is_some_and(|dir| dir.ends_with("plans"))
        && path
            .components()
            .any(|part| part.as_os_str().to_string_lossy().starts_with(".claude"))
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().to_owned()
}
