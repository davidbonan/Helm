//! Keeps the worktree of the sessions hosted from it the same on both sides while they
//! run (specs/hosts.md §5.4): right before a turn, as the agent works, at the turn's end.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError};
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use super::checkpoint::{Aside, CheckpointError, Shared};
use super::exchange::{Exchange, ExchangeError, SetAside};
use super::ignored::{written_since, Written};
use super::ssh::LinkError;
use super::wire::{Reply, Request};
use super::{copy, setup, Host};

const DURING_A_TURN: Duration = Duration::from_secs(3);
const AT_REST: Duration = Duration::from_secs(15);
/// Rounds take at most this share of the time.
const PACE: u32 = 10;
/// Calls of a few tools at once make one round.
const GATHERED: Duration = Duration::from_millis(150);
/// Rounds in a row that found files changing: past it, something else is in the way.
const STUCK_AFTER: usize = 5;
/// How long a turn or a move waits for both sides to be the same.
const PATIENCE: Duration = Duration::from_secs(30);

/// What the user is to know of a followed worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FollowNews {
    /// Work of this Mac's the host's session wrote over, and where it is kept.
    SetAside(SetAside),
    /// What the host's sessions changed of Claude's settings and skills, now here too;
    /// relative to the home folder.
    SetupBrought(Vec<PathBuf>),
    /// What the host had of its own in the place of this Mac's setup, kept there.
    SetupKeptAside(Vec<PathBuf>),
    /// Files of the agent too large to come back unasked, relative to the root.
    LargeFiles(Vec<PathBuf>),
    /// Changes stop following, and why; `None` once they do again.
    Paused(Option<String>),
    /// The project's post-create script failed there, and what it said last.
    NotReady(Option<String>),
    /// The large files the user asked for are here, or why they are not.
    Brought(Result<Vec<PathBuf>, String>),
    /// What a session did there after it went on here without its host, and where it is
    /// kept, or why it is not.
    LeftBehind(Result<Aside, String>),
}

impl FollowNews {
    /// `None` when Claude's memory alone came back: it comes and goes with each session.
    pub fn of_setup(brought: Vec<PathBuf>) -> Option<Self> {
        let told = brought.into_iter().filter(|file| !setup::is_memory(file));
        let told: Vec<_> = told.collect();
        (!told.is_empty()).then_some(Self::SetupBrought(told))
    }
}

enum Nudge {
    /// The agent used a tool.
    Changed,
    TurnStarted(SyncSender<()>),
    TurnEnded(Option<SessionFiles>),
    CatchUp(SyncSender<()>),
    BringBack(SessionFiles, SyncSender<Result<(), String>>),
    LetGo,
}

/// Claude Code's own files of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionFiles {
    pub config: PathBuf,
    pub session: String,
}

/// Up to when each side has the ignored files the other wrote, by its writer's clock: kept
/// beside the checkpoints, for a helm started since.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Passes {
    sent_until: SystemTime,
    /// `None` before the first pass.
    brought_until: Option<SystemTime>,
}

impl Passes {
    fn file(host: &Host, exchange: &Exchange) -> PathBuf {
        let name = format!("helm-passes-{}", host.ssh.key());
        exchange.worktree().git_dir().join(name)
    }

    fn read(file: &Path) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(file).ok()?).ok()
    }

    /// Lost, the next helm only misses files the agent made while there was none.
    fn write(&self, file: &Path) {
        let _ = std::fs::write(file, serde_json::to_vec(self).unwrap_or_default());
    }
}

/// A worktree followed until every clone of this is dropped.
#[derive(Clone)]
pub struct Following {
    nudges: Arc<Sender<Nudge>>,
}

/// The following of a worktree, for whoever is not to keep it going.
pub struct Followed {
    nudges: Weak<Sender<Nudge>>,
    thread: JoinHandle<()>,
}

impl Followed {
    /// `None` once no session works there.
    pub fn following(&self) -> Option<Following> {
        let nudges = self.nudges.upgrade()?;
        Some(Following { nudges })
    }

    /// Its last files came back.
    pub fn is_over(&self) -> bool {
        self.thread.is_finished()
    }

