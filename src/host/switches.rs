//! Where the session of each pane runs, and its way from there (specs/hosts.md §2, §9.1).
//! The one in a pane is left alone until the one to replace it, in a terminal nobody sees
//! yet, is up: then it has the pane.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SendError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::departure::Departure;
use super::exchange::{ExchangeError, Side};
use super::following::{FollowNews, Following, SessionFiles};
use super::hosted::HostedPanes;
use super::hosting::Hosting;
use super::kept::{self, Ending, KeptSession, KeptSessions};
use super::moving::{Move, Stayed, Step};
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
/// How often a session the last helm left is looked for on its host.
const FIND_AGAIN: Duration = Duration::from_secs(5);
const FINISH_CHECK: Duration = Duration::from_millis(20);
/// A turn that ended may open another at once, and the transcript is written last.
const AT_REST: Duration = Duration::from_secs(1);
const MOVE_PACE: Duration = Duration::from_millis(50);
/// A turn may last for hours.
const WAITING_PACE: Duration = Duration::from_millis(500);
const REST_CHECK: Duration = Duration::from_millis(100);

/// Where the session of a pane is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Here,
    Leaving(Step),
    There { is_out_of_reach: bool },
    Returning(Step),
}

/// What the session of a pane is at, as its chat tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rest {
    /// Nothing was said in it yet: a new one in its place loses nothing.
    Untouched,
    /// It has a message of the user's to answer.
    Answering,
    /// Something else goes on in it.
    Busy,
    /// Between two turns, under this id of Claude Code's.
    Idle(String),
}

/// What became of the session of a pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It runs where the user chose, and has the pane; not `ready`, its terminal waits
    /// for the user.
    Settled { is_ready: bool },
    /// It stays where it was, and why it does not go to `host`, or come back from it.
    Stayed { host: String, why: String },
    /// It stays on `side`, where the user wrote to it as it left.
    Spoken { host: String, side: Side },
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
    /// The entry of the sidebar its tab is in.
    pub entry: PathBuf,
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
    kept: KeptSessions,
    /// By the key of each host.
    hostings: HashMap<String, Arc<Mutex<Hosting>>>,
    tell: Sender<WorktreeNews>,
    news: Receiver<WorktreeNews>,
    panes: HashMap<PaneUid, Switch>,
    /// Those whose session was written to once it was on its way.
    spoken: HashSet<PaneUid>,
    endings: Vec<JoinHandle<()>>,
}

enum Switch {
    /// The move is given up once `told` is dropped.
    Leaving {
        host: Host,
        step: Step,
        gate: Gate,
        told: Receiver<Told>,
    },
    Arriving(Successor, HostedSession),
    There(HostedSession),
    /// One the last helm left there, its pane already on it.
    Finding(KeptSession, Receiver<Found>),
    /// Asked back to this Mac.
    Recalled {
        session: HostedSession,
        step: Step,
        gate: Gate,
        told: Receiver<Told>,
    },
    Returning(Successor, HostedSession),
    /// Its host out of reach, it goes on here instead of there.
    GoingOn(Successor, Box<Switch>),
}

/// Lets a session go once it is at rest.
struct Gate {
    /// `None` once it went.
    opens: Option<Sender<Going>>,
    idle_since: Option<Instant>,
}

/// Claude Code's own id of the session to go on with, `None` for a new one.
type Going = Option<String>;

enum Found {
    NotYet,
    Session(Box<HostedSession>),
}

enum Told {
    Step(Step),
    Moved(Box<HostedSession>),
    /// Its last work is here.
    Brought(Going),
    Stayed(String),
}

impl Told {
    fn step(&self) -> Option<Step> {
        match self {
            Self::Step(step) => Some(*step),
            _ => None,
        }
    }
}

/// A session the host runs for a pane.
struct HostedSession {
    host: Host,
    name: String,
    /// The entry of the sidebar its tab is in.
    entry: PathBuf,
    /// What it went on with there.
    claude: Going,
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
    pub fn new(hosted: HostedPanes, kept: KeptSessions) -> Self {
        let (tell, news) = mpsc::channel();
        Self {
            hosted,
            kept,
            hostings: HashMap::new(),
            tell,
            news,
            panes: HashMap::new(),
            spoken: HashSet::new(),
            endings: Vec::new(),
        }
    }

