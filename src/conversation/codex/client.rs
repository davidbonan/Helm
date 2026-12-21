//! helm as a second client of the user's Codex daemon (specs/conversation-agents.md
//! §4.2): one connection while a pane shows a thread, each pane's thread followed
//! on it, a daemon that restarts reconnected to with backoff.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::app_server::{AppServer, Closed, Incoming};
use super::events::Translator;
use crate::conversation::agent::Agent;
use crate::conversation::store::{Conversations, Opened};
use crate::conversation::wait::Asker;

/// The thread each pane shows, by pane: what helm follows.
pub type Bindings = HashMap<u64, String>;

/// Waits between failed connections, the last one repeated.
const RETRY: [Duration; 5] = [
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
];
/// The TUI or another client answered the request.
const RESOLVED: &str = "serverRequest/resolved";
/// How often the bindings are read while nothing is followed.
const IDLE: Duration = Duration::from_millis(250);

/// The client's thread, stopped and joined on drop.
pub struct CodexClient {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl CodexClient {
    /// Follows on the daemon at `socket` the threads `bindings` gives, read
    /// again and again, each in its pane's conversation.
    pub fn spawn(
        socket: PathBuf,
        conversations: Conversations,
        bindings: impl Fn() -> Bindings + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("codex-client".into())
            .spawn(move || Client::new(socket, conversations).run(&bindings, &stopping))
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

struct Client {
    socket: PathBuf,
    conversations: Conversations,
    server: Option<AppServer>,
    /// The threads followed on the current connection, by pane.
    followed: Bindings,
    /// What each pane shows, kept across connections: a reconnection's history
    /// only adds what the pane missed.
    shown: HashMap<u64, Shown>,
    /// The pane each pending `thread/read` is for.
    reads: HashMap<u64, u64>,
    /// What the panes' conversations answer the daemon.
    answers: (Sender<Value>, Receiver<Value>),
    failures: usize,
    retry_at: Option<Instant>,
}

/// A pane's thread as its conversation shows it.
struct Shown {
    thread: String,
    translator: Translator,
    opened: bool,
    /// What came before the thread's history: `None` once read.
    held: Option<Vec<Incoming>>,
}

impl Shown {
    fn new(thread: &str) -> Self {
        Self {
            thread: thread.to_owned(),
            translator: Translator::default(),
            opened: false,
            held: Some(Vec::new()),
        }
    }

    /// A notification or request about the thread, told to pane `pane`'s conversation.
    fn tell(&mut self, pane: u64, conversations: &Conversations, message: &Incoming) {
        match message {
            Incoming::Notification { method, params } if method == RESOLVED => {
                let resolved = &params["requestId"];
                conversations.close_wait(
                    pane,
                    |asker| matches!(asker, Asker::Codex { rpc_id, .. } if rpc_id == resolved),
                );
            }
            Incoming::Notification { method, params } => {
                for event in self.translator.notification(method, params) {
                    conversations.apply(pane, &self.thread, &event);
                }
            }
            Incoming::Request { id, method, params } => {
                if let Some(asked) = self.translator.approval(id, method, params) {
                    conversations.ask(pane, &self.thread, asked);
                }
            }
            Incoming::Response { .. } => {}
        }
    }
}

impl Client {
    fn new(socket: PathBuf, conversations: Conversations) -> Self {
        Self {
            socket,
            conversations,
            server: None,
            followed: Bindings::new(),
            shown: HashMap::new(),
            reads: HashMap::new(),
            answers: mpsc::channel(),
            failures: 0,
            retry_at: None,
        }
    }

    fn run(mut self, bindings: &dyn Fn() -> Bindings, stop: &AtomicBool) {
        while !stop.load(Ordering::Relaxed) {
            let wanted = bindings();
            self.forget_left(&wanted);
            if wanted.is_empty() {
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

    fn exchange(&mut self, wanted: &Bindings) -> Result<(), Closed> {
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
        let Some(server) = self.server.as_mut() else {
            return Ok(());
        };
        let left: Vec<u64> = self
            .followed
            .iter()
            .filter(|(pane, thread)| wanted.get(pane) != Some(thread))
            .map(|(pane, _)| *pane)
            .collect();
        for pane in left {
            if let Some(thread) = self.followed.remove(&pane) {
                server.request("thread/unsubscribe", json!({"threadId": thread}))?;
            }
        }
        for (pane, thread) in wanted {
            if self.followed.contains_key(pane) {
                continue;
            }
            server.request(
                "thread/resume",
                json!({"threadId": thread, "excludeTurns": true}),
            )?;
            let read = server.request(
                "thread/read",
                json!({"threadId": thread, "includeTurns": true}),
            )?;
            self.reads.insert(read, *pane);
            self.followed.insert(*pane, thread.clone());
            let shown = self
                .shown
                .entry(*pane)
                .or_insert_with(|| Shown::new(thread));
            shown.held.get_or_insert_with(Vec::new);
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
                Incoming::Response { id, answer } => {
                    if let (Some(pane), Ok(result)) = (self.reads.remove(&id), answer) {
                        self.read(pane, &result["thread"]);
                    }
                }
                about_a_thread => self.told(&about_a_thread),
            }
        }
        Ok(())
    }

    /// The history of the thread pane `pane` shows: its conversation opened, or
    /// what it missed added, then what came meanwhile.
    fn read(&mut self, pane: u64, thread: &Value) {
        let Some(shown) = self.shown.get_mut(&pane) else {
            return;
        };
        let history = shown.translator.history(thread);
        if shown.opened {
            for event in &history {
                self.conversations.apply(pane, &shown.thread, event);
            }
        } else {
            self.conversations.open_session(
                pane,
                Opened {
                    agent: Agent::Codex,
                    session_id: shown.thread.clone(),
                    cwd: thread["cwd"].as_str().unwrap_or_default().into(),
                    history,
                    link: self.answers.0.clone(),
                },
            );
            shown.opened = true;
        }
        for message in shown.held.take().unwrap_or_default() {
            shown.tell(pane, &self.conversations, &message);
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
            match shown.held.as_mut() {
                Some(held) => held.push(message.clone()),
                None => shown.tell(*pane, &self.conversations, message),
            }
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
        self.followed.clear();
        self.reads.clear();
        for pane in self.shown.keys() {
            self.conversations
                .close_wait(*pane, |asker| matches!(asker, Asker::Codex { .. }));
        }
    }
}
