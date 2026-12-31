//! A project's post-create script (specs/worktrees.md §6) run on a host of another system:
//! what it installed on this Mac was built for it alone.

use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::ChildStdout;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use git2::Repository;

use super::attach::reach;
use super::branches;
use super::last_words::LastWords;
use super::ssh::LinkError;
use super::wire::{Frame, Opening, Signal};
use super::Host;

const HEARING: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostCreate {
    pub script: String,
    /// The project's main worktree.
    pub project: PathBuf,
}

impl PostCreate {
    /// Those it has for a worktree just made.
    pub fn variables(&self, worktree: &Path) -> [(String, String); 4] {
        let branch = Repository::open(worktree).ok();
        let branch = branch.and_then(|repository| branches::current(&repository));
        let branch = branch.unwrap_or_default();
        [
            (
                "HELM_WORKTREE_PATH",
                worktree.to_string_lossy().into_owned(),
            ),
            ("HELM_WORKTREE_BRANCH", branch.clone()),
            (
                "HELM_PROJECT_ROOT",
                self.project.to_string_lossy().into_owned(),
            ),
            ("HELM_SOURCE_BRANCH", branch),
        ]
        .map(|(name, value)| (name.to_owned(), value))
    }
}

pub enum Ran {
    Whole,
    Failed(LastWords),
    GivenUp,
}

/// Runs `opening` to its end in a terminal nobody sees, for as long as `goes_on`.
pub fn run(host: &Host, opening: Opening, goes_on: &dyn Fn() -> bool) -> Result<Ran, LinkError> {
    let session = opening.session.clone();
    host.open(opening)?;
    let cut = || LinkError::OutOfReach("the link to it was cut".to_owned());
    let mut channel = reach(host, &session, None)?.ok_or_else(cut)?;
    let frames = heard_in(channel.frames);
    let mut said = LastWords::default();
    let ran = loop {
        match frames.recv_timeout(HEARING) {
            Ok(Frame::Bytes(output)) => said.hear(&output),
            Ok(Frame::Signal(Signal::Exited { code: Some(0) })) => break Ran::Whole,
            Ok(Frame::Signal(Signal::Exited { .. })) => break Ran::Failed(said),
            Ok(Frame::Signal(_)) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(cut()),
        }
        if !goes_on() {
            host.stop(&session)?;
            break Ran::GivenUp;
        }
    };
    let _ = channel.ssh.kill();
    let _ = channel.ssh.wait();
    Ok(ran)
}

fn heard_in(mut frames: BufReader<ChildStdout>) -> Receiver<Frame> {
    let (tell, heard) = mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(Some(frame)) = Frame::read_from(&mut frames) {
            if tell.send(frame).is_err() {
                break;
            }
        }
    });
    heard
}
