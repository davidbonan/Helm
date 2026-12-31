//! A hosted session's `HELM_SOCKET` (specs/hosts.md §8): what its processes tell or
//! ask helm goes to the Mac it comes from, through the pane that shows the session.

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::called::Called;
use super::session::Session;
use super::setup::Setup;
use crate::host::wire::Asked;
use crate::ipc::is_closed;

/// How long helm has to bring the user's last edits before a turn starts without them.
const BEFORE_TURN: Duration = Duration::from_secs(4);
/// Under the 8 s `helm run` waits.
const ANSWER_TIME: Duration = Duration::from_secs(7);
const CALLER_CHECK: Duration = Duration::from_millis(250);
const OUT_OF_REACH: &str = "the Mac helm runs on does not answer";
const NO_CHILD_SESSION: &str = "a session on a host cannot start or drive a child session yet";

/// What becomes of a request.
enum Manner {
    /// Answered at once: helm gets it whenever the link allows.
    Told,
    Asked(Wait),
    Refused(&'static str),
}

struct Wait {
    /// `None` as long as the caller lives.
    at_most: Option<Duration>,
    /// Past it.
    otherwise: Value,
}

pub fn serve(listener: UnixListener, (session, setup): (Arc<Session>, Arc<Setup>)) {
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (session, setup) = (Arc::clone(&session), Arc::clone(&setup));
            std::thread::spawn(move || relay(stream, (&session, &setup)));
        }
    });
}

fn relay(mut stream: UnixStream, (session, setup): (&Session, &Setup)) -> io::Result<()> {
    let mut line = String::new();
    BufReader::new(stream.try_clone()?).read_line(&mut line)?;
    let request: Value = serde_json::from_str(&line)?;
    let Called { missing, written } = Called::by(&request, (session.cwd(), setup));
    // Without a pane, nobody would answer.
    if !missing.is_empty() && session.unattended().is_none() {
        let brought = Wait {
            at_most: Some(ANSWER_TIME),
            otherwise: Value::Null,
        };
        ask(
            Asked::Files { files: missing },
            &brought,
            (session, &stream),
        );
    }
    if !written.is_empty() {
        session.tell(Asked::Written { files: written });
    }
    let response = match manner(&request) {
        Manner::Told => {
            session.tell(Asked::Helm {
                request,
                waits: false,
            });
            Some(accepted())
        }
        Manner::Asked(wait) => {
            let asked = Asked::Helm {
                request,
                waits: true,
            };
            ask(asked, &wait, (session, &stream))
        }
        Manner::Refused(why) => Some(error(why)),
    };
    match response {
        Some(response) => writeln!(stream, "{response}"),
        None => Ok(()),
    }
}

fn manner(request: &Value) -> Manner {
    let within = |at_most, otherwise| {
        Manner::Asked(Wait {
            at_most: Some(at_most),
            otherwise,
        })
    };
    let hook = request["input"]["hook_event_name"].as_str();
    match (request["op"].as_str(), hook) {
        (Some("hook"), Some("PermissionRequest")) => Manner::Asked(Wait {
            at_most: None,
            otherwise: Value::Null,
        }),
        (Some("hook"), Some("UserPromptSubmit")) => within(BEFORE_TURN, accepted()),
        (Some("hook"), _) => Manner::Told,
        (Some("spawn" | "send" | "wait" | "opencode"), _) => Manner::Refused(NO_CHILD_SESSION),
        _ => within(ANSWER_TIME, error(OUT_OF_REACH)),
    }
}

/// `None` once the caller is gone, or helm gave no answer.
fn ask(what: Asked, wait: &Wait, (session, caller): (&Session, &UnixStream)) -> Option<Value> {
    let (seq, answer) = session.ask(what);
    let since = Instant::now();
    loop {
        match answer.recv_timeout(CALLER_CHECK) {
            Ok(response) => return Some(response).filter(|response| !response.is_null()),
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) if is_closed(caller) => {
                session.withdraw(seq);
                return None;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if wait.at_most.is_some_and(|limit| since.elapsed() >= limit) {
            session.withdraw(seq);
            return Some(wait.otherwise.clone());
        }
    }
}

fn accepted() -> Value {
    json!({ "result": "accepted" })
}

fn error(message: &str) -> Value {
    json!({ "result": "error", "message": message })
}
