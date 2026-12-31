//! The dev servers of this Mac, on the `localhost` of the hosts whose sessions use them
//! (specs/hosts.md §8).

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use super::Host;

/// Between two tries: the host may be out of reach, or use the port itself.
const TRY_AGAIN: Duration = Duration::from_secs(10);
/// `ssh`'s own words for a port the host already uses.
const TAKEN: &str = "remote port forwarding failed";

/// A server of this Mac, for the sessions of a host.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Served {
    pub host: Host,
    pub port: u16,
}

#[derive(Default)]
pub struct Forwards(HashMap<Served, Forward>);

struct Forward {
    /// `None` when it could not start.
    link: Option<Child>,
    /// All that it said, once it ended.
    said: Receiver<String>,
    since: Instant,
    is_taken: bool,
}

impl Forwards {
    /// Has the hosts reach the servers of `wanted`, and no other. Returns those whose port
    /// the host turns out to use itself, each once.
    pub fn keep(&mut self, wanted: HashSet<Served>) -> Vec<Served> {
        self.0.retain(|served, _| wanted.contains(served));
        let mut taken = Vec::new();
        for served in wanted {
            let forward = self
                .0
                .entry(served.clone())
                .or_insert_with(|| Forward::open(&served));
            if forward.turns_out_taken(&served) {
                taken.push(served);
            }
        }
        taken
    }
}

impl Forward {
    fn open(Served { host, port }: &Served) -> Self {
        let mut ssh = host.ssh.forwarding(*port);
        // Its input ends with helm, however helm ends, and the link with it.
        let ssh = ssh.stdin(Stdio::piped()).stdout(Stdio::null());
        let mut link = ssh.stderr(Stdio::piped()).spawn().ok();
        let (tell, said) = mpsc::channel();
        if let Some(mut stderr) = link.as_mut().and_then(|link| link.stderr.take()) {
            std::thread::spawn(move || {
                let mut words = String::new();
                let _ = stderr.read_to_string(&mut words);
                let _ = tell.send(words);
            });
        }
        Self {
            link,
            said,
            since: Instant::now(),
            is_taken: false,
        }
    }

    /// Looks at what became of it, and opens it again when it ended.
    fn turns_out_taken(&mut self, served: &Served) -> bool {
        match self.said.try_recv() {
            Err(TryRecvError::Empty) => false,
            Ok(said) => {
                let was_taken = self.is_taken;
                self.is_taken = said.contains(TAKEN);
                self.is_taken && !was_taken
            }
            Err(TryRecvError::Disconnected) => {
                if self.since.elapsed() > TRY_AGAIN {
                    let is_taken = self.is_taken;
                    *self = Self::open(served);
                    self.is_taken = is_taken;
                }
                false
            }
        }
    }
}

impl Drop for Forward {
    fn drop(&mut self) {
        if let Some(link) = &mut self.link {
            let _ = link.kill();
            let _ = link.wait();
        }
    }
}