    pub fn wait(self) {
        let _ = self.thread.join();
    }
}

impl Following {
    /// Follows a worktree just brought there; `tell` runs on the following thread.
    pub fn start(
        host: Host,
        exchange: Exchange,
        tell: impl Fn(FollowNews) + Send + 'static,
    ) -> (Self, Followed) {
        let passes = Passes {
            sent_until: exchange.opened(),
            brought_until: None,
        };
        Self::since(passes, (host, exchange), tell)
    }

    /// Goes on with one the helm before this one followed.
    pub fn resume(
        host: Host,
        exchange: Exchange,
        tell: impl Fn(FollowNews) + Send + 'static,
    ) -> (Self, Followed) {
        let passes = Passes::read(&Passes::file(&host, &exchange)).unwrap_or(Passes {
            sent_until: exchange.opened(),
            brought_until: None,
        });
        Self::since(passes, (host, exchange), tell)
    }

    fn since(
        passes: Passes,
        (host, exchange): (Host, Exchange),
        tell: impl Fn(FollowNews) + Send + 'static,
    ) -> (Self, Followed) {
        let (nudges, received) = mpsc::channel();
        let follower = Follower {
            root: exchange.worktree().root().to_owned(),
            passes_file: Passes::file(&host, &exchange),
            host,
            in_turn: false,
            passes,
            exchange: Some(exchange),
            moving: 0,
            paused: None,
            tell: Box::new(tell),
        };
        let nudges = Arc::new(nudges);
        let followed = Followed {
            nudges: Arc::downgrade(&nudges),
            thread: std::thread::spawn(move || follower.run(&received)),
        };
        (Self { nudges }, followed)
    }

    pub fn changed(&self) {
        let _ = self.nudges.send(Nudge::Changed);
    }

    /// Returns once the agent will see this Mac's files as they are now.
    pub fn turn_started(&self) {
        self.wait_for(Nudge::TurnStarted);
    }

    pub fn turn_ended(&self, files: Option<SessionFiles>) {
        let _ = self.nudges.send(Nudge::TurnEnded(files));
    }

    /// Returns once both sides are the same.
    pub fn catch_up(&self) {
        self.wait_for(Nudge::CatchUp);
    }

    /// Returns once all `files` tell of a session at rest is here, its last work too; `None`
    /// once `goes_on` says no.
    pub fn bring_back(
        &self,
        files: SessionFiles,
        goes_on: impl Fn() -> bool,
    ) -> Option<Result<(), String>> {
        let (done, brought) = mpsc::sync_channel(1);
        let gone = || Some(Err("the worktree is no longer followed".to_owned()));
        if self.nudges.send(Nudge::BringBack(files, done)).is_err() {
            return gone();
        }
        loop {
            match brought.recv_timeout(GATHERED) {
                Ok(brought) => return Some(brought),
                Err(RecvTimeoutError::Disconnected) => return gone(),
                Err(RecvTimeoutError::Timeout) if goes_on() => {}
                Err(RecvTimeoutError::Timeout) => return None,
            }
        }
    }

    /// Follows no more, what the host has since left there.
    pub fn let_go(self) {
        let _ = self.nudges.send(Nudge::LetGo);
    }

    fn wait_for(&self, nudge: impl Fn(SyncSender<()>) -> Nudge) {
        let (done, waited) = mpsc::sync_channel(1);
        if self.nudges.send(nudge(done)).is_ok() {
            let _ = waited.recv_timeout(PATIENCE);
        }
    }
}

struct Follower {
    host: Host,
    root: PathBuf,
    /// `None` while the host is out of reach.
    exchange: Option<Exchange>,
    in_turn: bool,
    passes: Passes,
    passes_file: PathBuf,
    paused: Option<String>,
    /// Rounds in a row that found files changing.
    moving: usize,
    tell: Box<dyn Fn(FollowNews) + Send>,
}