    pub fn position(&self, pane: PaneUid) -> Position {
        match self.panes.get(&pane) {
            None => Position::Here,
            Some(Switch::Leaving { step, .. }) => Position::Leaving(*step),
            Some(Switch::Arriving(..)) => Position::Leaving(Step::Starting),
            Some(Switch::There(_) | Switch::Finding(..)) => Position::There {
                is_out_of_reach: self
                    .hosted
                    .get(pane.get())
                    .is_some_and(|hosted| hosted.is_out_of_reach),
            },
            Some(Switch::Recalled { step, .. }) => Position::Returning(*step),
            Some(Switch::Returning(..) | Switch::GoingOn(..)) => {
                Position::Returning(Step::Starting)
            }
        }
    }

    /// The session of `pane` left it already: what is said to it now is for the next one.
    pub fn has_gone(&self, pane: PaneUid) -> bool {
        self.panes.get(&pane).is_some_and(Switch::has_gone)
    }

    /// The one that runs the session of `pane`, or is on its way to or from it.
    pub fn host(&self, pane: PaneUid) -> Option<&Host> {
        match self.panes.get(&pane)? {
            Switch::Leaving { host, .. } => Some(host),
            switch => Some(switch.worktree()?.0),
        }
    }

    /// The panes [`Self::settle`] is to be called for.
    pub fn turned(&self) -> Vec<PaneUid> {
        self.panes.keys().copied().collect()
    }

    /// The worktrees sessions of a host work in, once each of them started.
    pub fn worktrees(&self) -> impl Iterator<Item = (&Host, &Path)> {
        self.panes.values().filter_map(Switch::worktree)
    }

    /// How often [`Self::settle`] is to be called without an event, while something is on
    /// its way.
    pub fn pace(&self) -> Option<Duration> {
        let paces = self.panes.values().filter_map(|switch| match switch {
            Switch::There(_) | Switch::Finding(..) => None,
            Switch::Leaving { step, .. } | Switch::Recalled { step, .. }
                if *step == Step::AwaitingTurn && !switch.has_gone() =>
            {
                Some(WAITING_PACE)
            }
            _ => Some(MOVE_PACE),
        });
        paces.min()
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
        let (gate, opened) = Gate::shut();
        std::thread::spawn(move || {
            let said = Cell::new(None);
            let say = |told: Told| {
                let step = told.step();
                let is_known = step.is_some() && said.replace(step) == step;
                let heard = tell.send(told);
                if !is_known {
                    wake();
                }
                heard
            };
            let tell = |step| say(Told::Step(step)).is_ok();
            let done = leave.run((pid, size), (&hosting, &opened), tell);
            if let Err(SendError(Told::Moved(session))) = say(done) {
                kept::stop(&session.host, &session.name);
            }
        });
        let step = Step::Connecting;
        self.panes.insert(
            pane.uid(),
            Switch::Leaving {
                host,
                step,
                gate,
                told,
            },
        );
    }

    /// The session of `pane` is at `rest`: it goes between two turns only.
    pub fn hear(&mut self, pane: PaneUid, rest: Rest) {
        let Some(switch) = self.panes.get_mut(&pane) else {
            return;
        };
        // Of a host out of reach, the turn it was in is all that is known.
        let is_heard = !matches!(switch, Switch::GoingOn(..));
        if is_heard && switch.has_gone() && rest == Rest::Answering {
            self.spoken.insert(pane);
        }
        if let Switch::Leaving { gate, .. } | Switch::Recalled { gate, .. } = switch {
            gate.hear(rest);
        }
    }

