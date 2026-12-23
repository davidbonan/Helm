//! The WebSocket messages (specs/remote.md §6), one JSON object per text frame.

use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use egui::Color32;
use serde::{Deserialize, Serialize};

use crate::agent_watch::claude_status::SessionStatus;
use crate::agent_watch::usage_limit::UsageLimit;
use crate::agent_watch::{recap, AgentBadge};
use crate::conversation::agent::{Agent, NoChat};
use crate::conversation::background::{actions_label, BackgroundWork};
use crate::conversation::capabilities::Capabilities;
use crate::conversation::commands::{
    effort_command, model_command, SlashCommand, EFFORT_CHOICES, MODEL_CHOICES,
};
use crate::conversation::entry::Entry;
use crate::conversation::render::{button_style, RenderedEntry};
use crate::conversation::resume::{resume_command, PastSession};
use crate::conversation::wait::{Button, Offered, Wait, WaitKind};
use crate::files::Listing;
use crate::remote::launch::LaunchTargets;
use crate::remote::links::{Tapped, TappedLink};
use crate::remote::registry::{ExposedAgent, ExposedPane, PhoneProject};
use crate::terminal::keys::{key_bytes, Key, Mods};
use crate::terminal::palette::TermPalette;
use crate::terminal::screen::{HistoryPage, Run, Screen, ScreenLine};
use crate::theme::{project_lane, Palette, LANE_COUNT};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentRow {
    pub id: u64,
    pub project: String,
    /// Index of the project's hue among the theme's `lane-N` tokens.
    pub lane: usize,
    pub branch: Option<String>,
    pub tab: String,
    pub recap: String,
    pub badge: &'static str,
    pub additions: usize,
    pub deletions: usize,
}

impl AgentRow {
    pub fn of(exposed: &ExposedAgent) -> Self {
        Self {
            id: exposed.pane.uid.get(),
            project: exposed.pane.project.clone(),
            lane: project_lane(&exposed.pane.project),
            branch: exposed.pane.branch.clone(),
            tab: exposed.pane.tab.clone(),
            recap: recap(
                exposed.pane.handle.osc_title().as_deref(),
                exposed.reading.agent.unwrap_or("agent"),
            ),
            badge: match exposed.reading.badge {
                AgentBadge::Working => "working",
                AgentBadge::Done => "done",
                AgentBadge::Idle | AgentBadge::None => "idle",
            },
            additions: exposed.pane.line_stats.0,
            deletions: exposed.pane.line_stats.1,
        }
    }
}

/// The id the page names a path by: stable across the UI's republishes, no path on the wire.
pub fn path_id(path: &Path) -> u64 {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    // The page's JS reads JSON numbers exactly only below 2^53.
    hasher.finish() >> 11
}

/// A workspace project as the phone shows or hides it: no path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectRow {
    pub id: u64,
    pub name: String,
    pub hidden: bool,
}

impl ProjectRow {
    pub fn of(project: &PhoneProject) -> Self {
        Self {
            id: path_id(&project.root),
            name: project.name.clone(),
            hidden: project.hidden,
        }
    }
}

/// A workspace entry as the phone picks it: no path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EntryChoice {
    pub id: u64,
    pub project: String,
    pub branch: Option<String>,
    pub worktree: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentChoice {
    pub id: usize,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Targets {
    pub entries: Vec<EntryChoice>,
    pub agents: Vec<AgentChoice>,
}

impl Targets {
    pub fn of(targets: &LaunchTargets) -> Self {
        Self {
            entries: targets
                .entries
                .iter()
                .map(|entry| EntryChoice {
                    id: entry.id,
                    project: entry.project.clone(),
                    branch: entry.branch.clone(),
                    worktree: entry.worktree,
                })
                .collect(),
            agents: targets
                .agents
                .iter()
                .enumerate()
                .map(|(id, agent)| AgentChoice {
                    id,
                    name: agent.name.clone(),
                })
                .collect(),
        }
    }
}

/// The project hues (`AgentRow::lane`), one token per `Palette::lane_colors` entry.
const LANE_TOKENS: [&str; LANE_COUNT] = [
    "lane-0", "lane-1", "lane-2", "lane-3", "lane-4", "lane-5", "lane-6", "lane-7",
];

/// helm's chrome colors under the page's token names (app.css `:root`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PageTheme {
    pub dark: bool,
    pub tokens: BTreeMap<&'static str, String>,
}

