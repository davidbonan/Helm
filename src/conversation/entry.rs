//! What a conversation shows (specs/conversation.md §4.1): messages, tool calls and
//! their outcome, questions, plans, dividers.

use std::path::{Path, PathBuf};

/// A path outside the cwd longer than this shows as `…/<last two>`.
const LONG_PATH: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStatus {
    Pending,
    Done,
    Error,
    /// Denied from the phone.
    Declined,
    /// Stopped by the user while it ran.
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub name: String,
    pub subject: Option<Subject>,
    /// The command of a `Bash` call.
    pub detail: Option<String>,
    pub status: ToolStatus,
    /// The image a `Read` returned, served from the file read.
    pub image: Option<Image>,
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
    Compacted,
    /// A resumed session whose earlier messages helm never saw.
    EarlierInTerminal,
}

impl Entry {
    /// What the user typed, `None` for anything but a message with text.
    pub fn prompt(&self) -> Option<&str> {
        match self {
            Entry::User { text, .. } if !text.is_empty() => Some(text),
            _ => None,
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
