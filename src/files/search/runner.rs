//! The files sidebar's search off the UI thread (files.md §3.2): one thread reads
//! the worktree, then ranks the queries sent, only the latest of a burst.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};

use super::{index_files, FileSearch, SearchHit, SearchQuery};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ranked {
    /// The query these hits answer: a burst's later ones are still on the way.
    pub query: SearchQuery,
    pub hits: Arc<[SearchHit]>,
    /// The worktree holds more files than a search reads.
    pub truncated: bool,
}

/// Dropping it stops the thread, mid-read included.
pub struct SearchRunner {
    queries: Sender<SearchQuery>,
    ranked: Receiver<Ranked>,
    cancelled: Arc<AtomicBool>,
    sent: Option<SearchQuery>,
    latest: Option<Ranked>,
}

impl SearchRunner {
    /// Starts reading `worktree` at once; `on_ranked` runs on the thread after each reply.
    pub fn spawn(worktree: &Path, on_ranked: impl Fn() + Send + 'static) -> Self {
        let (queries, asked) = crossbeam_channel::unbounded();
        let (answer, ranked) = crossbeam_channel::unbounded();
        let cancelled = Arc::new(AtomicBool::new(false));
        let thread = Thread {
            worktree: worktree.to_owned(),
            asked,
            answer,
            cancelled: Arc::clone(&cancelled),
        };
        std::thread::spawn(move || thread.run(on_ranked));
        Self {
            queries,
            ranked,
            cancelled,
            sent: None,
            latest: None,
        }
    }

    /// Sends `query` unless it is the one sent last.
    pub fn send(&mut self, query: &SearchQuery) {
        if self.sent.as_ref() == Some(query) {
            return;
        }
        self.sent = Some(query.clone());
        let _ = self.queries.send(query.clone());
    }

    /// The last query ranked so far, `None` while the worktree is being read.
    pub fn latest(&mut self) -> Option<&Ranked> {
        if let Some(ranked) = self.ranked.try_iter().last() {
            self.latest = Some(ranked);
        }
        self.latest.as_ref()
    }
}

impl Drop for SearchRunner {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

struct Thread {
    worktree: PathBuf,
    asked: Receiver<SearchQuery>,
    answer: Sender<Ranked>,
    cancelled: Arc<AtomicBool>,
}

impl Thread {
    /// Ends once the runner is dropped.
    fn run(self, on_ranked: impl Fn()) {
        let search = FileSearch::new(index_files(&self.worktree, &self.cancelled));
        while let Ok(query) = self.asked.recv() {
            let query = self.asked.try_iter().last().unwrap_or(query);
            let ranked = Ranked {
                hits: search.hits(&query).into(),
                query,
                truncated: search.truncated(),
            };
            if self.answer.send(ranked).is_err() {
                return;
            }
            on_ranked();
        }
    }
}
