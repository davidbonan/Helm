//! The agent state machine on its own thread (specs/remote.md §4): a hidden app
//! gets no frame, yet the badges must keep moving — the phone reads them precisely
//! when helm is out of sight. The UI hands over the live panes and the focused
//! ones, then reads the published readings; completions are reported from here,
//! since a backgrounded helm draws no frame to post them (specs/agents.md §5).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use alacritty_terminal::grid::Dimensions;
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};

use super::claude_session::{
    asks_before_exit, read_session, ClaudeProcess, Session, SessionReader, TurnStatus,
};
use super::claude_status::{account_label, SessionStatus};
use super::{newly_completed, probe, watched_agent, AgentBadge, PaneAgentState};
use crate::conversation::agent::{Agent, NoChat};
use crate::conversation::codex::client::{CodexPane, CodexPanes};
use crate::conversation::codex::launch::runs_thread_itself;
use crate::conversation::codex::report::{asks_the_user, PaneReports};
use crate::conversation::codex::rollout::is_rollout;
use crate::conversation::store::{ChatTurn, Conversations};
use crate::host::hosted::HostedPanes;
use crate::host::wire::HostedAgent;
use crate::terminal::activity::{now_ms, PaneActivity};
use crate::terminal::emu::{shows_cursor, tail_text, SharedTerm, TitleSlot};
use crate::terminal::pane::{Pane, PaneUid};
use crate::terminal::pty::PgidProbe;

/// Cadence of the state machine (specs/agents.md §2).
pub const TICK: Duration = Duration::from_secs(1);

/// What the watcher needs of a pane: shared handles only, so it never borrows
/// the `Pane` the UI thread owns.
pub struct WatchedPane {
    uid: PaneUid,
    activity: Arc<PaneActivity>,
    pgid_probe: Arc<PgidProbe>,
    reports: Arc<Mutex<PaneReports>>,
    title: TitleSlot,
    grid: SharedTerm,
    origin: PaneOrigin,
}

impl WatchedPane {
    pub fn of(pane: &Pane, origin: PaneOrigin) -> Self {
        Self {
            uid: pane.uid(),
            activity: pane.shared_activity(),
            pgid_probe: pane.shared_pgid_probe(),
            reports: pane.shared_reports(),
            title: pane.shared_title(),
            grid: Arc::clone(pane.grid()),
            origin,
        }
    }

    pub fn uid(&self) -> PaneUid {
        self.uid
    }

    /// The Codex running there waits on its terminal: its title says so, or a menu
    /// (`/new`, `/model`) took the cursor from its composer.
    fn codex_waits(&self) -> bool {
        self.codex_asks() || !shows_cursor(&self.grid.lock())
    }

    fn codex_asks(&self) -> bool {
        self.title.get().as_deref().is_some_and(asks_the_user)
    }

    /// The Claude Code running there, whose session file says `session`, waits on
    /// its terminal.
    fn claude_waits(&self, session: Option<&Session>) -> bool {
        session.is_some_and(|session| session.shows_dialog(SystemTime::now()))
            || asks_before_exit(&self.screen_text())
    }

    fn screen_text(&self) -> Vec<String> {
        let term = self.grid.lock();
        tail_text(&term, term.screen_lines())
    }
}

/// Where a pane runs, as its completion banner names it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PaneOrigin {
    pub repo: String,
    pub branch: Option<String>,
}

/// Something of an agent's the user did not see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    /// It finished a turn: its pane just rose into `Done`.
    Finished,
    /// It waits on the user: its pane just rose into `Waiting`.
    NeedsYou,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentAlert {
    pub kind: AlertKind,
    pub agent: &'static str,
    pub origin: PaneOrigin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneReading {
    /// Watchlist name of the agent in the foreground, `None` when absent.
    pub agent: Option<&'static str>,
    pub badge: AgentBadge,
    /// Claude Code's own word on its turn, when its session file gives it.
    pub turn: Option<TurnStatus>,
    /// When the agent's process started.
    pub agent_started: Option<SystemTime>,
}

impl PaneReading {
    /// The turn begun at `since` is over: an interrupt sends no hook. An idle older
    /// than the turn was read before it began; without Claude's word, a quiet
    /// terminal ends it.
    pub fn ends_turn(&self, since: SystemTime) -> bool {
        match self.turn {
            Some(TurnStatus::IdleSince(idle)) => idle >= since,
            Some(TurnStatus::Running) => false,
            None => self.badge != AgentBadge::Working,
        }
    }
}

/// The last tick's readings; `generation` moves only when a reading changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Readings {
    pub generation: u64,
    pub panes: HashMap<PaneUid, PaneReading>,
    /// Last prompt of each Claude Code pane, from its transcript (specs/agents.md §6).
    pub prompts: HashMap<PaneUid, String>,
    /// What each Claude Code pane's status line shows (specs/conversation.md §15).
    pub statuses: HashMap<PaneUid, SessionStatus>,
    /// Panes whose TUI shows a dialog the chat may know nothing of (Claude Code's
    /// `/model` warning, a menu of Codex's): the terminal answers it.
    pub dialogs: HashSet<PaneUid>,
    /// Each pane running Codex: its processes, the thread its TUI reports
    /// (conversation-agents.md §4.1).
    pub codex_panes: HashMap<PaneUid, CodexPane>,
}

