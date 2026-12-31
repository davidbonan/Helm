//! One agent of the host: its terminal, and all it has to say to the pane that shows
//! it — kept while no pane is attached (specs/hosts.md §4).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::{CStr, OsStr};
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use anyhow::Result;
use portable_pty::{CommandBuilder, PtySize};
use serde_json::Value;

use crate::agent_watch::claude_session::{read_session_file, ClaudeProcess};
use crate::agent_watch::probe;
use crate::host::departure::Departure;
use crate::host::setup::claude_code;
use crate::host::setup::environment::{AGENT_ENV, HOME};
use crate::host::wire::{Answer, Ask, Asked, Attached, Frame, HostedAgent, Opening, Signal};
use crate::terminal::pty::{
    login_shell_command, shell_program, shell_single_quote, PgidProbe, Pty, PtyResizer,
};
use crate::terminal::sizing::GridSize;

const KEPT_OUTPUT_BYTES: usize = 8 * 1024 * 1024;
const KEPT_ASKS: usize = 10_000;
const CHUNK_BYTES: usize = 64 * 1024;
/// How often the agent is read.
const READING: Duration = Duration::from_secs(1);
/// How often the agent's end is looked for: a job it left may hold the terminal open.
const EXIT_CHECK: Duration = Duration::from_millis(200);

pub struct Session {
    cwd: PathBuf,
    departure: Option<Departure>,
    attendance: Mutex<Attendance>,
    pty: Mutex<Pty>,
    keys: Mutex<Box<dyn Write + Send>>,
    resizer: PtyResizer,
    foreground: PgidProbe,
    said: Mutex<Said>,
    more: Condvar,
}

#[derive(Default)]
struct Said {
    output: VecDeque<u8>,
    /// Output no longer kept.
    dropped: u64,
    shown: u64,
    asks: BTreeMap<u64, Asked>,
    last_ask: u64,
    waiting: HashMap<u64, Sender<Value>>,
    agent: Option<HostedAgent>,
    agent_changes: u64,
    exited: Option<Option<u32>>,
}

/// The panes that show a session.
struct Attendance {
    panes: usize,
    /// By the machine's clock: a computer asleep forgets as well.
    left: SystemTime,
}

/// One of them, as long as it lives.
pub struct Attending<'a>(&'a Mutex<Attendance>);

impl Drop for Attending<'_> {
    fn drop(&mut self) {
        let mut attendance = lock(self.0);
        attendance.panes -= 1;
        attendance.left = SystemTime::now();
    }
}

/// What an attached pane was given so far.
#[derive(Default)]
pub struct Cursor {
    output: u64,
    ask: u64,
    agent_changes: u64,
}

impl Session {
    /// `env` is helm's own.
    pub fn start(opening: &Opening, helm_exe: &Path, env: &[(&str, PathBuf)]) -> Result<Arc<Self>> {
        let mut command = agent_command(opening, helm_exe)?;
        for (name, value) in env {
            command.env(name, value);
        }
        let pty = Pty::spawn(command, pty_size(opening.size))?;
        let output = pty.reader()?;
        let session = Arc::new(Self {
            cwd: opening.cwd.clone(),
            departure: opening.departure.as_deref().cloned(),
            attendance: Mutex::new(Attendance {
                panes: 0,
                left: SystemTime::now(),
            }),
            keys: Mutex::new(pty.take_writer()?),
            resizer: pty.resizer()?,
            foreground: pty.pgid_probe()?,
            pty: Mutex::new(pty),
            said: Mutex::default(),
            more: Condvar::new(),
        });
        let reading = Arc::clone(&session);
        std::thread::spawn(move || reading.keep_output(output));
        let watching = Arc::clone(&session);
        std::thread::spawn(move || watching.watch_agent());
        Ok(session)
    }

    pub fn type_in(&self, keys: &[u8]) {
        let mut writer = lock(&self.keys);
        let _ = writer.write_all(keys).and_then(|()| writer.flush());
    }

    pub fn resize(&self, size: GridSize) {
        let _ = self.resizer.resize(size);
    }

    /// Has a full-screen program paint again what a pane missed.
    pub fn repaint(&self, size: GridSize) {
        self.resize(GridSize {
            rows: size.rows.saturating_sub(1).max(1),
            ..size
        });
        std::thread::sleep(EXIT_CHECK);
        self.resize(size);
    }

    pub fn departure(&self) -> Option<&Departure> {
        self.departure.as_ref()
    }

