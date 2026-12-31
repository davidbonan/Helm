//! `helm host attach <session>` (specs/hosts.md §8): the terminal of a session a host runs,
//! in a pane of this Mac. It comes back by itself when the link does, and stands in for the
//! session with this Mac's helm.

use std::collections::{BTreeMap, HashMap};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::given::Given;
use super::hosted::HostNews;
use super::last_words::LastWords;
use super::ssh::LinkError;
use super::wire::{Answer, Ask, Asked, Attached, Attaching, Frame, Reply, Request, Signal};
use super::Host;
use crate::terminal::sizing::GridSize;

const RETRIES: [Duration; 4] = [
    Duration::from_millis(200),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(3),
];
/// Past it, an answer lost with the link is asked again rather than sent again.
const KEPT_ANSWERS: usize = 1_000;
/// Asks the terminal for its status, answered after all it was asked before.
const STATUS_QUERY: &[u8] = b"\x1b[5n";
const STATUS_ANSWER: &[u8] = b"\x1b[0n";
const STATUS_PATIENCE: Duration = Duration::from_secs(2);
/// The line that attached the pane is no part of the session.
const FRESH_SCREEN: &[u8] = b"\x1b[H\x1b[2J\x1b[3J";
/// A helm that quits closes its pane right after its socket.
const HELM_CHECK: Duration = Duration::from_millis(300);
const LAST_WORDS: Duration = Duration::from_secs(2);
/// What a full-screen program that did not end by itself leaves on: its screen, the
/// mouse, bracketed paste, keyboard modes, a hidden cursor.
const LEAVE_PROGRAM: &str =
    "\x1b[?1049l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[<u\x1b[?25h\x1b[0m\r\n";

/// The session's command returned `Some` code, or its end was never told.
type Ending = Option<u32>;

/// Runs until the session ends; the exit code of its agent.
pub fn attach(host: &Host, session: &str) -> i32 {
    let terminal = match RawTerminal::enter() {
        Ok(terminal) => terminal,
        Err(err) => {
            eprintln!("helm: attach needs a terminal: {err}");
            return 1;
        }
    };
    let bridge = Arc::new(Bridge::default());
    follow_keys(&bridge, Given::to(host.clone()));
    follow_size(&bridge);
    let pane = PaneAsks::spawn(Arc::clone(&bridge), host.clone());
    let mut screen = Screen::default();
    let mut failures = 0;
    let ending = loop {
        match reach(host, session, screen.shown) {
            Ok(None) => break Err("the session is over: the host restarted".to_owned()),
            Ok(Some(channel)) => {
                failures = 0;
                pane.tell(HostNews::Reached);
                if let Some(ending) = bridge.show(channel, &mut screen, &pane) {
                    break Ok(ending);
                }
            }
            Err(LinkError::Failed(why)) if screen.shown.is_none() => break Err(why),
            Err(_) => {}
        }
        pane.tell(HostNews::OutOfReach);
        std::thread::sleep(RETRIES[failures.min(RETRIES.len() - 1)]);
        failures += 1;
    };
    drop(terminal);
    match ending {
        Ok(code) => {
            let code = code.and_then(|code| i32::try_from(code).ok()).unwrap_or(1);
            pane.finish((code != 0).then(|| screen.said.told()).flatten());
            code
        }
        Err(why) => {
            if screen.shown.is_some() {
                print!("{LEAVE_PROGRAM}");
            }
            println!("helm: {why}");
            pane.finish(Some(why));
            1
        }
    }
}

/// What the pane shows of the session.
#[derive(Default)]
struct Screen {
    /// How much of its output, once some is.
    shown: Option<u64>,
    said: LastWords,
}

/// The terminal of a session.
pub(super) struct Channel {
    pub(super) ssh: Child,
    typed: ChildStdin,
    pub(super) frames: BufReader<ChildStdout>,
    attached: Attached,
}

