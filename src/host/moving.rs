//! An agent session of this Mac started on a host instead (specs/hosts.md §9.1). The one
//! running here is left alone: it ends once the other is up.

use std::path::{Path, PathBuf};

use super::checkpoint::{Shared, Worktree};
use super::copy::{self, Copied};
use super::departure::Departure;
use super::exchange::{repository_of, Exchange, ExchangeError};
use super::following::{session_files, FollowNews, Following};
use super::hosting::Hosting;
use super::ignored::{self, Entry};
use super::platform::Platform;
use super::post_create::{self, PostCreate, Ran};
use super::setup::login_shell::LoginShell;
use super::setup::{Sending, Sent};
use super::ssh::LinkError;
use super::wire::Opening;
use super::{install, Host};
use crate::terminal::sizing::GridSize;

/// The state the project was made ready to work on there, by its post-create script.
const READY: &str = "ready";

/// Where a move is, as the switch tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Connecting,
    SendingSettings,
    SendingProject,
    SendingFiles {
        sent: u64,
        bytes: u64,
    },
    /// The post-create script runs.
    Installing,
    /// All is there but the session: it moves between two turns.
    AwaitingTurn,
    /// Back to this Mac, what it did last.
    BringingWork,
    Starting,
}

/// A host with all a session needs, its worktree the same on both sides.
pub struct Ready {
    platform: Platform,
    pub following: Following,
}

/// Why a session stays on this Mac.
#[derive(Debug)]
pub enum Stayed {
    GivenUp,
    Refused(ExchangeError),
}

impl<E: Into<ExchangeError>> From<E> for Stayed {
    fn from(err: E) -> Self {
        Self::Refused(err.into())
    }
}

/// What git does not carry of a project, before its first move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Luggage {
    pub taken: Vec<Entry>,
    /// Built by tools for this Mac: the host, of another system, builds its own.
    pub left: Vec<Entry>,
}

/// Of the worktree at `root`, once sure that `host` can run its sessions.
pub fn luggage(host: &Host, root: &Path) -> Result<Luggage, ExchangeError> {
    repository_of(root)?;
    let platform = install::platform_of(host)?;
    let shared = Shared::with(&host.ssh.key(), root);
    let entries = ignored::entries(&Worktree::open(&shared, &host.folders())?)?;
    let is_left = |entry: &Entry| platform != Platform::OWN && entry.is_rebuilt;
    let (left, taken) = entries.into_iter().partition(is_left);
    Ok(Luggage { taken, left })
}

pub struct Move<'a> {
    pub host: &'a Host,
    pub departure: &'a Departure,
    pub shell: &'a LoginShell,
    /// The large ignored entries the user wants there.
    pub large: &'a [PathBuf],
    pub post_create: Option<&'a PostCreate>,
    pub size: GridSize,
}