/// An agent gets this long from its start to open its pane's chat before the pane
/// says why it has none: Codex and opencode open it within a second.
const CHAT_GRACE: Duration = Duration::from_secs(3);

impl Readings {
    /// Why pane `uid`'s agent offers no chat at `now`, `said` what its own
    /// connection told; nothing while the agent starts.
    pub fn no_chat(&self, uid: PaneUid, said: Option<NoChat>, now: SystemTime) -> Option<NoChat> {
        let reading = self.panes.get(&uid)?;
        let agent = Agent::of_program(reading.agent?)?;
        if said.is_some() {
            return said;
        }
        let starting = reading
            .agent_started
            .is_some_and(|started| now.duration_since(started).unwrap_or_default() < CHAT_GRACE);
        if starting {
            return None;
        }
        let codex = self.codex_panes.get(&uid);
        Some(match codex.filter(|codex| codex.runs_thread_itself()) {
            Some(codex) if codex.rollouts.is_empty() => NoChat::CodexBeforeFirstTurn,
            Some(_) => NoChat::CodexInProcess,
            None => NoChat::of(agent),
        })
    }

    /// Another agent than `agent` runs in pane `uid`'s foreground: a chat of
    /// `agent`'s there is not the pane's any more.
    pub fn agent_replaced(&self, uid: PaneUid, agent: Agent) -> bool {
        self.panes
            .get(&uid)
            .and_then(|reading| reading.agent)
            .is_some_and(|program| program != agent.program())
    }
}

/// What the UI hands over at each poll.
pub struct Track {
    pub panes: Vec<WatchedPane>,
    /// The pane the user is on — seeing acknowledges a green (specs/agents.md §1).
    pub focused: Option<PaneUid>,
    /// Alerts reach `on_alert` (Preferences › Agent notifications).
    pub alerts: bool,
    /// What the agents' own connections tell of their turns.
    pub conversations: Option<Conversations>,
    /// The panes whose agent runs on a host.
    pub hosted: HostedPanes,
}

impl Track {
    /// Nobody looking, no completion reported.
    pub fn new(panes: Vec<WatchedPane>) -> Self {
        Self {
            panes,
            focused: None,
            alerts: false,
            conversations: None,
            hosted: HostedPanes::default(),
        }
    }
}

struct Sinks<'a> {
    on_change: &'a dyn Fn(),
    on_alert: &'a dyn Fn(&AgentAlert),
}

enum Command {
    Track(Track),
    /// A phone shows the pane: seeing it there acknowledges, like the Mac focus.
    PhoneSees(PaneUid),
    PhoneLeaves(PaneUid),
    /// A pane the phone launched, watched until a `Track` lists it (the UI adopted
    /// it) or it is forgotten (dropped unadopted).
    Launched(WatchedPane),
    Forget(PaneUid),
    /// Sent on drop: the phone's links keep the channel open, so its closing
    /// cannot end the loop.
    Stop,
}

/// Joined on drop, like the git worker.
pub struct AgentWatcher {
    commands: Option<Sender<Command>>,
    readings: Arc<Mutex<Readings>>,
    thread: Option<JoinHandle<()>>,
}

impl AgentWatcher {
    /// Both run on the watcher thread: `on_change` whenever a reading changes,
    /// `on_alert` once per finished turn or request while the `Track` asks for it.
    pub fn spawn(
        on_change: impl Fn() + Send + 'static,
        on_alert: impl Fn(&AgentAlert) + Send + 'static,
    ) -> Self {
        let (sender, commands) = crossbeam_channel::unbounded();
        let readings = Arc::new(Mutex::new(Readings::default()));
        let published = Arc::clone(&readings);
        let thread = std::thread::Builder::new()
            .name("agent-watch".into())
            .spawn(move || {
                let sinks = Sinks {
                    on_change: &on_change,
                    on_alert: &on_alert,
                };
                run(&commands, &published, &sinks)
            })
            .expect("spawn the agent watcher thread");
        Self {
            commands: Some(sender),
            readings,
            thread: Some(thread),
        }
    }