/// `None` when the session is over: its service does not know it, or ended with it.
pub(super) fn reach(
    host: &Host,
    session: &str,
    shown: Option<u64>,
) -> Result<Option<Channel>, LinkError> {
    let mut service = host.service()?;
    let attaching = Attaching {
        session: session.to_owned(),
        size: terminal_size().unwrap_or(GridSize { rows: 24, cols: 80 }),
        shown,
    };
    match service.ask(&Request::Attach(attaching))? {
        Reply::Attached(attached) => {
            let (ssh, typed, frames) = service.into_channel();
            Ok(Some(Channel {
                ssh,
                typed,
                frames,
                attached,
            }))
        }
        Reply::Unknown | Reply::Unserved => Ok(None),
        reply => Err(reply.into()),
    }
}

/// The pane's side of the channel, whatever the state of the link.
#[derive(Default)]
struct Bridge {
    typed: Mutex<Option<ChildStdin>>,
    replay: Mutex<Option<Replay>>,
}

/// A new pane is shown output another one answered already: what its terminal answers
/// meanwhile must not reach the agent.
struct Replay {
    since: Instant,
    tail: Vec<u8>,
}

impl Bridge {
    fn send(&self, frame: &Frame) {
        let mut typed = lock(&self.typed);
        let sent = typed.as_mut().map(|channel| frame.write_to(channel));
        if matches!(sent, Some(Err(_))) {
            *typed = None;
        }
    }

    fn type_in(&self, keys: &[u8]) {
        let mut replay = lock(&self.replay);
        let Some(replaying) = replay.as_mut() else {
            drop(replay);
            return self.send(&Frame::Bytes(keys.to_vec()));
        };
        let is_late = replaying.since.elapsed() > STATUS_PATIENCE;
        let after = if is_late {
            Some(keys.to_vec())
        } else {
            replaying.after_answers(keys)
        };
        let Some(after) = after else {
            return;
        };
        *replay = None;
        drop(replay);
        if !after.is_empty() {
            self.send(&Frame::Bytes(after));
        }
    }

    /// Shows the channel's output until it ends: the session's end, or `None`.
    fn show(&self, mut channel: Channel, screen: &mut Screen, pane: &PaneAsks) -> Option<Ending> {
        let attached = &channel.attached;
        let mut terminal = io::stdout().lock();
        let mut position = attached.from;
        let mut replayed_until = None;
        if screen.shown.is_none() {
            let _ = terminal.write_all(FRESH_SCREEN);
        }
        if screen.shown.is_none() && attached.answered > attached.from {
            *lock(&self.replay) = Some(Replay {
                since: Instant::now(),
                tail: Vec::new(),
            });
            replayed_until = Some(attached.answered);
        }
        *lock(&self.typed) = Some(channel.typed);
        let ending = loop {
            match Frame::read_from(&mut channel.frames) {
                Ok(Some(Frame::Bytes(output))) => {
                    let _ = terminal.write_all(&output).and_then(|()| terminal.flush());
                    position += output.len() as u64;
                    screen.shown = Some(position);
                    screen.said.hear(&output);
                    if replayed_until.is_some_and(|until| position >= until) {
                        replayed_until = None;
                        let query = terminal.write_all(STATUS_QUERY);
                        let _ = query.and_then(|()| terminal.flush());
                    }
                }
                Ok(Some(Frame::Signal(Signal::Ask(ask)))) => pane.pass_on(ask),
                Ok(Some(Frame::Signal(Signal::Agent(agent)))) => {
                    pane.tell(HostNews::Agent { agent });
                }
                Ok(Some(Frame::Signal(Signal::Exited { code }))) => break Some(code),
                Ok(Some(Frame::Signal(_))) => {}
                Ok(None) | Err(_) => break None,
            }
        };
        *lock(&self.typed) = None;
        let _ = channel.ssh.kill();
        let _ = channel.ssh.wait();
        ending
    }
}

impl Replay {
    /// The keys typed after the terminal's last answer, once it came.
    fn after_answers(&mut self, keys: &[u8]) -> Option<Vec<u8>> {
        self.tail.extend(keys);
        let end = self
            .tail
            .windows(STATUS_ANSWER.len())
            .position(|window| window == STATUS_ANSWER)?;
        Some(self.tail.split_off(end + STATUS_ANSWER.len()))
    }
}

