//! What this Mac and the host service say to each other over one SSH channel
//! (specs/hosts.md §4): a JSON line asks and one answers, until an `attach` turns the
//! channel into a terminal, in frames both ways.

use std::collections::BTreeSet;
use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::branches::Tips;
use super::checkpoint::{Aside, CheckpointError, LeftOut, Prevailing, Shared};
use super::departure::Departure;
use super::ignored::Written;
use super::platform::Platform;
use super::setup::environment::Environment;
use crate::terminal::sizing::GridSize;

/// Raised when a request or a frame changes: a service of another one is not asked
/// anything but to retire.
pub const PROTOCOL: u32 = 3;

const MAX_FRAME_BYTES: u32 = 64 * 1024 * 1024;
const BYTES_TAG: u8 = 0;
const SIGNAL_TAG: u8 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Hello,
    /// Starts an agent; what it prints waits for an `attach`.
    Open(Opening),
    Attach(Attaching),
    /// Ends a session's processes.
    Stop {
        session: String,
    },
    /// How a session left this Mac, for a helm started since.
    Recall {
        session: String,
    },
    /// Leaves the place to the helm installed since, once no session runs.
    Retire,
    Prepare(Project),
    /// The settings of `repository` came from this Mac: some are for its files alone.
    Adapt {
        repository: PathBuf,
    },
    /// `shared` is the last state both sides had.
    Take {
        worktree: Shared,
        shared: Option<String>,
    },
    Land(Landing),
    Branches {
        repository: PathBuf,
    },
    /// Has the machine share more of this Mac's home; what it had of its own in the
    /// place of the paths new to it is kept aside, and told.
    ShareSetup(SharedSetup),
    /// The files of `returning` written there since both sides had it the same.
    SetupWritten {
        returning: BTreeSet<PathBuf>,
    },
    /// Puts what the user chose in Claude's state `file` there.
    MergeState {
        file: PathBuf,
        state: Value,
    },
    /// What Claude Code keeps of its `session` in `config`.
    SessionFiles {
        config: PathBuf,
        session: String,
    },
    /// The files git does not carry written there since `since`, by its own clock;
    /// `None` only asks what time it is.
    Written {
        worktree: Shared,
        since: Option<SystemTime>,
    },
}

/// A project about to be received.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub worktree: Shared,
    /// The repository it is a worktree of, `None` for a folder without git.
    pub repository: Option<PathBuf>,
    /// The last state both sides had, as this one knows it.
    pub shared: Option<String>,
}

/// Has the checkpoint that just arrived take its place in a worktree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Landing {
    pub worktree: Shared,
    pub repository: Option<PathBuf>,
    pub base: Option<String>,
    pub prevailing: Prevailing,
}

/// What its sessions have of this Mac's home, relative to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharedSetup {
    /// What helm is about to copy there.
    pub sent: BTreeSet<PathBuf>,
    /// What comes back once written there, the same on both sides as of `since`, by the
    /// host's clock.
    pub returning: BTreeSet<PathBuf>,
    pub since: SystemTime,
}

