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
/// How often the loaded threads are read again while a pane running Codex is
/// bound to none: its TUI's thread may have started before helm connected, or
/// before its server was added to it.
const REDISCOVERY: Duration = Duration::from_secs(3);
/// Before following again a thread the daemon refused: one its TUI bound before
/// the first turn has no rollout to resume yet.
const FOLLOW_RETRY: Duration = Duration::from_secs(1);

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
    Resume(u64),
    /// The history of the thread a pane shows.
    History(u64),
    /// The threads loaded before helm connected.
    Loaded,
    /// What one of them is: maybe a TUI's.
    Described,
    /// Which TUI serves the candidate.
    Owner(Candidate),
}

struct Client {
    socket: PathBuf,
    conversations: Conversations,
    server: Option<AppServer>,
    panes: CodexPanes,
    owners: Owners,
    /// The threads followed on the current connection, by pane.
    followed: Bindings,
    /// When each pane whose thread the daemon refused is followed again.
    refused: HashMap<u64, Instant>,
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
            refused: HashMap::new(),
            shown: HashMap::new(),
            pending: HashMap::new(),
            answers: mpsc::channel(),
            failures: 0,
            retry_at: None,
            discovered_at: None,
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
            let thread = match &codex.reported {
                Some(reported) if reported.in_process => return None,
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

    /// The loaded threads asked for on a new connection, then again while a pane
    /// running Codex on the daemon is bound to none.
    fn discover(&mut self, wanted: &Bindings) -> Result<(), Closed> {
        let unbound = self
            .panes
            .iter()
            .any(|(pane, codex)| codex.reported.is_none() && !wanted.contains_key(pane));
        let due = match self.discovered_at {
            None => true,
            Some(at) => unbound && at.elapsed() >= REDISCOVERY,
        };
        if !due {
            return Ok(());
        }
        self.discovered_at = Some(Instant::now());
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
            if let (Some(thread), Some(server)) = (self.followed.remove(&pane), &mut self.server) {
                server.request("thread/unsubscribe", json!({"threadId": thread}))?;
            }
        }
        let now = Instant::now();
        self.refused
            .retain(|pane, at| wanted.contains_key(pane) && now < *at);
        for (pane, thread) in wanted {
            if self.followed.contains_key(pane) || self.refused.contains_key(pane) {
                continue;
            }
            let resume = json!({"threadId": thread, "excludeTurns": true});
            self.ask("thread/resume", resume, Pending::Resume(*pane))?;
            let history = json!({"threadId": thread, "includeTurns": true});
            self.ask("thread/read", history, Pending::History(*pane))?;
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

    /// A thread the daemon would not resume or read is followed again later.
    fn refused(&mut self, id: u64) {
        let (Some(Pending::Resume(pane)) | Some(Pending::History(pane))) = self.pending.remove(&id)
        else {
            return;
        };
        self.followed.remove(&pane);
        self.refused.insert(pane, Instant::now() + FOLLOW_RETRY);
    }

    fn answered(&mut self, id: u64, result: &Value) -> Result<(), Closed> {
        match self.pending.remove(&id) {
            Some(Pending::History(pane)) => {
                if let Some(shown) = self.shown.get_mut(&pane) {
                    let pane = (pane, &self.conversations);
                    shown.read(pane, &result["thread"], &self.answers.0);
                }
            }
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
        self.followed.clear();
        self.pending.clear();
        for pane in self.shown.keys() {
            self.conversations
                .close_wait(*pane, |asker| matches!(asker, Asker::Codex { .. }));
        }
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}
