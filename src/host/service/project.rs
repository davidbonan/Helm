//! A project of the host, received here at the same path (specs/hosts.md §5.5).

use std::path::Path;

use git2::{Oid, Repository};

use crate::git::cli;
use crate::host::checkpoint::{
    kept_repository_path, Arrival, CheckpointError, Prevailing, Shared, Worktree, ARRIVED, SHARED,
};
use crate::host::wire::{Landing, Prepared, Project, Reply};

const IGNORES_CASE: &str = "core.ignorecase";

/// Makes a repository ready to receive it; what it already holds stays.
pub fn prepare(project: &Project, folders: &Path) -> Result<Prepared, CheckpointError> {
    let Project {
        worktree,
        repository,
        shared,
    } = project;
    let git_dir = match repository {
        Some(repository) => {
            if !repository.exists() {
                create_repository(repository)?;
            }
            repository.clone()
        }
        None => {
            std::fs::create_dir_all(&worktree.root)?;
            Worktree::open(worktree, folders)?;
            kept_repository_path(worktree, folders)
        }
    };
    let holds = |id: &str| -> Result<bool, CheckpointError> {
        let is_there = repository.is_none() || Repository::open(&worktree.root).is_ok();
        let kept = Repository::open(&git_dir)?;
        let held = kept.find_commit(Oid::from_str(id)?).is_ok();
        Ok(held && is_there)
    };
    let holds_shared = shared.as_deref().map(holds).transpose()?;
    Ok(Prepared {
        holds_shared: holds_shared.unwrap_or(false),
        git_dir,
    })
}

/// `<root>/.git` belongs to a main worktree, any other path to a bare repository.
fn create_repository(git_dir: &Path) -> Result<(), CheckpointError> {
    let root = git_dir.parent().filter(|_| git_dir.ends_with(".git"));
    match root {
        Some(root) => {
            std::fs::create_dir_all(root)?;
            Repository::init(root)?;
        }
        None => {
            Repository::init_bare(git_dir)?;
        }
    }
    Ok(())
}

/// Whether names that differ by their case are the same file is for this machine's own
/// files to say, asked as git does when it makes a repository.
pub fn adapt(repository: &Path) -> Result<Reply, CheckpointError> {
    let ignores_case = repository.join("CoNfIg").exists();
    let mut config = Repository::open(repository)?.config()?;
    if config.get_bool(IGNORES_CASE).ok() != Some(ignores_case) {
        config.set_bool(IGNORES_CASE, ignores_case)?;
    }
    Ok(Reply::Done)
}

/// `shared` is the last state both sides had, kept until the next one.
pub fn take(
    worktree: &Shared,
    shared: Option<&str>,
    folders: &Path,
) -> Result<Reply, CheckpointError> {
    let worktree = Worktree::open(worktree, folders)?;
    if let Some(shared) = shared {
        worktree.record(SHARED, Oid::from_str(shared)?)?;
    }
    let id = worktree.take()?.id.to_string();
    Ok(Reply::Taken { id })
}

/// Lands the checkpoint that just arrived. Work of this machine it replaces is kept here.
pub fn land(landing: &Landing, folders: &Path) -> Result<Reply, CheckpointError> {
    if let Some(repository) = &landing.repository {
        add_worktree(repository, &landing.worktree)?;
    }
    let worktree = Worktree::open(&landing.worktree, folders)?;
    let theirs = worktree
        .recorded(ARRIVED)
        .ok_or_else(|| CheckpointError::Failed("no checkpoint arrived".to_owned()))?;
    let base = landing.base.as_deref().map(Oid::from_str).transpose()?;
    let landed = worktree.land(&Arrival {
        base,
        theirs,
        prevailing: landing.prevailing,
    })?;
    if let (Some(loss), Prevailing::Theirs) = (&landed.loss, landing.prevailing) {
        worktree.set_aside(loss)?;
    }
    Ok(Reply::Landed {
        id: landed.checkpoint.id.to_string(),
        left_out: landed.loss.map(|loss| loss.left_out),
    })
}

/// A linked worktree whose files the checkpoint brings; the main one came with its
/// repository.
fn add_worktree(repository: &Path, worktree: &Shared) -> Result<(), CheckpointError> {
    if Repository::open(&worktree.root).is_ok() {
        return Ok(());
    }
    let arrived = Repository::open(repository)?.refname_to_id(&worktree.reference(ARRIVED))?;
    let root = worktree.root.to_string_lossy();
    let commit = format!("{arrived}^1^1");
    let added = cli::run(
        repository,
        &[
            "worktree",
            "add",
            "--quiet",
            "--detach",
            "--no-checkout",
            "--force",
            &root,
            &commit,
        ],
    )?;
    if added.success() {
        return Ok(());
    }
    Err(CheckpointError::Failed(added.stderr.trim().to_owned()))
}
