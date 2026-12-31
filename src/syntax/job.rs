use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, TryRecvError};

use super::{plain_line, text_color, Engine, LineSpans};

/// Lines sent back together: small enough that the first screen lands early, big
/// enough that a long file is not a message per line.
const BATCH_LINES: usize = 256;

/// Highlighting run on a worker thread, its lines landing in order while the caller
/// keeps painting: a line not reached yet reads `None` and renders plain. Dropping
/// the job cancels what is left of it.
#[derive(Debug)]
pub struct HighlightJob {
    batches: Option<Receiver<Vec<LineSpans>>>,
    lines: Vec<LineSpans>,
    signals: Arc<Signals>,
}

/// What the caller tells the worker.
#[derive(Debug, Default)]
struct Signals {
    /// Non-zero once the job is dropped: tree-sitter's own cancellation flag.
    cancel: AtomicUsize,
    /// The caller is blocked in `settle`, taking the lines in as they land: they
    /// need no repaint.
    settling: AtomicBool,
}

impl HighlightJob {
    /// Highlights each of `texts` as a whole of its own, one after the other; their
    /// lines come back as one list, `texts[0]`'s first. `notify` runs whenever lines
    /// land. `None` when `path` has no known syntax.
    pub fn spawn(
        path: &str,
        theme: &'static str,
        texts: Vec<String>,
        notify: impl Fn() + Send + 'static,
    ) -> Option<Self> {
        let engine = Engine::for_path(path)?;
        let (sender, batches) = crossbeam_channel::unbounded();
        let signals = Arc::new(Signals::default());
        let worker = Arc::clone(&signals);
        std::thread::Builder::new()
            .name("syntax-highlight".to_owned())
            .spawn(move || {
                let mut batch = Vec::new();
                let flush = |batch: &mut Vec<LineSpans>| {
                    let _ = sender.send(std::mem::take(batch));
                    if !worker.settling.load(Ordering::SeqCst) {
                        notify();
                    }
                };
                for text in &texts {
                    let mut emitted = 0;
                    let complete = engine.highlight(theme, text, &worker.cancel, &mut |line| {
                        emitted += 1;
                        batch.push(line);
                        if batch.len() >= BATCH_LINES {
                            flush(&mut batch);
                        }
                    });
                    if worker.cancel.load(Ordering::Relaxed) != 0 {
                        return;
                    }
                    if !complete {
                        let plain = text_color(theme);
                        let rest = text.split('\n').skip(emitted);
                        batch.extend(rest.map(|line| plain_line(line, plain)));
                    }
                }
                flush(&mut batch);
            })
            .ok()?;
        Some(Self {
            batches: Some(batches),
            lines: Vec::new(),
            signals,
        })
    }

    /// A job already complete with `lines`, highlighted elsewhere.
    pub fn finished(lines: Vec<LineSpans>) -> Self {
        Self {
            batches: None,
            lines,
            signals: Arc::default(),
        }
    }

    /// Takes in the lines that landed since the last call.
    pub fn poll(&mut self) {
        let Some(batches) = &self.batches else {
            return;
        };
        loop {
            match batches.try_recv() {
                Ok(batch) => self.lines.extend(batch),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.batches = None;
                    return;
                }
            }
        }
    }

    /// Waits for the job to finish, at most `timeout`, taking in the lines that land
    /// meanwhile: the frame that opens a file shows it colored when that is quick.
    pub fn settle(&mut self, timeout: Duration) {
        let deadline = Instant::now().checked_add(timeout);
        self.signals.settling.store(true, Ordering::SeqCst);
        while let Some(batches) = &self.batches {
            let landed = match deadline {
                Some(deadline) => batches.recv_deadline(deadline),
                None => batches.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match landed {
                Ok(batch) => self.lines.extend(batch),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => self.batches = None,
            }
        }
        self.signals.settling.store(false, Ordering::SeqCst);
        // A batch the worker sent without a repaint while this waited.
        self.poll();
    }

    pub fn is_finished(&self) -> bool {
        self.batches.is_none()
    }

    pub fn line(&self, index: usize) -> Option<&LineSpans> {
        self.lines.get(index)
    }

    /// Empties the lines `is_shown` refuses: nothing reads them any more.
    pub fn retain_lines(&mut self, is_shown: impl Fn(usize) -> bool) {
        for (index, line) in self.lines.iter_mut().enumerate() {
            if !is_shown(index) {
                *line = LineSpans::default();
            }
        }
        self.lines.shrink_to_fit();
    }

    /// Moves the lines landed so far out of the job.
    pub fn take_lines(&mut self) -> Vec<LineSpans> {
        std::mem::take(&mut self.lines)
    }
}

impl Drop for HighlightJob {
    fn drop(&mut self) {
        self.signals.cancel.store(1, Ordering::Relaxed);
    }
}
