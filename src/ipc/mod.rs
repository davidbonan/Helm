//! Local control socket (specs/cli.md §9): the CLI asks the **running** app about
//! the Run strips and drives them.
//!
//! `helm://` is one-way — LaunchServices delivers a URL and nothing comes back —
//! so a question like "is a server up on this worktree?" needs its own channel. A
//! Unix socket next to the prefs gives request/response, and inherits the support
//! dir's scoping for free: the dev build (`helm-dev`) never answers for the
//! installed app.
//!
//! One JSON line in, one JSON line out, connection closed. The socket thread owns
//! no state: it **parks** each request for the UI thread (the Run panes live in
//! `HelmApp`) and blocks on the reply, exactly like the `helm://` handler parks a
//! target.

#[cfg(target_os = "macos")]
pub mod server;

use std::io::{BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::child_session::report::Report;
use crate::child_session::ChildRef;
use crate::host::hosted::HostNews;

/// The client waits longer than the app takes to give up, so a timeout is
/// reported as the app closing the connection — one story, not two.
const CLIENT_TIMEOUT: Duration = Duration::from_secs(8);

/// What the CLI asks of the running app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    /// Every worktree of the workspace.
    List,
    /// One worktree (canonical working-tree path).
    Status { path: PathBuf },
    /// Spawn the resolved run command. A **running** process is left alone —
    /// "make sure it is up", not "restart it" (that is `Relaunch`).
    Start { path: PathBuf },
    /// Drop the pane, killing the process tree.
    Stop { path: PathBuf },
    /// Stop then Start, unconditionally.
    Relaunch { path: PathBuf },
    /// Tail of what the process printed: the strip's viewer, as text.
    Logs { path: PathBuf, lines: usize },
    /// A Claude Code hook's input (conversation.md §3) and where it ran: the pane
    /// (`HELM_PANE`), the workflow run (`HELM_WORKFLOW_RUN`). Answered off the UI thread.
    Hook {
        pane: Option<u64>,
        run: Option<String>,
        input: serde_json::Value,
        /// Of a session a host runs, passed on by its pane.
        #[serde(default)]
        from_host: bool,
    },
    /// `helm spawn`: a child session in a new tab (specs/cli.md §11).
    Spawn(crate::child_session::Spawn),
    /// `helm send`: a further prompt to a child at rest.
    Send(crate::child_session::FollowUp),
    /// `helm wait`: the child's report, once its turn is over. Answered off the UI
    /// thread.
    Wait(ChildRef),
    /// helm's opencode plugin, connected for as long as its TUI runs
    /// (specs/conversation-agents.md §5.1). Served off the UI thread.
    Opencode(crate::conversation::opencode::connection::Hello),
    /// News of a session a host runs, from the `helm host attach` of its pane
    /// (specs/hosts.md §8). Answered off the UI thread.
    Hosted { pane: u64, news: HostNews },
}

impl Request {
    /// The worktree the request targets, if any.
    pub fn path(&self) -> Option<&Path> {
        match self {
            Request::List
            | Request::Hook { .. }
            | Request::Spawn(_)
            | Request::Send(_)
            | Request::Wait(_)
            | Request::Opencode(_)
            | Request::Hosted { .. } => None,
            Request::Status { path }
            | Request::Start { path }
            | Request::Stop { path }
            | Request::Relaunch { path }
            | Request::Logs { path, .. } => Some(path),
        }
    }
}

/// Live state of a worktree's Run process — the strip's status dot (git.md §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    /// No process: never started, or stopped.
    Stopped,
    Running,
    /// The command returned on its own.
    Exited,
    /// The PTY failed to spawn; `RunEntry::error` carries why.
    Failed,
}

impl RunState {
    pub fn label(self) -> &'static str {
        match self {
            RunState::Stopped => "stopped",
            RunState::Running => "running",
            RunState::Exited => "exited",
            RunState::Failed => "failed",
        }
    }
}

/// One worktree's Run strip, flattened for a caller outside the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunEntry {
    pub worktree: PathBuf,
    /// Group root's name: a root and its worktrees share it (specs/agents.md §5).
    pub project: String,
    pub branch: Option<String>,
    pub state: RunState,
    /// Resolved `$PORT` for this worktree, or `None` when the command ignores it.
    pub port: Option<u16>,
    /// Stored (or auto-detected) command template, `$PORT` unsubstituted. Empty
    /// when nothing is configured and no manifest matched.
    pub command: String,
    /// What actually spawns: `command` with `$PORT` resolved.
    pub launch_command: String,
    /// Spawn failure message, on `Failed`.
    pub error: Option<String>,
    /// Code the command returned, on `Exited` — the difference between a server
    /// that was asked to stop and one that died.
    pub exit_code: Option<u32>,
}

