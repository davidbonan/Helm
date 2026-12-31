//! A project of the host, received here at the same path (specs/hosts.md §5.5).

use std::path::{Path, PathBuf};
use std::process::Command;

use git2::{Oid, Repository};

use crate::git::cli;
use crate::host::checkpoint::{
    is_shared, kept_repository_path, Arrival, CheckpointError, Prevailing, Shared, Worktree,
    ARRIVED, SHARED,
};
use crate::host::exchange::REPOSITORY_FILES;
use crate::host::install::{folders, kept_aside_now};
use crate::host::wire::{Landing, Prepared, Project, Reply};

const IGNORES_CASE: &str = "core.ignorecase";

/// Makes a repository ready to receive it; what it already holds stays. `folder` is
/// helm's.
pub fn prepare(project: &Project, folder: &Path) -> Result<Prepared, CheckpointError> {
    let folders = &folders(folder);
    let Project {
        worktree,
        repository,
        shared,
    } = project;
    let mut kept_aside = Vec::new();
    let git_dir = match repository {
        Some(repository) => {
            if repository.exists() {
                kept_aside = keep_settings_aside(repository, folder)?;
            } else {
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
        kept_aside,
    })
}

/// A copy of what this Mac's settings are to replace in a repository helm never brought;
/// returns what was copied.
fn keep_settings_aside(repository: &Path, folder: &Path) -> Result<Vec<PathBuf>, CheckpointError> {
    if is_shared(&Repository::open(repository)?) {
        return Ok(Vec::new());
    }
    let settings = REPOSITORY_FILES.iter().map(|name| repository.join(name));
    let settings: Vec<_> = settings.filter(|path| path.exists()).collect();
    let place = repository.strip_prefix("/").unwrap_or(repository);
    let place = kept_aside_now(folder).join(place);
    std::fs::create_dir_all(&place)?;
    let copied = Command::new("cp")
        .arg("-Rp")
        .args(&settings)
        .arg(&place)
        .output()?;
    if copied.status.success() {
        return Ok(settings);
    }
    let said = String::from_utf8_lossy(&copied.stderr).trim().to_owned();
    Err(CheckpointError::Failed(said))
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
    let is_own_loss = landing.prevailing == Prevailing::Theirs;
    let own_loss = landed.loss.as_ref().filter(|_| is_own_loss);
    let aside = own_loss.map(|loss| worktree.set_aside(loss)).transpose()?;
    Ok(Reply::Landed {
        id: landed.checkpoint.id.to_string(),
        left_out: landed.loss.map(|loss| loss.left_out),
        aside,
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
