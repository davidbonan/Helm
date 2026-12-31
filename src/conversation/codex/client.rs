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
use super::commands::{turn_start, Command, Follow};
use super::discovery::{About, Discovery, Question};
use super::report::ReportedThread;
use super::shown::Shown;
use super::transcripts::Transcripts;
use crate::conversation::agent::Agent;
use crate::conversation::event::FeedEvent;
use crate::conversation::message::Message;
use crate::conversation::store::Conversations;
use crate::conversation::wait::Asker;

/// What the client needs of a pane running Codex.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexPane {
    /// Its foreground processes: the TUI serving its threads' `codex_tui` is one.
    pub processes: Vec<i32>,
    /// When its TUI started.
    pub started: Option<SystemTime>,
    /// The thread its TUI reports (OSC 7577).
    pub reported: Option<ReportedThread>,
    /// Its TUI's launch options run its thread in its own process.
    pub launched_in_process: bool,
    /// The rollouts a TUI running its threads itself holds open: its subagents have
    /// theirs, a thread has none before its first turn.
    pub rollouts: Vec<PathBuf>,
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
/// Before following again a thread the daemon refused: one its TUI bound before
/// the first turn has no rollout to resume yet, though it reads.
const FOLLOW_RETRY: Duration = Duration::from_secs(1);
/// A thread the daemon cannot read either waits twice as long at each refusal,
/// up to this.
const MAX_FOLLOW_RETRY: Duration = Duration::from_secs(60);

/// Why a message may not have arrived: it is never sent twice.
const CONNECTION_LOST: &str = "its connection dropped, it may have arrived";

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
    /// Which thread a pane shows whose TUI reports none.
    Discovery(About),
    /// The end of the turn asked for, by its id.
    Interrupt(Follow, String),
    /// The user's message.
    Send(Follow, Message),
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
    discovery: Discovery,
    /// The threads followed on the current connection, by pane.
    followed: Bindings,
    /// The panes whose thread the daemon refused, followed again later.
    retries: HashMap<u64, Retry>,
    /// What each pane shows, kept across connections: a reconnection's history
    /// only adds what the pane missed.
    shown: HashMap<u64, Shown>,
    pending: HashMap<u64, Pending>,
    /// The threads run off the daemon.
    transcripts: Transcripts,
    /// What the panes' conversations ask of the daemon.
    commands: (Sender<Command>, Receiver<Command>),
    failures: usize,
    retry_at: Option<Instant>,
}

impl Client {
    fn new(socket: PathBuf, conversations: Conversations) -> Self {
        Self {
            socket,
            conversations,
            server: None,
            panes: CodexPanes::new(),
            discovery: Discovery::default(),
            followed: Bindings::new(),
            retries: HashMap::new(),
            shown: HashMap::new(),
            pending: HashMap::new(),
            transcripts: Transcripts::default(),
            commands: mpsc::channel(),
            failures: 0,
            retry_at: None,
        }
    }