impl PageTheme {
    pub fn of(palette: &Palette) -> Self {
        let tokens = [
            ("accent", palette.accent),
            ("sidebar", palette.bg_sidebar),
            ("canvas", palette.bg_canvas),
            ("surface", palette.bg_surface),
            ("surface-hover", palette.bg_surface_hover),
            ("border", palette.border_subtle),
            ("border-input", palette.border_input),
            ("text", palette.text_primary),
            ("text-secondary", palette.text_secondary),
            ("muted", palette.text_muted),
            ("added", palette.git_added),
            ("modified", palette.git_modified),
            ("deleted", palette.git_deleted),
            ("renamed", palette.git_renamed),
            ("conflict", palette.git_conflict),
            ("ai", palette.accent_ai),
        ];
        let lanes = LANE_TOKENS.into_iter().zip(palette.lane_colors);
        Self {
            dark: palette.dark,
            tokens: tokens
                .into_iter()
                .chain(lanes)
                .map(|(name, color)| (name, hex(color)))
                .collect(),
        }
    }

    /// Declarations for the page's `<html style>`: its first paint already wears helm's theme.
    pub fn css(&self) -> String {
        self.tokens
            .iter()
            .map(|(name, color)| format!("--{name}:{color};"))
            .collect()
    }
}

fn hex(color: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WireRun {
    pub t: String,
    pub fg: String,
    pub bg: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
}

impl WireRun {
    fn of(run: &Run) -> Self {
        Self {
            t: run.text.clone(),
            fg: run.style.fg.to_hex(),
            bg: run.style.bg.to_hex(),
            bold: run.style.bold,
            italic: run.style.italic,
            underline: run.style.underline,
        }
    }
}

pub fn wire_lines(lines: &[ScreenLine]) -> Vec<Vec<WireRun>> {
    lines
        .iter()
        .map(|line| line.iter().map(WireRun::of).collect())
        .collect()
}

/// A conversation entry as the phone inserts it (specs/conversation.md §7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WireEntry {
    pub index: usize,
    pub kind: &'static str,
    pub html: String,
}

impl WireEntry {
    pub fn of(index: usize, entry: RenderedEntry) -> Self {
        Self {
            index,
            kind: entry.kind,
            html: entry.html,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WireCommand {
    pub name: String,
    pub description: String,
}

/// A choice of a status line's menu, a model or an effort: its label, the message
/// that sets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WireStatusChoice {
    pub label: &'static str,
    pub description: &'static str,
    pub command: String,
}

impl WireStatusChoice {
    fn models() -> Vec<Self> {
        MODEL_CHOICES
            .iter()
            .map(|model| Self {
                label: model.label,
                description: model.description,
                command: model_command(model.alias),
            })
            .collect()
    }

    fn efforts() -> Vec<Self> {
        EFFORT_CHOICES
            .iter()
            .map(|effort| Self {
                label: effort.level,
                description: effort.description,
                command: effort_command(effort.level),
            })
            .collect()
    }
}

/// A session `/resume` can pick: its title, `4m ago · main`, the message that resumes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WireSession {
    pub title: String,
    pub meta: String,
    pub command: String,
}

impl WireSession {
    fn of(session: &PastSession, now: SystemTime) -> Self {
        Self {
            title: session.title.clone(),
            meta: session.age_and_branch(now),
            command: resume_command(session),
        }
    }
}

impl WireCommand {
    pub fn of(command: &SlashCommand) -> Self {
        Self {
            name: command.name.clone(),
            description: command.description.clone(),
        }
    }
}

/// A Claude Code status line, labelled as the Mac labels it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WireStatus {
    model: Option<String>,
    effort: Option<String>,
    context_percent: Option<u64>,
    context_label: Option<String>,
    context_high: bool,
    account: Option<String>,
    limits: Vec<WireLimit>,
}

/// One of the account's rate-limit windows, labelled as the Mac labels it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WireLimit {
    label: String,
    reset: Option<String>,
    high: bool,
}

