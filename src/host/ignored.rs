//! The files of a worktree its repository does not carry (specs/hosts.md §3): what git
//! ignores, and what is too large for it. The same rules on both sides.

use std::fs::Metadata;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::checkpoint::{CheckpointError, Worktree};

/// Past it, the user says whether it is copied.
pub const LARGE_BYTES: u64 = 500 * 1024 * 1024;
const MEASURE_TIME: Duration = Duration::from_secs(2);
/// Folders a tool fills again by itself.
const REBUILT: [&str; 18] = [
    "node_modules",
    ".venv",
    "venv",
    "__pycache__",
    ".next",
    ".nuxt",
    ".turbo",
    ".cache",
    ".parcel-cache",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".gradle",
    ".build",
    ".vite",
    "DerivedData",
    "Pods",
    ".DS_Store",
];
/// Marks a folder as a cache, whatever its name (`target`).
const CACHE_TAG: &str = "CACHEDIR.TAG";

/// A file or a whole folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Relative to the worktree's root.
    pub path: PathBuf,
    /// What was counted: less than what it holds when `is_cut_short`.
    pub bytes: u64,
    pub is_cut_short: bool,
    /// A folder a tool fills again, for the system it runs on.
    pub is_rebuilt: bool,
}

impl Entry {
    pub fn is_large(&self) -> bool {
        self.bytes > LARGE_BYTES || self.is_cut_short
    }
}

/// What was written on one side since a date of its own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    pub files: Vec<PathBuf>,
    /// Over [`LARGE_BYTES`].
    pub large: Vec<PathBuf>,
}

pub fn entries(worktree: &Worktree) -> Result<Vec<Entry>, CheckpointError> {
    let paths = worktree.uncarried()?;
    let root = worktree.root();
    let measured = paths.into_par_iter().map(|path| {
        let entry = root.join(&path);
        let (bytes, is_cut_short) = measure(&entry);
        Entry {
            path,
            bytes,
            is_cut_short,
            is_rebuilt: is_rebuilt(&entry),
        }
    });
    Ok(measured.collect())
}

pub fn written_since(worktree: &Worktree, since: SystemTime) -> Result<Written, CheckpointError> {
    Ok(written_in(worktree.root(), &worktree.uncarried()?, since))
}

/// Of the files and folders `entries` of `root`, outside those tools fill again.
pub fn written_in<'a>(
    root: &Path,
    entries: impl IntoIterator<Item = &'a PathBuf>,
    since: SystemTime,
) -> Written {
    let since = since.duration_since(UNIX_EPOCH).unwrap_or_default();
    let mut written = Written::default();
    for entry in entries {
        for_each_file(&root.join(entry), &mut |path, file| {
            let Ok(path) = path.strip_prefix(root) else {
                return;
            };
            if changed(file) < since {
                return;
            }
            let kept = if file.len() > LARGE_BYTES {
                &mut written.large
            } else {
                &mut written.files
            };
            kept.push(path.to_owned());
        });
    }
    written
}

/// Since the epoch: a copy keeps its content's date, not the one it was made at.
fn changed(file: &Metadata) -> Duration {
    let written = (file.mtime(), file.mtime_nsec());
    let (seconds, nanos) = written.max((file.ctime(), file.ctime_nsec()));
    Duration::new(seconds.max(0) as u64, nanos as u32)
}

fn is_rebuilt(path: &Path) -> bool {
    let name = path.file_name().and_then(|name| name.to_str());
    name.is_some_and(|name| REBUILT.contains(&name)) || path.join(CACHE_TAG).exists()
}

/// A link is a file, never followed.
fn for_each_file(path: &Path, visit: &mut impl FnMut(&Path, &Metadata)) {
    let Ok(file) = path.symlink_metadata() else {
        return;
    };
    if !file.is_dir() {
        return visit(path, &file);
    }
    if is_rebuilt(path) {
        return;
    }
    let entries = std::fs::read_dir(path).into_iter().flatten().flatten();
    for entry in entries {
        for_each_file(&entry.path(), visit);
    }
}

/// Every byte under `path`, as far as a couple of seconds allow; `true` when they did not.
fn measure(path: &Path) -> (u64, bool) {
    measure_up_to(u64::MAX, path)
}

/// [`measure`], over as soon as `path` holds more than `limit`.
pub fn measure_up_to(limit: u64, path: &Path) -> (u64, bool) {
    let deadline = Instant::now() + MEASURE_TIME;
    let mut bytes = 0;
    let mut folders = vec![path.to_owned()];
    while let Some(folder) = folders.pop() {
        if bytes > limit || Instant::now() > deadline {
            return (bytes, true);
        }
        let Ok(file) = folder.symlink_metadata() else {
            continue;
        };
        if !file.is_dir() {
            bytes += file.len();
            continue;
        }
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(inner) if inner.is_dir() => folders.push(entry.path()),
                Ok(inner) => bytes += inner.len(),
                Err(_) => {}
            }
        }
    }
    (bytes, false)
}
