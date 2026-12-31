//! A worktree kept the same on both sides, driven from the one the user is on
//! (specs/hosts.md §5): what the other made comes first, then what this one adds.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use git2::{Oid, Repository};

use super::branches::{self, Tips};
use super::checkpoint::{
    Arrival, Aside, CheckpointError, LeftOut, Loss, Prevailing, Shared, Worktree, ARRIVED, SHARED,
    TAKEN,
};
use super::ssh::{LinkError, ServiceLink};
use super::wire::{Landing, Project, Reply, Request};
use super::{copy, Host};
use crate::git::cli::{self, CliOutput, NETWORK_TIMEOUT};

/// Files of the repository itself: remotes, identity, hooks, exclusions.
pub const REPOSITORY_FILES: [&str; 3] = ["config", "hooks", "info"];
const REMOTES: &str = "refs/remotes";
/// Has the host take a push of a branch one of its worktrees is on, and one of a clone
/// cut short.
const RECEIVE_PACK: &str =
    "git -c receive.denyCurrentBranch=ignore -c receive.shallowUpdate=true receive-pack";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExchangeError {
    Link(LinkError),
    Worktree(CheckpointError),
}

impl std::fmt::Display for ExchangeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Link(err) => err.fmt(f),
            Self::Worktree(err) => err.fmt(f),
        }
    }
}

impl From<LinkError> for ExchangeError {
    fn from(err: LinkError) -> Self {
        Self::Link(err)
    }
}

impl<E: Into<CheckpointError>> From<E> for ExchangeError {
    fn from(err: E) -> Self {
        Self::Worktree(err.into())
    }
}

/// What a round left out of one side's work, and where that side keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetAside {
    pub of: Side,
    pub left_out: LeftOut,
    pub aside: Aside,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    ThisMac,
    Host,
}

pub struct Exchange {
    host: Host,
    service: ServiceLink,
    shared: Shared,
    worktree: Worktree,
    /// The repository it is a worktree of, `None` for a folder without git.
    repository: Option<PathBuf>,
    their_git_dir: PathBuf,
    base: Option<Oid>,
    is_new_there: bool,
    opened: SystemTime,
    replaced: Vec<PathBuf>,
}

impl Exchange {
    /// Brings the worktree at `root` to the host, this one's version prevailing over
    /// what is left of an older session there but for what never came back.
    pub fn begin(host: &Host, root: &Path) -> Result<(Self, Vec<SetAside>), ExchangeError> {
        let mut exchange = Self::open(host, root)?;
        exchange.send_repository_files()?;
        let set_aside = exchange.round()?;
        exchange.settle_branches()?;
        exchange.send_references()?;
        Ok((exchange, set_aside))
    }

    /// Goes on with a worktree the host's session works in, after the link was cut.
    pub fn resume(host: &Host, root: &Path) -> Result<(Self, Vec<SetAside>), ExchangeError> {
        let mut exchange = Self::open(host, root)?;
        let set_aside = exchange.round()?;
        Ok((exchange, set_aside))
    }

    /// Has the host take this Mac's state as it is, what a session did there since both
    /// were the same kept apart here.
    pub fn leave_behind(host: &Host, root: &Path) -> Result<Option<Aside>, ExchangeError> {
        let mut exchange = Self::open(host, root)?;
        let Some(base) = exchange.base else {
            return Ok(None);
        };
        let theirs = exchange.take_there(base)?;
        if theirs == base {
            return Ok(None);
        }
        exchange.fetch()?;
        let has_commits = exchange.worktree.has_other_commits((base, theirs))?;
        let aside = exchange.worktree.set_aside(&Loss {
            lost: theirs,
            left_out: LeftOut {
                files: Vec::new(),
                commits: has_commits,
            },
        })?;
        let ours = exchange.worktree.take()?.id;
        exchange.land_there(ours, Some(theirs))?;
        exchange.worktree.record(SHARED, ours)?;
        Ok(Some(aside))
    }

    fn open(host: &Host, root: &Path) -> Result<Self, ExchangeError> {
        let opened = SystemTime::now();
        let shared = Shared::with(&host.ssh.key(), root);
        let worktree = Worktree::open(&shared, &host.folders())?;
        let repository = repository_of(root)?;
        let base = worktree.recorded(SHARED);
        let mut service = host.service()?;
        let reply = service.ask(&Request::Prepare(Project {
            worktree: shared.clone(),
            repository: repository.clone(),
            shared: base.map(|base| base.to_string()),
        }))?;
        let Reply::Prepared(prepared) = reply else {
            return Err(unexpected(reply));
        };
        Ok(Self {
            host: host.clone(),
            service,
            shared,
            worktree,
            repository,
            their_git_dir: prepared.git_dir,
            base: base.filter(|_| prepared.holds_shared),
            is_new_there: base.is_none() || !prepared.holds_shared,
            opened,
            replaced: prepared.kept_aside,
        })
    }

