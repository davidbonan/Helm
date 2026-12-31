//! Where the session of each pane runs, and its way from there (specs/hosts.md §2, §9.1).
//! The one in a pane is left alone until the one to replace it, in a terminal nobody sees
//! yet, is up: then it has the pane.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SendError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::departure::Departure;
use super::following::{FollowNews, Following};
use super::hosted::HostedPanes;
use super::hosting::Hosting;
use super::moving::{Move, Moved, Stayed, Step};
use super::post_create::PostCreate;
use super::setup::environment::AGENT_ENV;
use super::setup::login_shell::LoginShell;
use super::ssh::LinkError;
use super::{copy, Host, HOST_ENV};
use crate::agent_watch::claude_session::{read_session, ClaudeProcess};
use crate::agent_watch::probe;
use crate::terminal::pane::{Pane, PaneUid, TypedCommand};
use crate::terminal::sizing::GridSize;

/// Past it, the terminal is shown as it is: Claude may ask something there.
const START_PATIENCE: Duration = Duration::from_secs(20);
/// A session closed while the host is out of reach is stopped once it answers.
const STOP_AGAIN: Duration = Duration::from_secs(30);
const FINISH_CHECK: Duration = Duration::from_millis(20);

/// Where the session of a pane is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Here,
    Leaving(Step),
    There { is_out_of_reach: bool },
    Returning,
}

/// What became of the session of a pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It runs where the user chose, and has the pane; not `ready`, its terminal waits
    /// for the user.
    Settled { is_ready: bool },
    /// It stays where it was, and why it does not go to `host`, or come back from it.
    Stayed { host: String, why: String },
    /// It stays on `host`: its first message was sent there as it came back.
    Begun { host: String },
    /// It ended there: the pane is its shell's again.
    Ended,
}

impl Outcome {
    fn stayed(host: &Host, why: impl ToString) -> Self {
        Self::Stayed {
            host: host.name.clone(),
            why: why.to_string(),
        }
    }
}

/// Where a pane's session is to go, with what.
pub struct Leave {
    pub host: Host,
    pub root: PathBuf,
    /// The large ignored entries the user wants there.
    pub large: Vec<PathBuf>,
    pub extra_paths: Vec<PathBuf>,
    pub post_create: Option<PostCreate>,
}

/// What a host has to tell of the worktree at `root`.
pub struct WorktreeNews {
    pub host: Host,
    pub root: PathBuf,
    pub news: FollowNews,
}

pub struct Switches {
    hosted: HostedPanes,
    /// By the key of each host.
    hostings: HashMap<String, Arc<Mutex<Hosting>>>,
    tell: Sender<WorktreeNews>,
    news: Receiver<WorktreeNews>,
    panes: HashMap<PaneUid, Switch>,
    endings: Vec<JoinHandle<()>>,
}

enum Switch {
    /// The move is given up once `told` is dropped.
    Leaving {
        host: Host,
        step: Step,
        told: Receiver<Told>,
    },
    Arriving(Successor, HostedSession),
    There(HostedSession),
    Returning(Successor, HostedSession),
}

enum Told {
    Step(Step),
    Moved(Box<HostedSession>),
    Stayed(String),
}

/// A session the host runs for a pane.
struct HostedSession {
    host: Host,
    name: String,
    departure: Departure,
    following: Following,
}

/// The terminal to have the pane next.
struct Successor {
    pane: Pane,
    since: Instant,
}

impl Switches {
    /// `hosted` is told of the sessions by their panes.
    pub fn new(hosted: HostedPanes) -> Self {
        let (tell, news) = mpsc::channel();
        Self {
            hosted,
            hostings: HashMap::new(),
            tell,
            news,
            panes: HashMap::new(),
            endings: Vec::new(),
        }
    }

    pub fn position(&self, pane: PaneUid) -> Position {
        match self.panes.get(&pane) {
            None => Position::Here,
            Some(Switch::Leaving { step, .. }) => Position::Leaving(*step),
            Some(Switch::Arriving(..)) => Position::Leaving(Step::Starting),
            Some(Switch::There(_)) => Position::There {
                is_out_of_reach: self
                    .hosted
                    .get(pane.get())
                    .is_some_and(|hosted| hosted.is_out_of_reach),
            },
            Some(Switch::Returning(..)) => Position::Returning,
        }
    }