impl Move<'_> {
    /// All but the session, which goes on here; `tell` hears each step, and gives the move
    /// up by answering `false`.
    pub fn prepare(
        &self,
        hosting: &mut Hosting,
        tell: impl Fn(Step) -> bool,
    ) -> Result<Ready, Stayed> {
        let enter = |step| tell(step).then_some(()).ok_or(Stayed::GivenUp);
        enter(Step::Connecting)?;
        let running = install::bring_up(self.host)?;
        hosting.settle_behind(self.host)?;
        let platform = running.platform;
        let owner = self.host.owner().map_err(LinkError::from)?;
        for session in hosting.left_over(running.sessions, &owner) {
            self.host.stop(&session)?;
        }
        enter(Step::SendingSettings)?;
        let root = &self.departure.setup.root;
        self.send_setup(platform, hosting)?;
        let following = match hosting.following(root) {
            Some(following) => {
                following.catch_up();
                following
            }
            None => {
                enter(Step::SendingProject)?;
                let (exchange, set_aside) = Exchange::begin(self.host, root)?;
                self.send_ignored(&exchange, platform, &tell)?;
                if platform != Platform::OWN {
                    enter(Step::Installing)?;
                    self.make_ready(&exchange, platform, (hosting, &tell))?;
                }
                hosting.follow(self.host, (exchange, set_aside))
            }
        };
        Ok(Ready {
            platform,
            following,
        })
    }

    /// Has the host run it, the one here at rest: on with the session `claude`, from where
    /// its files say. The host's name for it.
    pub fn start(
        &self,
        (hosting, ready): (&mut Hosting, &Ready),
        claude: Option<&str>,
    ) -> Result<String, LinkError> {
        if let Some(claude) = claude {
            ready.following.catch_up();
            let config = &self.departure.setup.config;
            let files = session_files(config, claude);
            copy::send_newer((self.host, config), &files, &|_| true)?;
        }
        let session = Hosting::session_name(&self.host.owner()?);
        let mut opening = self.opening(ready.platform, session.clone());
        if let Some(claude) = claude {
            opening.argv = self.departure.resuming(claude).argv_on(ready.platform);
        }
        self.host.open(opening)?;
        hosting.started(session.clone());
        Ok(session)
    }

    fn send_setup(&self, platform: Platform, hosting: &Hosting) -> Result<(), LinkError> {
        let setup = &self.departure.setup;
        let sending = Sending {
            host: self.host,
            platform,
            shell: self.shell,
            worktrees: hosting.followed(),
        };
        let Sent {
            brought,
            kept_aside,
        } = sending.run(setup)?;
        if let Some(news) = FollowNews::of_setup(brought) {
            hosting.tell(&setup.root, news);
        }
        if !kept_aside.is_empty() {
            hosting.tell(&setup.root, FollowNews::SetupKeptAside(kept_aside));
        }
        Ok(())
    }

    /// What a tool built for this Mac stays here when the host is of another system.
    fn send_ignored(
        &self,
        exchange: &Exchange,
        platform: Platform,
        tell: &dyn Fn(Step) -> bool,
    ) -> Result<(), Stayed> {
        let entries = ignored::entries(exchange.worktree())?;
        let is_sent = |entry: &Entry| {
            let is_wanted = !entry.is_large() || self.large.contains(&entry.path);
            is_wanted && (platform == Platform::OWN || !entry.is_rebuilt)
        };
        let sent: Vec<_> = entries.into_iter().filter(is_sent).collect();
        let bytes = sent.iter().map(|entry| entry.bytes).sum();
        let paths: Vec<_> = sent.into_iter().map(|entry| entry.path).collect();
        let root: &Path = exchange.worktree().root();
        let tell = |sent| tell(Step::SendingFiles { sent, bytes });
        match copy::send_newer((self.host, root), &paths, &tell)? {
            Copied::GivenUp => Err(Stayed::GivenUp),
            Copied::Whole | Copied::InPart => Ok(()),
        }
    }

    /// Once per worktree there. Its failure is told, and left to the session.
    fn make_ready(
        &self,
        exchange: &Exchange,
        platform: Platform,
        (hosting, tell): (&Hosting, &dyn Fn(Step) -> bool),
    ) -> Result<(), Stayed> {
        let worktree = exchange.worktree();
        let is_ready = !exchange.is_new_there() && worktree.recorded(READY).is_some();
        let Some(post_create) = self.post_create.filter(|_| !is_ready) else {
            return Ok(());
        };
        let root = worktree.root();
        let owner = self.host.owner().map_err(LinkError::from)?;
        let mut opening = self.opening(platform, Hosting::session_name(&owner));
        opening.cwd = root.to_owned();
        opening.departure = None;
        opening.argv = ["bash", "-c", &post_create.script]
            .map(str::to_owned)
            .into();
        let variables = &mut opening.environment.variables;
        variables.extend(post_create.variables(root));
        match post_create::run(self.host, opening, &|| tell(Step::Installing))? {
            Ran::GivenUp => return Err(Stayed::GivenUp),
            Ran::Failed(said) => hosting.tell(root, FollowNews::NotReady(said.told())),
            Ran::Whole => {
                if let Some(state) = exchange.shared_state() {
                    worktree.record(READY, state)?;
                }
            }
        }
        Ok(())
    }

    fn opening(&self, platform: Platform, session: String) -> Opening {
        Opening {
            session,
            cwd: self.departure.cwd.clone(),
            argv: self.departure.argv_on(platform),
            environment: self.departure.environment_on(platform).clone(),
            size: self.size,
            departure: Some(Box::new(self.departure.clone())),
        }
    }
}