/// An agent to run on the host as it ran on this Mac.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Opening {
    pub session: String,
    pub cwd: PathBuf,
    /// Its command line, the program found in the login shell's `PATH`.
    pub argv: Vec<String>,
    pub environment: Environment,
    pub size: GridSize,
    /// How it is to start again on this Mac: its variables are kept nowhere else.
    pub departure: Option<Box<Departure>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attaching {
    pub session: String,
    pub size: GridSize,
    /// The output already shown, `None` for a pane that shows nothing yet.
    pub shown: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Reply {
    Hello(Hello),
    Done,
    Attached(Attached),
    Recalled {
        departure: Option<Box<Departure>>,
    },
    /// `Attach` or `Stop` of a session the service does not run.
    Unknown,
    Refused {
        why: String,
    },
    /// Said in the service's place when it does not run: no session does either.
    Unserved,
    Prepared(Prepared),
    Taken {
        id: String,
    },
    Landed {
        id: String,
        left_out: Option<LeftOut>,
        /// Where the host keeps what it left out of its own work.
        aside: Option<Aside>,
    },
    /// [`CheckpointError::Unsettled`], of a `Take` or a `Land`.
    Unsettled,
    /// [`CheckpointError::Moving`], likewise.
    Moving,
    Branches {
        tips: Tips,
        /// Those its sessions are on.
        busy: BTreeSet<String>,
    },
    /// Relative to the folder asked about.
    Files {
        files: Vec<PathBuf>,
    },
    Written {
        written: Written,
        until: SystemTime,
    },
}

impl From<CheckpointError> for Reply {
    fn from(err: CheckpointError) -> Self {
        match err {
            CheckpointError::Unsettled => Self::Unsettled,
            CheckpointError::Moving => Self::Moving,
            CheckpointError::Failed(why) => Self::Refused { why },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Prepared {
    /// The repository checkpoints are pushed to.
    pub git_dir: PathBuf,
    /// The state both sides had is still there.
    pub holds_shared: bool,
    /// The settings of a repository the host had by itself, kept aside before this Mac's
    /// take their place.
    pub kept_aside: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: u32,
    pub platform: Platform,
    /// The helm it runs, as [`crate::host::install::build_of`] names it.
    pub build: String,
    pub sessions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attached {
    /// Where the output that follows starts: past what was asked when it is lost.
    pub from: u64,
    /// The output some pane has shown, its terminal's answers already given.
    pub answered: u64,
}

/// One piece of an attached channel.
#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    /// The agent's output, or the keys typed to it.
    Bytes(Vec<u8>),
    Signal(Signal),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "signal", rename_all = "snake_case")]
pub enum Signal {
    Resize { size: GridSize },
    Ask(Ask),
    Answer(Answer),
    Agent(HostedAgent),
    Exited { code: Option<u32> },
}

/// Something the session's processes ask of helm, sent again until answered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    pub seq: u64,
    pub what: Asked,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "asked", rename_all = "snake_case")]
pub enum Asked {
    /// A line for helm's control socket (`ipc::Request`).
    Helm { request: Value, waits: bool },
    /// Those of `files`, relative to the home folder, this Mac has: copied there before a
    /// call that names them.
    Files { files: Vec<PathBuf> },
    /// What a call wrote there outside its worktree, likewise: copied here.
    Written { files: Vec<PathBuf> },
    /// Nobody waits for the answer to `seq` any more.
    Withdrawn { seq: u64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub seq: u64,
    /// helm's response, `null` when it gave none.
    pub response: Value,
}

/// What the host's probe reads of a session's agent (specs/agents.md §2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostedAgent {
    pub program: String,
    pub started: Option<SystemTime>,
    pub config: PathBuf,
    /// Claude Code's own `sessions/<pid>.json`.
    pub session: Option<Value>,
    pub compact_window: Option<u64>,
    /// It waits for the user to sign in: there is no session yet.
    pub is_signing_in: bool,
}

impl Frame {
    pub fn write_to(&self, channel: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Bytes(bytes) => write_tagged(channel, BYTES_TAG, bytes),
            Self::Signal(signal) => write_tagged(channel, SIGNAL_TAG, &serde_json::to_vec(signal)?),
        }
    }

    /// `None` at the end of the channel. A signal this helm does not know is skipped.
    pub fn read_from(channel: &mut impl Read) -> io::Result<Option<Self>> {
        loop {
            let mut head = [0; 5];
            match channel.read_exact(&mut head) {
                Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
                read => read?,
            }
            let [tag, length @ ..] = head;
            let length = u32::from_be_bytes(length);
            if length > MAX_FRAME_BYTES {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut payload = vec![0; length as usize];
            channel.read_exact(&mut payload)?;
            if tag == BYTES_TAG {
                return Ok(Some(Self::Bytes(payload)));
            }
            if let Ok(signal) = serde_json::from_slice(&payload) {
                return Ok(Some(Self::Signal(signal)));
            }
        }
    }
}

fn write_tagged(channel: &mut impl Write, tag: u8, payload: &[u8]) -> io::Result<()> {
    let length = u32::try_from(payload.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    let mut frame = Vec::with_capacity(payload.len() + 5);
    frame.push(tag);
    frame.extend(length.to_be_bytes());
    frame.extend(payload);
    channel.write_all(&frame)?;
    channel.flush()
}

pub fn write_line(channel: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    channel.write_all(&line)?;
    channel.flush()
}

/// `None` at the end of the channel.
pub fn read_line<T: for<'de> Deserialize<'de>>(
    channel: &mut impl BufRead,
) -> io::Result<Option<T>> {
    let mut line = String::new();
    if channel.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    Ok(Some(serde_json::from_str(&line)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_come_back_as_sent_past_one_this_helm_does_not_know() {
        let sent = [
            Frame::Bytes(vec![0, 27, 255]),
            Frame::Signal(Signal::Exited { code: Some(3) }),
        ];
        let mut channel = Vec::new();
        sent[0].write_to(&mut channel).unwrap();
        write_tagged(&mut channel, SIGNAL_TAG, br#"{"signal":"newer"}"#).unwrap();
        sent[1].write_to(&mut channel).unwrap();

        let mut channel = channel.as_slice();
        let read: Vec<_> = std::iter::from_fn(|| Frame::read_from(&mut channel).unwrap()).collect();

        assert_eq!(read, sent);
    }

    #[test]
    fn a_length_no_frame_has_is_refused_before_it_is_read() {
        let mut channel: &[u8] = &[BYTES_TAG, 255, 255, 255, 255, 0];

        assert!(Frame::read_from(&mut channel).is_err());
    }
}