    /// Replaces the watched set.
    pub fn track(&self, track: Track) {
        if let Some(commands) = &self.commands {
            let _ = commands.send(Command::Track(track));
        }
    }

    pub fn link(&self) -> WatcherLink {
        WatcherLink {
            readings: Arc::clone(&self.readings),
            commands: self.commands.clone().expect("the channel lives until drop"),
        }
    }

    /// The readings, when their generation differs from `generation`.
    pub fn changed_since(&self, generation: u64) -> Option<Readings> {
        let readings = lock(&self.readings);
        (readings.generation != generation).then(|| readings.clone())
    }
}

/// The watcher as another thread (the phone server) reaches it: the published
/// readings, and which panes a phone shows.
#[derive(Clone)]
pub struct WatcherLink {
    readings: Arc<Mutex<Readings>>,
    commands: Sender<Command>,
}

impl WatcherLink {
    pub fn get(&self, uid: PaneUid) -> Option<PaneReading> {
        lock(&self.readings).panes.get(&uid).copied()
    }

    pub fn status(&self, uid: PaneUid) -> Option<SessionStatus> {
        lock(&self.readings).statuses.get(&uid).cloned()
    }

    pub fn shows_dialog(&self, uid: PaneUid) -> bool {
        lock(&self.readings).dialogs.contains(&uid)
    }

    /// Why pane `uid`'s agent offers no chat now, `said` what its own connection told.
    pub fn no_chat(&self, uid: PaneUid, said: Option<NoChat>) -> Option<NoChat> {
        lock(&self.readings).no_chat(uid, said, SystemTime::now())
    }

    /// Another agent than `agent` runs in pane `uid`'s foreground.
    pub fn agent_replaced(&self, uid: PaneUid, agent: Agent) -> bool {
        lock(&self.readings).agent_replaced(uid, agent)
    }

    /// The panes running Codex: what helm follows on its daemon.
    pub fn codex_panes(&self) -> CodexPanes {
        lock(&self.readings)
            .codex_panes
            .iter()
            .map(|(uid, codex)| (uid.get(), codex.clone()))
            .collect()
    }

    pub fn phone_sees(&self, uid: PaneUid) {
        let _ = self.commands.send(Command::PhoneSees(uid));
    }

    pub fn phone_leaves(&self, uid: PaneUid) {
        let _ = self.commands.send(Command::PhoneLeaves(uid));
    }

    pub fn launched(&self, pane: WatchedPane) {
        let _ = self.commands.send(Command::Launched(pane));
    }

    pub fn forget(&self, uid: PaneUid) {
        let _ = self.commands.send(Command::Forget(uid));
    }
}

