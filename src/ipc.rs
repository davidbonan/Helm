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

use std::io::{BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::child_session::children::Children;
use crate::child_session::report::{await_report, NoReport, Patience, Report};
use crate::child_session::ChildRef;
use crate::conversation::store::{Conversations, Delivery};
use crate::workflow::runner::WorkflowRunner;

/// How long the socket thread waits for the UI thread, which answers even while
/// its window is hidden (`HelmApp::logic`); past this it is wedged and the request
/// can only be dropped.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

/// The client waits longer than the app takes to give up, so a timeout is
/// reported as the app closing the connection — one story, not two.
const CLIENT_TIMEOUT: Duration = Duration::from_secs(8);

/// How often a waiting hook's connection is checked for its process gone.
const WAIT_CHECK: Duration = Duration::from_millis(250);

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
            | Request::Opencode(_) => None,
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
    let prefs = crate::persistence::prefs_path()?;
    Some(prefs.parent()?.join("helm.sock"))
}

/// Binds the socket and serves it on a background thread. Failures are reported
/// and swallowed: no app launch is ever blocked on the control socket.
pub fn serve() {
    let Some(path) = socket_path() else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // A socket file outlives the process that bound it and would refuse the bind.
    // The instance lock (cli::acquire_instance_lock) has already proved no other
    // helm is live, so any file here is a leftover.
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("helm: cannot open the control socket: {err}");
            return;
        }
    };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    serve_on(listener);
}

/// Serves `listener` as the control socket on a background thread (the canary
/// binds its own).
pub fn serve_on(listener: UnixListener) {
    std::thread::spawn(move || serve_loop(listener, route));
}

/// What the requests answered off the UI thread work on.
pub struct Sinks {
    pub workflows: WorkflowRunner,
    pub conversations: Conversations,
    pub children: Children,
}

static PENDING: Mutex<Vec<(Request, Sender<Response>)>> = Mutex::new(Vec::new());
static REPAINTER: Mutex<Option<egui::Context>> = Mutex::new(None);
static SINKS: Mutex<Option<Arc<Sinks>>> = Mutex::new(None);

pub fn arm_sinks(sinks: Sinks) {
    if let Ok(mut armed) = SINKS.lock() {
        *armed = Some(Arc::new(sinks));
    }
}

/// A hook never waits for a frame: a hidden helm draws none, and its runs must
/// still advance; an opencode plugin keeps its connection, a parent waits as long as
/// its child works. Everything else is parked for the UI thread.
fn route(request: Request, lines: BufReader<UnixStream>) -> Option<Response> {
    let sinks = || SINKS.lock().ok().and_then(|sinks| sinks.clone());
    match request {
        Request::Hook { pane, run, input } => {
            let Some(sinks) = sinks() else {
                return Some(Response::Accepted);
            };
            Some(deliver_hook(&sinks, (pane, run), &input, lines.get_ref()))
        }
        Request::Opencode(hello) => {
            if let Some(sinks) = sinks() {
                crate::conversation::opencode::connection::serve(
                    hello,
                    lines,
                    &sinks.conversations,
                );
            }
            None
        }
        Request::Wait(child) => match sinks() {
            Some(sinks) => await_child(&sinks, child, lines.get_ref()),
            None => Some(Response::Error {
                message: child.not_found(),
            }),
        },
        request => park(request),
    }
}

/// `None` once the waiting `helm` is gone.
pub fn await_child(sinks: &Sinks, child: ChildRef, stream: &UnixStream) -> Option<Response> {
    let chats = (&sinks.children, &sinks.conversations);
    let message = match await_report(child, chats, &Patience::default(), || is_closed(stream)) {
        Ok(report) => return Some(Response::Report { report }),
        Err(NoReport::CallerGone) => return None,
        Err(NoReport::Unknown) => child.not_found(),
        Err(NoReport::Exited) => format!("child {} exited before it reported", child.child),
        Err(NoReport::Unsettled) => format!(
            "child {id} stopped without saying how its turn ended: have the user look at its \
             tab, then `helm wait {id}`",
            id = child.child
        ),
        Err(NoReport::NotStarted) => {
            let why = sinks.conversations.no_chat_said(child.child);
            let why = why.map_or("a screen before its chat may wait for the user", |why| {
                why.reason()
            });
            format!(
                "child {id} has not taken its prompt: {why}. Have the user look at its tab, \
                 then `helm wait {id}`",
                id = child.child
            )
        }
    };
    Some(Response::Error { message })
}