    pub fn attend(&self) -> Attending<'_> {
        lock(&self.attendance).panes += 1;
        Attending(&self.attendance)
    }

    /// Since when no pane shows it.
    pub fn unattended(&self) -> Option<Duration> {
        let attendance = lock(&self.attendance);
        let is_alone = attendance.panes == 0;
        is_alone.then(|| attendance.left.elapsed().unwrap_or_default())
    }

    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    pub fn process_id(&self) -> Option<u32> {
        lock(&self.pty).process_id()
    }

    pub fn is_running(&self) -> bool {
        self.said().exited.is_none()
    }

    pub fn attach(&self, shown: Option<u64>) -> (Attached, Cursor) {
        let said = self.said();
        let from = shown.unwrap_or(0).max(said.dropped);
        let attached = Attached {
            from,
            answered: said.shown,
        };
        let cursor = Cursor {
            output: from,
            ..Cursor::default()
        };
        (attached, cursor)
    }

    /// What `cursor` was not given, waiting up to `patience` for some.
    pub fn next(&self, cursor: &mut Cursor, patience: Duration) -> Vec<Frame> {
        let deadline = Instant::now() + patience;
        let mut said = self.said();
        loop {
            let frames = said.after(cursor);
            let left = deadline.saturating_duration_since(Instant::now());
            if !frames.is_empty() || left.is_zero() {
                return frames;
            }
            said = match self.more.wait_timeout(said, left) {
                Ok((said, _)) => said,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
    }

    /// Passes `what` on to the Mac, nobody waiting for its answer.
    pub fn tell(&self, what: Asked) {
        self.said().ask(what);
        self.more.notify_all();
    }

    pub fn ask(&self, what: Asked) -> (u64, Receiver<Value>) {
        let (sender, answer) = mpsc::channel();
        let mut said = self.said();
        let seq = said.ask(what);
        said.waiting.insert(seq, sender);
        drop(said);
        self.more.notify_all();
        (seq, answer)
    }

    pub fn withdraw(&self, seq: u64) {
        let mut said = self.said();
        said.waiting.remove(&seq);
        if said.asks.remove(&seq).is_some() {
            said.ask(Asked::Withdrawn { seq });
        }
        drop(said);
        self.more.notify_all();
    }

    pub fn answer(&self, answer: Answer) {
        let mut said = self.said();
        said.asks.remove(&answer.seq);
        if let Some(waiting) = said.waiting.remove(&answer.seq) {
            let _ = waiting.send(answer.response);
        }
    }

    pub fn stop(&self) {
        lock(&self.pty).shutdown();
    }

    fn said(&self) -> MutexGuard<'_, Said> {
        lock(&self.said)
    }

    fn keep_output(&self, mut output: impl Read) {
        let mut chunk = vec![0; CHUNK_BYTES];
        while let Ok(read @ 1..) = output.read(&mut chunk) {
            self.said().keep(&chunk[..read]);
            self.more.notify_all();
        }
    }

    fn watch_agent(&self) {
        let mut next_reading = Instant::now();
        let code = loop {
            if let Ok(Some(status)) = lock(&self.pty).child().try_wait() {
                break status.exit_code();
            }
            if Instant::now() >= next_reading {
                self.read_agent();
                let is_known = self
                    .said()
                    .agent
                    .as_ref()
                    .is_some_and(|agent| agent.session.is_some());
                // The pane that takes over here waits for it.
                next_reading = Instant::now() + if is_known { READING } else { EXIT_CHECK };
            }
            std::thread::sleep(EXIT_CHECK);
        };
        // Its last output may still be on its way through the terminal.
        std::thread::sleep(EXIT_CHECK);
        self.stop();
        self.said().exited = Some(Some(code));
        self.more.notify_all();
    }

    fn read_agent(&self) {
        let agent = hosted_agent(self.foreground.foreground_pgid());
        let mut said = self.said();
        if agent.is_none() || said.agent == agent {
            return;
        }
        said.agent = agent;
        said.agent_changes += 1;
        drop(said);
        self.more.notify_all();
    }
}

impl Said {
    fn keep(&mut self, output: &[u8]) {
        self.output.extend(output);
        let excess = self.output.len().saturating_sub(KEPT_OUTPUT_BYTES);
        self.output.drain(..excess);
        self.dropped += excess as u64;
    }

    fn ask(&mut self, what: Asked) -> u64 {
        self.last_ask += 1;
        self.asks.insert(self.last_ask, what);
        if self.asks.len() > KEPT_ASKS {
            self.asks.pop_first();
        }
        self.last_ask
    }