impl Follower {
    fn run(mut self, nudges: &Receiver<Nudge>) {
        self.attempt(|follower| follower.bring_written(None));
        let mut next = Instant::now() + AT_REST;
        let mut after_calls = None;
        loop {
            let patience = next.saturating_duration_since(Instant::now());
            let nudge = match after_calls.take() {
                Some(nudge) => Ok(nudge),
                None => nudges.recv_timeout(patience),
            };
            let started = Instant::now();
            match nudge {
                Ok(Nudge::Changed) => {
                    self.in_turn = true;
                    std::thread::sleep(GATHERED);
                    after_calls = next_but_changes(nudges);
                    // Any other nudge makes a round of its own.
                    if after_calls.is_none() {
                        self.settle();
                    }
                }
                Err(RecvTimeoutError::Timeout) => self.settle(),
                Err(RecvTimeoutError::Disconnected) => break,
                Ok(Nudge::TurnStarted(done)) => {
                    self.in_turn = true;
                    self.attempt(Self::send_written);
                    self.settle();
                    let _ = done.send(());
                }
                Ok(Nudge::TurnEnded(files)) => {
                    self.in_turn = false;
                    self.settle();
                    self.attempt(|follower| follower.bring_written(files.as_ref()));
                    self.attempt(Self::bring_setup);
                }
                Ok(Nudge::CatchUp(done)) => {
                    self.settle();
                    self.attempt(Self::send_written);
                    let _ = done.send(());
                }
                Ok(Nudge::BringBack(files, done)) => {
                    self.in_turn = false;
                    let brought = self.bring_back(&files);
                    if let Err(why) = &brought {
                        self.pause(why);
                    }
                    let _ = done.send(brought.map_err(|why| why.to_string()));
                }
                Ok(Nudge::LetGo) => return,
            }
            let rhythm = if self.in_turn { DURING_A_TURN } else { AT_REST };
            next = Instant::now() + rhythm.max(started.elapsed() * PACE);
        }
        // What the last session did before it was stopped.
        self.settle();
        self.attempt(|follower| follower.bring_written(None));
        self.attempt(Self::bring_setup);
    }

    /// Makes a round: once it goes through, both sides follow each other again.
    fn settle(&mut self) {
        match self.reach().and_then(|()| self.round()) {
            Ok(()) => {
                self.moving = 0;
                self.tell_paused(None);
            }
            Err(ExchangeError::Worktree(CheckpointError::Moving)) if self.moving < STUCK_AFTER => {
                self.moving += 1;
            }
            Err(err) => self.pause(&err),
        }
    }

    /// Does `work` once the host is reached.
    fn attempt(&mut self, work: impl Fn(&mut Self) -> Result<(), ExchangeError>) {
        if let Err(err) = self.reach().and_then(|()| work(self)) {
            self.pause(&err);
        }
    }

    fn bring_back(&mut self, files: &SessionFiles) -> Result<(), ExchangeError> {
        self.reach()?;
        for _ in 0..STUCK_AFTER {
            match self.round() {
                Err(ExchangeError::Worktree(CheckpointError::Moving)) => {
                    std::thread::sleep(GATHERED);
                }
                round => {
                    round?;
                    break;
                }
            }
        }
        self.bring_written(Some(files))?;
        self.bring_setup()
    }

    fn pause(&mut self, why: &ExchangeError) {
        if matches!(why, ExchangeError::Link(_)) {
            let was_reached = self.exchange.take().is_some();
            // Told once: each try finds words of its own for it.
            if !was_reached && self.paused.is_some() {
                return;
            }
        }
        self.tell_paused(Some(why.to_string()));
    }

    /// Each change of it once.
    fn tell_paused(&mut self, paused: Option<String>) {
        if self.paused != paused {
            (self.tell)(FollowNews::Paused(paused.clone()));
            self.paused = paused;
        }
    }

    fn reach(&mut self) -> Result<(), ExchangeError> {
        if self.exchange.is_none() {
            let (exchange, set_aside) = Exchange::resume(&self.host, &self.root)?;
            self.exchange = Some(exchange);
            self.tell_set_aside(set_aside);
        }
        Ok(())
    }

    fn exchange(&mut self) -> Result<&mut Exchange, ExchangeError> {
        let gone = || LinkError::OutOfReach("the link to it was cut".to_owned());
        Ok(self.exchange.as_mut().ok_or_else(gone)?)
    }