    pub fn worktree(&self) -> &Worktree {
        &self.worktree
    }

    /// The host held nothing of it before.
    pub fn is_new_there(&self) -> bool {
        self.is_new_there
    }

    /// Before anything of this Mac's was read.
    pub fn opened(&self) -> SystemTime {
        self.opened
    }

    /// The settings of its own repository this Mac's took the place of, kept there in
    /// [`install::kept_aside`](super::install::kept_aside).
    pub fn replaced(&self) -> &[PathBuf] {
        &self.replaced
    }

    /// The last state both sides had.
    pub fn shared_state(&self) -> Option<Oid> {
        self.base
    }

    pub fn service(&mut self) -> &mut ServiceLink {
        &mut self.service
    }

    /// Both sides the same afterwards, but for what changed meanwhile.
    pub fn round(&mut self) -> Result<Vec<SetAside>, ExchangeError> {
        let mut set_aside = Vec::new();
        let theirs = match self.base {
            Some(base) => Some(self.take_there(base)?),
            None => None,
        };
        let ours = match theirs.filter(|_| theirs != self.base) {
            Some(theirs) => {
                self.fetch()?;
                let landed = self.worktree.land(&Arrival {
                    base: self.base,
                    theirs,
                    prevailing: Prevailing::Theirs,
                })?;
                set_aside.extend(self.set_aside(landed.loss)?);
                landed.checkpoint.id
            }
            None => self.worktree.take()?.id,
        };
        if theirs != Some(ours) {
            set_aside.extend(self.land_there(ours, theirs)?);
        }
        self.worktree.record(SHARED, ours)?;
        self.base = Some(ours);
        Ok(set_aside)
    }

    fn set_aside(&self, loss: Option<Loss>) -> Result<Option<SetAside>, ExchangeError> {
        let Some(loss) = loss else {
            return Ok(None);
        };
        let aside = self.worktree.set_aside(&loss)?;
        Ok(Some(SetAside {
            of: Side::ThisMac,
            left_out: loss.left_out,
            aside,
        }))
    }

    fn take_there(&mut self, shared: Oid) -> Result<Oid, ExchangeError> {
        let reply = self.service.ask(&Request::Take {
            worktree: self.shared.clone(),
            shared: Some(shared.to_string()),
        })?;
        match reply {
            Reply::Taken { id } => Ok(Oid::from_str(&id)?),
            reply => Err(unexpected(reply)),
        }
    }

    /// What of `ours` the host's session wrote over meanwhile, or what the host had of its
    /// own before the two ever shared a state.
    fn land_there(
        &mut self,
        ours: Oid,
        theirs: Option<Oid>,
    ) -> Result<Option<SetAside>, ExchangeError> {
        let arrived = self.shared.reference(ARRIVED);
        self.push(&[format!("+{ours}:{arrived}")])?;
        let reply = self.service.ask(&Request::Land(Landing {
            worktree: self.shared.clone(),
            repository: self.repository.clone(),
            base: theirs.map(|theirs| theirs.to_string()),
            prevailing: match theirs {
                Some(_) => Prevailing::Ours,
                None => Prevailing::Theirs,
            },
        }))?;
        match (reply, theirs) {
            (Reply::Landed { left_out, .. }, Some(_)) => {
                self.set_aside(left_out.map(|left_out| Loss {
                    lost: ours,
                    left_out,
                }))
            }
            (
                Reply::Landed {
                    left_out, aside, ..
                },
                None,
            ) => Ok(left_out.zip(aside).map(|(left_out, aside)| SetAside {
                of: Side::Host,
                left_out,
                aside,
            })),
            (reply, _) => Err(unexpected(reply)),
        }
    }

    fn fetch(&self) -> Result<(), ExchangeError> {
        let taken = self.shared.reference(TAKEN);
        let refs = format!("+{taken}:{}", self.shared.reference(ARRIVED));
        transferred(self.fetch_output(&[refs])?)
    }

    fn fetch_output(&self, refs: &[String]) -> Result<CliOutput, ExchangeError> {
        let remote = self.host.ssh.at(&self.their_git_dir);
        let mut args = vec![
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            &remote,
        ];
        args.extend(refs.iter().map(String::as_str));
        self.git(&args)
    }

    fn push(&self, refs: &[String]) -> Result<(), ExchangeError> {
        transferred(self.push_output(&[], refs)?)
    }

    fn push_output(&self, leases: &[String], refs: &[String]) -> Result<CliOutput, ExchangeError> {
        let receive_pack = format!("--receive-pack={RECEIVE_PACK}");
        let remote = self.host.ssh.at(&self.their_git_dir);
        let mut args = vec!["push", "--quiet", "--no-verify", &receive_pack];
        args.extend(leases.iter().map(String::as_str));
        args.push(&remote);
        args.extend(refs.iter().map(String::as_str));
        self.git(&args)
    }