    /// The sessions the last helm left on the hosts, for a pane each: until then, none is
    /// stopped as one nobody has. Those the user was done with are stopped.
    pub fn left_there(&mut self) -> Vec<KeptSession> {
        let (ended, left): (Vec<_>, Vec<_>) = self
            .kept
            .all()
            .into_iter()
            .partition(|session| session.ending.is_some());
        for KeptSession {
            host,
            name,
            root,
            ending,
            ..
        } in ended
        {
            match ending {
                Some(Ending::LeftBehind) => self.leave_behind((host, name), root),
                _ => self.stop(host, name),
            }
        }
        for session in &left {
            let hosting = self.hosting(&session.host);
            let mut hosting = hosting.lock().unwrap_or_else(PoisonError::into_inner);
            hosting.started(session.name.clone());
        }
        left
    }

    /// `pane` is on `session`, one of [`Self::left_there`]; `wake` is called once all of it
    /// is known again.
    pub fn find_again(
        &mut self,
        pane: PaneUid,
        session: KeptSession,
        wake: impl Fn() + Send + 'static,
    ) {
        self.hosted.go_on(pane.get());
        let hosting = self.hosting(&session.host);
        let (tell, found) = mpsc::channel();
        let (sought, news) = (session.clone(), self.tell.clone());
        std::thread::spawn(move || {
            let mut told = None;
            while tell.send(Found::NotYet).is_ok() {
                match sought.found(&hosting) {
                    Ok(Some(session)) => {
                        let _ = tell.send(Found::Session(Box::new(session)));
                        return wake();
                    }
                    // Its pane tells it is over.
                    Ok(None) => return,
                    Err(ExchangeError::Link(LinkError::OutOfReach(_))) => {}
                    Err(why) if told.as_ref() == Some(&why.to_string()) => {}
                    Err(why) => {
                        let why = why.to_string();
                        told = Some(why.clone());
                        let _ = news.send(WorktreeNews {
                            host: sought.host.clone(),
                            root: sought.root.clone(),
                            news: FollowNews::Paused(Some(why)),
                        });
                        wake();
                    }
                }
                std::thread::sleep(FIND_AGAIN);
            }
        });
        self.panes.insert(pane, Switch::Finding(session, found));
    }

    /// Has the session of `pane` come back to this Mac once it is at rest, `wake` called as
    /// it advances.
    pub fn come_back(
        &mut self,
        pane: PaneUid,
        wake: impl Fn() + Send + 'static,
    ) -> Option<Outcome> {
        let session = match self.panes.remove(&pane)? {
            Switch::There(session) => session,
            Switch::Finding(session, found) => {
                let why = "helm has yet to hear from it";
                let stayed = Outcome::stayed(&session.host, why);
                self.panes.insert(pane, Switch::Finding(session, found));
                return Some(stayed);
            }
            other => {
                self.panes.insert(pane, other);
                return None;
            }
        };
        let (tell, told) = mpsc::channel();
        let (gate, opened) = Gate::shut();
        let following = session.following.clone();
        let config = session.departure.setup.config.clone();
        std::thread::spawn(move || {
            let said = Cell::new(None);
            let say = |told: Told| {
                let step = told.step();
                let is_known = step.is_some() && said.replace(step) == step;
                let is_heard = tell.send(told).is_ok();
                if !is_known {
                    wake();
                }
                is_heard
            };
            let Some(going) = await_rest(&opened, || say(Told::Step(Step::AwaitingTurn))) else {
                return;
            };
            let files = going
                .clone()
                .map(|session| SessionFiles { config, session });
            let brought = files
                .map(|files| following.bring_back(files, || say(Told::Step(Step::BringingWork))));
            match brought {
                None | Some(Some(Ok(()))) => say(Told::Brought(going)),
                Some(Some(Err(why))) => say(Told::Stayed(why)),
                Some(None) => false,
            };
        });
        let recalled = Switch::Recalled {
            session,
            step: Step::BringingWork,
            gate,
            told,
        };
        self.panes.insert(pane, recalled);
        None
    }