    fn round(&mut self) -> Result<(), ExchangeError> {
        let set_aside = self.exchange()?.round()?;
        self.tell_set_aside(set_aside);
        Ok(())
    }

    fn tell_set_aside(&self, set_aside: Vec<SetAside>) {
        for left_out in set_aside {
            (self.tell)(FollowNews::SetAside(left_out));
        }
    }

    /// The ignored files changed here since they were last sent.
    fn send_written(&mut self) -> Result<(), ExchangeError> {
        let until = SystemTime::now();
        let since = self.passes.sent_until;
        let written = written_since(self.exchange()?.worktree(), since)?;
        if !written.files.is_empty() {
            copy::send_newer((&self.host, &self.root), &written.files, &|_| true)?;
        }
        self.passes.sent_until = until;
        self.passes.write(&self.passes_file);
        Ok(())
    }

    /// The ignored files the agent wrote, its other branches and its session's own files.
    fn bring_written(&mut self, files: Option<&SessionFiles>) -> Result<(), ExchangeError> {
        let since = self.passes.brought_until;
        let worktree = Shared::with(&self.host.ssh.key(), &self.root);
        let exchange = self.exchange()?;
        exchange.settle_branches()?;
        let reply = exchange
            .service()
            .ask(&Request::Written { worktree, since })?;
        let (written, until) = match reply {
            Reply::Written { written, until } => (written, until),
            reply => return Err(LinkError::from(reply).into()),
        };
        let Written {
            files: small,
            large,
        } = written;
        if copy::bring_newer(&self.host, &self.root, &small)?.is_whole {
            self.passes.brought_until = Some(until);
            self.passes.write(&self.passes_file);
        }
        if !large.is_empty() {
            (self.tell)(FollowNews::LargeFiles(large));
        }
        match files {
            Some(files) => self.bring_session(files),
            None => Ok(()),
        }
    }

    /// The transcript here is the one read for the last prompt, the model, the context;
    /// a session this Mac can resume by itself.
    fn bring_session(&mut self, files: &SessionFiles) -> Result<(), ExchangeError> {
        let SessionFiles { config, session } = files.clone();
        let there = config.clone();
        let asked = Request::SessionFiles { config, session };
        let files = match self.exchange()?.service().ask(&asked)? {
            Reply::Files { files } => files,
            reply => return Err(LinkError::from(reply).into()),
        };
        copy::bring_newer(&self.host, &there, &files)?;
        Ok(())
    }

    /// What the agent changed for every session, its memory of the project included.
    fn bring_setup(&mut self) -> Result<(), ExchangeError> {
        let (host, root) = (self.host.clone(), self.root.clone());
        let brought = setup::bring_back((&host, self.exchange()?.service()), &root)?;
        if let Some(news) = FollowNews::of_setup(brought) {
            (self.tell)(news);
        }
        Ok(())
    }
}

/// Calls of tools in a row make one round: the first nudge past them, if there is one yet.
fn next_but_changes(nudges: &Receiver<Nudge>) -> Option<Nudge> {
    loop {
        match nudges.try_recv() {
            Ok(Nudge::Changed) => {}
            Ok(nudge) => return Some(nudge),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => return None,
        }
    }
}

/// What Claude Code keeps of `session` in `config`, relative to it.
pub fn session_files(config: &Path, session: &str) -> Vec<PathBuf> {
    let projects = std::fs::read_dir(config.join("projects"));
    let projects = projects.into_iter().flatten().flatten();
    let projects = projects.map(|project| Path::new("projects").join(project.file_name()));
    let kept = projects.flat_map(|project| {
        [format!("{session}.jsonl"), session.to_owned()].map(|name| project.join(name))
    });
    let tasks = [
        session.to_owned(),
        format!("session-{}", session.get(..8).unwrap_or(session)),
    ];
    let tasks = tasks.map(|name| Path::new("tasks").join(name));
    let kept = kept.chain([Path::new("file-history").join(session)]);
    let kept = kept.chain(tasks);
    kept.filter(|path| config.join(path).exists()).collect()
}
