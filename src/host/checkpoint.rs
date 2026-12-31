//! A worktree's whole state as one git commit, taken here, landed there (specs/hosts.md §5).

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use git2::{
    Commit, Delta, ErrorCode, Index, IndexEntry, Oid, Repository, RepositoryState, Signature,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::git::cli::{self, CliError, CliOutput};

/// Past this size an untracked file travels with the ignored ones, not in the repository.
pub const LARGE_FILE_BYTES: u64 = 50 * 1024 * 1024;

/// Fixed, and dated at the epoch: the same state gives the same id on both sides.
const AUTHOR: &str = "helm";
const AUTHOR_EMAIL: &str = "helm@localhost";
const INDEX_MESSAGE: &str = "index";
const DETACHED: &str = "detached";
const REFLOG: &str = "helm: from the host";

/// One per host beside git's own, whose lock a user's or an agent's command may need at
/// any time.
const OWN_INDEX: &str = "helm-index";
const KEPT_BRANCH: &str = "refs/heads/files";
/// Every one helm keeps, for any host.
const ALL_REFERENCES: &str = "refs/helm/*";
/// A file saved while the state lands is taken again, then merged again.
const LANDING_ATTEMPTS: usize = 3;
const CONFLICT_STAGE_BITS: u16 = 0x3000;
/// Paths given to one git command.
const PATHS_AT_ONCE: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckpointError {
    /// A merge, a rebase or a conflict is under way: the state settles once it ends.
    Unsettled,
    /// Files or git's index changed meanwhile: the next round carries them.
    Moving,
    Failed(String),
}

impl std::fmt::Display for CheckpointError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsettled => f.write_str("a merge, a rebase or a conflict is under way"),
            Self::Moving => f.write_str("files kept changing"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

impl From<git2::Error> for CheckpointError {
    fn from(err: git2::Error) -> Self {
        Self::Failed(err.message().to_owned())
    }
}

impl From<CliError> for CheckpointError {
    fn from(err: CliError) -> Self {
        Self::Failed(match err {
            CliError::NotFound => "git is missing".to_owned(),
            CliError::TimedOut(after) => format!("git took over {} s", after.as_secs()),
            CliError::Io(err) => err.to_string(),
        })
    }
}

impl From<io::Error> for CheckpointError {
    fn from(err: io::Error) -> Self {
        Self::Failed(err.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Head {
    /// `refs/heads/…`, `None` when detached.
    branch: Option<String>,
    /// `None` before the first commit.
    commit: Option<Oid>,
    upstream: Option<Upstream>,
}

/// Where a branch is pushed, and how far it was: a `git push` there shows here.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Upstream {
    remote: String,
    merge: String,
    tracking: String,
    commit: Oid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct State {
    files: Oid,
    index: Oid,
    head: Head,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoint {
    pub id: Oid,
    state: State,
}

/// Whose version stays where both sides changed the same thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Prevailing {
    Ours,
    Theirs,
}

/// A checkpoint of the other side, already in this repository.
#[derive(Debug, Clone, Copy)]
pub struct Arrival {
    /// The last state both sides shared; `None` when they never did.
    pub base: Option<Oid>,
    pub theirs: Oid,
    pub prevailing: Prevailing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Landed {
    pub checkpoint: Checkpoint,
    pub loss: Option<Loss>,
}

/// What a landing left out of a side's work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loss {
    /// That side's whole state.
    pub lost: Oid,
    pub left_out: LeftOut,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOut {
    /// Files where both sides changed the same lines.
    pub files: Vec<String>,
    /// Both sides committed: one's commits are off the branch.
    pub commits: bool,
}

/// Where the losing side's state is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Aside {
    pub reference: String,
    pub branch: Option<String>,
}

/// A worktree a host shares; its checkpoints go by the same name on both sides.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Shared {
    /// Its [`Ssh::key`](super::ssh::Ssh::key).
    host: String,
    /// Names it for both.
    worktree: String,
    pub root: PathBuf,
}

impl Shared {
    pub fn with(host: &str, root: &Path) -> Self {
        let digest = Sha256::digest(root.as_os_str().as_encoded_bytes());
        let worktree = digest[..6].iter().map(|byte| format!("{byte:02x}"));
        Self {
            host: host.to_owned(),
            worktree: worktree.collect(),
            root: root.to_owned(),
        }
    }

    /// `refs/helm/<host>/<worktree>/<name>`: no branch, so no graph shows it and no push
    /// sends it.
    pub fn reference(&self, name: &str) -> String {
        format!("refs/helm/{}/{}/{name}", self.host, self.worktree)
    }
}

/// The checkpoint taken or landed last.
pub const TAKEN: &str = "taken";
/// The last one received.
pub const ARRIVED: &str = "arrived";
/// The last state both sides had.
pub const SHARED: &str = "shared";

/// A git worktree, or a folder without git followed by a repository helm keeps elsewhere.
pub struct Worktree {
    shared: Shared,
    repo: Repository,
}

impl Worktree {
    /// `folders` holds the repositories of the folders without one.
    pub fn open(shared: &Shared, folders: &Path) -> Result<Self, CheckpointError> {
        let repo = match Repository::open(&shared.root) {
            Ok(repo) => repo,
            Err(err) if err.code() == ErrorCode::NotFound => kept_repository(shared, folders)?,
            Err(err) => return Err(err.into()),
        };
        Ok(Self {
            shared: shared.clone(),
            repo,
        })
    }

    pub fn root(&self) -> &Path {
        &self.shared.root
    }

    /// The repository to exchange checkpoints with.
    pub fn git_dir(&self) -> &Path {
        self.repo.path()
    }

    pub fn recorded(&self, name: &str) -> Option<Oid> {
        self.repo.refname_to_id(&self.shared.reference(name)).ok()
    }

    pub fn record(&self, name: &str, id: Oid) -> Result<(), CheckpointError> {
        self.repo
            .reference(&self.shared.reference(name), id, true, REFLOG)?;
        Ok(())
    }

    pub fn read(&self, id: Oid) -> Result<Checkpoint, CheckpointError> {
        let commit = self.repo.find_commit(id)?;
        let index = commit.parent(0)?;
        let mut lines = commit.message()?.lines();
        let branch = lines.next().filter(|branch| *branch != DETACHED);
        let upstream = lines.next().zip(index.parent_id(1).ok());
        let state = State {
            files: commit.tree_id(),
            index: index.tree_id(),
            head: Head {
                branch: branch.map(str::to_owned),
                commit: index.parent_id(0).ok(),
                upstream: upstream.and_then(|(line, commit)| Upstream::told(line, commit)),
            },
        };
        Ok(Checkpoint { id, state })
    }

    /// The two states are on different commits.
    pub fn has_other_commits(&self, (one, other): (Oid, Oid)) -> Result<bool, CheckpointError> {
        Ok(self.read(one)?.state.head.commit != self.read(other)?.state.head.commit)
    }

    pub fn take(&self) -> Result<Checkpoint, CheckpointError> {
        let index = Index::open(&self.repo.path().join("index"))?;
        if self.repo.state() != RepositoryState::Clean || index.has_conflicts() {
            return Err(CheckpointError::Unsettled);
        }
        self.follow_files()?;
        self.commit(State {
            files: self.tree_of(Index::open(&self.own_index())?)?,
            index: self.tree_of(index)?,
            head: self.head()?,
        })
    }

    /// Brings this worktree to what both sides made of `base`.
    pub fn land(&self, arrival: &Arrival) -> Result<Landed, CheckpointError> {
        let theirs = self.read(arrival.theirs)?;
        let base = arrival.base.map(|id| self.read(id)).transpose()?;
        for _ in 0..LANDING_ATTEMPTS {
            let ours = self.with_uncarried_of(self.take()?, theirs.state.files)?;
            let (target, loss) = match &base {
                Some(base) => self.settle(base, [&ours, &theirs], arrival.prevailing)?,
                None => self.settle_strangers([&ours, &theirs], arrival.prevailing)?,
            };
            match self.move_files(ours.state.files, target.files) {
                Err(CheckpointError::Moving) => continue,
                moved => moved?,
            }
            self.move_git_state(&ours.state, &target)?;
            return Ok(Landed {
                checkpoint: self.commit(target)?,
                loss,
            });
        }
        Err(CheckpointError::Moving)
    }

    /// `ours` with the files of this side no checkpoint held and that `theirs` has, as one
    /// too large the other side committed: git would not write over them.
    fn with_uncarried_of(
        &self,
        ours: Checkpoint,
        theirs: Oid,
    ) -> Result<Checkpoint, CheckpointError> {
        let [from, to] = [ours.state.files, theirs].map(|id| self.repo.find_tree(id));
        let changes = self
            .repo
            .diff_tree_to_tree(Some(&from?), Some(&to?), None)?;
        let added = changes
            .deltas()
            .filter(|delta| delta.status() == Delta::Added);
        let added = added.filter_map(|delta| delta.new_file().path()?.to_str().map(str::to_owned));
        let is_here = |path: &String| {
            let file = self.shared.root.join(path).symlink_metadata();
            file.is_ok_and(|file| !file.is_dir())
        };
        let mut uncarried: Vec<String> = added.filter(is_here).collect();
        self.forget_other_cases(&mut uncarried)?;
        if uncarried.is_empty() {
            return Ok(ours);
        }
        self.follow_whatever_git_ignores(&uncarried)?;
        self.commit(State {
            files: self.tree_of(Index::open(&self.own_index())?)?,
            ..ours.state
        })
    }

    /// A Mac's disk finds `Lib.rs` where `lib.rs` is: a file helm follows, about to be renamed.
    fn forget_other_cases(&self, paths: &mut Vec<String>) -> Result<(), CheckpointError> {
        if paths.is_empty() || !self.ignores_case()? {
            return Ok(());
        }
        let own = Index::open(&self.own_index())?;
        let followed: HashSet<_> = own.iter().map(|entry| lowercase(&entry.path)).collect();
        paths.retain(|path| !followed.contains(&lowercase(path.as_bytes())));
        Ok(())
    }

    /// Keeps the losing side's state: a ref, and a branch for commits off theirs.
    pub fn set_aside(&self, loss: &Loss) -> Result<Aside, CheckpointError> {
        let reference = self
            .shared
            .reference(&format!("aside/{}", short(loss.lost)));
        self.repo.reference(&reference, loss.lost, true, REFLOG)?;
        let head = self.read(loss.lost)?.state.head;
        let branch = match (loss.left_out.commits, head.commit) {
            (true, Some(commit)) => Some(self.branch_aside(head.branch.as_deref(), commit)?),
            _ => None,
        };
        Ok(Aside { reference, branch })
    }

    fn branch_aside(&self, branch: Option<&str>, commit: Oid) -> Result<String, CheckpointError> {
        let branch = branch.map_or(DETACHED, short_branch);
        let name = format!("{branch}-aside-{}", short(commit));
        self.repo
            .branch(&name, &self.repo.find_commit(commit)?, true)?;
        Ok(name)
    }

    fn own_index(&self) -> PathBuf {
        let name = format!("{OWN_INDEX}-{}", self.shared.host);
        self.repo.path().join(name)
    }

    /// helm's index holds the files as they are, read by their dates like git's own.
    fn follow_files(&self) -> Result<(), CheckpointError> {
        let own = self.own_index();
        if !own.exists() {
            match std::fs::copy(self.repo.path().join("index"), &own) {
                Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err.into()),
                _ => {}
            }
        }
        self.follow_renames_by_case()?;
        let large = self.large_untracked_files()?;
        let left_out: Vec<String> = large
            .iter()
            .map(|path| format!(":(exclude,top,literal){path}"))
            .collect();
        let mut add = vec!["add", "--all", "--ignore-errors", "--", "."];
        add.extend(left_out.iter().map(String::as_str));
        let added = self.git_on_own_index(&add)?;
        // 1: a file vanished or cannot be read; the others are in.
        if !matches!(added.code, Some(0 | 1)) {
            return Err(failure(&added));
        }
        let forced = [
            "ls-files",
            "--cached",
            "--ignored",
            "--exclude-standard",
            "-z",
        ];
        let forced = self.git(&forced, &[])?.stdout;
        let forced: Vec<_> = forced.split_terminator('\0').map(str::to_owned).collect();
        self.follow_whatever_git_ignores(&forced)?;
        if large.is_empty() {
            return Ok(());
        }
        let mut forget = vec!["update-index", "--force-remove", "--"];
        forget.extend(large.iter().map(String::as_str));
        succeeded(self.git_on_own_index(&forget)?)
    }

    /// Those the user had git make: on a disk that ignores case, `git add` keeps the old name.
    fn follow_renames_by_case(&self) -> Result<(), CheckpointError> {
        if !self.ignores_case()? {
            return Ok(());
        }
        let paths = |index: PathBuf| -> Result<HashSet<Vec<u8>>, CheckpointError> {
            Ok(Index::open(&index)?
                .iter()
                .map(|entry| entry.path)
                .collect())
        };
        let users = paths(self.repo.path().join("index"))?;
        let own = paths(self.own_index())?;
        let new: HashSet<_> = users.difference(&own).map(|path| lowercase(path)).collect();
        if new.is_empty() {
            return Ok(());
        }
        let old = own.difference(&users);
        let old: Vec<_> = old.filter(|path| new.contains(&lowercase(path))).collect();
        for paths in old.chunks(PATHS_AT_ONCE) {
            let paths: Vec<_> = paths
                .iter()
                .map(|path| String::from_utf8_lossy(path))
                .collect();
            let mut forget = vec!["update-index", "--force-remove", "--"];
            forget.extend(paths.iter().map(|path| path.as_ref()));
            succeeded(self.git_on_own_index(&forget)?)?;
        }
        Ok(())
    }

    fn ignores_case(&self) -> Result<bool, CheckpointError> {
        let ignores_case = self.repo.config()?.get_bool("core.ignorecase");
        Ok(ignores_case.unwrap_or(false))
    }

    fn follow_whatever_git_ignores(&self, paths: &[String]) -> Result<(), CheckpointError> {
        for paths in paths.chunks(PATHS_AT_ONCE) {
            let mut add = vec!["update-index", "--add", "--remove", "--"];
            add.extend(paths.iter().map(String::as_str));
            succeeded(self.git_on_own_index(&add)?)?;
        }
        Ok(())
    }

    /// What no checkpoint holds, relative to the root: ignored entries, folders whole,
    /// and untracked files too large.
    pub fn uncarried(&self) -> Result<Vec<PathBuf>, CheckpointError> {
        let ignored = self.git(
            &[
                "ls-files",
                "--others",
                "--ignored",
                "--exclude-standard",
                "--directory",
                "-z",
            ],
            &[],
        )?;
        let ignored = ignored.stdout.split_terminator('\0');
        let large = self.large_untracked_files()?;
        Ok(ignored
            .map(|path| path.trim_end_matches('/'))
            .chain(large.iter().map(String::as_str))
            .map(PathBuf::from)
            .collect())
    }

    fn large_untracked_files(&self) -> Result<Vec<String>, CheckpointError> {
        let untracked = self.git(&["ls-files", "--others", "--exclude-standard", "-z"], &[])?;
        let is_large = |path: &&str| {
            std::fs::symlink_metadata(self.shared.root.join(path))
                .is_ok_and(|file| file.is_file() && file.len() > LARGE_FILE_BYTES)
        };
        Ok(untracked
            .stdout
            .split_terminator('\0')
            .filter(is_large)
            .map(str::to_owned)
            .collect())
    }

    fn tree_of(&self, mut index: Index) -> Result<Oid, CheckpointError> {
        Ok(index.write_tree_to(&self.repo)?)
    }

    fn head(&self) -> Result<Head, CheckpointError> {
        let head = self.repo.find_reference("HEAD")?;
        let branch = head.symbolic_target()?.map(str::to_owned);
        let commit = self.repo.head().ok().and_then(|head| head.target());
        let upstream = match (&branch, commit) {
            (Some(branch), Some(_)) => self.upstream(branch),
            _ => None,
        };
        Ok(Head {
            branch,
            commit,
            upstream,
        })
    }

    /// `None` as well when its remote branch was never fetched here.
    fn upstream(&self, branch: &str) -> Option<Upstream> {
        let text = |buffer: git2::Buf| buffer.as_str().ok().map(str::to_owned);
        let tracking = text(self.repo.branch_upstream_name(branch).ok()?)?;
        Some(Upstream {
            remote: text(self.repo.branch_upstream_remote(branch).ok()?)?,
            merge: text(self.repo.branch_upstream_merge(branch).ok()?)?,
            commit: self.repo.refname_to_id(&tracking).ok()?,
            tracking,
        })
    }

    fn commit(&self, state: State) -> Result<Checkpoint, CheckpointError> {
        let upstream = state.head.upstream.as_ref();
        let history = state.head.commit.into_iter();
        let history = history.chain(upstream.map(|upstream| upstream.commit));
        let index = self.bare_commit(INDEX_MESSAGE, state.index, history.collect())?;
        let branch = state.head.branch.as_deref().unwrap_or(DETACHED);
        let message = match upstream {
            Some(upstream) => format!("{branch}\n{}", upstream.line()),
            None => branch.to_owned(),
        };
        let id = self.bare_commit(&message, state.files, vec![index])?;
        self.record(TAKEN, id)?;
        Ok(Checkpoint { id, state })
    }

    fn bare_commit(
        &self,
        message: &str,
        tree: Oid,
        parents: Vec<Oid>,
    ) -> Result<Oid, CheckpointError> {
        let author = Signature::new(AUTHOR, AUTHOR_EMAIL, &git2::Time::new(0, 0))?;
        let tree = self.repo.find_tree(tree)?;
        let parents = parents.into_iter().map(|id| self.repo.find_commit(id));
        let parents: Vec<Commit<'_>> = parents.collect::<Result<_, _>>()?;
        let parents: Vec<_> = parents.iter().collect();
        Ok(self
            .repo
            .commit(None, &author, &author, message, &tree, &parents)?)
    }

    fn settle(
        &self,
        base: &Checkpoint,
        [ours, theirs]: [&Checkpoint; 2],
        prevailing: Prevailing,
    ) -> Result<(State, Option<Loss>), CheckpointError> {
        let states = [&base.state, &ours.state, &theirs.state];
        let (files, conflicts) = self.merge(states.map(|side| side.files), prevailing)?;
        let (index, _) = self.merge(states.map(|side| side.index), prevailing)?;
        let (head, commits) = self.settle_heads(states.map(|side| &side.head), prevailing)?;
        let left_out = LeftOut {
            files: conflicts,
            commits,
        };
        let lost = match prevailing {
            Prevailing::Ours => theirs.id,
            Prevailing::Theirs => ours.id,
        };
        Ok((State { files, index, head }, left_out.of(lost)))
    }

    /// Without a common state nothing tells who changed what: one side's stays whole.
    fn settle_strangers(
        &self,
        [ours, theirs]: [&Checkpoint; 2],
        prevailing: Prevailing,
    ) -> Result<(State, Option<Loss>), CheckpointError> {
        let (kept, lost) = match prevailing {
            Prevailing::Ours => (ours, theirs),
            Prevailing::Theirs => (theirs, ours),
        };
        let holds_nothing_more =
            lost.state.files == kept.state.files || self.is_committed(&lost.state)?;
        let left_out = LeftOut {
            files: if holds_nothing_more {
                Vec::new()
            } else {
                vec![".".to_owned()]
            },
            commits: match (lost.state.head.commit, kept.state.head.commit) {
                (Some(lost), Some(kept)) => !self.holds(kept, lost)?,
                (lost, _) => lost.is_some(),
            },
        };
        Ok((kept.state.clone(), left_out.of(lost.id)))
    }

    /// Nothing in it but what its last commit holds, or nothing at all.
    fn is_committed(&self, state: &State) -> Result<bool, CheckpointError> {
        if state.files == self.repo.treebuilder(None)?.write()? {
            return Ok(true);
        }
        Ok(match state.head.commit {
            Some(commit) => state.files == self.repo.find_commit(commit)?.tree_id(),
            None => false,
        })
    }

    /// What both sides changed since `base`; on the same lines, `prevailing`'s whole file.
    fn merge(
        &self,
        [base, ours, theirs]: [Oid; 3],
        prevailing: Prevailing,
    ) -> Result<(Oid, Vec<String>), CheckpointError> {
        if theirs == base || theirs == ours {
            return Ok((ours, Vec::new()));
        }
        if ours == base {
            return Ok((theirs, Vec::new()));
        }
        let [base, ours, theirs] = [base, ours, theirs].map(|id| self.repo.find_tree(id));
        let mut merged = self.repo.merge_trees(&base?, &ours?, &theirs?, None)?;
        let conflicts = merged.conflicts()?.collect::<Result<Vec<_>, _>>()?;
        let mut files = Vec::new();
        for conflict in conflicts {
            let entries = [&conflict.ancestor, &conflict.our, &conflict.their];
            for entry in entries.into_iter().flatten() {
                let path = String::from_utf8_lossy(&entry.path).into_owned();
                let _ = merged.conflict_remove(Path::new(&path));
                if !files.contains(&path) {
                    files.push(path);
                }
            }
            let kept = match prevailing {
                Prevailing::Ours => conflict.our,
                Prevailing::Theirs => conflict.their,
            };
            if let Some(entry) = kept {
                merged.add(&IndexEntry {
                    flags: entry.flags & !CONFLICT_STAGE_BITS,
                    ..entry
                })?;
            }
        }
        Ok((merged.write_tree_to(&self.repo)?, files))
    }

    /// The head of the side that moved it, and whether the other's commits are left out.
    fn settle_heads(
        &self,
        [base, ours, theirs]: [&Head; 3],
        prevailing: Prevailing,
    ) -> Result<(Head, bool), CheckpointError> {
        if theirs == base || theirs == ours {
            return Ok((ours.clone(), false));
        }
        if ours == base {
            return Ok((theirs.clone(), false));
        }
        if let (true, Some(our), Some(their)) =
            (ours.branch == theirs.branch, ours.commit, theirs.commit)
        {
            if self.holds(our, their)? {
                return Ok((ours.clone(), false));
            }
            if self.holds(their, our)? {
                return Ok((theirs.clone(), false));
            }
        }
        let kept = match prevailing {
            Prevailing::Ours => ours,
            Prevailing::Theirs => theirs,
        };
        Ok((kept.clone(), true))
    }

    fn holds(&self, commit: Oid, ancestor: Oid) -> Result<bool, CheckpointError> {
        Ok(commit == ancestor || self.repo.graph_descendant_of(commit, ancestor)?)
    }

    fn move_files(&self, from: Oid, to: Oid) -> Result<(), CheckpointError> {
        if from == to {
            return Ok(());
        }
        let (from, to) = (from.to_string(), to.to_string());
        succeeded(self.git_on_own_index(&["read-tree", "-m", "-u", &from, &to])?)
    }

    fn move_git_state(&self, from: &State, to: &State) -> Result<(), CheckpointError> {
        if from.head != to.head {
            self.move_head(&to.head)?;
        }
        if from.index == to.index {
            return Ok(());
        }
        succeeded(self.git(&["read-tree", "-i", "-m", &to.index.to_string()], &[])?)?;
        // Exits with 1 while files differ from the index, as they may.
        self.git(&["update-index", "-q", "--refresh"], &[])?;
        Ok(())
    }

    fn move_head(&self, head: &Head) -> Result<(), CheckpointError> {
        match (&head.branch, head.commit) {
            (Some(branch), commit) => {
                if let Some(commit) = commit {
                    self.repo.reference(branch, commit, true, REFLOG)?;
                }
                self.repo.set_head(branch)?;
            }
            (None, Some(commit)) => self.repo.set_head_detached(commit)?,
            (None, None) => {}
        }
        match (&head.branch, &head.upstream) {
            (Some(branch), Some(upstream)) => self.follow_upstream(branch, upstream),
            _ => Ok(()),
        }
    }

    fn follow_upstream(&self, branch: &str, upstream: &Upstream) -> Result<(), CheckpointError> {
        self.repo
            .reference(&upstream.tracking, upstream.commit, true, REFLOG)?;
        let name = short_branch(branch);
        let mut config = self.repo.config()?;
        for (key, value) in [("remote", &upstream.remote), ("merge", &upstream.merge)] {
            let key = format!("branch.{name}.{key}");
            if config.get_string(&key).ok().as_ref() != Some(value) {
                config.set_str(&key, value)?;
            }
        }
        Ok(())
    }

    fn git_on_own_index(&self, args: &[&str]) -> Result<CliOutput, CheckpointError> {
        let index = self.own_index().to_string_lossy().into_owned();
        self.git(args, &[("GIT_INDEX_FILE", index)])
    }

    /// Runs no hook of the user's.
    fn git(&self, args: &[&str], envs: &[(&str, String)]) -> Result<CliOutput, CheckpointError> {
        let git_dir = format!("--git-dir={}", self.repo.path().display());
        let work_tree = format!("--work-tree={}", self.shared.root.display());
        let mut all = vec![
            git_dir.as_str(),
            work_tree.as_str(),
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.safecrlf=false",
            "-c",
            "core.fsmonitor=false",
        ];
        all.extend(args);
        Ok(cli::run_with_env(&self.shared.root, &all, envs)?)
    }
}

impl LeftOut {
    fn of(self, lost: Oid) -> Option<Loss> {
        (self != Self::default()).then_some(Loss {
            lost,
            left_out: self,
        })
    }
}

impl Upstream {
    fn line(&self) -> String {
        format!("{} {} {}", self.remote, self.merge, self.tracking)
    }

    fn told(line: &str, commit: Oid) -> Option<Self> {
        let mut words = line.split(' ').map(str::to_owned);
        Some(Self {
            remote: words.next()?,
            merge: words.next()?,
            tracking: words.next()?,
            commit,
        })
    }
}

fn lowercase(path: &[u8]) -> String {
    String::from_utf8_lossy(path).to_lowercase()
}

fn short_branch(branch: &str) -> &str {
    branch.strip_prefix("refs/heads/").unwrap_or(branch)
}

fn succeeded(output: CliOutput) -> Result<(), CheckpointError> {
    if output.success() {
        return Ok(());
    }
    Err(failure(&output))
}

/// git's words for a file or an index that changed under it.
const MOVING: [&str; 4] = [
    "not uptodate",
    "would be overwritten",
    "would be removed",
    "index.lock",
];

fn failure(output: &CliOutput) -> CheckpointError {
    if MOVING.iter().any(|words| output.stderr.contains(words)) {
        return CheckpointError::Moving;
    }
    CheckpointError::Failed(output.stderr.trim().to_owned())
}

fn short(id: Oid) -> String {
    id.to_string()[..10].to_owned()
}

/// helm already carried a worktree of `repository`, to or from here.
pub fn is_shared(repository: &Repository) -> bool {
    let references = repository.references_glob(ALL_REFERENCES);
    references.is_ok_and(|mut references| references.next().is_some())
}

/// Where a folder without git has its repository.
pub fn kept_repository_path(shared: &Shared, folders: &Path) -> PathBuf {
    folders.join(format!("{}-{}.git", shared.host, shared.worktree))
}

fn kept_repository(shared: &Shared, folders: &Path) -> Result<Repository, CheckpointError> {
    let dir = kept_repository_path(shared, folders);
    if !dir.is_dir() {
        std::fs::create_dir_all(folders)?;
        let repo = Repository::init_bare(&dir)?;
        repo.set_head(KEPT_BRANCH)?;
        let mut config = repo.config()?;
        config.set_bool("core.bare", false)?;
        config.set_str("core.worktree", &shared.root.to_string_lossy())?;
    }
    Ok(Repository::open(&dir)?)
}