    /// Goes on in `pane` with the session `claude` of Claude Code's, from what came back of
    /// it: its host, out of reach, may still run it.
    pub fn go_on_here(&mut self, pane: &Pane, claude: &str) -> Option<Outcome> {
        let uid = pane.uid();
        let there = self.panes.remove(&uid)?;
        let (host, departure) = match &there {
            Switch::There(session) => (session.host.clone(), session.departure.clone()),
            Switch::Finding(session, _) => (session.host.clone(), session.departure()),
            _ => {
                self.panes.insert(uid, there);
                return None;
            }
        };
        let successor = match departure.transcript(claude) {
            Some(_) => Successor::again_here((&host, &departure), Some(claude), pane),
            None => Err(anyhow::anyhow!("none of its turns came back yet")),
        };
        match successor {
            Ok(successor) => {
                let switch = Switch::GoingOn(successor, Box::new(there));
                self.panes.insert(uid, switch);
                None
            }
            Err(why) => {
                self.panes.insert(uid, there);
                Some(Outcome::stayed(&host, why))
            }
        }
    }

    /// The session of `pane` stays where it is.
    pub fn give_up(&mut self, pane: PaneUid) {
        self.spoken.remove(&pane);
        let stays = match self.panes.remove(&pane) {
            Some(Switch::Arriving(_, session)) => {
                self.hosted.forget(pane.get());
                return self.end(session);
            }
            Some(Switch::Returning(_, session) | Switch::Recalled { session, .. }) => {
                Switch::There(session)
            }
            Some(Switch::GoingOn(_, there)) => *there,
            Some(there @ (Switch::There(_) | Switch::Finding(..))) => there,
            Some(Switch::Leaving { .. }) | None => return,
        };
        self.panes.insert(pane, stays);
    }

    /// Brings the switch of `pane` forward: the session it waits for has it once up.
    pub fn settle(&mut self, pane: &mut Pane) -> Option<Outcome> {
        let uid = pane.uid();
        if self.spoken.contains(&uid) {
            return self.stay_as_spoken(uid);
        }
        match self.panes.remove(&uid)? {
            Switch::Leaving {
                host,
                step,
                gate,
                told,
            } => self.follow_move(pane, (host, step), (gate, told)),
            Switch::Arriving(successor, session) => self.arrive(pane, successor, session),
            Switch::There(session) => {
                let hosted = self.hosted.get(uid.get()).unwrap_or_default();
                if hosted.has_ended {
                    self.hosted.forget(uid.get());
                    self.end(session);
                    return Some(Outcome::Ended);
                }
                if let Some(claude) = hosted.session_id() {
                    self.kept.identify(&session.name, claude);
                }
                self.panes.insert(uid, Switch::There(session));
                None
            }
            Switch::Finding(session, found) => self.find(uid, session, found),
            Switch::Recalled {
                session,
                step,
                gate,
                told,
            } => self.follow_return(pane, (session, step), (gate, told)),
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
            Switch::GoingOn(successor, there) => {
                let is_ready = successor.runs_an_agent();
                if !is_ready && successor.since.elapsed() < START_PATIENCE {
                    self.panes.insert(uid, Switch::GoingOn(successor, there));
                    return None;
                }
                *pane = successor.pane;
                self.hosted.forget(uid.get());
                self.go_on_without(*there);
                Some(Outcome::Settled { is_ready })
            }
        }
    }

    fn stay_as_spoken(&mut self, pane: PaneUid) -> Option<Outcome> {
        let host = self.host(pane).map(|host| host.name.clone());
        self.give_up(pane);
        let side = match self.panes.contains_key(&pane) {
            true => Side::Host,
            false => Side::ThisMac,
        };
        Some(Outcome::Spoken { host: host?, side })
    }

