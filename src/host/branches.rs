//! The branches the hosted worktree is not on, kept the same on both sides
//! (specs/hosts.md §3): one moved on a single side follows on the other, one moved on
//! both stays as each has it.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use git2::Repository;
use serde::{Deserialize, Serialize};

use super::checkpoint::CheckpointError;

const HEADS: &str = "refs/heads/";

/// The commit each branch is at, by its short name.
pub type Tips = BTreeMap<String, String>;

/// The branches of a repository, and those its worktrees are on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branches {
    pub tips: Tips,
    pub checked_out: BTreeSet<String>,
}

/// The branch the worktree of `repo` is on, a short name.
pub fn current(repo: &Repository) -> Option<String> {
    let head = repo.find_reference("HEAD").ok()?;
    let branch = head.symbolic_target().ok()??;
    Some(branch.strip_prefix(HEADS)?.to_owned())
}

pub fn of(repository: &Path) -> Result<Branches, CheckpointError> {
    let repo = Repository::open(repository)?;
    let mut tips = Tips::new();
    for reference in repo.references_glob(&format!("{HEADS}*"))? {
        let reference = reference?;
        let branch = reference.name()?.strip_prefix(HEADS).map(str::to_owned);
        if let (Some(branch), Some(commit)) = (branch, reference.target()) {
            tips.insert(branch, commit.to_string());
        }
    }
    let linked = repo.worktrees()?;
    let linked = linked.iter().flatten().flatten();
    let linked = linked.filter_map(|name| {
        let worktree = repo.find_worktree(name).ok()?;
        current(&Repository::open_from_worktree(&worktree).ok()?)
    });
    let main = current(&repo).filter(|_| !repo.is_bare());
    Ok(Branches {
        checked_out: linked.chain(main).collect(),
        tips,
    })
}

/// What makes both sides alike again.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Settlement {
    /// Arguments of `git push`, the remote between the two.
    pub leases: Vec<String>,
    pub pushed: Vec<String>,
    /// Refspecs of `git fetch`.
    pub fetched: Vec<String>,
}

/// `base` holds the tips both sides last had. What `apart` names is left to others.
pub fn settle(base: &Tips, ours: &Branches, theirs: &Tips, apart: &BTreeSet<String>) -> Settlement {
    let mut settlement = Settlement::default();
    let names: BTreeSet<_> = ours.tips.keys().chain(theirs.keys()).collect();
    for name in names.into_iter().filter(|name| !apart.contains(*name)) {
        let (our, their) = (ours.tips.get(name), theirs.get(name));
        let shared = base.get(name);
        let refs = format!("{HEADS}{name}:{HEADS}{name}");
        if our == their {
            continue;
        }
        match (our, their) {
            (Some(_), Some(their)) if shared == Some(their) => {
                let lease = format!("--force-with-lease={HEADS}{name}:{their}");
                settlement.leases.push(lease);
                settlement.pushed.push(format!("+{refs}"));
            }
            (our, Some(_)) if shared == our => {
                if !ours.checked_out.contains(name) {
                    settlement.fetched.push(format!("+{refs}"));
                }
            }
            // Refused there unless it only adds commits.
            (Some(_), _) => settlement.pushed.push(refs),
            // Deleted here, and moved there since.
            (None, Some(their)) if shared != Some(their) => {
                settlement.fetched.push(format!("+{refs}"));
            }
            (None, _) => {}
        }
    }
    settlement
}

/// The tips both sides have; for a branch they still differ on, the one they last had in
/// `base`.
pub fn common(base: &Tips, ours: &Tips, theirs: &Tips) -> Tips {
    let names: BTreeSet<_> = ours.keys().chain(theirs.keys()).collect();
    let common = names.into_iter().filter_map(|name| {
        let (our, their) = (ours.get(name), theirs.get(name));
        let tip = if our == their { our } else { base.get(name) };
        Some((name.clone(), tip?.clone()))
    });
    common.collect()
}

/// One `<commit> <branch>` a line.
pub fn read(file: &Path) -> Tips {
    let lines = std::fs::read_to_string(file).unwrap_or_default();
    let tips = lines.lines().filter_map(|line| line.split_once(' '));
    tips.map(|(tip, name)| (name.to_owned(), tip.to_owned()))
        .collect()
}

pub fn write(file: &Path, tips: &Tips) -> io::Result<()> {
    let lines = tips.iter().map(|(name, tip)| format!("{tip} {name}\n"));
    std::fs::write(file, lines.collect::<String>())
}