/// Struct variants, not newtypes: an internally-tagged enum cannot serialize a
/// variant that is a bare sequence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Response {
    Runs {
        runs: Vec<RunEntry>,
    },
    /// The worktree's entry plus the captured output, newest last. Empty when no
    /// process ever ran there — a stopped strip keeps no buffer.
    Logs {
        entry: RunEntry,
        lines: Vec<String>,
    },
    Error {
        message: String,
    },
    /// A hook event, a child's prompt was taken; nothing to report back.
    Accepted,
    /// A child whose report helm reads opened in pane `child`.
    ChildStarted {
        child: u64,
    },
    Report {
        report: Report,
    },
    /// A `PermissionRequest` hook's output: the phone's decision, or `None` to let
    /// Claude Code's own dialog decide (specs/conversation.md §5).
    Decision {
        output: Option<serde_json::Value>,
    },
}

/// Why a request could not be answered. All but `Failed` mean "no answer to be
/// had": the caller should do the job itself rather than retry.
#[derive(Debug)]
pub enum ClientError {
    /// No socket, or nothing listening on it: helm is not running.
    NotRunning,
    /// Running but silent: its UI thread is wedged.
    NotAnswering,
    /// Gone while a request with no time limit waited for its answer.
    Quit,
    /// The exchange itself broke.
    Failed(String),
}

/// The socket of the app that owns a pane, in its shell's environment: a hook any
/// build runs reaches that app.
pub const SOCKET_ENV: &str = "HELM_SOCKET";

/// `<support dir>/helm.sock`, beside the prefs and the instance lock.
pub fn socket_path() -> Option<PathBuf> {
    crate::support_dir::support_file("helm.sock")
}

/// [`request_at`] answered whenever the app decides: a permission request's hook
/// waits for the phone.
pub fn request_waiting_at(path: &Path, request: &Request) -> Result<Response, ClientError> {
    exchange(path, request, None)
}

/// Sends `request` to the app that listens on `path`. `Err` covers the exchange
/// itself; the app's own refusal comes back as `Ok(Response::Error)`.
pub fn request_at(path: &Path, request: &Request) -> Result<Response, ClientError> {
    exchange(path, request, Some(CLIENT_TIMEOUT))
}

fn exchange(
    path: &Path,
    request: &Request,
    timeout: Option<Duration>,
) -> Result<Response, ClientError> {
    let mut stream = UnixStream::connect(path).map_err(|err| match err.kind() {
        // No file, or a leftover socket nobody listens on.
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused => {
            ClientError::NotRunning
        }
        _ => ClientError::Failed(err.to_string()),
    })?;
    let _ = stream.set_read_timeout(timeout);
    let body =
        serde_json::to_string(request).map_err(|err| ClientError::Failed(err.to_string()))?;
    writeln!(stream, "{body}").map_err(|err| ClientError::Failed(err.to_string()))?;
    let mut line = String::new();
    let read = BufReader::new(&stream)
        .read_line(&mut line)
        .map_err(|err| match err.kind() {
            // The read timeout fires as EAGAIN here: a raw errno would say nothing.
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => {
                ClientError::NotAnswering
            }
            _ => ClientError::Failed(err.to_string()),
        })?;
    // EOF: a bounded request was given up by the app, an unbounded one lost it.
    if read == 0 {
        return Err(match timeout {
            Some(_) => ClientError::NotAnswering,
            None => ClientError::Quit,
        });
    }
    serde_json::from_str::<Response>(line.trim())
        .map_err(|err| ClientError::Failed(format!("malformed answer: {err}")))
}

/// The client sends nothing after its request: a readable end-of-file is its exit.
pub fn is_closed(stream: &UnixStream) -> bool {
    let mut byte = [0u8; 1];
    let read = unsafe {
        libc::recv(
            stream.as_raw_fd(),
            byte.as_mut_ptr().cast(),
            1,
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        )
    };
    read == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_opencode_plugin_s_hello_is_a_request() {
        let line = r#"{"op":"opencode","pane":5,"pid":901,"cwd":"/repo","version":"2.6.6","supported":true,"protocol":2}"#;
        let Ok(Request::Opencode(hello)) = serde_json::from_str::<Request>(line) else {
            panic!("an opencode hello");
        };
        assert_eq!((hello.pane, hello.pid), (5, 901));
        assert!(hello.supported);
    }

    #[test]
    fn requests_round_trip_through_json() {
        let request = Request::Start {
            path: PathBuf::from("/dev/api"),
        };
        let text = serde_json::to_string(&request).unwrap();
        assert_eq!(text, r#"{"op":"start","path":"/dev/api"}"#);
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
    }

    #[test]
    fn the_state_is_a_stable_lowercase_string() {
        let text = serde_json::to_string(&RunState::Running).unwrap();
        assert_eq!(text, r#""running""#);
    }

    #[test]
    fn no_listener_reads_as_not_running() {
        let dir = tempfile::tempdir().unwrap();
        let err = request_at(&dir.path().join("absent.sock"), &Request::List).unwrap_err();
        assert!(matches!(err, ClientError::NotRunning), "{err:?}");
    }
}