    fn arrive(
        &mut self,
        pane: &mut Pane,
        successor: Successor,
        session: HostedSession,
    ) -> Option<Outcome> {
        let uid = pane.uid();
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

    fn find(
        &mut self,
        pane: PaneUid,
        session: KeptSession,
        found: Receiver<Found>,
    ) -> Option<Outcome> {
        let hosted = self.hosted.get(pane.get()).unwrap_or_default();
        if hosted.has_ended {
            self.hosted.forget(pane.get());
            self.stop(session.host, session.name);
            return Some(Outcome::Ended);
        }
        let whole = found.try_iter().find_map(|found| match found {
            Found::Session(session) => Some(session),
            Found::NotYet => None,
        });
        let switch = match whole {
            Some(whole) => {
                self.hosted.follow(pane.get(), whole.following.clone());
                Switch::There(*whole)
            }
            None => Switch::Finding(session, found),
        };
        self.panes.insert(pane, switch);
        None
    }

    fn has_begun(&self, pane: PaneUid) -> bool {
        let hosted = self.hosted.get(pane.get());
        hosted.is_some_and(|hosted| hosted.has_begun)
    }

    fn follow_move(
        &mut self,
        pane: &Pane,
        (host, mut step): (Host, Step),
        (gate, told): (Gate, Receiver<Told>),
    ) -> Option<Outcome> {
        loop {
            match told.try_recv() {
                Ok(Told::Step(next)) => step = next,
                Ok(Told::Moved(session)) => return self.await_arrival(pane, *session),
                Ok(Told::Stayed(why)) => return Some(Outcome::stayed(&host, why)),
                Err(TryRecvError::Empty) => {
                    let switch = Switch::Leaving {
                        host,
                        step,
                        gate,
                        told,
                    };
                    self.panes.insert(pane.uid(), switch);
                    return None;
                }
                Ok(Told::Brought(_)) | Err(TryRecvError::Disconnected) => {
                    return Some(Outcome::stayed(&host, "the move stopped halfway"));
                }
            }
        }
    }

    fn follow_return(
        &mut self,
        pane: &Pane,
        (session, mut step): (HostedSession, Step),
        (gate, told): (Gate, Receiver<Told>),
    ) -> Option<Outcome> {
        let uid = pane.uid();
        let why = loop {
            match told.try_recv() {
                Ok(Told::Step(next)) => step = next,
                Ok(Told::Brought(going)) => {
                    let from = (&session.host, &session.departure);
                    match Successor::again_here(from, going.as_deref(), pane) {
                        Ok(successor) => {
                            let switch = Switch::Returning(successor, session);
                            self.panes.insert(uid, switch);
                            return None;
                        }
                        Err(why) => break why.to_string(),
                    }
                }
                Ok(Told::Stayed(why)) => break why,
                Err(TryRecvError::Empty) => {
                    let switch = Switch::Recalled {
                        session,
                        step,
                        gate,
                        told,
                    };
                    self.panes.insert(uid, switch);
                    return None;
                }
                Ok(Told::Moved(_)) | Err(TryRecvError::Disconnected) => {
                    break "its return stopped halfway".to_owned();
                }
            }
        };
        let stayed = Outcome::stayed(&session.host, why);
        self.panes.insert(uid, Switch::There(session));
        Some(stayed)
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
        if session.claude.is_some() {
            self.hosted.go_on(uid.get());
        }
        self.kept.keep(session.kept());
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
        self.wait_until_over(patience);
    }

    /// The same, but those the user wrote to go on there: the next helm finds them again.
    pub fn part(&mut self, patience: Duration) {
        let begun: Vec<_> = self
            .panes
            .iter()
            .filter(|(uid, switch)| match switch {
                Switch::There(_) | Switch::Recalled { .. } | Switch::Returning(..) => {
                    self.has_begun(**uid)
                }
                Switch::Finding(..) | Switch::GoingOn(..) => true,
                Switch::Leaving { .. } | Switch::Arriving(..) => false,
            })
            .map(|(uid, _)| *uid)
            .collect();
        for uid in begun {
            self.hosted.forget(uid.get());
            self.panes.remove(&uid);
        }
        self.finish(patience);
    }

    fn wait_until_over(&self, patience: Duration) {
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
            Switch::Finding(session, _) => self.stop(session.host, session.name),
            Switch::GoingOn(_, there) => self.close(*there),
            Switch::Arriving(_, session)
            | Switch::There(session)
            | Switch::Recalled { session, .. }
            | Switch::Returning(_, session) => self.end(session),
        }
    }

