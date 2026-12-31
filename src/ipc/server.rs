//! The app's end of the control socket: it answers the CLI and the hooks of its panes.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{is_closed, socket_path, Request, Response};
use crate::child_session::children::Children;
use crate::child_session::report::{await_report, NoReport, Patience};
use crate::child_session::ChildRef;
use crate::conversation::store::{Conversations, Delivery};
use crate::host::hosted::HostedPanes;
use crate::workflow::runner::WorkflowRunner;

/// How long the socket thread waits for the UI thread, which answers even while
/// its window is hidden (`HelmApp::logic`); past this it is wedged and the request
/// can only be dropped.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

/// How often a waiting hook's connection is checked for its process gone.
const WAIT_CHECK: Duration = Duration::from_millis(250);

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
    pub hosted: HostedPanes,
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
        Request::Hook {
            pane,
            run,
            input,
            from_host,
        } => {
            let Some(sinks) = sinks() else {
                return Some(Response::Accepted);
            };
            let is_end = input["hook_event_name"] == "SessionEnd";
            if is_end && pane.is_some_and(|pane| sinks.hosted.is_double(pane, from_host)) {
                return Some(Response::Accepted);
            }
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
        Request::Hosted { pane, news } => {
            if let Some(sinks) = sinks() {
                sinks.hosted.hear(pane, news);
            }
            Some(Response::Accepted)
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
        Delivery::Taken => {
            sinks.hosted.pace(pane, input);
            Response::Accepted
        }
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::ipc::{request_at, request_waiting_at, ClientError, RunEntry, RunState};
    use tempfile::tempdir;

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
}