fn follow_keys(bridge: &Arc<Bridge>, mut given: Given) {
    let bridge = Arc::clone(bridge);
    std::thread::spawn(move || {
        let mut keys = [0; 4096];
        while let Ok(read @ 1..) = io::stdin().lock().read(&mut keys) {
            bridge.type_in(&given.typed(&keys[..read]));
        }
        // The pane is gone.
        std::process::exit(0);
    });
}

static RESIZES: AtomicI32 = AtomicI32::new(-1);

extern "C" fn note_resize(_: libc::c_int) {
    let pipe = RESIZES.load(Ordering::Relaxed);
    unsafe { libc::write(pipe, b"!".as_ptr().cast(), 1) };
}

fn follow_size(bridge: &Arc<Bridge>) {
    let Ok((mut resizes, noted)) = io::pipe() else {
        return;
    };
    RESIZES.store(noted.as_raw_fd(), Ordering::Relaxed);
    std::mem::forget(noted);
    unsafe {
        libc::signal(
            libc::SIGWINCH,
            note_resize as *const () as libc::sighandler_t,
        )
    };
    let bridge = Arc::clone(bridge);
    std::thread::spawn(move || {
        let mut note = [0; 64];
        while let Ok(1..) = resizes.read(&mut note) {
            if let Some(size) = terminal_size() {
                bridge.send(&Frame::Signal(Signal::Resize { size }));
            }
        }
    });
}

fn terminal_size() -> Option<GridSize> {
    let mut size = std::mem::MaybeUninit::<libc::winsize>::zeroed();
    let read = unsafe { libc::ioctl(libc::STDIN_FILENO, libc::TIOCGWINSZ, size.as_mut_ptr()) };
    if read != 0 {
        return None;
    }
    let size = unsafe { size.assume_init() };
    (size.ws_row > 0 && size.ws_col > 0).then_some(GridSize {
        rows: size.ws_row,
        cols: size.ws_col,
    })
}

/// Every key goes to the host as typed, as long as this lives.
struct RawTerminal {
    before: libc::termios,
}

impl RawTerminal {
    fn enter() -> io::Result<Self> {
        let mut before = std::mem::MaybeUninit::<libc::termios>::zeroed();
        if unsafe { libc::tcgetattr(libc::STDIN_FILENO, before.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let before = unsafe { before.assume_init() };
        let mut raw = before;
        unsafe { libc::cfmakeraw(&mut raw) };
        if unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { before })
    }
}

impl Drop for RawTerminal {
    fn drop(&mut self) {
        unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &self.before) };
    }
}

/// The session as this Mac's helm sees it: its asks and its news, under this pane's name.
struct PaneAsks {
    lines: Sender<Line>,
    relay: Option<JoinHandle<()>>,
}

enum Line {
    Ask(Ask),
    News(HostNews),
}

/// Where this pane's helm listens.
#[derive(Clone)]
struct Helm {
    socket: PathBuf,
    pane: u64,
}

impl PaneAsks {
    fn spawn(bridge: Arc<Bridge>, host: Host) -> Self {
        let (lines, received) = mpsc::channel();
        let relay = Helm::of_this_pane().map(|helm| {
            std::thread::spawn(move || relay_in_order(&received, (&helm, &host), &bridge))
        });
        Self { lines, relay }
    }

    /// Tells the session is over, once all it said was passed on.
    fn finish(self, why: Option<String>) {
        self.tell(HostNews::Ended { why });
        drop(self.lines);
        let deadline = Instant::now() + LAST_WORDS;
        while self
            .relay
            .as_ref()
            .is_some_and(|relay| !relay.is_finished())
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn pass_on(&self, ask: Ask) {
        let _ = self.lines.send(Line::Ask(ask));
    }

    fn tell(&self, news: HostNews) {
        let _ = self.lines.send(Line::News(news));
    }
}

impl Helm {
    fn of_this_pane() -> Option<Self> {
        Some(Self {
            socket: std::env::var_os(crate::ipc::SOCKET_ENV)?.into(),
            pane: std::env::var(crate::terminal::pane::PANE_ENV)
                .ok()?
                .parse()
                .ok()?,
        })
    }