    /// The one that runs the session of `pane`, or is on its way to or from it.
    pub fn host(&self, pane: PaneUid) -> Option<&Host> {
        match self.panes.get(&pane)? {
            Switch::Leaving { host, .. } => Some(host),
            Switch::Arriving(_, session)
            | Switch::There(session)
            | Switch::Returning(_, session) => Some(&session.host),
        }
    }

    /// The panes [`Self::settle`] is to be called for.
    pub fn turned(&self) -> Vec<PaneUid> {
        self.panes.keys().copied().collect()
    }

    /// The worktrees sessions of a host work in, once each of them started.
    pub fn worktrees(&self) -> impl Iterator<Item = (&Host, &Path)> {
        self.panes.values().filter_map(|switch| match switch {
            Switch::Leaving { .. } => None,
            Switch::Arriving(_, session)
            | Switch::There(session)
            | Switch::Returning(_, session) => {
                Some((&session.host, session.departure.setup.root.as_path()))
            }
        })
    }

    /// Something is on its way: [`Self::settle`] is not to wait for an event.
    pub fn is_moving(&self) -> bool {
        let mut switches = self.panes.values();
        switches.any(|switch| !matches!(switch, Switch::There(_)))
    }

    /// What became of the followed worktrees since last asked.
    pub fn news(&self) -> Vec<WorktreeNews> {
        self.news.try_iter().collect()
    }

    /// Copies here the large `files` a session made in the worktree at `root`.
    pub fn bring(&self, host: Host, root: PathBuf, files: Vec<PathBuf>) {
        let tell = self.tell.clone();
        std::thread::spawn(move || {
            let brought = match copy::bring_newer(&host, &root, &files) {
                Ok(brought) if brought.is_whole => Ok(files),
                Ok(_) => Err("some could not be read there".to_owned()),
                Err(why) => Err(why.to_string()),
            };
            let news = FollowNews::Brought(brought);
            let _ = tell.send(WorktreeNews { host, root, news });
        });
    }

    fn hosting(&mut self, host: &Host) -> Arc<Mutex<Hosting>> {
        let hosting = self.hostings.entry(host.ssh.key()).or_insert_with(|| {
            let (tell, host) = (self.tell.clone(), host.clone());
            let hosting = Hosting::new(move |root, news| {
                let (host, root) = (host.clone(), root.to_owned());
                let _ = tell.send(WorktreeNews { host, root, news });
            });
            Arc::new(Mutex::new(hosting))
        });
        Arc::clone(hosting)
    }

    /// Sends the agent `pane` runs to its host, `wake` called as it advances.
    pub fn leave(&mut self, pane: &Pane, leave: Leave, wake: impl Fn() + Send + 'static) {
        let agent = pane.foreground_pgid().and_then(probe::foreground_agent_pid);
        let Some((pid, _)) = agent else {
            return;
        };
        let size = pane.size();
        let host = leave.host.clone();
        let hosting = self.hosting(&host);
        let (tell, told) = mpsc::channel();
        std::thread::spawn(move || {
            let say = |said| {
                let heard = tell.send(said);
                wake();
                heard
            };
            let done = leave.run((pid, size), &hosting, |step| say(Told::Step(step)).is_ok());
            if let Err(SendError(Told::Moved(session))) = say(done) {
                session.end();
            }
        });
        let step = Step::Connecting;
        self.panes
            .insert(pane.uid(), Switch::Leaving { host, step, told });
    }

    /// Starts the session of `pane` again on this Mac, as it was.
    pub fn come_back(&mut self, pane: &Pane) -> Option<Outcome> {
        let uid = pane.uid();
        let session = match self.panes.remove(&uid)? {
            Switch::There(session) => session,
            other => {
                self.panes.insert(uid, other);
                return None;
            }
        };
        match session.again_here(pane) {
            Ok(successor) => {
                self.panes
                    .insert(uid, Switch::Returning(successor, session));
                None
            }
            Err(err) => {
                let stayed = Outcome::stayed(&session.host, err);
                self.panes.insert(uid, Switch::There(session));
                Some(stayed)
            }
        }
    }