    /// The session of `there` goes on on this Mac: the one its host has is over.
    fn go_on_without(&mut self, there: Switch) {
        let (host, name, root) = match there {
            Switch::There(session) => {
                let root = session.departure.setup.root;
                let has_others = self.worktrees().any(|(host, other)| {
                    (host.ssh.key(), other) == (session.host.ssh.key(), &root)
                });
                if !has_others {
                    session.following.let_go();
                }
                (session.host, session.name, root)
            }
            Switch::Finding(session, _) => (session.host, session.name, session.root),
            other => return self.close(other),
        };
        self.leave_behind((host, name), root);
    }

    fn leave_behind(&mut self, (host, session): (Host, String), root: PathBuf) {
        self.kept.end(&session, Ending::LeftBehind);
        let hosting = self.hosting(&host);
        let held = Arc::clone(&hosting);
        let kept = self.kept.clone();
        self.end_apart(move || {
            let hosting = || held.lock().unwrap_or_else(PoisonError::into_inner);
            hosting().left_behind(session.clone(), root);
            while hosting().settle_behind(&host).is_err() {
                std::thread::sleep(kept::STOP_AGAIN);
            }
            kept.forget(&session);
        });
    }

    /// Stopped there; what it wrote last comes back as its worktree stops being followed.
    fn end(&mut self, session: HostedSession) {
        let HostedSession {
            host,
            name,
            following,
            ..
        } = session;
        self.stop_then((host, name), move || drop(following));
    }

    fn stop(&mut self, host: Host, session: String) {
        self.stop_then((host, session), || {});
    }

    /// Should helm end before, the next one stops it.
    fn stop_then(&mut self, (host, session): (Host, String), then: impl FnOnce() + Send + 'static) {
        self.kept.end(&session, Ending::Closed);
        let kept = self.kept.clone();
        self.end_apart(move || {
            kept::stop(&host, &session);
            kept.forget(&session);
            then();
        });
    }

    fn end_apart(&mut self, end: impl FnOnce() + Send + 'static) {
        self.endings.retain(|ending| !ending.is_finished());
        self.endings.push(std::thread::spawn(end));
    }
}

impl Switch {
    fn has_gone(&self) -> bool {
        match self {
            Self::Leaving { gate, .. } | Self::Recalled { gate, .. } => gate.opens.is_none(),
            Self::Arriving(..) | Self::Returning(..) | Self::GoingOn(..) => true,
            Self::There(_) | Self::Finding(..) => false,
        }
    }

    /// The one its session works in on a host, once it started there.
    fn worktree(&self) -> Option<(&Host, &Path)> {
        match self {
            Self::Leaving { .. } => None,
            Self::Finding(session, _) => Some((&session.host, session.root.as_path())),
            Self::GoingOn(_, there) => there.worktree(),
            Self::Arriving(_, session)
            | Self::There(session)
            | Self::Recalled { session, .. }
            | Self::Returning(_, session) => {
                Some((&session.host, session.departure.setup.root.as_path()))
            }
        }
    }
}

impl Gate {
    fn shut() -> (Self, Receiver<Going>) {
        let (opens, opened) = mpsc::channel();
        let gate = Self {
            opens: Some(opens),
            idle_since: None,
        };
        (gate, opened)
    }

    fn hear(&mut self, rest: Rest) {
        let going = match rest {
            Rest::Untouched => None,
            Rest::Answering | Rest::Busy => {
                self.idle_since = None;
                return;
            }
            Rest::Idle(claude) => {
                let since = self.idle_since.get_or_insert_with(Instant::now);
                if since.elapsed() < AT_REST {
                    return;
                }
                Some(claude)
            }
        };
        if let Some(opens) = self.opens.take() {
            let _ = opens.send(going);
        }
    }
}

/// The session to go with, once at rest; `None` once `goes_on` says no.
fn await_rest(opened: &Receiver<Going>, goes_on: impl Fn() -> bool) -> Option<Going> {
    loop {
        match opened.recv_timeout(REST_CHECK) {
            Ok(going) => return Some(going),
            Err(RecvTimeoutError::Timeout) if goes_on() => {}
            Err(_) => return None,
        }
    }
}