impl WireStatus {
    pub fn of(status: &SessionStatus) -> Self {
        Self {
            model: status.model.clone(),
            effort: status.effort.clone(),
            context_percent: status.context_percent(),
            context_label: status.context_label(),
            context_high: status.is_context_high(),
            account: status.account.clone(),
            limits: status.limits.iter().map(WireLimit::of).collect(),
        }
    }
}

impl WireLimit {
    fn of(limit: &UsageLimit) -> Self {
        Self {
            label: limit.label(),
            reset: limit.reset_label(SystemTime::now()),
            high: limit.is_high(),
        }
    }
}

/// A task still running in the session's background.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WireTask {
    label: String,
    description: String,
    /// An agent's calls so far, as the Mac labels them.
    actions: Option<String>,
    /// Milliseconds since the epoch: the phone counts from it.
    started: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WireScheduled {
    schedule: String,
    prompt: String,
}

/// The waiting sheet (specs/conversation.md §8): `request` is what `answer` names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WirePrompt {
    pub request: u64,
    /// `permission`, `questions`, `plan`, or `in_terminal` (no buttons).
    pub kind: &'static str,
    pub head_html: String,
    pub questions: Vec<WireQuestion>,
    pub buttons: Vec<WireButton>,
}

impl WirePrompt {
    pub fn of(wait: &Wait, head_html: String) -> Self {
        Self {
            request: wait.request,
            kind: match wait.kind() {
                WaitKind::Permission => "permission",
                WaitKind::Questions => "questions",
                WaitKind::Plan => "plan",
            },
            head_html,
            questions: wire_questions(wait),
            buttons: wait.buttons().iter().map(WireButton::of).collect(),
        }
    }

    /// A dialog helm cannot answer (an MCP elicitation): *Answer in terminal*.
    pub fn in_terminal() -> Self {
        Self {
            request: 0,
            kind: "in_terminal",
            head_html: String::new(),
            questions: Vec::new(),
            buttons: Vec::new(),
        }
    }
}

