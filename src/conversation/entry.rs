//! What a conversation shows (specs/conversation.md §4.1): messages, tool calls and
//! their outcome, questions, plans, dividers.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::conversation::shell::typed_command;

/// A path outside the cwd longer than this shows as `…/<last two>`.
const LONG_PATH: usize = 32;

/// The `status` of a task notification whose task ran to its end.
const COMPLETED: &str = "completed";
/// That of a task stopped before its end, by the agent or with its process.
const STOPPED: &str = "stopped";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStatus {
    Pending,
    Done,
    Error,
    /// Denied from the phone.
    Declined,
    /// Stopped while it ran.
    Interrupted,
    /// The turn moved on without its result: declined or interrupted in the
    /// terminal — no hook tells which.
    NotRun,
}

impl ToolStatus {
    /// The tag a row carries when its call never ran to the end.
    pub fn tag(self) -> Option<&'static str> {
        match self {
            ToolStatus::Declined => Some("declined"),
            ToolStatus::Interrupted => Some("interrupted"),
            ToolStatus::NotRun => Some("not run"),
            ToolStatus::Pending | ToolStatus::Done | ToolStatus::Error => None,
        }
    }

    /// The footer of a Questions card.
    pub fn questions_footer(self) -> &'static str {
        match self {
            ToolStatus::Pending => "Waiting for your answer",
            ToolStatus::Done => "Answered",
            ToolStatus::Error
            | ToolStatus::Declined
            | ToolStatus::Interrupted
            | ToolStatus::NotRun => "Skipped",
        }
    }

    /// The footer of a Plan card.
    pub fn plan_footer(self) -> &'static str {
        match self {
            ToolStatus::Pending => "Waiting for your approval",
            ToolStatus::Done => "Approved",
            ToolStatus::Error
            | ToolStatus::Declined
            | ToolStatus::Interrupted
            | ToolStatus::NotRun => "Rejected",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Image {
    File(PathBuf),
    /// Pasted on the Mac without a path: no hook carries its bytes.
    Pasted,
}

/// What a tool call works on, as its row names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    Prose(String),
    Code(String),
    /// `shown` is relative to the session's cwd, else `~/…`, else shortened.
    File {
        path: PathBuf,
        shown: String,
    },
}

