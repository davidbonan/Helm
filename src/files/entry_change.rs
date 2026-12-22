//! What the files sidebar's context menu does to the worktree (specs/files.md §3.4):
//! new file or folder, rename, duplicate, move to the Trash.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use objc2_foundation::{NSFileManager, NSString, NSURL};

use crate::files::{child_path, parent_of, resolve, GIT_DIR};

/// One change to the worktree; paths relative to it, `/`-separated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryChange {
    CreateFile(String),
    CreateFolder(String),
    Rename { from: String, to: String },
    DuplicateFile(String),
    Trash(String),
}

impl EntryChange {
    /// The entry already on disk this change acts on.
    pub fn target(&self) -> Option<&str> {
        match self {
            Self::CreateFile(_) | Self::CreateFolder(_) => None,
            Self::Rename { from: path, .. } | Self::DuplicateFile(path) | Self::Trash(path) => {
                Some(path)
            }
        }
    }
}

/// A change waiting for the name the user types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Naming {
    /// The folder the file goes in, `""` for the root.
    NewFile {
        folder: String,
    },
    NewFolder {
        folder: String,
    },
    /// The entry to rename.
    Rename(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    Empty,
    Unchanged,
    Invalid,
    Taken,
}

impl Naming {
    pub fn initial_name(&self) -> &str {
        match self {
            Self::NewFile { .. } | Self::NewFolder { .. } => "",
            Self::Rename(path) => name_of(path),
        }
    }

    pub fn folder(&self) -> &str {
        match self {
            Self::NewFile { folder } | Self::NewFolder { folder } => folder,
            Self::Rename(path) => parent_of(path),
        }
    }

    /// The change `name` makes in the worktree `root`.
    pub fn change(&self, root: &Path, name: &str) -> Result<EntryChange, NameError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(NameError::Empty);
        }
        if name == self.initial_name() {
            return Err(NameError::Unchanged);
        }
        if !is_valid_name(name) {
            return Err(NameError::Invalid);
        }
        let to = child_path(self.folder(), name);
        let source = match self {
            Self::NewFile { .. } | Self::NewFolder { .. } => None,
            Self::Rename(from) => Some(root.join(from)),
        };
        if is_taken(&root.join(&to), source.as_deref()) {
            return Err(NameError::Taken);
        }
        Ok(match self {
            Self::NewFile { .. } => EntryChange::CreateFile(to),
            Self::NewFolder { .. } => EntryChange::CreateFolder(to),
            Self::Rename(from) => EntryChange::Rename {
                from: from.clone(),
                to,
            },
        })
    }
}

/// Applies `change` in the worktree `root`, never overwriting an entry; returns the
/// path it leaves, the trashed one included.
pub fn apply(root: &Path, change: &EntryChange) -> io::Result<String> {
    match change {
        EntryChange::CreateFile(path) => {
            fs::File::create_new(entry_path(root, path)?)?;
            Ok(path.clone())
        }
        EntryChange::CreateFolder(path) => {
            fs::create_dir(entry_path(root, path)?)?;
            Ok(path.clone())
        }
        EntryChange::Rename { from, to } => {
            let (source, destination) = (entry_path(root, from)?, entry_path(root, to)?);
            if is_taken(&destination, Some(&source)) {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("“{}” already exists", name_of(to)),
                ));
            }
            fs::rename(source, destination)?;
            Ok(to.clone())
        }
        EntryChange::DuplicateFile(path) => duplicate_file(root, path),
        EntryChange::Trash(path) => {
            move_to_trash(&entry_path(root, path)?)?;
            Ok(path.clone())
        }
    }
}

/// `path` after `from` became `to`: itself or an entry below it; `None` elsewhere.
pub fn renamed_path(path: &str, from: &str, to: &str) -> Option<String> {
    let below = path.strip_prefix(from)?;
    (below.is_empty() || below.starts_with('/')).then(|| format!("{to}{below}"))
}

/// Whether `path` is `entry` or lies below it.
pub fn is_within(path: &str, entry: &str) -> bool {
    renamed_path(path, entry, entry).is_some()
}

pub fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// `.git` in any case: the default macOS volume does not tell them apart.
fn is_valid_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && !name.contains(['/', '\0'])
        && !name.eq_ignore_ascii_case(GIT_DIR)
}

/// Whether an entry other than `source` stands at `destination`; on a volume blind to
/// case, `readme.md` is no obstacle to its own rename to `README.md`.
fn is_taken(destination: &Path, source: Option<&Path>) -> bool {
    if destination.symlink_metadata().is_err() {
        return false;
    }
    !source.is_some_and(|source| is_same_entry(source, destination))
}

fn is_same_entry(source: &Path, destination: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let folded = |path: &Path| path.to_string_lossy().to_lowercase();
    let inode = |path: &Path| {
        path.symlink_metadata()
            .ok()
            .map(|entry| (entry.dev(), entry.ino()))
    };
    folded(source) == folded(destination) && inode(source) == inode(destination)
}

/// The entry itself, a symlink not followed, its folder inside the worktree.
fn entry_path(root: &Path, path: &str) -> io::Result<PathBuf> {
    let name = name_of(path);
    if !is_valid_name(name) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("“{name}” is not a valid name"),
        ));
    }
    let folder = resolve(root, parent_of(path)).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "its folder is not in the worktree anymore",
        )
    })?;
    Ok(folder.join(name))
}

fn duplicate_file(root: &Path, path: &str) -> io::Result<String> {
    let source = entry_path(root, path)?;
    let copy = (1..)
        .map(|nth| child_path(parent_of(path), &copy_name(name_of(path), nth)))
        .find(|copy| !is_taken(&root.join(copy), None))
        .expect("an unbounded range always holds a free name");
    fs::copy(source, entry_path(root, &copy)?)?;
    Ok(copy)
}

/// `main.rs` ⇒ `main copy.rs`, then `main copy 2.rs`; `.env` ⇒ `.env copy`.
fn copy_name(name: &str, nth: usize) -> String {
    let (stem, extension) = name.split_at(stem_len(name));
    match nth {
        1 => format!("{stem} copy{extension}"),
        _ => format!("{stem} copy {nth}{extension}"),
    }
}

/// Bytes of `name` before its extension; all of it for a dotfile.
pub fn stem_len(name: &str) -> usize {
    name.rfind('.').filter(|dot| *dot > 0).unwrap_or(name.len())
}

fn move_to_trash(path: &Path) -> io::Result<()> {
    let path = path
        .to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "its path is not UTF-8"))?;
    // SAFETY: plain Foundation calls on owned objects; the default manager is thread-safe.
    unsafe {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, None)
            .map_err(|err| io::Error::other(err.localizedDescription().to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_keeps_the_extension_and_counts_from_the_second() {
        assert_eq!(copy_name("main.rs", 1), "main copy.rs");
        assert_eq!(copy_name("main.rs", 2), "main copy 2.rs");
        assert_eq!(copy_name(".env", 1), ".env copy");
        assert_eq!(copy_name("Makefile", 1), "Makefile copy");
    }

    #[test]
    fn a_rename_carries_what_lies_below_the_entry_and_nothing_beside_it() {
        assert_eq!(renamed_path("src", "src", "lib").as_deref(), Some("lib"));
        assert_eq!(
            renamed_path("src/ui/mod.rs", "src", "lib").as_deref(),
            Some("lib/ui/mod.rs")
        );
        assert_eq!(renamed_path("srcs/a.rs", "src", "lib"), None);
    }
}