    fn run(mut self, panes: &dyn Fn() -> CodexPanes, stop: &AtomicBool) {
        while !stop.load(Ordering::Relaxed) {
            self.panes = panes();
            self.discovery.retain(&self.panes);
            let wanted = self.bindings();
            self.forget_left(&wanted);
            self.transcripts.follow(&self.panes, &self.conversations);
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
        self.transcripts
            .follow(&CodexPanes::new(), &self.conversations);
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
                None => self.discovery.thread_of(*pane)?.to_owned(),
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

    fn ask(&mut self, method: &str, params: Value, pending: Pending) -> Result<(), Closed> {
        let Some(server) = self.server.as_mut() else {
            return Ok(());
        };
        let id = server.request(method, params)?;
        self.pending.insert(id, pending);
        Ok(())
    }

    fn discover(&mut self, questions: impl IntoIterator<Item = Question>) -> Result<(), Closed> {
        for question in questions {
            let pending = Pending::Discovery(question.about);
            self.ask(question.method, question.params, pending)?;
        }
        Ok(())
    }

    fn exchange(&mut self, wanted: &Bindings) -> Result<(), Closed> {
        let question = self.discovery.next(&self.panes);
        self.discover(question)?;
        self.follow(wanted)?;
        self.carry_out()?;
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
            self.ask_history(follow())?;
            self.followed.insert(*pane, thread.clone());
            self.shown
                .entry(*pane)
                .or_insert_with(|| Shown::new(thread))
                .hold();
        }
        Ok(())
    }

    fn ask_history(&mut self, follow: Follow) -> Result<(), Closed> {
        let thread = json!({"threadId": follow.thread, "includeTurns": true});
        self.ask("thread/read", thread, Pending::History(follow))
    }

    /// The user took messages of `thread` back: the chats on it start over.
    fn read_anew(&mut self, thread: &str) -> Result<(), Closed> {
        let mut outdated = Vec::new();
        for (pane, shown) in &mut self.shown {
            if shown.thread == thread && self.followed.contains_key(pane) {
                shown.start_over();
                outdated.push(Follow {
                    pane: *pane,
                    thread: thread.to_owned(),
                });
            }
        }
        for follow in outdated {
            self.ask_history(follow)?;
        }
        Ok(())
    }

    /// What the panes' chats ask, passed on.
    fn carry_out(&mut self) -> Result<(), Closed> {
        while let Ok(command) = self.commands.1.try_recv() {
            match command {
                Command::Answer(response) => {
                    if let Some(server) = self.server.as_mut() {
                        server.reply(&response)?;
                    }
                }
                Command::Interrupt(follow) => self.interrupt(follow)?,
                Command::Send(follow, message) => {
                    let turn = turn_start(&follow.thread, &message);
                    self.ask("turn/start", turn, Pending::Send(follow, message))?;
                }
            }
        }
        Ok(())
    }

    /// The turn the pane's chat shows running, ended; nothing between turns.
    fn interrupt(&mut self, follow: Follow) -> Result<(), Closed> {
        let shown = self.shown.get(&follow.pane);
        let Some(turn) = shown.and_then(Shown::turn).map(str::to_owned) else {
            return Ok(());
        };
        let params = json!({"threadId": follow.thread, "turnId": turn});
        self.ask("turn/interrupt", params, Pending::Interrupt(follow, turn))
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
                Incoming::Response {
                    id,
                    answer: Err(error),
                } => self.refused(id, error["message"].as_str().unwrap_or_default()),
                Incoming::Notification { method, params } if method == "thread/started" => {
                    let question = self.discovery.started(&params["thread"]);
                    self.discover(question)?;
                }
                Incoming::Notification { method, params } if method == "thread/closed" => {
                    self.discovery
                        .closed(params["threadId"].as_str().unwrap_or_default());
                }
                Incoming::Notification { method, params } if method == "thread/reverted" => {
                    self.read_anew(params["threadId"].as_str().unwrap_or_default())?;
                }
                about_a_thread => self.told(&about_a_thread),
            }
        }
        Ok(())
    }

    fn refused(&mut self, id: u64, error: &str) {
        match self.pending.remove(&id) {
            Some(Pending::Resume(follow)) if self.shows(&follow) => self.retry(follow, false),
            Some(Pending::History(follow)) if self.shows(&follow) => self.retry(follow, true),
            Some(Pending::Send(follow, message)) => self.not_sent(&follow, message, error),
            Some(Pending::Interrupt(follow, turn)) => {
                let shown = self.shown.get(&follow.pane);
                if shown.and_then(Shown::turn) == Some(turn.as_str()) {
                    let said = Agent::Codex.did_not_stop(error);
                    self.tell(&follow, &FeedEvent::CommandFailed { said });
                }
            }
            _ => {}
        }
    }

    /// The user's message stays in the chat, with why Codex has it not.
    fn not_sent(&self, follow: &Follow, message: Message, why: &str) {
        let said = Agent::Codex.did_not_take(why);
        let Message { text, images } = message;
        self.tell(follow, &FeedEvent::MessageRefused { text, images });
        self.tell(follow, &FeedEvent::CommandFailed { said });
    }

    fn tell(&self, follow: &Follow, event: &FeedEvent) {
        self.conversations.apply(follow.pane, &follow.thread, event);
    }

    /// A thread the daemon would not resume is followed again a second later; one
    /// it would not read either, later and later.
    fn retry(&mut self, follow: Follow, unreadable: bool) {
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
            Some(Pending::Discovery(about)) => {
                let questions = self.discovery.answered(about, result, &self.panes);
                self.discover(questions)?;
            }
            Some(Pending::Resume(follow)) => self.resumed(&follow, result),
            Some(Pending::Interrupt(..) | Pending::Send(..)) | None => {}
        }
        Ok(())
    }

    /// The model of the thread a pane still shows.
    fn resumed(&mut self, follow: &Follow, resumed: &Value) {
        if !self.shows(follow) {
            return;
        }
        if let Some(shown) = self.shown.get_mut(&follow.pane) {
            shown.resumed(follow.pane, &self.conversations, resumed);
        }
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
            shown.read((follow.pane, &self.conversations), thread, &self.commands.0);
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
        self.discovery.disconnected();
        self.followed.clear();
        for (_, pending) in std::mem::take(&mut self.pending) {
            if let Pending::Send(follow, message) = pending {
                self.not_sent(&follow, message, CONNECTION_LOST);
            }
        }
        for (pane, shown) in &self.shown {
            self.conversations
                .close_wait(*pane, |asker| matches!(asker, Asker::Codex { .. }));
            self.conversations.mark_reconnecting(*pane, &shown.thread);
        }
    }
}