    fn send_repository_files(&mut self) -> Result<(), ExchangeError> {
        let Some(repository) = self.repository.clone() else {
            return Ok(());
        };
        let files = REPOSITORY_FILES.map(PathBuf::from).into_iter();
        // Which branch is a remote's default: a push would send its commit alone.
        let remotes = std::fs::read_dir(repository.join(REMOTES));
        let remotes = remotes.into_iter().flatten().flatten();
        let defaults =
            remotes.map(|remote| Path::new(REMOTES).join(remote.file_name()).join("HEAD"));
        let files: Vec<_> = files.chain(defaults).collect();
        copy::send(&self.host, &repository, &files)?;
        match self.service.ask(&Request::Adapt { repository })? {
            Reply::Done => Ok(()),
            reply => Err(unexpected(reply)),
        }
    }

    /// The branches this worktree is not on follow the side that moved them.
    pub fn settle_branches(&mut self) -> Result<(), ExchangeError> {
        let Some(repository) = self.repository.clone() else {
            return Ok(());
        };
        let record = repository.join(format!("helm-branches-{}", self.host.ssh.key()));
        let ours = branches::of(&repository)?;
        let (theirs, mut apart) = self.branches_there(&repository)?;
        apart.extend(branches::current(&Repository::open(self.worktree.root())?));
        let changes = branches::settle(&branches::read(&record), &ours, &theirs, &apart);
        // One that cannot be written does not stop the others.
        if !changes.pushed.is_empty() {
            self.push_output(&changes.leases, &changes.pushed)?;
        }
        if !changes.fetched.is_empty() {
            self.fetch_output(&changes.fetched)?;
        }
        let ours = branches::of(&repository)?;
        let (theirs, _) = self.branches_there(&repository)?;
        let base = branches::common(&branches::read(&record), &ours.tips, &theirs);
        branches::write(&record, &base)?;
        Ok(())
    }

    fn branches_there(
        &mut self,
        repository: &Path,
    ) -> Result<(Tips, BTreeSet<String>), ExchangeError> {
        let repository = repository.to_owned();
        match self.service.ask(&Request::Branches { repository })? {
            Reply::Branches { tips, busy } => Ok((tips, busy)),
            reply => Err(unexpected(reply)),
        }
    }

    /// Remote branches and tags, as this Mac last fetched them.
    fn send_references(&self) -> Result<(), ExchangeError> {
        if self.repository.is_none() {
            return Ok(());
        }
        let refs = ["+refs/remotes/*:refs/remotes/*", "refs/tags/*:refs/tags/*"];
        self.push_output(&[], &refs.map(str::to_owned)).map(drop)
    }

    fn git(&self, args: &[&str]) -> Result<CliOutput, ExchangeError> {
        let envs = [
            ("GIT_DIR", self.worktree.git_dir().display().to_string()),
            ("GIT_SSH_COMMAND", self.host.ssh.transport()),
        ];
        let git_dir = self.worktree.git_dir();
        Ok(cli::run_with_env_timeout(
            git_dir,
            args,
            NETWORK_TIMEOUT,
            &envs,
        )?)
    }
}

/// The folder a session working in `cwd` takes along: its git worktree, else `cwd`.
pub fn worktree_at(cwd: &Path, home: &Path) -> Result<PathBuf, CheckpointError> {
    let repository = Repository::discover(cwd).ok();
    let worktree = repository.as_ref().and_then(Repository::workdir);
    let root: PathBuf = worktree.unwrap_or(cwd).components().collect();
    if home.starts_with(&root) {
        let why = "it works in the home folder itself, not in a project";
        return Err(CheckpointError::Failed(why.to_owned()));
    }
    Ok(root)
}

/// The repository `root` is a worktree of; `Err` when helm cannot carry it.
pub fn repository_of(root: &Path) -> Result<Option<PathBuf>, CheckpointError> {
    let Ok(repository) = Repository::open(root) else {
        return Ok(None);
    };
    if root.join(".gitmodules").exists() {
        let why = "a repository with submodules cannot move yet";
        return Err(CheckpointError::Failed(why.to_owned()));
    }
    let common = repository.commondir().to_owned();
    if common.join("lfs").exists() {
        let why = "a repository with Git LFS cannot move yet";
        return Err(CheckpointError::Failed(why.to_owned()));
    }
    // Without the slash git2 ends it with.
    Ok(Some(common.components().collect()))
}

fn transferred(output: CliOutput) -> Result<(), ExchangeError> {
    if output.success() {
        return Ok(());
    }
    Err(LinkError::told(&output.stderr).into())
}

fn unexpected(reply: Reply) -> ExchangeError {
    match reply {
        Reply::Unsettled => CheckpointError::Unsettled.into(),
        Reply::Moving => CheckpointError::Moving.into(),
        reply => LinkError::from(reply).into(),
    }
}