    /// The session of `pane` stays where it is.
    pub fn give_up(&mut self, pane: PaneUid) {
        match self.panes.remove(&pane) {
            Some(Switch::Arriving(_, session)) => {
                self.hosted.forget(pane.get());
                self.end(session);
            }
            Some(Switch::Returning(_, session) | Switch::There(session)) => {
                self.panes.insert(pane, Switch::There(session));
            }
            Some(Switch::Leaving { .. }) | None => {}
        }
    }

    /// Brings the switch of `pane` forward: the session it waits for has it once up.
    pub fn settle(&mut self, pane: &mut Pane) -> Option<Outcome> {
        let uid = pane.uid();
        match self.panes.remove(&uid)? {
            Switch::Leaving { host, step, told } => self.follow_move(pane, (host, step), told),
            Switch::Arriving(successor, session) => {
                let hosted = self.hosted.get(uid.get()).unwrap_or_default();
                if hosted.has_ended {
                    self.hosted.forget(uid.get());
                    let ended = || "Claude Code ended as it started there".to_owned();
                    let why = hosted.why_it_ended.unwrap_or_else(ended);
                    let stayed = Outcome::stayed(&session.host, why);
                    self.end(session);
                    return Some(stayed);
                }
                let is_ready = hosted.session_id().is_some() && successor.pane.takes_pastes();
                let is_signing_in = hosted.agent.is_some_and(|agent| agent.is_signing_in);
                if !is_ready && !is_signing_in && successor.since.elapsed() < START_PATIENCE {
                    self.panes.insert(uid, Switch::Arriving(successor, session));
                    return None;
                }
                *pane = successor.pane;
                self.panes.insert(uid, Switch::There(session));
                Some(Outcome::Settled { is_ready })
            }
            Switch::There(session) => {
                let has_ended = self
                    .hosted
                    .get(uid.get())
                    .is_some_and(|hosted| hosted.has_ended);
                if !has_ended {
                    self.panes.insert(uid, Switch::There(session));
                    return None;
                }
                self.hosted.forget(uid.get());
                self.end(session);
                Some(Outcome::Ended)
            }
            Switch::Returning(_, session) if self.has_begun(uid) => {
                let host = session.host.name.clone();
                self.panes.insert(uid, Switch::There(session));
                Some(Outcome::Begun { host })
            }
            Switch::Returning(successor, session) => {
                let is_ready = successor.runs_an_agent();
                if !is_ready && successor.since.elapsed() < START_PATIENCE {
                    self.panes
                        .insert(uid, Switch::Returning(successor, session));
                    return None;
                }
                *pane = successor.pane;
                self.hosted.forget(uid.get());
                self.end(session);
                Some(Outcome::Settled { is_ready })
            }
        }
    }

    fn has_begun(&self, pane: PaneUid) -> bool {
        let hosted = self.hosted.get(pane.get());
        hosted.is_some_and(|hosted| hosted.has_begun)
    }

    fn follow_move(
        &mut self,
        pane: &Pane,
        (host, mut step): (Host, Step),
        told: Receiver<Told>,
    ) -> Option<Outcome> {
        loop {
            match told.try_recv() {
                Ok(Told::Step(next)) => step = next,
                Ok(Told::Moved(session)) => return self.await_arrival(pane, *session),
                Ok(Told::Stayed(why)) => return Some(Outcome::stayed(&host, why)),
                Err(TryRecvError::Empty) => {
                    let switch = Switch::Leaving { host, step, told };
                    self.panes.insert(pane.uid(), switch);
                    return None;
                }
                Err(TryRecvError::Disconnected) => {
                    return Some(Outcome::stayed(&host, "the move stopped halfway"));
                }
            }
        }
    }

    fn await_arrival(&mut self, pane: &Pane, session: HostedSession) -> Option<Outcome> {
        let uid = pane.uid();
        let successor = match session.shown_in_place_of(pane) {
            Ok(successor) => successor,
            Err(err) => {
                let stayed = Outcome::stayed(&session.host, err);
                self.end(session);
                return Some(stayed);
            }
        };
        self.hosted.forget(uid.get());
        self.hosted.follow(uid.get(), session.following.clone());
        self.panes.insert(uid, Switch::Arriving(successor, session));
        None
    }

