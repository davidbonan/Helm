//! The analyses under way (specs/onboarding.md §5): a few at a time, off the UI thread,
//! each project on its own.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};

use super::agents::Reader;
use super::analysis::{analyze, Desk};
use super::setup::RunSetup;

const AT_ONCE: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    Waiting,
    Reading,
    Done(RunSetup),
    Failed(String),
}

impl Progress {
    pub fn is_settled(&self) -> bool {
        matches!(self, Progress::Done(_) | Progress::Failed(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analysis {
    pub root: PathBuf,
    pub reader: Reader,
    pub progress: Progress,
}

impl Analysis {
    /// `reader` read the project at `root`, or is about to: nothing to ask again.
    pub fn covers(&self, root: &Path, reader: &Reader) -> bool {
        let has_failed = matches!(self.progress, Progress::Failed(_));
        self.root == root && self.reader == *reader && !has_failed
    }
}

struct Attempt {
    id: u64,
    root: PathBuf,
    is_cancelled: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

struct Answered {
    attempt: u64,
    root: PathBuf,
    setup: Result<RunSetup, String>,
}

/// Dropped, it stops every agent it started.
pub struct AnalysisRunner {
    shell: PathBuf,
    schema_file: PathBuf,
    timeout: Duration,
    on_event: Arc<dyn Fn() + Send + Sync>,
    analyses: Vec<Analysis>,
    attempts: Vec<Attempt>,
    /// Cancelled, their agent maybe not dead yet.
    stopping: Vec<Attempt>,
    next_attempt: u64,
    answers_tx: Sender<Answered>,
    answers_rx: Receiver<Answered>,
}

impl AnalysisRunner {
    pub fn new(desk: &Desk<'_>, on_event: impl Fn() + Send + Sync + 'static) -> Self {
        let (answers_tx, answers_rx) = crossbeam_channel::unbounded();
        Self {
            shell: desk.shell.to_owned(),
            schema_file: desk.schema_file.to_owned(),
            timeout: desk.timeout,
            on_event: Arc::new(on_event),
            analyses: Vec::new(),
            attempts: Vec::new(),
            stopping: Vec::new(),
            next_attempt: 0,
            answers_tx,
            answers_rx,
        }
    }

    pub fn analyses(&self) -> &[Analysis] {
        &self.analyses
    }

    pub fn is_settled(&self) -> bool {
        self.analyses
            .iter()
            .all(|analysis| analysis.progress.is_settled())
    }

    /// Has exactly `wanted` read, in that order: what is covered already is kept, the
    /// agents on anything else stop.
    pub fn read(&mut self, wanted: impl IntoIterator<Item = (PathBuf, Reader)>) {
        let mut earlier = std::mem::take(&mut self.analyses);
        for (root, reader) in wanted {
            let covering = earlier.iter().position(|it| it.covers(&root, &reader));
            let analysis = match covering {
                Some(index) => earlier.swap_remove(index),
                None => Analysis {
                    root,
                    reader,
                    progress: Progress::Waiting,
                },
            };
            self.analyses.push(analysis);
        }
        for dropped in earlier {
            self.stop(&dropped.root);
        }
        self.start_waiting();
    }

    fn stop(&mut self, root: &Path) {
        self.stopping
            .retain(|attempt| !attempt.thread.is_finished());
        if let Some(index) = self.attempts.iter().position(|it| it.root == root) {
            let attempt = self.attempts.swap_remove(index);
            attempt.is_cancelled.store(true, Ordering::Relaxed);
            self.stopping.push(attempt);
        }
    }

    /// Has `reader` read the project at `root`, again when it was read before; ignored
    /// while it is being read.
    pub fn request(&mut self, root: PathBuf, reader: Reader) {
        let analysis = Analysis {
            root,
            reader,
            progress: Progress::Waiting,
        };
        match self.analyses.iter_mut().find(|it| it.root == analysis.root) {
            Some(earlier) if earlier.progress.is_settled() => *earlier = analysis,
            Some(_) => return,
            None => self.analyses.push(analysis),
        }
        self.start_waiting();
    }

    /// Adopts the answers that came and starts what waited for them.
    pub fn poll(&mut self) {
        while let Ok(answered) = self.answers_rx.try_recv() {
            let Answered {
                attempt,
                root,
                setup,
            } = answered;
            let Some(index) = self.attempts.iter().position(|it| it.id == attempt) else {
                // Stopped just as it answered.
                continue;
            };
            self.attempts.swap_remove(index);
            if let Some(analysis) = self.analyses.iter_mut().find(|it| it.root == root) {
                analysis.progress = match setup {
                    Ok(setup) => Progress::Done(setup),
                    Err(reason) => Progress::Failed(reason),
                };
            }
        }
        self.start_waiting();
    }

    fn start_waiting(&mut self) {
        let free = AT_ONCE.saturating_sub(self.attempts.len());
        let waiting = self
            .analyses
            .iter_mut()
            .filter(|analysis| analysis.progress == Progress::Waiting)
            .take(free);
        for analysis in waiting {
            analysis.progress = Progress::Reading;
            let is_cancelled = Arc::new(AtomicBool::new(false));
            let attempt = Reading {
                root: analysis.root.clone(),
                reader: analysis.reader.clone(),
                shell: self.shell.clone(),
                schema_file: self.schema_file.clone(),
                timeout: self.timeout,
                is_cancelled: Arc::clone(&is_cancelled),
            };
            let answers = self.answers_tx.clone();
            let on_event = Arc::clone(&self.on_event);
            let id = self.next_attempt;
            self.next_attempt += 1;
            self.attempts.push(Attempt {
                id,
                root: analysis.root.clone(),
                is_cancelled,
                thread: std::thread::spawn(move || {
                    let root = attempt.root.clone();
                    if let Some(setup) = attempt.run() {
                        let _ = answers.send(Answered {
                            attempt: id,
                            root,
                            setup,
                        });
                        on_event();
                    }
                }),
            });
        }
    }
}

impl Drop for AnalysisRunner {
    fn drop(&mut self) {
        for attempt in &self.attempts {
            attempt.is_cancelled.store(true, Ordering::Relaxed);
        }
        // helm may be quitting: an agent not killed yet would outlive it.
        for attempt in self.attempts.drain(..).chain(self.stopping.drain(..)) {
            let _ = attempt.thread.join();
        }
    }
}

/// What one thread needs to read one project.
struct Reading {
    root: PathBuf,
    reader: Reader,
    shell: PathBuf,
    schema_file: PathBuf,
    timeout: Duration,
    is_cancelled: Arc<AtomicBool>,
}

impl Reading {
    /// `None` once cancelled.
    fn run(&self) -> Option<Result<RunSetup, String>> {
        let desk = Desk {
            shell: Path::new(&self.shell),
            schema_file: &self.schema_file,
            timeout: self.timeout,
        };
        let is_cancelled = || self.is_cancelled.load(Ordering::Relaxed);
        analyze(&self.root, &self.reader, &desk, &is_cancelled).transpose()
    }
}
