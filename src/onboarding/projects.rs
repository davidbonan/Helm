//! The projects behind the agents' sessions (specs/onboarding.md §4).

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::histories::{Account, Session};
use crate::git::{containing_repo, worktree};

/// A project used this recently is ticked at first…
const RECENT: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// …the most recent ones alone.
const TICKED_AT_MOST: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundProject {
    pub root: PathBuf,
    /// Not a plain folder, where helm runs nothing (overview.md §3.1).
    pub is_repository: bool,
    pub last_used: SystemTime,
    pub sessions: usize,
    /// Every account that worked there, the last used first.
    pub accounts: Vec<Account>,
}

/// The projects of `sessions`, the last used first. A session counts for the root of its
/// worktree or subfolder; a folder that is gone, `home`, its Library, what lies under
/// `scratch_dirs` and a plain folder that only holds other projects count for nothing.
pub fn found(
    mut sessions: Vec<Session>,
    home: &Path,
    scratch_dirs: &[PathBuf],
) -> Vec<FoundProject> {
    sessions.sort_by_key(|session| Reverse(session.last_used));
    let mut roots = HashMap::new();
    let mut projects: Vec<FoundProject> = Vec::new();
    for session in sessions {
        let root = roots
            .entry(session.folder)
            .or_insert_with_key(|folder| {
                root_of(folder).filter(|root| is_worked_in(&root.path, home, scratch_dirs))
            })
            .clone();
        let Some(root) = root else { continue };
        match projects
            .iter_mut()
            .find(|project| project.root == root.path)
        {
            Some(project) => {
                project.sessions += 1;
                if !project.accounts.contains(&session.account) {
                    project.accounts.push(session.account);
                }
            }
            None => projects.push(FoundProject {
                root: root.path,
                is_repository: root.is_repository,
                last_used: session.last_used,
                sessions: 1,
                accounts: vec![session.account],
            }),
        }
    }
    let all_roots: Vec<PathBuf> = projects.iter().map(|p| p.root.clone()).collect();
    projects.retain(|project| project.is_repository || !holds_another(&project.root, &all_roots));
    projects
}

/// The roots ticked at first among `projects`, the last used first.
pub fn ticked_at_first(projects: &[FoundProject], now: SystemTime) -> HashSet<PathBuf> {
    let is_recent = |project: &&FoundProject| {
        now.duration_since(project.last_used)
            .map_or(true, |since| since <= RECENT)
    };
    projects
        .iter()
        .filter(|project| project.is_repository)
        .take_while(is_recent)
        .take(TICKED_AT_MOST)
        .map(|project| project.root.clone())
        .collect()
}

/// The project a folder the user picks belongs to.
pub fn picked(folder: &Path) -> Option<FoundProject> {
    let root = root_of(folder)?;
    Some(FoundProject {
        root: root.path,
        is_repository: root.is_repository,
        last_used: SystemTime::now(),
        sessions: 0,
        accounts: Vec::new(),
    })
}

/// Where agents work without a project: temporary folders and helm's own.
pub fn scratch_dirs() -> Vec<PathBuf> {
    let helm = crate::persistence::support_file("");
    [Some(std::env::temp_dir()), Some("/tmp".into()), helm]
        .into_iter()
        .flatten()
        .filter_map(|dir| dir.canonicalize().ok())
        .collect()
}

#[derive(Clone)]
struct Root {
    path: PathBuf,
    is_repository: bool,
}

/// `None` when the folder is gone, or its repository unreadable.
fn root_of(folder: &Path) -> Option<Root> {
    let folder = folder.canonicalize().ok().filter(|path| path.is_dir())?;
    Some(match containing_repo(&folder).ok()? {
        Some(repo) => Root {
            path: worktree::resolve_root_repo(&repo).ok()?,
            is_repository: true,
        },
        None => Root {
            path: folder,
            is_repository: false,
        },
    })
}

fn is_worked_in(root: &Path, home: &Path, scratch_dirs: &[PathBuf]) -> bool {
    root != home
        && !root.starts_with(home.join("Library"))
        && !scratch_dirs.iter().any(|dir| root.starts_with(dir))
}

fn holds_another(folder: &Path, roots: &[PathBuf]) -> bool {
    roots
        .iter()
        .any(|root| root != folder && root.starts_with(folder))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    fn projects_used(days_ago: &[u32], now: SystemTime) -> Vec<FoundProject> {
        days_ago
            .iter()
            .enumerate()
            .map(|(index, days)| FoundProject {
                root: PathBuf::from(format!("/dev/{index}")),
                is_repository: true,
                last_used: now - DAY * *days,
                sessions: 1,
                accounts: vec![Account::Codex],
            })
            .collect()
    }

    #[test]
    fn only_projects_of_the_last_month_are_ticked() {
        let now = SystemTime::now();
        let projects = projects_used(&[0, 30, 31, 90], now);
        assert_eq!(ticked_at_first(&projects, now).len(), 2);
    }

    #[test]
    fn no_more_than_eight_projects_are_ticked() {
        let now = SystemTime::now();
        let projects = projects_used(&[1; 12], now);
        assert_eq!(ticked_at_first(&projects, now).len(), 8);
    }

    #[test]
    fn a_plain_folder_is_not_ticked_and_takes_no_place() {
        let now = SystemTime::now();
        let mut projects = projects_used(&[1; 9], now);
        projects[0].is_repository = false;
        let ticked = ticked_at_first(&projects, now);
        assert_eq!(ticked.len(), 8);
        assert!(!ticked.contains(&projects[0].root));
    }
}
