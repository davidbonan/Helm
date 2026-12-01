//! Reading the worktree for the search (files.md §3.2): a parallel walk, each
//! thread asking git with its own handle whether an entry is ignored.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crossbeam_channel::Sender;
use ignore::{DirEntry, WalkBuilder, WalkState};
use rayon::slice::ParallelSliceMut;

use crate::files::{is_ignored, GIT_DIR};

use super::{FileIndex, IndexedFile};

/// Files a search reads, then it stops.
const INDEXED_MAX: usize = 50_000;

/// Build outputs and caches: never read once an ignore rule covers them. Other
/// ignored folders (a scratch dir) stay searchable.
const BUILD_FOLDERS: [&str; 22] = [
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "vendor",
    "coverage",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".turbo",
    ".parcel-cache",
    ".cache",
    ".gradle",
    ".venv",
    "venv",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    "DerivedData",
    "pnpm-store",
    "@types",
];

/// Every file of the worktree but `.git`, the ignored build folders and the
/// repositories nested in it; symlinks listed, never followed; inside an ignored
/// folder every entry is ignored. The files git keeps come first: past
/// [`INDEXED_MAX`], ignored ones are what is left out. Stops early once `cancelled`.
pub fn index_files(worktree: &Path, cancelled: &AtomicBool) -> FileIndex {
    if git2::Repository::open(worktree).is_err() {
        return FileIndex::default();
    }
    let walk = Walk {
        worktree,
        budget: AtomicUsize::new(INDEXED_MAX),
        truncated: AtomicBool::new(false),
        cancelled,
    };
    let (mut files, ignored_folders) = walk.run(&[worktree.to_owned()], Scope::Worktree);
    files.extend(walk.run(&ignored_folders, Scope::IgnoredFolders).0);
    files.par_sort_unstable_by(|a, b| a.path.cmp(&b.path));
    FileIndex {
        files,
        truncated: walk.truncated.into_inner(),
    }
}

#[derive(Clone, Copy)]
enum Scope {
    /// Git says which entry is ignored; an ignored folder is left for later.
    Worktree,
    /// Everything below these roots is ignored: no git asked.
    IgnoredFolders,
}

enum Found {
    File(IndexedFile),
    IgnoredFolder(PathBuf),
}

struct Walk<'a> {
    worktree: &'a Path,
    /// Files still to read before the index stops.
    budget: AtomicUsize,
    truncated: AtomicBool,
    cancelled: &'a AtomicBool,
}

impl Walk<'_> {
    /// The files found below `roots`, and the ignored folders met there.
    fn run(&self, roots: &[PathBuf], scope: Scope) -> (Vec<IndexedFile>, Vec<PathBuf>) {
        let Some((first, rest)) = roots.split_first() else {
            return (Vec::new(), Vec::new());
        };
        let mut builder = WalkBuilder::new(first);
        rest.iter().for_each(|root| {
            builder.add(root);
        });
        let (found, received) = crossbeam_channel::unbounded();
        builder.standard_filters(false).build_parallel().run(|| {
            // git2 handles are not Sync: one per walking thread.
            let repo = match scope {
                Scope::Worktree => git2::Repository::open(self.worktree).ok(),
                Scope::IgnoredFolders => None,
            };
            let found = found.clone();
            Box::new(move |entry| match entry {
                Ok(entry) => self.visit(&entry, repo.as_ref(), &found),
                Err(_) => WalkState::Continue,
            })
        });
        drop(found);
        let mut files = Vec::new();
        let mut ignored_folders = Vec::new();
        for found in received {
            match found {
                Found::File(file) => files.push(file),
                Found::IgnoredFolder(folder) => ignored_folders.push(folder),
            }
        }
        (files, ignored_folders)
    }

    /// `repo` is `None` below an ignored folder, where everything is ignored.
    fn visit(
        &self,
        entry: &DirEntry,
        repo: Option<&git2::Repository>,
        found: &Sender<Found>,
    ) -> WalkState {
        if self.cancelled.load(Ordering::Relaxed) {
            return WalkState::Quit;
        }
        // A root is the worktree, or an ignored folder already sorted out.
        if entry.depth() == 0 {
            return WalkState::Continue;
        }
        if entry.file_name() == GIT_DIR {
            return WalkState::Skip;
        }
        let (Some(path), Some(kind)) = (self.relative(entry.path()), entry.file_type()) else {
            return WalkState::Skip;
        };
        let ignored = repo.is_none_or(|repo| is_ignored(repo, Path::new(&path)));
        if !kind.is_dir() {
            let symlink = kind.is_symlink();
            return self.take_file(
                IndexedFile {
                    path,
                    symlink,
                    ignored,
                },
                found,
            );
        }
        if is_repository(entry.path()) || (ignored && is_build_folder(entry)) {
            return WalkState::Skip;
        }
        if ignored && repo.is_some() {
            let _ = found.send(Found::IgnoredFolder(entry.path().to_owned()));
            return WalkState::Skip;
        }
        WalkState::Continue
    }

    fn take_file(&self, file: IndexedFile, found: &Sender<Found>) -> WalkState {
        let taken = self
            .budget
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                left.checked_sub(1)
            })
            .is_ok();
        if !taken {
            self.truncated.store(true, Ordering::Relaxed);
            return WalkState::Quit;
        }
        let _ = found.send(Found::File(file));
        WalkState::Continue
    }

    /// `/`-separated, `None` for a path that is not UTF-8.
    fn relative(&self, path: &Path) -> Option<String> {
        path.strip_prefix(self.worktree)
            .ok()?
            .to_str()
            .map(str::to_owned)
    }
}

/// A repository or worktree nested in this one: its files are not this worktree's.
fn is_repository(folder: &Path) -> bool {
    folder.join(GIT_DIR).symlink_metadata().is_ok()
}

fn is_build_folder(entry: &DirEntry) -> bool {
    entry
        .file_name()
        .to_str()
        .is_some_and(|name| BUILD_FOLDERS.contains(&name))
}