    /// Ends the sessions of the panes that are gone.
    pub fn retain(&mut self, live: &HashSet<PaneUid>) {
        let gone: Vec<_> = self
            .panes
            .extract_if(|uid, _| !live.contains(uid))
            .collect();
        for (uid, switch) in gone {
            self.hosted.forget(uid.get());
            self.close(switch);
        }
    }

    /// Ends them all, their last files back as far as `patience` allows.
    pub fn finish(&mut self, patience: Duration) {
        self.retain(&HashSet::new());
        let deadline = Instant::now() + patience;
        while !self.is_over() && Instant::now() < deadline {
            std::thread::sleep(FINISH_CHECK);
        }
    }

    fn is_over(&self) -> bool {
        let is_over =
            |hosting: &Arc<Mutex<Hosting>>| hosting.try_lock().is_ok_and(|held| held.is_over());
        self.endings.iter().all(JoinHandle::is_finished) && self.hostings.values().all(is_over)
    }

    fn close(&mut self, switch: Switch) {
        match switch {
            Switch::Leaving { .. } => {}
            Switch::Arriving(_, session)
            | Switch::There(session)
            | Switch::Returning(_, session) => self.end(session),
        }
    }

    fn end(&mut self, session: HostedSession) {
        self.endings.retain(|ending| !ending.is_finished());
        self.endings.push(std::thread::spawn(move || session.end()));
    }
}

impl Leave {
    fn run(
        self,
        (pid, size): (i32, GridSize),
        hosting: &Mutex<Hosting>,
        tell: impl Fn(Step) -> bool,
    ) -> Told {
        let shell = LoginShell::read(&self.host.home);
        let Some(mut departure) = Departure::of(pid, &self.root, &shell) else {
            return Told::Stayed("the session has ended".to_owned());
        };
        departure.setup.extra_paths = self.extra_paths;
        let moving = Move {
            host: &self.host,
            departure: &departure,
            shell: &shell,
            large: &self.large,
            post_create: self.post_create.as_ref(),
            size,
        };
        let mut hosting = hosting.lock().unwrap_or_else(PoisonError::into_inner);
        match moving.run(&mut hosting, tell) {
            Ok(Moved { session, following }) => Told::Moved(Box::new(HostedSession {
                host: self.host,
                name: session,
                departure,
                following,
            })),
            Err(Stayed::GivenUp) => Told::Stayed("the move was given up".to_owned()),
            Err(Stayed::Refused(why)) => Told::Stayed(why.to_string()),
        }
    }
}

impl HostedSession {
    fn shown_in_place_of(&self, pane: &Pane) -> anyhow::Result<Successor> {
        let host = serde_json::to_string(&self.host)?;
        let line = self.host.attach_line(&self.name);
        self.successor(pane, &line, (HOST_ENV, host))
    }

    fn again_here(&self, pane: &Pane) -> anyhow::Result<Successor> {
        let added = serde_json::to_string(&self.departure.environment)?;
        let line = self.host.run_line(&self.departure.argv);
        self.successor(pane, &line, (AGENT_ENV, added))
    }

    fn successor(
        &self,
        pane: &Pane,
        line: &str,
        (name, value): (&str, String),
    ) -> anyhow::Result<Successor> {
        let command = TypedCommand {
            cwd: &self.departure.cwd,
            line,
            prompt: None,
        };
        let home = self.host.home.to_string_lossy().into_owned();
        let env = BTreeMap::from([(name.to_owned(), value), ("HOME".to_owned(), home)]);
        Ok(Successor {
            pane: pane.successor(&command, &env)?,
            since: Instant::now(),
        })
    }

    /// Stopped there; what it wrote last comes back as its worktree stops being followed.
    fn end(self) {
        while let Err(LinkError::OutOfReach(_)) = self.host.stop(&self.name) {
            std::thread::sleep(STOP_AGAIN);
        }
    }
}

impl Successor {
    fn runs_an_agent(&self) -> bool {
        let agent = self.pane.foreground_pgid();
        let agent = agent.and_then(probe::foreground_agent_pid);
        let session = agent.and_then(|(pid, _)| {
            let claude = ClaudeProcess::read(pid)?;
            read_session(&claude.config, pid)
        });
        session.is_some() && self.pane.takes_pastes()
    }
}