impl Drop for AgentWatcher {
    fn drop(&mut self) {
        if let Some(commands) = self.commands.take() {
            let _ = commands.send(Command::Stop);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn lock(readings: &Mutex<Readings>) -> MutexGuard<'_, Readings> {
    readings
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn run(commands: &Receiver<Command>, published: &Mutex<Readings>, sinks: &Sinks) {
    let mut watched: Vec<WatchedPane> = Vec::new();
    let mut launched: Vec<WatchedPane> = Vec::new();
    let mut focused: Option<PaneUid> = None;
    let mut alerts = false;
    let mut conversations: Option<Conversations> = None;
    let mut hosted = HostedPanes::default();
    // Phones showing each pane: two phones on one agent both count.
    let mut phone_seen: HashMap<PaneUid, usize> = HashMap::new();
    let mut states: HashMap<PaneUid, PaneAgentState> = HashMap::new();
    let mut session_reader = SessionReader::default();
    let mut next_tick = Instant::now();
    loop {
        let sight_moved = match commands.recv_deadline(next_tick) {
            Ok(Command::Track(track)) => {
                let focus_moved = track.focused != focused;
                watched = track.panes;
                focused = track.focused;
                alerts = track.alerts;
                conversations = track.conversations;
                hosted = track.hosted;
                launched.retain(|pane| !watched.iter().any(|w| w.uid == pane.uid));
                states
                    .retain(|uid, _| watched.iter().chain(&launched).any(|pane| pane.uid == *uid));
                focus_moved
            }
            Ok(Command::PhoneSees(uid)) => {
                *phone_seen.entry(uid).or_default() += 1;
                true
            }
            Ok(Command::PhoneLeaves(uid)) => {
                if let Some(count) = phone_seen.get_mut(&uid) {
                    *count -= 1;
                    if *count == 0 {
                        phone_seen.remove(&uid);
                    }
                }
                false
            }
            Ok(Command::Launched(pane)) => {
                launched.push(pane);
                true
            }
            Ok(Command::Forget(uid)) => {
                launched.retain(|pane| pane.uid != uid);
                states.remove(&uid);
                true
            }
            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => true,
        };
        // A new sight acknowledges a green now rather than at the next tick.
        if !sight_moved {
            continue;
        }
        let mut seen: HashSet<PaneUid> = phone_seen.keys().copied().collect();
        // A frame reports the focus, and a hidden or napping helm draws none: the
        // last focus reported must not keep acknowledging once helm is away.
        if probe::helm_is_frontmost() {
            seen.extend(focused);
        }
        let mut next = tick(
            watched.iter().chain(&launched),
            Sources {
                seen: &seen,
                conversations: conversations.as_ref(),
                hosted: &hosted,
            },
            &mut states,
            &mut session_reader,
            now_ms(),
        );
        next_tick = Instant::now() + TICK;
        let mut readings = lock(published);
        next.generation = readings.generation;
        if *readings == next {
            continue;
        }
        let raised: Vec<AgentAlert> = watched
            .iter()
            .chain(&launched)
            .filter(|_| alerts)
            .filter_map(|pane| {
                let before = readings.panes.get(&pane.uid);
                let now = next.panes.get(&pane.uid)?;
                let kind = alert_kind(before.map_or(AgentBadge::None, |r| r.badge), now.badge)?;
                let unseen = kind == AlertKind::Finished || !seen.contains(&pane.uid);
                unseen.then(|| AgentAlert {
                    kind,
                    agent: now.agent.unwrap_or("agent"),
                    origin: pane.origin.clone(),
                })
            })
            .collect();
        next.generation += 1;
        *readings = next;
        drop(readings);
        (sinks.on_change)();
        for alert in &raised {
            (sinks.on_alert)(alert);
        }
    }
}

/// What a pane's badge going from `before` to `now` alerts of: once per finished turn
/// or request, never repeated while it lasts.
fn alert_kind(before: AgentBadge, now: AgentBadge) -> Option<AlertKind> {
    if newly_completed(before, now) {
        return Some(AlertKind::Finished);
    }
    (now == AgentBadge::Waiting && before != now).then_some(AlertKind::NeedsYou)
}

/// What a tick knows beyond the panes themselves.
#[derive(Clone, Copy)]
struct Sources<'a> {
    /// The panes under the user's eyes.
    seen: &'a HashSet<PaneUid>,
    conversations: Option<&'a Conversations>,
    /// The panes whose agent runs on a host.
    hosted: &'a HostedPanes,
}

impl Sources<'_> {
    /// The agent in the foreground of `pane`, wherever it runs.
    fn agent(&self, pane: &WatchedPane, pgid: Option<i32>) -> Option<FoundAgent> {
        let there = || FoundAgent::there(self.hosted.get(pane.uid.get())?.agent?);
        pgid.and_then(FoundAgent::here).or_else(there)
    }

    /// The turn of `pane`'s `agent`, when its own connection or title tells it.
    fn turn(&self, pane: &WatchedPane, agent: &str) -> Option<ChatTurn> {
        if agent == Agent::Codex.program() && pane.codex_asks() {
            return Some(ChatTurn::Waiting);
        }
        self.conversations?.turn(pane.uid.get(), agent)
    }
}

/// The agent in a pane's foreground, wherever it runs.
struct FoundAgent {
    program: &'static str,
    started: Option<SystemTime>,
    /// Its process on this Mac.
    pid: Option<i32>,
    claude: Option<ClaudeProcess>,
    session: Option<Session>,
}

impl FoundAgent {
    fn here(pgid: i32) -> Option<Self> {
        let (pid, program) = probe::foreground_agent_pid(pgid)?;
        let claude = (program == "claude").then(|| ClaudeProcess::read(pid));
        let claude = claude.flatten();
        Some(Self {
            program,
            started: probe::started(pid),
            pid: Some(pid),
            session: claude
                .as_ref()
                .and_then(|claude| read_session(&claude.config, pid)),
            claude,
        })
    }