/// A workflow run takes its events; a pane's conversation takes them all, and a
/// permission request waits there for the phone.
pub fn deliver_hook(
    sinks: &Sinks,
    (pane, run): (Option<u64>, Option<String>),
    input: &serde_json::Value,
    stream: &UnixStream,
) -> Response {
    let event = crate::workflow::hooks::parse_hook_input(input);
    if let (Some(run), Some(event)) = (run, event) {
        sinks.workflows.deliver(&run, event);
    }
    let Some(pane) = pane else {
        return Response::Accepted;
    };
    match sinks.conversations.deliver(pane, input) {
        Delivery::Taken => Response::Accepted,
        Delivery::Wait { request, decision } => Response::Decision {
            output: await_decision(stream, &decision).unwrap_or_else(|| {
                sinks.conversations.drop_wait(pane, request);
                None
            }),
        },
    }
}

/// `None` once the hook's process is gone (`Esc` in the terminal kills it).
fn await_decision(
    stream: &UnixStream,
    decision: &Receiver<Option<serde_json::Value>>,
) -> Option<Option<serde_json::Value>> {
    loop {
        match decision.recv_timeout(WAIT_CHECK) {
            Ok(decision) => return Some(decision),
            Err(RecvTimeoutError::Disconnected) => return Some(None),
            Err(RecvTimeoutError::Timeout) if is_closed(stream) => return None,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

/// The client sends nothing after its request: a readable end-of-file is its exit.
fn is_closed(stream: &UnixStream) -> bool {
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

/// Lets a request arriving while the app is idle wake the event loop.
pub fn arm(ctx: &egui::Context) {
    if let Ok(mut repainter) = REPAINTER.lock() {
        *repainter = Some(ctx.clone());
    }
}

/// Requests parked for the UI thread, taken by `HelmApp::logic`.
pub fn take_pending() -> Vec<(Request, Sender<Response>)> {
    PENDING
        .lock()
        .map(|mut p| std::mem::take(&mut *p))
        .unwrap_or_default()
}

/// Hands the request to the UI thread and waits for its answer. `None` ⇒ it did not
/// answer in time: the connection is closed unanswered rather than dressed up as a
/// refusal, which is a different thing entirely.
fn park(request: Request) -> Option<Response> {
    let answer = enqueue(request)?;
    if let Ok(repainter) = REPAINTER.lock() {
        if let Some(ctx) = repainter.as_ref() {
            ctx.request_repaint();
        }
    }
    answer.recv_timeout(REPLY_TIMEOUT).ok()
}

pub(crate) fn enqueue(request: Request) -> Option<Receiver<Response>> {
    let (tx, rx) = mpsc::channel();
    PENDING.lock().ok()?.push((request, tx));
    Some(rx)
}

/// Serves connections one at a time: a request is a line of JSON and an answer
/// costs a frame, so a queue behind a slow one is bounded by `REPLY_TIMEOUT`.
/// One thread per connection: a permission request holds its own until the phone
/// answers, and the hooks after it must still get through.
fn serve_loop(
    listener: UnixListener,
    dispatch: fn(Request, BufReader<UnixStream>) -> Option<Response>,
) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        std::thread::spawn(move || answer(stream, dispatch));
    }
}

/// The request's line is read through the reader `dispatch` gets: a connection
/// that goes on keeps what came after it.
fn answer(
    mut stream: UnixStream,
    dispatch: fn(Request, BufReader<UnixStream>) -> Option<Response>,
) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(REPLY_TIMEOUT));
    let mut line = String::new();
    let mut lines = BufReader::new(stream.try_clone()?);
    lines.read_line(&mut line)?;
    let response = match serde_json::from_str::<Request>(line.trim()) {
        Ok(request) => dispatch(request, lines),
        Err(err) => Some(Response::Error {
            message: format!("malformed request: {err}"),
        }),
    };
    // Nothing to say ⇒ close: the client reads EOF and reports a silent app.
    let Some(response) = response else {
        return Ok(());
    };
    let body = serde_json::to_string(&response)
        .unwrap_or_else(|_| r#"{"result":"error","message":"unserializable response"}"#.to_owned());
    writeln!(stream, "{body}")?;
    stream.flush()
}

/// Sends `request` to the running app. `Err` covers the exchange itself; the
/// app's own refusal comes back as `Ok(Response::Error)`.
pub fn request(request: &Request) -> Result<Response, ClientError> {
    let path = socket_path().ok_or(ClientError::NotRunning)?;
    request_at(&path, request)
}

/// [`request`] answered whenever the app decides: a permission request's hook
/// waits for the phone.
pub fn request_waiting(request: &Request) -> Result<Response, ClientError> {
    let path = socket_path().ok_or(ClientError::NotRunning)?;
    request_waiting_at(&path, request)
}

/// [`request_waiting`] against an explicit socket path (the canary).
pub fn request_waiting_at(path: &Path, request: &Request) -> Result<Response, ClientError> {
    exchange(path, request, None)
}

/// [`request`] against an explicit socket path (tests).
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn the_opencode_plugin_s_hello_is_a_request() {
        let line = r#"{"op":"opencode","pane":5,"pid":901,"cwd":"/repo","version":"2.6.6","supported":true,"protocol":2}"#;
        let Ok(Request::Opencode(hello)) = serde_json::from_str::<Request>(line) else {
            panic!("an opencode hello");
        };
        assert_eq!((hello.pane, hello.pid), (5, 901));
        assert!(hello.supported);
    }

    fn entry(worktree: &str, state: RunState) -> RunEntry {
        RunEntry {
            worktree: PathBuf::from(worktree),
            project: "api".to_owned(),
            branch: Some("main".to_owned()),
            state,
            port: Some(3000),
            command: "npm run dev -- --port $PORT".to_owned(),
            launch_command: "npm run dev -- --port 3000".to_owned(),
            error: None,
            exit_code: None,
        }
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
        let text = serde_json::to_string(&entry("/dev/api", RunState::Running)).unwrap();
        assert!(text.contains(r#""state":"running""#), "{text}");
    }

    #[test]
    fn a_round_trip_carries_the_entries_back() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("helm.sock");
        let listener = UnixListener::bind(&path).unwrap();
        std::thread::spawn(move || {
            serve_loop(listener, |request, _| match request {
                Request::List => Some(Response::Runs {
                    runs: vec![entry("/dev/api", RunState::Running)],
                }),
                _ => Some(Response::Error {
                    message: "unexpected".to_owned(),
                }),
            })
        });

        let answer = request_at(&path, &Request::List).unwrap();
        assert_eq!(
            answer,
            Response::Runs {
                runs: vec![entry("/dev/api", RunState::Running)]
            }
        );
    }

    #[test]
    fn a_round_trip_carries_the_captured_output_back() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("helm.sock");
        let listener = UnixListener::bind(&path).unwrap();
        std::thread::spawn(move || {
            serve_loop(listener, |request, _| match request {
                Request::Logs { lines, .. } => Some(Response::Logs {
                    entry: entry("/dev/api", RunState::Running),
                    lines: vec![format!("listening on :3000 ({lines} asked)")],
                }),
                _ => Some(Response::Error {
                    message: "unexpected".to_owned(),
                }),
            })
        });

        let answer = request_at(
            &path,
            &Request::Logs {
                path: PathBuf::from("/dev/api"),
                lines: 40,
            },
        )
        .unwrap();
        assert_eq!(
            answer,
            Response::Logs {
                entry: entry("/dev/api", RunState::Running),
                lines: vec!["listening on :3000 (40 asked)".to_owned()],
            }
        );
    }

    #[test]
    fn an_app_refusal_comes_back_as_an_error_answer() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("helm.sock");
        let listener = UnixListener::bind(&path).unwrap();
        std::thread::spawn(move || {
            serve_loop(listener, |_, _| {
                Some(Response::Error {
                    message: "no run command".to_owned(),
                })
            })
        });

        let answer = request_at(&path, &Request::List).unwrap();
        assert!(
            matches!(&answer, Response::Error { message } if message == "no run command"),
            "{answer:?}"
        );
    }

    #[test]
    fn an_app_that_says_nothing_reads_as_not_answering() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("helm.sock");
        let listener = UnixListener::bind(&path).unwrap();
        // What a wedged UI thread produces: the socket thread has nothing to
        // write and closes.
        std::thread::spawn(move || serve_loop(listener, |_, _| None));

        let err = request_at(&path, &Request::List).unwrap_err();
        assert!(
            matches!(err, ClientError::NotAnswering),
            "silence is not a refusal: {err:?}"
        );
    }

    #[test]
    fn an_app_gone_during_an_unbounded_wait_reads_as_quit() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("helm.sock");
        let listener = UnixListener::bind(&path).unwrap();
        std::thread::spawn(move || serve_loop(listener, |_, _| None));

        let err = request_waiting_at(&path, &Request::List).unwrap_err();
        assert!(matches!(err, ClientError::Quit), "{err:?}");
    }

    #[test]
    fn no_listener_reads_as_not_running() {
        let dir = tempdir().unwrap();
        let err = request_at(&dir.path().join("absent.sock"), &Request::List).unwrap_err();
        assert!(matches!(err, ClientError::NotRunning), "{err:?}");
    }
}