    fn send(&self, mut request: Value) -> io::Result<UnixStream> {
        if request.get("pane").is_some() {
            request["pane"] = json!(self.pane);
        }
        if request["op"] == "hook" {
            request["from_host"] = json!(true);
        }
        let mut stream = UnixStream::connect(&self.socket)?;
        writeln!(stream, "{request}")?;
        Ok(stream)
    }

    /// Without an answer, helm may have ended: the next one is to be asked again.
    fn has_ended(&self) -> bool {
        std::thread::sleep(HELM_CHECK);
        UnixStream::connect(&self.socket).is_err()
    }
}

fn response(stream: &UnixStream) -> Value {
    let mut line = String::new();
    let _ = BufReader::new(stream).read_line(&mut line);
    serde_json::from_str(&line).unwrap_or(Value::Null)
}

fn relay_in_order(lines: &Receiver<Line>, (helm, host): (&Helm, &Host), bridge: &Arc<Bridge>) {
    let answers = Arc::new(Mutex::new(BTreeMap::<u64, Value>::new()));
    let waiting = Arc::new(Mutex::new(HashMap::<u64, UnixStream>::new()));
    let mut last = 0;
    for line in lines {
        let Ask { seq, what } = match line {
            Line::Ask(ask) => ask,
            Line::News(news) => {
                let pane = helm.pane;
                let news = crate::ipc::Request::Hosted { pane, news };
                if let Ok(stream) = serde_json::to_value(news).map(|news| helm.send(news)) {
                    let _ = stream.map(|stream| response(&stream));
                }
                continue;
            }
        };
        let answer = {
            let (answers, bridge) = (Arc::clone(&answers), Arc::clone(bridge));
            move |response: Value| {
                bridge.send(&Frame::Signal(Signal::Answer(Answer {
                    seq,
                    response: response.clone(),
                })));
                let mut answers = lock(&answers);
                answers.insert(seq, response);
                if answers.len() > KEPT_ANSWERS {
                    answers.pop_first();
                }
            }
        };
        if seq <= last {
            // Asked again after a cut: answered already, or helm still has it.
            let given = lock(&answers).get(&seq).cloned();
            if let Some(given) = given {
                answer(given);
            }
            continue;
        }
        last = seq;
        match what {
            Asked::Helm {
                request,
                waits: false,
            } => {
                let stream = helm.send(request);
                let response = stream.map_or(Value::Null, |stream| response(&stream));
                if response.is_null() && helm.has_ended() {
                    continue;
                }
                answer(response);
            }
            Asked::Helm { request, .. } => match helm.send(request) {
                Ok(stream) => {
                    if let Ok(kept) = stream.try_clone() {
                        lock(&waiting).insert(seq, kept);
                    }
                    let (waiting, helm) = (Arc::clone(&waiting), helm.clone());
                    std::thread::spawn(move || {
                        let response = response(&stream);
                        let is_withdrawn = lock(&waiting).remove(&seq).is_none();
                        if response.is_null() && !is_withdrawn && helm.has_ended() {
                            return;
                        }
                        answer(response);
                    });
                }
                Err(_) if helm.has_ended() => {}
                Err(_) => answer(Value::Null),
            },
            Asked::Files { files } => {
                let given = Given::to(host.clone());
                std::thread::spawn(move || {
                    given.lend(&files);
                    answer(Value::Null);
                });
            }
            Asked::Written { files } => {
                let given = Given::to(host.clone());
                std::thread::spawn(move || {
                    given.take_back(&files);
                    answer(Value::Null);
                });
            }
            Asked::Withdrawn { seq } => {
                if let Some(stream) = lock(&waiting).remove(&seq) {
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                }
                answer(Value::Null);
            }
        }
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

    #[test]
    fn a_replay_drops_the_terminals_answers_and_keeps_the_keys_typed_after() {
        let mut replay = Replay {
            since: Instant::now(),
            tail: Vec::new(),
        };

        assert_eq!(replay.after_answers(b"\x1b[?62;c\x1b[0"), None);
        assert_eq!(replay.after_answers(b"nhello"), Some(b"hello".to_vec()));
    }
}
