//! helm as a second client of the user's Codex daemon (specs/conversation-agents.md
//! §4.1, §4.2): one connection while a pane runs Codex, the thread each pane shows
//! followed on it, a daemon that restarts reconnected to with backoff.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};

use super::app_server::{AppServer, Closed, Incoming};
use super::owners::{tui_port, Candidate, Owners, TUI_SERVER};
use super::report::ReportedThread;
use super::shown::Shown;
use crate::agent_watch::probe::listens_on;
use crate::conversation::store::Conversations;
use crate::conversation::wait::Asker;

/// What the client needs of a pane running Codex.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexPane {
    /// Its foreground processes: the TUI serving its threads' `codex_tui` is one.
    pub processes: Vec<i32>,
    /// The thread its TUI reports (OSC 7577).
    pub reported: Option<ReportedThread>,
    /// Its TUI's launch options run its thread in its own process.
    pub launched_in_process: bool,
}

impl CodexPane {
    /// Its TUI runs its thread itself: no daemon to follow it on (§4.5).
    pub fn runs_thread_itself(&self) -> bool {
        self.launched_in_process
            || self
                .reported
                .as_ref()
                .is_some_and(|reported| reported.in_process)
    }
}

/// The panes running Codex, by pane.
pub type CodexPanes = HashMap<u64, CodexPane>;

/// The thread each pane shows, by pane.
type Bindings = HashMap<u64, String>;

/// Waits between failed connections, the last one repeated.
const RETRY: [Duration; 5] = [
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
];
/// How often the panes are read while no connection is wanted or made.
const IDLE: Duration = Duration::from_millis(250);
/// How long before the loaded threads are read again while a pane running Codex
/// is bound to none: its TUI's thread may have started before helm connected, or
/// before its server was added to it. Doubled at each read that binds nothing,
/// up to [`MAX_REDISCOVERY`]: a TUI in tmux never binds.
const REDISCOVERY: Duration = Duration::from_secs(3);
const MAX_REDISCOVERY: Duration = Duration::from_secs(60);
/// Before following again a thread the daemon refused: one its TUI bound before
/// the first turn has no rollout to resume yet, though it reads.
const FOLLOW_RETRY: Duration = Duration::from_secs(1);
/// A thread the daemon cannot read either waits twice as long at each refusal,
/// up to this.
const MAX_FOLLOW_RETRY: Duration = Duration::from_secs(60);