    /// `told` by a host, whose paths are this Mac's.
    fn there(told: HostedAgent) -> Option<Self> {
        Some(Self {
            program: watched_agent(&told.program)?,
            started: told.started,
            pid: None,
            session: told.session.as_ref().and_then(Session::told_by),
            claude: Some(ClaudeProcess {
                config: told.config,
                home: PathBuf::from(std::env::var_os("HOME")?),
                compact_window: told.compact_window,
            }),
        })
    }
}

fn tick<'a>(
    watched: impl Iterator<Item = &'a WatchedPane>,
    sources: Sources,
    states: &mut HashMap<PaneUid, PaneAgentState>,
    session_reader: &mut SessionReader,
    now_ms: u64,
) -> Readings {
    let mut readings = Readings::default();
    for pane in watched {
        let pgid = pane.pgid_probe.foreground_pgid();
        let found = sources.agent(pane, pgid);
        let state = states.entry(pane.uid).or_default();
        let activity = pane.activity.snapshot();
        let seen = sources.seen.contains(&pane.uid);
        let turn = found
            .as_ref()
            .and_then(|found| sources.turn(pane, found.program));
        let badge = match turn {
            Some(turn) => state.tick_told(turn, &activity, seen),
            None => state.tick(found.is_some(), &activity, seen, now_ms),
        };
        let reading = readings.panes.entry(pane.uid).or_insert(PaneReading {
            agent: found.as_ref().map(|found| found.program),
            badge,
            turn: None,
            agent_started: found.as_ref().and_then(|found| found.started),
        });
        let Some(found) = found else {
            continue;
        };
        if let ("codex", Some(pid), Some(pgid)) = (found.program, found.pid, pgid) {
            readings
                .codex_panes
                .insert(pane.uid, codex_pane(pane, pgid, pid));
            if pane.codex_waits() {
                readings.dialogs.insert(pane.uid);
            }
        }
        let (Some(claude), session) = (found.claude, found.session) else {
            continue;
        };
        reading.turn = session.as_ref().and_then(|session| session.turn);
        if pane.claude_waits(session.as_ref()) {
            readings.dialogs.insert(pane.uid);
        }
        let glance = session.and_then(|session| session_reader.glance(&claude.config, &session));
        if let Some(glance) = glance {
            if let Some(prompt) = glance.last_prompt {
                readings.prompts.insert(pane.uid, prompt);
            }
            let status = SessionStatus {
                compact_window: claude.compact_window.or(glance.status.compact_window),
                account: account_label(&claude.config, &claude.home),
                ..glance.status
            };
            readings.statuses.insert(pane.uid, status);
        }
    }
    readings
}

/// A pane whose foreground group `pgid` runs Codex, as `pid`: its processes, the
/// thread its TUI reports, how it was launched.
fn codex_pane(pane: &WatchedPane, pgid: i32, pid: i32) -> CodexPane {
    let reported = pane
        .reports
        .lock()
        .ok()
        .and_then(|reports| reports.thread(Instant::now()).cloned());
    let mut codex = CodexPane {
        processes: probe::group_comms(pgid)
            .into_iter()
            .map(|(pid, _)| pid)
            .collect(),
        started: probe::started(pid),
        reported,
        launched_in_process: runs_thread_itself(&probe::argv(pid)),
        rollouts: Vec::new(),
    };
    if codex.runs_thread_itself() {
        let open = codex.processes.iter().copied().flat_map(probe::open_files);
        codex.rollouts = open.filter(|path| is_rollout(path)).collect();
    }
    codex
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reads(turn: Option<TurnStatus>, badge: AgentBadge) -> PaneReading {
        PaneReading {
            agent: Some("claude"),
            badge,
            turn,
            agent_started: None,
        }
    }

    #[test]
    fn only_an_idle_come_after_the_turn_began_ends_it() {
        let began = SystemTime::now();
        let second = Duration::from_secs(1);
        let idle_since = |at| reads(Some(TurnStatus::IdleSince(at)), AgentBadge::Idle);

        assert!(idle_since(began + second).ends_turn(began), "interrupted");
        assert!(
            !idle_since(began - second).ends_turn(began),
            "read before the prompt"
        );
        assert!(
            !reads(Some(TurnStatus::Running), AgentBadge::Idle).ends_turn(began),
            "a silent terminal"
        );
    }

    #[test]
    fn a_quiet_terminal_ends_the_turn_of_a_claude_that_tells_no_status() {
        let began = SystemTime::now();

        assert!(reads(None, AgentBadge::Idle).ends_turn(began));
        assert!(!reads(None, AgentBadge::Working).ends_turn(began));
    }

    #[test]
    fn dropping_the_watcher_ends_its_thread_while_a_phone_link_lives() {
        let watcher = AgentWatcher::spawn(|| {}, |_| {});
        let _phone = watcher.link();
        let (done, dropped) = crossbeam_channel::bounded(1);

        std::thread::spawn(move || {
            drop(watcher);
            let _ = done.send(());
        });

        assert!(dropped.recv_timeout(Duration::from_secs(5)).is_ok());
    }
}
