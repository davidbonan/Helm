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

struct Attempt {
    root: PathBuf,
    is_cancelled: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

struct Answered {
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
        while let Ok(Answered { root, setup }) = self.answers_rx.try_recv() {
            self.attempts.retain(|attempt| attempt.root != root);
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
            self.attempts.push(Attempt {
                root: analysis.root.clone(),
                is_cancelled,
                thread: std::thread::spawn(move || {
                    let root = attempt.root.clone();
                    if let Some(setup) = attempt.run() {
                        let _ = answers.send(Answered { root, setup });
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
        for attempt in self.attempts.drain(..) {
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