/// The client's thread, stopped and joined on drop.
pub struct CodexClient {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl CodexClient {
    /// Follows on the daemon at `socket` the thread each pane `panes` gives
    /// shows, read again and again, in its pane's conversation.
    pub fn spawn(
        socket: PathBuf,
        conversations: Conversations,
        panes: impl Fn() -> CodexPanes + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("codex-client".into())
            .spawn(move || Client::new(socket, conversations).run(&panes, &stopping))
            .expect("spawn the Codex client thread");
        Self {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for CodexClient {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// What a request of helm's is for, by its id.
enum Pending {
    /// The subscription to the thread a pane shows.
    Resume(Follow),
    /// The history of the thread a pane shows.
    History(Follow),
    /// The threads loaded before helm connected.
    Loaded,
    /// What one of them is: maybe a TUI's.
    Described,
    /// Which TUI serves the candidate.
    Owner(Candidate),
}

/// The thread a pane showed when helm asked about it: the pane may show another
/// by the answer.
struct Follow {
    pane: u64,
    thread: String,
}

/// A thread the daemon refused to follow, followed again `at`.
struct Retry {
    thread: String,
    at: Instant,
    /// Its reads refused in a row.
    unread: u32,
}

impl Retry {
    fn delay(&self) -> Duration {
        FOLLOW_RETRY
            .saturating_mul(2u32.saturating_pow(self.unread))
            .min(MAX_FOLLOW_RETRY)
    }
}

struct Client {
    socket: PathBuf,
    conversations: Conversations,
    server: Option<AppServer>,
    panes: CodexPanes,
    owners: Owners,
    /// The threads followed on the current connection, by pane.
    followed: Bindings,
    /// The panes whose thread the daemon refused, followed again later.
    retries: HashMap<u64, Retry>,
    /// What each pane shows, kept across connections: a reconnection's history
    /// only adds what the pane missed.
    shown: HashMap<u64, Shown>,
    pending: HashMap<u64, Pending>,
    /// What the panes' conversations answer the daemon.
    answers: (Sender<Value>, Receiver<Value>),
    failures: usize,
    retry_at: Option<Instant>,
    /// When the loaded threads were last asked for on this connection.
    discovered_at: Option<Instant>,
    /// How long after that they are asked for again.
    rediscovery: Duration,
}

impl Client {
    fn new(socket: PathBuf, conversations: Conversations) -> Self {
        Self {
            socket,
            conversations,
            server: None,
            panes: CodexPanes::new(),
            owners: Owners::default(),
            followed: Bindings::new(),
            retries: HashMap::new(),
            shown: HashMap::new(),
            pending: HashMap::new(),
            answers: mpsc::channel(),
            failures: 0,
            retry_at: None,
            discovered_at: None,
            rediscovery: REDISCOVERY,
        }
    }

    fn run(mut self, panes: &dyn Fn() -> CodexPanes, stop: &AtomicBool) {
        while !stop.load(Ordering::Relaxed) {
            self.panes = panes();
            self.owners.retain(|pane| self.panes.contains_key(&pane));
            let wanted = self.bindings();
            self.forget_left(&wanted);
            if self.panes.is_empty() {
                self.disconnect();
                std::thread::sleep(IDLE);
                continue;
            }
            if self.connected().is_none() {
                std::thread::sleep(IDLE);
                continue;
            }
            if self.exchange(&wanted).is_err() {
                self.lost();
            }
        }
        self.forget_left(&Bindings::new());
    }

    /// Each pane's thread: the one its TUI reports, else the one it serves; none
    /// for a thread the TUI runs itself.
    fn bindings(&self) -> Bindings {
        let thread = |(pane, codex): (&u64, &CodexPane)| {
            if codex.runs_thread_itself() {
                return None;
            }
            let thread = match &codex.reported {
                Some(reported) => reported.thread_id.clone(),
                None => self.owners.thread_of(*pane)?.to_owned(),
            };
            Some((*pane, thread))
        };
        self.panes.iter().filter_map(thread).collect()
    }

    /// The connection, made when its retry is due.
    fn connected(&mut self) -> Option<&mut AppServer> {
        if self.server.is_none() && self.retry_at.is_none_or(|at| Instant::now() >= at) {
            match AppServer::connect(&self.socket) {
                Ok(server) => {
                    self.server = Some(server);
                    self.failures = 0;
                    self.retry_at = None;
                }
                Err(Closed) => self.lost(),
            }
        }
        self.server.as_mut()
    }

    /// The loaded threads asked for on a new connection, then again, less and
    /// less often, while a pane running Codex on the daemon is bound to none.
    fn discover(&mut self, wanted: &Bindings) -> Result<(), Closed> {
        let unbound = self.panes.iter().any(|(pane, codex)| {
            codex.reported.is_none() && !codex.runs_thread_itself() && !wanted.contains_key(pane)
        });
        if !unbound {
            self.rediscovery = REDISCOVERY;
        }
        let Some(at) = self.discovered_at else {
            self.discovered_at = Some(Instant::now());
            return self.ask("thread/loaded/list", json!({}), Pending::Loaded);
        };
        if !unbound || at.elapsed() < self.rediscovery {
            return Ok(());
        }
        self.discovered_at = Some(Instant::now());
        self.rediscovery = (self.rediscovery * 2).min(MAX_REDISCOVERY);
        self.ask("thread/loaded/list", json!({}), Pending::Loaded)
    }

    fn ask(&mut self, method: &str, params: Value, pending: Pending) -> Result<(), Closed> {
        let Some(server) = self.server.as_mut() else {
            return Ok(());
        };
        let id = server.request(method, params)?;
        self.pending.insert(id, pending);
        Ok(())
    }

    fn exchange(&mut self, wanted: &Bindings) -> Result<(), Closed> {
        self.discover(wanted)?;
        self.follow(wanted)?;
        self.answer()?;
        self.receive()
    }

    /// The conversations of panes that show another thread or none end.
    fn forget_left(&mut self, wanted: &Bindings) {
        let left: Vec<u64> = self
            .shown
            .iter()
            .filter(|(pane, shown)| wanted.get(pane) != Some(&shown.thread))
            .map(|(pane, _)| *pane)
            .collect();
        for pane in left {
            if let Some(shown) = self.shown.remove(&pane) {
                self.conversations.end_session(pane, &shown.thread);
            }
        }
    }

    /// Unsubscribes from the threads no pane shows any more, resumes and reads
    /// the ones panes came to show.
    fn follow(&mut self, wanted: &Bindings) -> Result<(), Closed> {
        let left: Vec<u64> = self
            .followed
            .iter()
            .filter(|(pane, thread)| wanted.get(pane) != Some(thread))
            .map(|(pane, _)| *pane)
            .collect();
        for pane in left {
            let Some(thread) = self.followed.remove(&pane) else {
                continue;
            };
            if self.followed.values().any(|followed| *followed == thread) {
                continue;
            }
            if let Some(server) = &mut self.server {
                server.request("thread/unsubscribe", json!({"threadId": thread}))?;
            }
        }
        let now = Instant::now();
        self.retries
            .retain(|pane, retry| wanted.get(pane) == Some(&retry.thread));
        for (pane, thread) in wanted {
            let waits = self.retries.get(pane).is_some_and(|retry| now < retry.at);
            if self.followed.contains_key(pane) || waits {
                continue;
            }
            let follow = || Follow {
                pane: *pane,
                thread: thread.clone(),
            };
            let resume = json!({"threadId": thread, "excludeTurns": true});
            self.ask("thread/resume", resume, Pending::Resume(follow()))?;
            let history = json!({"threadId": thread, "includeTurns": true});
            self.ask("thread/read", history, Pending::History(follow()))?;
            self.followed.insert(*pane, thread.clone());
            self.shown
                .entry(*pane)
                .or_insert_with(|| Shown::new(thread))
                .hold();
        }
        Ok(())
    }

    /// The panes' answers, passed on.
    fn answer(&mut self) -> Result<(), Closed> {
        let Some(server) = self.server.as_mut() else {
            return Ok(());
        };
        while let Ok(response) = self.answers.1.try_recv() {
            server.reply(&response)?;
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<(), Closed> {
        while let Some(message) = self
            .server
            .as_mut()
            .map(AppServer::receive)
            .transpose()?
            .flatten()
        {
            match message {
                Incoming::Response {
                    id,
                    answer: Ok(result),
                } => self.answered(id, &result)?,
                Incoming::Response { id, answer: Err(_) } => self.refused(id),
                Incoming::Notification { method, params } if method == "thread/started" => {
                    self.rediscovery = REDISCOVERY;
                    self.started(Candidate::of(&params["thread"], now_secs()))?;
                }
                Incoming::Notification { method, params } if method == "thread/closed" => {
                    self.owners
                        .closed(params["threadId"].as_str().unwrap_or_default());
                }
                about_a_thread => self.told(&about_a_thread),
            }
        }
        Ok(())
    }

    /// A thread the daemon would not resume is followed again a second later; one
    /// it would not read either, later and later.
    fn refused(&mut self, id: u64) {
        let (follow, unreadable) = match self.pending.remove(&id) {
            Some(Pending::Resume(follow)) => (follow, false),
            Some(Pending::History(follow)) => (follow, true),
            _ => return,
        };
        if !self.shows(&follow) {
            return;
        }
        self.followed.remove(&follow.pane);
        let retry = self.retries.entry(follow.pane).or_insert_with(|| Retry {
            thread: follow.thread,
            at: Instant::now(),
            unread: 0,
        });
        if unreadable {
            retry.unread += 1;
        }
        retry.at = Instant::now() + retry.delay();
    }

    /// The pane still shows the thread helm asked about.
    fn shows(&self, follow: &Follow) -> bool {
        self.shown
            .get(&follow.pane)
            .is_some_and(|shown| shown.thread == follow.thread)
    }

    fn answered(&mut self, id: u64, result: &Value) -> Result<(), Closed> {
        match self.pending.remove(&id) {
            Some(Pending::History(follow)) => self.read(&follow, &result["thread"]),
            Some(Pending::Loaded) => {
                for thread in result["data"].as_array().into_iter().flatten() {
                    let read = json!({"threadId": thread, "includeTurns": false});
                    self.ask("thread/read", read, Pending::Described)?;
                }
            }
            Some(Pending::Described) => {
                let thread = &result["thread"];
                let since = thread["updatedAt"].as_u64().unwrap_or_default();
                self.started(Candidate::of(thread, since))?;
            }
            Some(Pending::Owner(candidate)) => self.located(candidate, result),
            Some(Pending::Resume(_)) | None => {}
        }
        Ok(())
    }

    /// The history of the thread a pane still shows.
    fn read(&mut self, follow: &Follow, thread: &Value) {
        if !self.shows(follow) {
            return;
        }
        if let Some(retry) = self.retries.get_mut(&follow.pane) {
            retry.unread = 0;
        }
        if let Some(shown) = self.shown.get_mut(&follow.pane) {
            shown.read((follow.pane, &self.conversations), thread, &self.answers.0);
        }
    }

    /// A TUI's thread: which one serves it is asked.
    fn started(&mut self, candidate: Option<Candidate>) -> Result<(), Closed> {
        let Some(candidate) = candidate else {
            return Ok(());
        };
        let status = json!({"threadId": candidate.thread, "serverName": TUI_SERVER,
                            "detail": "toolsAndAuthOnly"});
        self.ask("mcpServerStatus/list", status, Pending::Owner(candidate))
    }

    /// The pane whose process listens on the candidate's server owns it; a port
    /// nobody listens on is an exited TUI's.
    fn located(&mut self, candidate: Candidate, status: &Value) {
        let Some(port) = tui_port(status) else {
            return;
        };
        let owner = self.panes.iter().find(|(_, codex)| {
            codex
                .processes
                .iter()
                .any(|process| listens_on(*process, port))
        });
        if let Some((pane, _)) = owner {
            self.owners.owned(*pane, candidate);
        }
    }

    /// A notification or request, to the panes showing its thread.
    fn told(&mut self, message: &Incoming) {
        let (Incoming::Notification { params, .. } | Incoming::Request { params, .. }) = message
        else {
            return;
        };
        let thread = params["threadId"].as_str().unwrap_or_default();
        for (pane, shown) in self
            .shown
            .iter_mut()
            .filter(|(_, shown)| shown.thread == thread)
        {
            shown.receive(*pane, &self.conversations, message);
        }
    }

    /// The connection failed or ended: what it followed is followed anew on the next.
    fn lost(&mut self) {
        self.disconnect();
        let wait = RETRY[self.failures.min(RETRY.len() - 1)];
        self.failures += 1;
        self.retry_at = Some(Instant::now() + wait);
    }

    /// What the connection's requests waited on can no longer be answered on it.
    fn disconnect(&mut self) {
        self.server = None;
        self.discovered_at = None;
        self.rediscovery = REDISCOVERY;
        self.followed.clear();
        self.pending.clear();
        for (pane, shown) in &self.shown {
            self.conversations
                .close_wait(*pane, |asker| matches!(asker, Asker::Codex { .. }));
            self.conversations.mark_reconnecting(*pane, &shown.thread);
        }
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}
