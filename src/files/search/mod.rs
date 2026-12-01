//! The files sidebar's search (specs/files.md §3.2): every file of the worktree,
//! read when a search starts, ranked by a fuzzy match on its path.

use std::cmp::{Ordering, Reverse};

use rayon::prelude::*;

use crate::files::parent_of;
use crate::fuzzy::fuzzy_match;

pub use index::index_files;

mod index;
pub mod runner;

/// Hits a search shows, best first.
const HITS_MAX: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedFile {
    /// Relative to the worktree, `/`-separated.
    pub path: String,
    pub symlink: bool,
    pub ignored: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileIndex {
    pub files: Vec<IndexedFile>,
    /// Stopped at the most files a search reads.
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub path: String,
    pub symlink: bool,
    pub ignored: bool,
    /// Char indexes the query matched in the name, then in the folder.
    pub name_matched: Vec<usize>,
    pub folder_matched: Vec<usize>,
}

impl SearchHit {
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// `""` for a file at the root.
    pub fn folder(&self) -> &str {
        parent_of(&self.path)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub text: String,
    /// Ignored files left out of the hits (files.md §3.3).
    pub hide_ignored: bool,
}

/// A worktree's index, ranked against each query.
#[derive(Debug, Default)]
pub struct FileSearch {
    index: FileIndex,
}

impl FileSearch {
    pub fn new(index: FileIndex) -> Self {
        Self { index }
    }

    /// Best first: a match in the name, then on the whole path; then the score,
    /// tracked files before ignored ones, the shorter path. Scored in parallel.
    pub fn hits(&self, query: &SearchQuery) -> Vec<SearchHit> {
        if query.text.trim().is_empty() {
            return Vec::new();
        }
        let mut scored: Vec<Scored> = self
            .index
            .files
            .par_iter()
            .filter(|file| !(query.hide_ignored && file.ignored))
            .filter_map(|file| Scored::of(file, &query.text))
            .collect();
        if scored.len() > HITS_MAX {
            scored.select_nth_unstable_by(HITS_MAX, Scored::rank);
            scored.truncate(HITS_MAX);
        }
        scored.sort_unstable_by(Scored::rank);
        scored.into_iter().map(Scored::into_hit).collect()
    }

    pub fn truncated(&self) -> bool {
        self.index.truncated
    }
}

/// A file the query matched, its path not yet copied: most never make the hits.
struct Scored<'a> {
    file: &'a IndexedFile,
    in_name: bool,
    score: i32,
    name_matched: Vec<usize>,
    folder_matched: Vec<usize>,
}

impl<'a> Scored<'a> {
    /// The whole path is matched as one text so a typed `/` meets the path's own.
    fn of(file: &'a IndexedFile, query: &str) -> Option<Self> {
        let name = file.path.rsplit('/').next().unwrap_or(&file.path);
        if let Some(found) = fuzzy_match(query, &[name]) {
            let name_matched = found.positions.into_iter().next().unwrap_or_default();
            return Some(Self {
                file,
                in_name: true,
                score: found.score,
                name_matched,
                folder_matched: Vec::new(),
            });
        }
        let found = fuzzy_match(query, &[&file.path])?;
        let name_start = file.path.chars().count() - name.chars().count();
        let folder_len = name_start.saturating_sub(1);
        let positions = found.positions.into_iter().flatten();
        Some(Self {
            file,
            in_name: false,
            score: found.score,
            folder_matched: positions.clone().filter(|&i| i < folder_len).collect(),
            name_matched: positions
                .filter_map(|i| i.checked_sub(name_start))
                .collect(),
        })
    }

    fn rank(&self, other: &Self) -> Ordering {
        self.key().cmp(&other.key())
    }

    fn key(&self) -> (Reverse<bool>, Reverse<i32>, bool, usize, &str) {
        (
            Reverse(self.in_name),
            Reverse(self.score),
            self.file.ignored,
            self.file.path.len(),
            &self.file.path,
        )
    }

    fn into_hit(self) -> SearchHit {
        SearchHit {
            path: self.file.path.clone(),
            symlink: self.file.symlink,
            ignored: self.file.ignored,
            name_matched: self.name_matched,
            folder_matched: self.folder_matched,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(paths: &[&str]) -> FileIndex {
        FileIndex {
            files: paths
                .iter()
                .map(|path| IndexedFile {
                    path: (*path).to_owned(),
                    symlink: false,
                    ignored: false,
                })
                .collect(),
            truncated: false,
        }
    }

    fn query(text: &str) -> SearchQuery {
        SearchQuery {
            text: text.to_owned(),
            hide_ignored: false,
        }
    }

    fn paths(hits: &[SearchHit]) -> Vec<String> {
        hits.iter().map(|hit| hit.path.clone()).collect()
    }

    fn ranked(paths: &[&str], text: &str) -> Vec<String> {
        self::paths(&FileSearch::new(index(paths)).hits(&query(text)))
    }

    /// `main.rs` in `src/b`, and in an ignored `tmp/a`.
    fn with_ignored_main() -> FileSearch {
        let mut files = index(&["tmp/a/main.rs", "src/b/main.rs"]);
        files.files[0].ignored = true;
        FileSearch::new(files)
    }

    #[test]
    fn a_match_in_the_name_outranks_one_spread_over_the_folders() {
        let paths = ["tree/editor/notes.md", "src/ui/file_tree.rs"];
        assert_eq!(
            ranked(&paths, "tree"),
            ["src/ui/file_tree.rs", "tree/editor/notes.md"]
        );
    }

    #[test]
    fn a_typed_slash_matches_across_folder_and_name() {
        let search = FileSearch::new(index(&["src/files/tree.rs", "src/ui/tree.rs"]));
        let hits = search.hits(&query("files/tr"));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].folder_matched, [4, 5, 6, 7, 8]);
        assert_eq!(
            hits[0].name_matched,
            [0, 1],
            "the slash between them lights nothing"
        );
    }

    #[test]
    fn a_tracked_file_wins_a_tie_over_an_ignored_one() {
        let hits = with_ignored_main().hits(&query("main"));
        assert_eq!(paths(&hits), ["src/b/main.rs", "tmp/a/main.rs"]);
    }

    #[test]
    fn hiding_the_ignored_files_leaves_them_out_of_the_hits() {
        let hits = with_ignored_main().hits(&SearchQuery {
            hide_ignored: true,
            ..query("main")
        });
        assert_eq!(paths(&hits), ["src/b/main.rs"]);
    }

    #[test]
    fn past_the_hits_shown_the_best_ones_are_kept_in_order() {
        let mut paths: Vec<String> = (0..HITS_MAX + 50)
            .map(|n| format!("m/a/i/n/{n}.rs"))
            .collect();
        paths.extend(["src/main.rs".to_owned(), "src/domain.rs".to_owned()]);
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();

        let hits = ranked(&paths, "main");

        assert_eq!(hits.len(), HITS_MAX);
        assert_eq!(hits[..2], ["src/main.rs", "src/domain.rs"]);
    }

    #[test]
    fn a_blank_query_finds_nothing() {
        assert!(ranked(&["a.rs"], "  ").is_empty());
    }
}