    fn after(&mut self, cursor: &mut Cursor) -> Vec<Frame> {
        let mut frames = Vec::new();
        for (&seq, what) in self.asks.range(cursor.ask + 1..) {
            let what = what.clone();
            frames.push(Frame::Signal(Signal::Ask(Ask { seq, what })));
        }
        cursor.ask = self.last_ask;
        if let Some(agent) = &self.agent {
            if cursor.agent_changes != self.agent_changes {
                frames.push(Frame::Signal(Signal::Agent(agent.clone())));
                cursor.agent_changes = self.agent_changes;
            }
        }
        cursor.output = cursor.output.max(self.dropped);
        let skipped = (cursor.output - self.dropped) as usize;
        let chunk: Vec<u8> = self
            .output
            .iter()
            .skip(skipped)
            .take(CHUNK_BYTES)
            .copied()
            .collect();
        cursor.output += chunk.len() as u64;
        self.shown = self.shown.max(cursor.output);
        match (chunk.is_empty(), self.exited) {
            (false, _) => frames.push(Frame::Bytes(chunk)),
            (true, Some(code)) => frames.push(Frame::Signal(Signal::Exited { code })),
            (true, None) => {}
        }
        frames
    }
}

/// The account's interactive login shell, of any kind, which leaves its place to helm, and
/// helm to the agent.
fn agent_command(opening: &Opening, helm_exe: &Path) -> Result<CommandBuilder> {
    let mut command = login_shell_command(shell_program(), &opening.cwd);
    let run = [&helm_exe.to_string_lossy(), "host", "run"].map(shell_single_quote);
    let argv = opening.argv.iter().map(|word| shell_single_quote(word));
    let run: Vec<_> = run.into_iter().chain(argv).collect();
    command.args(["-i", "-c", &format!("exec {}", run.join(" "))]);
    let environment = &opening.environment;
    command.env(AGENT_ENV, serde_json::to_string(environment)?);
    let account_home = environment.variables.get(HOME).and_then(|_| account_home());
    if let Some(home) = account_home {
        command.env(HOME, home);
    }
    Ok(command)
}

/// Whatever `HOME` says.
fn account_home() -> Option<PathBuf> {
    let account = unsafe { libc::getpwuid(libc::getuid()).as_ref() }?;
    let home = unsafe { CStr::from_ptr(account.pw_dir) };
    Some(PathBuf::from(OsStr::from_bytes(home.to_bytes())))
}

fn hosted_agent(foreground: Option<i32>) -> Option<HostedAgent> {
    let (pid, program) = probe::foreground_agent_pid(foreground?)?;
    let claude = ClaudeProcess::read(pid)?;
    Some(HostedAgent {
        program: program.to_owned(),
        started: probe::started(pid),
        session: read_session_file(&claude.config, pid),
        config: claude.config,
        compact_window: claude.compact_window,
        is_signing_in: claude_code::is_sign_in(&probe::argv(pid)),
    })
}

fn pty_size(GridSize { rows, cols }: GridSize) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(frames: &[Frame]) -> Vec<u8> {
        let output = frames.iter().filter_map(|frame| match frame {
            Frame::Bytes(bytes) => Some(bytes.as_slice()),
            Frame::Signal(_) => None,
        });
        output.collect::<Vec<_>>().concat()
    }

    #[test]
    fn output_past_what_is_kept_starts_later_at_its_own_offset() {
        let mut said = Said::default();
        said.keep(b"lost");
        said.keep(&vec![b'x'; KEPT_OUTPUT_BYTES]);
        let mut cursor = Cursor::default();

        let frames = said.after(&mut cursor);

        assert_eq!(bytes(&frames), vec![b'x'; CHUNK_BYTES]);
        assert_eq!(cursor.output, 4 + CHUNK_BYTES as u64);
    }

    #[test]
    fn an_ask_is_sent_to_each_new_pane_until_it_is_answered() {
        let mut said = Said::default();
        let first = said.ask(Asked::Withdrawn { seq: 9 });
        said.ask(Asked::Withdrawn { seq: 10 });
        let sent = |said: &mut Said, cursor: &mut Cursor| said.after(cursor).len();
        let mut cursor = Cursor::default();
        assert_eq!(sent(&mut said, &mut cursor), 2);
        assert_eq!(sent(&mut said, &mut cursor), 0);

        said.asks.remove(&first);

        assert_eq!(sent(&mut said, &mut Cursor::default()), 1);
    }

    #[test]
    fn the_exit_is_told_after_the_last_output() {
        let mut said = Said::default();
        said.keep(b"bye");
        said.exited = Some(Some(2));
        let mut cursor = Cursor::default();

        assert_eq!(said.after(&mut cursor), [Frame::Bytes(b"bye".to_vec())]);
        let exited = Frame::Signal(Signal::Exited { code: Some(2) });
        assert_eq!(said.after(&mut cursor), [exited]);
    }
}