/// Plain text, laid out by the phone with `textContent`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WireQuestion {
    pub header: String,
    pub text: String,
    pub multi_select: bool,
    pub options: Vec<WireChoice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WireChoice {
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WireButton {
    pub button: Button,
    pub label: String,
    pub style: &'static str,
    /// The button asks for the user's text first.
    pub note: bool,
}

impl WireButton {
    fn of(offered: &Offered) -> Self {
        Self {
            button: offered.button,
            label: offered.label.clone(),
            style: button_style(offered.style),
            note: offered.note,
        }
    }
}

fn wire_questions(wait: &Wait) -> Vec<WireQuestion> {
    wait.questions()
        .into_iter()
        .map(|asked| WireQuestion {
            header: asked.header,
            text: asked.text,
            multi_select: asked.multi_select,
            options: asked
                .options
                .into_iter()
                .map(|choice| WireChoice {
                    label: choice.label,
                    description: choice.description,
                })
                .collect(),
        })
        .collect()
}

/// The session a pane's chat shows, as the phone is told of it.
pub struct ShownSession<'a> {
    pub agent: Agent,
    pub capabilities: Capabilities,
    pub reconnecting: bool,
    pub commands: &'a [SlashCommand],
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToPhone {
    /// The relay's answers to the LAN's HTTP routes (specs/relay.md §7).
    Files {
        req: u32,
        #[serde(flatten)]
        listing: Listing,
    },
    FileHead {
        req: u32,
        content_type: &'static str,
        size: u64,
    },
    FileEnd {
        req: u32,
    },
    Uploaded {
        req: u32,
        name: String,
    },
    /// The status the LAN route would have answered.
    Error {
        req: u32,
        status: u16,
    },
    /// The Mac's helm version: a page of another one reloads (specs/relay.md §6.3).
    Version {
        version: &'static str,
    },
    Theme(PageTheme),
    Agents {
        agents: Vec<AgentRow>,
    },
    Screen {
        id: u64,
        cols: usize,
        rows: usize,
        /// The palette's own ink and background: what a blank cell shows.
        fg: String,
        bg: String,
        lines: Vec<Vec<WireRun>>,
        cursor: Option<(usize, usize)>,
        writable: bool,
        app_scrolls: bool,
    },
    History {
        id: u64,
        first: i32,
        lines: Vec<Vec<WireRun>>,
    },
    Ended {
        id: u64,
    },
    Targets(Targets),
    Projects {
        projects: Vec<ProjectRow>,
    },
    Launched {
        id: u64,
    },
    /// The pane a `watch` or a `chat` shows: the agents list no longer names one
    /// whose agent exited.
    Pane {
        id: u64,
        project: String,
        branch: Option<String>,
        tab: String,
    },
    LaunchFailed {
        message: String,
    },
    /// What a tap hit: a worktree `path`, or a `grant` for a file elsewhere.
    Link {
        id: u64,
        name: String,
        line: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        dir: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        grant: Option<String>,
    },
    /// The Mac is still there: an idle agent list sends nothing else.
    Ping,
    /// `state` is `chat` or `terminal_only`, `reason` says why for the latter;
    /// `writable` while an agent is in the pane's foreground, as a `screen`'s;
    /// `agent` as the chat names it, `product` as its maker does, `not_running` what
    /// the chat says once it left.
    ChatMeta {
        id: u64,
        state: &'static str,
        reason: Option<&'static str>,
        writable: bool,
        agent: Option<&'static str>,
        product: Option<&'static str>,
        not_running: Option<String>,
        /// The agent's connection dropped: what the chat says meanwhile.
        reconnecting: Option<String>,
        commands: Vec<WireCommand>,
        models: Vec<WireStatusChoice>,
        efforts: Vec<WireStatusChoice>,
    },
    ChatEntries {
        id: u64,
        total: usize,
        entries: Vec<WireEntry>,
    },
    /// `/resume` alone: the sessions to pick from, newest first.
    Sessions {
        id: u64,
        sessions: Vec<WireSession>,
    },
    /// The phone's message runs a command only the TUI shows: the pane's terminal.
    ShowTerminal {
        id: u64,
    },
    /// A Claude session started in the watched pane: its chat is there to open.
    SessionStarted {
        id: u64,
    },
    /// A new session in the pane: the feed starts over.
    ChatReset {
        id: u64,
    },
    /// Claude works on a turn: the phone offers Stop and queues messages.
    ChatActivity {
        id: u64,
        working: bool,
    },
    ChatPrompt {
        id: u64,
        prompt: Option<WirePrompt>,
    },
    /// The prompt Claude Code suggests for the next turn, a tap to take.
    ChatSuggestion {
        id: u64,
        text: Option<String>,
    },
    /// What the session's status line shows, under the feed (conversation.md §15).
    ChatStatus {
        id: u64,
        status: Option<WireStatus>,
    },
    /// `waiting`: the line under the feed once the turn is over with tasks alive.
    ChatBackground {
        id: u64,
        headline: String,
        waiting: Option<String>,
        tasks: Vec<WireTask>,
        scheduled: Vec<WireScheduled>,
    },
    /// The messages typed while Claude works, until Claude Code takes them; an
    /// image's alone is empty.
    ChatQueued {
        id: u64,
        messages: Vec<String>,
    },
    ChooseFailed {
        id: u64,
        reason: String,
    },
    /// The grant a thumbnail outside the worktree loads its image by.
    ChatThumb {
        id: u64,
        link: usize,
        grant: String,
    },
}

impl ToPhone {
    pub fn chat_queued(id: u64, queued: &[Entry]) -> Self {
        let messages = queued
            .iter()
            .map(|message| message.prompt().unwrap_or_default().into_owned())
            .collect();
        ToPhone::ChatQueued { id, messages }
    }

    pub fn chat_background(id: u64, work: &BackgroundWork) -> Self {
        let tasks = work
            .tasks
            .iter()
            .map(|task| WireTask {
                label: task.label.clone(),
                description: task.description.clone(),
                actions: task.actions.filter(|&calls| calls > 0).map(actions_label),
                started: task
                    .opened_at
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map_or(0, |since| since.as_millis() as u64),
            })
            .collect();
        let scheduled = work
            .scheduled
            .iter()
            .map(|prompt| WireScheduled {
                schedule: prompt.schedule.clone(),
                prompt: prompt.first_line().to_owned(),
            })
            .collect();
        ToPhone::ChatBackground {
            id,
            headline: work.headline(),
            waiting: work.waiting_label(),
            tasks,
            scheduled,
        }
    }

    pub fn pane(pane: &ExposedPane) -> Self {
        Self::Pane {
            id: pane.uid.get(),
            project: pane.project.clone(),
            branch: pane.branch.clone(),
            tab: pane.tab.clone(),
        }
    }

    pub fn screen(id: u64, screen: &Screen, palette: &TermPalette, writable: bool) -> Self {
        Self::Screen {
            id,
            cols: screen.cols,
            rows: screen.lines.len(),
            fg: palette.foreground.to_hex(),
            bg: palette.background.to_hex(),
            lines: wire_lines(&screen.lines),
            cursor: screen.cursor,
            writable,
            app_scrolls: screen.app_scrolls,
        }
    }

    /// What a tapped path opens; a file outside the worktree by the token `grant` mints.
    pub fn link(id: u64, link: TappedLink, grant: impl FnOnce(PathBuf) -> String) -> Option<Self> {
        let (path, dir, grant, name) = match link.target {
            Tapped::InWorktree { path, dir } => {
                let name = path.rsplit('/').next().unwrap_or_default().to_owned();
                (Some(path), dir, None, name)
            }
            Tapped::Elsewhere(file) => {
                let name = file.file_name()?.to_string_lossy().into_owned();
                (None, false, Some(grant(file)), name)
            }
        };
        Some(Self::Link {
            id,
            name,
            line: link.line,
            path,
            dir,
            grant,
        })
    }

    /// The chat's session and its commands, or why the pane has none.
    pub fn chat_meta(id: u64, session: Result<ShownSession, NoChat>, writable: bool) -> Self {
        let (state, reason) = match &session {
            Ok(_) => ("chat", None),
            Err(no_chat) => ("terminal_only", Some(no_chat.reason())),
        };
        let session = session.ok();
        let agent = session.as_ref().map(|session| session.agent);
        let model_picker = session
            .as_ref()
            .is_some_and(|session| session.capabilities.model_picker);
        let reconnecting = session
            .as_ref()
            .filter(|session| session.reconnecting)
            .map(|session| session.agent.reconnecting());
        Self::ChatMeta {
            id,
            state,
            reason,
            writable,
            agent: agent.map(Agent::name),
            product: agent.map(Agent::product),
            not_running: agent.map(Agent::not_running),
            reconnecting,
            commands: session
                .map(|session| session.commands)
                .unwrap_or_default()
                .iter()
                .map(WireCommand::of)
                .collect(),
            models: model_picker
                .then(WireStatusChoice::models)
                .unwrap_or_default(),
            efforts: model_picker
                .then(WireStatusChoice::efforts)
                .unwrap_or_default(),
        }
    }

    pub fn sessions(id: u64, sessions: &[PastSession], now: SystemTime) -> Self {
        Self::Sessions {
            id,
            sessions: sessions
                .iter()
                .map(|session| WireSession::of(session, now))
                .collect(),
        }
    }

    pub fn history(id: u64, page: &HistoryPage) -> Self {
        Self::History {
            id,
            first: page.first,
            lines: wire_lines(&page.lines),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromPhone {
    Watch {
        id: u64,
        rows: u16,
        cols: u16,
    },
    Resize {
        id: u64,
        rows: u16,
        cols: u16,
    },
    Unwatch,
    Send {
        id: u64,
        text: String,
    },
    Key {
        id: u64,
        key: QuickKey,
    },
    History {
        id: u64,
        before: i32,
        count: usize,
    },
    OpenLink {
        id: u64,
        line: i32,
        col: usize,
    },
    Launch {
        entry: u64,
        agent: usize,
        rows: u16,
        cols: u16,
    },
    SetProjectHidden {
        project: u64,
        hidden: bool,
    },
    /// End the agent: its pane closes on the Mac, like `Cmd+W`.
    Close {
        id: u64,
    },
    /// The chat's Stop: the agent's turn ends, the way its own TUI ends it.
    Stop {
        id: u64,
    },
    /// `lines > 0` = upward, at the cell under the finger — the Mac wheel's encoding.
    Scroll {
        id: u64,
        lines: i32,
        line: usize,
        col: usize,
    },
    /// Follow the pane's conversation instead of its screen (specs/conversation.md §7).
    Chat {
        id: u64,
    },
    ChatHistory {
        id: u64,
        before: usize,
        count: usize,
    },
    /// Take the queued messages back out of Claude Code's queue: cancelled, or
    /// edited in the phone's composer.
    WithdrawQueued {
        id: u64,
    },
    /// The phone's answer to what Claude waits on (specs/conversation.md §5).
    Answer {
        id: u64,
        request: u64,
        button: Button,
        answers: Option<serde_json::Map<String, serde_json::Value>>,
        message: Option<String>,
    },
    /// A chat link outside the worktree: its `data-link` number.
    OpenChatLink {
        id: u64,
        link: usize,
    },
    /// A thumbnail outside the worktree came into view.
    ChatThumb {
        id: u64,
        link: usize,
    },
    /// The page's answer to a `ping` (specs/relay.md §7: liveness runs end to end).
    Pong,
    /// `GET /files` over the relay (specs/relay.md §7).
    Files {
        req: u32,
        pane: u64,
        #[serde(default)]
        path: String,
    },
    /// `GET /file` over the relay: a worktree `path` or a `grant`.
    File {
        req: u32,
        pane: u64,
        path: Option<String>,
        grant: Option<String>,
    },
    /// The bytes of file `req` the phone holds so far.
    FileAck {
        req: u32,
        received: u64,
    },
    /// The phone no longer wants file `req`, or gives up sending it.
    Cancel {
        req: u32,
    },
    /// `POST /upload` over the relay: binary chunks follow, then `upload_end`.
    Upload {
        req: u32,
        pane: u64,
        name: String,
        size: u64,
    },
    UploadEnd {
        req: u32,
    },
}

/// The phone's quick-key row (specs/remote.md §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickKey {
    Escape,
    Up,
    Down,
    Tab,
    Backtab,
    Backspace,
    CtrlC,
    Enter,
}

impl QuickKey {
    /// Encoded by the Mac keyboard's own table (`terminal::keys`).
    pub fn bytes(self) -> Vec<u8> {
        let chord = match self {
            Self::Escape => (Key::Escape, Mods::NONE),
            Self::Up => (Key::ArrowUp, Mods::NONE),
            Self::Down => (Key::ArrowDown, Mods::NONE),
            Self::Tab => (Key::Tab, Mods::NONE),
            Self::Backtab => (Key::Tab, Mods::SHIFT),
            Self::Backspace => (Key::Backspace, Mods::NONE),
            Self::CtrlC => (Key::Letter('C'), Mods::CTRL),
            Self::Enter => (Key::Enter, Mods::NONE),
        };
        key_bytes(chord.0, chord.1).expect("every quick key has an encoding")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_whose_agent_connection_dropped_tells_the_phone_what_to_say() {
        let session = ShownSession {
            agent: Agent::Codex,
            capabilities: Capabilities::CODEX,
            reconnecting: true,
            commands: &[],
        };

        let meta = serde_json::to_value(ToPhone::chat_meta(7, Ok(session), true)).unwrap();

        assert_eq!(meta["reconnecting"], "Reconnecting to Codex…");
    }

    #[test]
    fn a_path_id_survives_the_pages_json_numbers() {
        assert!(path_id(Path::new("/Users/dev/api")) < 1 << 53);
    }

    #[test]
    fn quick_keys_use_the_terminal_encoding() {
        assert_eq!(QuickKey::Backtab.bytes(), b"\x1b[Z");
        assert_eq!(QuickKey::CtrlC.bytes(), [0x03]);
        assert_eq!(QuickKey::Escape.bytes(), b"\x1b");
    }

    #[test]
    fn phone_messages_parse_from_their_json() {
        let key: FromPhone = serde_json::from_str(r#"{"type":"key","id":7,"key":"down"}"#).unwrap();
        let send: FromPhone =
            serde_json::from_str(r#"{"type":"send","id":7,"text":"go"}"#).unwrap();
        let watch: FromPhone =
            serde_json::from_str(r#"{"type":"watch","id":7,"rows":40,"cols":52}"#).unwrap();

        assert_eq!(
            key,
            FromPhone::Key {
                id: 7,
                key: QuickKey::Down
            }
        );
        assert_eq!(
            send,
            FromPhone::Send {
                id: 7,
                text: "go".to_owned()
            }
        );
        assert_eq!(
            watch,
            FromPhone::Watch {
                id: 7,
                rows: 40,
                cols: 52
            }
        );
    }
}