impl Subject {
    pub fn text(&self) -> &str {
        match self {
            Subject::Prose(text) | Subject::Code(text) => text,
            Subject::File { shown, .. } => shown,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Subagent {
    pub calls: u64,
    /// Its latest call, while it runs.
    pub latest: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackgroundRun {
    pub opened_at: SystemTime,
    pub running: bool,
}

/// The lines an edit adds and removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineCount {
    pub added: usize,
    pub removed: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub name: String,
    pub subject: Option<Subject>,
    /// The command of a `Bash` call.
    pub detail: Option<String>,
    /// What an edit changed, when its input tells.
    pub lines: Option<LineCount>,
    pub status: ToolStatus,
    /// The image a `Read` returned, served from the file read.
    pub image: Option<Image>,
    pub subagent: Option<Subagent>,
    pub background: Option<BackgroundRun>,
}

impl ToolCall {
    pub fn runs_in_background(&self) -> bool {
        self.background.is_some_and(|run| run.running)
    }

    /// Its row tells what goes on now: the call runs, or its subagent does.
    pub fn is_at_work(&self) -> bool {
        self.status == ToolStatus::Pending || (self.subagent.is_some() && self.runs_in_background())
    }

    /// What the call does to its subject, as a sentence opens: *Edited*, *Reading*;
    /// `None` when the subject is a command's description, a sentence of its own.
    pub fn verb(&self) -> Option<String> {
        if self.is_described_command() {
            return None;
        }
        let Some(verb) = Verb::of(&self.name) else {
            return Some(shown_tool_name(&self.name));
        };
        let form = match self.status {
            ToolStatus::Pending => verb.ongoing,
            ToolStatus::Done | ToolStatus::Error => verb.past,
            ToolStatus::Declined | ToolStatus::Interrupted | ToolStatus::NotRun => verb.base,
        };
        Some(form.to_owned())
    }

    /// The call put as the question its permission asks: *Edit notes.md?*
    pub fn permission_title(&self) -> String {
        let asked = self.subject.as_ref().and_then(|subject| match subject {
            Subject::Prose(text) if self.name == BASH => {
                Some(text.trim_end_matches(['.', '?']).to_owned())
            }
            Subject::File { shown, .. } => {
                Verb::of(&self.name).map(|verb| format!("{} {shown}", verb.base))
            }
            _ => None,
        });
        match asked {
            Some(asked) => format!("{asked}?"),
            None => permission_title(&self.name),
        }
    }

    fn is_described_command(&self) -> bool {
        self.name == BASH && matches!(self.subject, Some(Subject::Prose(_)))
    }
}

/// The question a tool's permission asks when only its name is known.
pub fn permission_title(tool_name: &str) -> String {
    format!("Allow {}?", shown_tool_name(tool_name))
}

const BASH: &str = "Bash";
/// Claude Code's tool that ends a background task.
pub const TASK_STOP: &str = "TaskStop";

struct Verb {
    base: &'static str,
    ongoing: &'static str,
    past: &'static str,
}

impl Verb {
    fn of(tool: &str) -> Option<Self> {
        let (base, ongoing, past) = match tool {
            "Read" => ("Read", "Reading", "Read"),
            "Edit" | "MultiEdit" | "NotebookEdit" => ("Edit", "Editing", "Edited"),
            "Write" => ("Write", "Writing", "Wrote"),
            BASH => ("Run", "Running", "Ran"),
            "Grep" => ("Search", "Searching", "Searched"),
            "Glob" => ("Find", "Finding", "Found"),
            "WebFetch" => ("Fetch", "Fetching", "Fetched"),
            "WebSearch" => (
                "Search the web for",
                "Searching the web for",
                "Searched the web for",
            ),
            "Skill" => ("Use", "Using", "Used"),
            TASK_STOP => ("Stop", "Stopping", "Stopped"),
            _ => return None,
        };
        Some(Self {
            base,
            ongoing,
            past,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskEnd {
    pub subject: Option<Subject>,
    pub status: String,
}

impl TaskEnd {
    pub fn outcome(&self) -> ToolStatus {
        match self.status.as_str() {
            COMPLETED => ToolStatus::Done,
            STOPPED => ToolStatus::Interrupted,
            _ => ToolStatus::Error,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub header: String,
    pub text: String,
    pub options: Vec<String>,
    pub multi_select: bool,
    pub answer: Option<String>,
}

impl Question {
    /// `option` is the answer, or one of a multiSelect's.
    pub fn is_chosen(&self, option: &str) -> bool {
        let answer = self.answer.as_deref().unwrap_or_default();
        answer == option || answer.split(", ").any(|part| part == option)
    }

    /// An answer typed rather than picked among the options.
    pub fn free_answer(&self) -> Option<&str> {
        let answer = self.answer.as_deref().filter(|answer| !answer.is_empty())?;
        let picked = self.options.iter().any(|option| self.is_chosen(option));
        (!picked).then_some(answer)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    User {
        text: String,
        images: Vec<Image>,
    },
    Assistant(String),
    /// A command the user ran in Claude Code's shell mode (`!`).
    Shell(String),
    Tool(ToolCall),
    /// An `AskUserQuestion`; declined reads as skipped.
    Questions {
        questions: Vec<Question>,
        status: ToolStatus,
    },
    /// An `ExitPlanMode`; done reads as approved, anything else closed as rejected.
    Plan {
        markdown: String,
        status: ToolStatus,
    },
    Background(TaskEnd),
    /// The first line of what a monitor reported.
    MonitorEvent(String),
    Compacted,
    /// A resumed session whose earlier messages helm never saw.
    EarlierInTerminal,
    /// The options an agent's question offers: each one sent as the next message.
    Choices(Vec<String>),
    /// What the agent refused to do and why, as the chat says it.
    CommandFailed(String),
}

impl Entry {
    /// What the user typed: a message's text, a shell command with its `!`; `None`
    /// for anything else and a message without text.
    pub fn prompt(&self) -> Option<Cow<'_, str>> {
        match self {
            Entry::User { text, .. } if !text.is_empty() => Some(Cow::Borrowed(text)),
            Entry::Shell(command) => Some(Cow::Owned(typed_command(command))),
            _ => None,
        }
    }

    /// The images a message carries; none for any other entry.
    pub fn images(&self) -> &[Image] {
        match self {
            Entry::User { images, .. } => images,
            _ => &[],
        }
    }

    /// The outcome of a tool call, `None` for an entry that is not one.
    pub fn status(&self) -> Option<ToolStatus> {
        match self {
            Entry::Tool(call) => Some(call.status),
            Entry::Questions { status, .. } | Entry::Plan { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// Closes a pending call; `false` for anything else.
    pub fn close(&mut self, outcome: ToolStatus) -> bool {
        let status = match self {
            Entry::Tool(ToolCall { status, .. })
            | Entry::Questions { status, .. }
            | Entry::Plan { status, .. } => status,
            _ => return false,
        };
        if *status != ToolStatus::Pending {
            return false;
        }
        *status = outcome;
        true
    }
}

/// `mcp__<server>__<tool>` reads `<server> · <tool>`.
pub fn shown_tool_name(name: &str) -> String {
    match name
        .strip_prefix("mcp__")
        .and_then(|rest| rest.split_once("__"))
    {
        Some((server, tool)) => format!("{server} · {tool}"),
        None => name.to_owned(),
    }
}

/// A path as shown outside the session's cwd: from `~/` under `home`, and
/// `…/<last two>` when long.
pub fn shortened_path(path: &Path, home: &Path) -> String {
    let shown = match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    };
    let parts: Vec<&str> = shown.split('/').collect();
    if shown.chars().count() <= LONG_PATH || parts.len() <= 3 {
        return shown;
    }
    format!("…/{}", parts[parts.len() - 2..].join("/"))
}
