//! helm as a second client of the user's Codex daemon (specs/conversation-agents.md
//! §4.2): one connection while a pane shows a thread, each pane's thread followed
//! on it, a daemon that restarts reconnected to with backoff.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::json;

use super::app_server::{AppServer, Closed};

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
/// How often the bindings are read while nothing is followed.
const IDLE: Duration = Duration::from_millis(250);

/// The client's thread, stopped and joined on drop.
pub struct CodexClient {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl CodexClient {
    /// Follows on the daemon at `socket` the threads `bindings` gives, read
    /// again and again.
    pub fn spawn(socket: PathBuf, bindings: impl Fn() -> Bindings + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("codex-client".into())
            .spawn(move || Client::new(socket).run(&bindings, &stopping))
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
    server: Option<AppServer>,
    /// The threads followed on the current connection, by pane.
    followed: Bindings,
    failures: usize,
    retry_at: Option<Instant>,
}

impl Client {
    fn new(socket: PathBuf) -> Self {
        Self {
            socket,
            server: None,
            followed: Bindings::new(),
            failures: 0,
            retry_at: None,
        }
    }

    fn run(mut self, bindings: &dyn Fn() -> Bindings, stop: &AtomicBool) {
        while !stop.load(Ordering::Relaxed) {
            let wanted = bindings();
            if wanted.is_empty() {
                self.disconnect();
                std::thread::sleep(IDLE);
                continue;
            }
            if self.connected().is_none() {
                std::thread::sleep(IDLE);
                continue;
            }
            if self.follow(&wanted).and_then(|()| self.receive()).is_err() {
                self.lost();
            }
        }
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
            server.request(
                "thread/read",
                json!({"threadId": thread, "includeTurns": true}),
            )?;
            self.followed.insert(*pane, thread.clone());
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<(), Closed> {
        let Some(server) = self.server.as_mut() else {
            return Ok(());
        };
        while server.receive()?.is_some() {}
        Ok(())
    }

    /// The connection failed or ended: what it followed is followed anew on the next.
    fn lost(&mut self) {
        self.disconnect();
        let wait = RETRY[self.failures.min(RETRY.len() - 1)];
        self.failures += 1;
        self.retry_at = Some(Instant::now() + wait);
    }

    fn disconnect(&mut self) {
        self.server = None;
        self.followed.clear();
    }
}