impl Leave {
    fn run(
        self,
        (pid, size): (i32, GridSize),
        (hosting, opened): (&Mutex<Hosting>, &Receiver<Going>),
        tell: impl Fn(Step) -> bool,
    ) -> Told {
        let shell = LoginShell::read(&self.host.home);
        let departs = || Departure::of(pid, &self.root, &shell);
        let ended = || Told::Stayed("the session has ended".to_owned());
        let Some(mut departure) = departs() else {
            return ended();
        };
        departure.setup.extra_paths = self.extra_paths.clone();
        let moving = Move {
            host: &self.host,
            departure: &departure,
            shell: &shell,
            large: &self.large,
            post_create: self.post_create.as_ref(),
            size,
        };
        let hosting = || hosting.lock().unwrap_or_else(PoisonError::into_inner);
        let ready = match moving.prepare(&mut hosting(), &tell) {
            Ok(ready) => ready,
            Err(Stayed::GivenUp) => return Told::Stayed("the move was given up".to_owned()),
            Err(Stayed::Refused(why)) => return Told::Stayed(why.to_string()),
        };
        // The host is free for other moves meanwhile.
        let Some(claude) = await_rest(opened, || tell(Step::AwaitingTurn)) else {
            return Told::Stayed("the move was given up".to_owned());
        };
        if departs().is_none() {
            return ended();
        }
        tell(Step::Starting);
        let started = moving.start((&mut hosting(), &ready), claude.as_deref());
        match started {
            Ok(name) => Told::Moved(Box::new(HostedSession {
                host: self.host.clone(),
                name,
                entry: self.entry.clone(),
                claude,
                departure,
                following: ready.following,
            })),
            Err(why) => Told::Stayed(why.to_string()),
        }
    }
}

impl HostedSession {
    fn shown_in_place_of(&self, pane: &Pane) -> anyhow::Result<Successor> {
        let host = serde_json::to_string(&self.host)?;
        let line = self.host.attach_line(&self.name);
        let from = (&self.host, &self.departure);
        Successor::typing(from, (&line, (HOST_ENV, host)), pane)
    }

    fn kept(&self) -> KeptSession {
        let departure = (&self.departure, self.entry.clone());
        KeptSession {
            claude: self.claude.clone(),
            ..KeptSession::of(&self.host, self.name.clone(), departure)
        }
    }
}

impl KeptSession {
    /// All a move knows of it, its worktree followed again; `None` once it is over.
    fn found(&self, hosting: &Mutex<Hosting>) -> Result<Option<HostedSession>, ExchangeError> {
        let Some(departure) = self.host.recall(&self.name)? else {
            return Ok(None);
        };
        let mut hosting = hosting.lock().unwrap_or_else(PoisonError::into_inner);
        let following = hosting.follow_again(&self.host, &self.root)?;
        following.catch_up();
        following.turn_ended(self.files());
        Ok(Some(HostedSession {
            host: self.host.clone(),
            name: self.name.clone(),
            entry: self.entry.clone(),
            claude: self.claude.clone(),
            departure,
            following,
        }))
    }
}

impl Successor {
    /// Claude Code as it left this Mac, on with the session `claude` if one began.
    fn again_here(
        (host, departure): (&Host, &Departure),
        claude: Option<&str>,
        pane: &Pane,
    ) -> anyhow::Result<Self> {
        let added = serde_json::to_string(&departure.environment)?;
        let argv = match claude {
            Some(claude) => departure.resuming(claude).argv,
            None => departure.argv.clone(),
        };
        let line = host.run_line(&argv);
        Self::typing((host, departure), (&line, (AGENT_ENV, added)), pane)
    }

    fn typing(
        (host, departure): (&Host, &Departure),
        (line, (name, value)): (&str, (&str, String)),
        pane: &Pane,
    ) -> anyhow::Result<Self> {
        let command = TypedCommand {
            cwd: &departure.cwd,
            line,
            prompt: None,
        };
        let home = host.home.to_string_lossy().into_owned();
        let env = BTreeMap::from([(name.to_owned(), value), ("HOME".to_owned(), home)]);
        Ok(Self {
            pane: pane.successor(&command, &env)?,
            since: Instant::now(),
        })
    }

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
