pub mod branch;
pub mod cli;
pub mod commit;
pub mod commit_detail;
pub mod conflict;
pub mod diff;
pub mod discard;
pub mod edit;
pub mod file_tree;
pub mod forge;
pub mod graph;
pub mod intraline;
pub mod rebase;
pub mod side_by_side;
pub mod stage;
pub mod stash;
pub mod status;
pub mod sync;
pub mod tag;
#[cfg(target_os = "macos")]
pub mod worker;
pub mod worktree;

use std::path::Path;

pub fn is_repo(path: &Path) -> bool {
    git2::Repository::open(path).is_ok()
}

/// An existing folder without a repository of its own. One that git refuses to open
/// (foreign owner, corrupted) stays versioned: it is a repository, only unreadable.
pub fn is_unversioned(folder: &Path) -> bool {
    folder.is_dir()
        && git2::Repository::open(folder).is_err_and(|err| err.code() == git2::ErrorCode::NotFound)
}

/// The repository `path` belongs to, looked up from it and its parents; `None` when
/// nothing above it is versioned.
pub fn containing_repo(path: &Path) -> Result<Option<git2::Repository>, git2::Error> {
    match git2::Repository::discover(path) {
        Ok(repo) => Ok(Some(repo)),
        Err(err) if err.code() == git2::ErrorCode::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_repo_detects_git_dir_and_rejects_plain_dir() {
        let repo = tempfile::tempdir().unwrap();
        git2::Repository::init(repo.path()).unwrap();
        assert!(is_repo(repo.path()));

        let plain = tempfile::tempdir().unwrap();
        assert!(!is_repo(plain.path()));
    }
}
