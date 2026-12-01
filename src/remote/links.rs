//! What a tap on a path in the mirror opens (specs/remote.md §7.6): a path of the
//! agent's worktree by its relative name, a file anywhere else by a grant.

use std::path::{Component, Path, PathBuf};

use crate::terminal::links::LinkAction;

const GIT_DIR: &str = ".git";

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Tapped {
    /// Relative to the worktree, `/`-separated.
    InWorktree {
        path: String,
        dir: bool,
    },
    Elsewhere(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TappedLink {
    pub target: Tapped,
    pub line: Option<u32>,
}

/// `None` for a URL, a folder outside the worktree, anything under a `.git`.
pub fn tapped(action: LinkAction, worktree: &Path) -> Option<TappedLink> {
    let (path, line, dir) = match action {
        LinkAction::File { path, line, .. } => (path, line, false),
        LinkAction::Folder(path) => (path, None, true),
        LinkAction::Url(_) => return None,
    };
    let path = path.canonicalize().ok()?;
    if path
        .components()
        .any(|part| part == Component::Normal(GIT_DIR.as_ref()))
    {
        return None;
    }
    let worktree = worktree.canonicalize().ok()?;
    let target = match path.strip_prefix(&worktree) {
        Ok(inside) => Tapped::InWorktree {
            path: inside.to_str()?.to_owned(),
            dir,
        },
        Err(_) if dir => return None,
        Err(_) => Tapped::Elsewhere(path),
    };
    Some(TappedLink { target, line })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Disk {
        _root: tempfile::TempDir,
        worktree: PathBuf,
        outside: PathBuf,
    }

    fn disk() -> Disk {
        let root = tempfile::tempdir().unwrap();
        let worktree = root.path().join("worktree");
        std::fs::create_dir_all(worktree.join("src")).unwrap();
        std::fs::create_dir_all(worktree.join(".git")).unwrap();
        std::fs::write(worktree.join("src/a.rs"), "").unwrap();
        std::fs::write(worktree.join(".git/config"), "").unwrap();
        let outside = root.path().join("shot.png");
        std::fs::write(&outside, "").unwrap();
        Disk {
            worktree,
            outside,
            _root: root,
        }
    }

    fn file(path: PathBuf, line: Option<u32>) -> LinkAction {
        LinkAction::File {
            path,
            line,
            column: None,
        }
    }

    #[test]
    fn a_path_in_the_worktree_is_named_relative_to_it() {
        let disk = disk();

        let source = tapped(
            file(disk.worktree.join("src/a.rs"), Some(42)),
            &disk.worktree,
        );
        let folder = tapped(
            LinkAction::Folder(disk.worktree.join("src")),
            &disk.worktree,
        );

        assert_eq!(
            source,
            Some(TappedLink {
                target: Tapped::InWorktree {
                    path: "src/a.rs".into(),
                    dir: false
                },
                line: Some(42)
            })
        );
        assert_eq!(
            folder.unwrap().target,
            Tapped::InWorktree {
                path: "src".into(),
                dir: true
            }
        );
    }

    #[test]
    fn a_file_outside_the_worktree_opens_but_no_folder_nor_git() {
        let disk = disk();
        let parent = disk.outside.parent().unwrap().to_path_buf();

        let shot = tapped(file(disk.outside.clone(), None), &disk.worktree);
        let folder = tapped(LinkAction::Folder(parent), &disk.worktree);
        let git = tapped(
            file(disk.worktree.join(".git/config"), None),
            &disk.worktree,
        );
        let url = tapped(
            LinkAction::Url("https://example.com".into()),
            &disk.worktree,
        );

        assert_eq!(
            shot.unwrap().target,
            Tapped::Elsewhere(disk.outside.canonicalize().unwrap())
        );
        assert_eq!([folder, git, url], [None, None, None]);
    }
}
