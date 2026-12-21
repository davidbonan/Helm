//! Business e2e: helm as a client of the Codex app-server daemon
//! (specs/conversation-agents.md §4.2), against a fake daemon speaking JSON-RPC
//! over a WebSocket on a Unix socket.

use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tungstenite::{Message, WebSocket};

use helm::conversation::codex::client::{Bindings, CodexClient};

const PANE: u64 = 7;
const OTHER_PANE: u64 = 8;
const THREAD: &str = "01a298ac-c973-77f2-80e8-79d5e8ab7bde";
const OTHER_THREAD: &str = "01a298b0-6fdf-78e3-a0ef-686fd0f57b9f";

struct FakeDaemon {
    listener: UnixListener,
    socket: PathBuf,
    _dir: tempfile::TempDir,
}

impl FakeDaemon {
    fn listen() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("app-server-control.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        Self {
            listener,
            socket,
            _dir: dir,
        }
    }

    /// The next client, initialized.
    fn accept(&self) -> Connection {
        let deadline = Instant::now() + Duration::from_secs(5);
        let stream = loop {
            match self.listener.accept() {
                Ok((stream, _)) => break stream,
                Err(_) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(error) => panic!("no client connected: {error}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut connection = Connection {
            ws: tungstenite::accept(stream).unwrap(),
        };
        let initialize = connection.next_message();
        assert_eq!(initialize["method"], "initialize");
        assert_eq!(
            initialize["params"]["capabilities"]["experimentalApi"],
            true
        );
        connection.answer(&initialize, json!({"userAgent": "codex-tui/0.179.0"}));
        assert_eq!(connection.next_message(), json!({"method": "initialized"}));
        connection
    }
}

struct Connection {
    ws: WebSocket<UnixStream>,
}

impl Connection {
    fn next_message(&mut self) -> Value {
        loop {
            match self.ws.read().expect("a message from helm") {
                Message::Text(text) => return serde_json::from_str(text.as_str()).unwrap(),
                Message::Close(_) => panic!("helm closed the connection"),
                _ => {}
            }
        }
    }

    fn answer(&mut self, request: &Value, result: Value) {
        let answer = json!({"id": request["id"], "result": result});
        self.ws.send(Message::text(answer.to_string())).unwrap();
    }

    /// helm's next request, which must be `method` on `thread`.
    fn expect(&mut self, method: &str, thread: &str) -> Value {
        let request = self.next_message();
        assert_eq!(request["method"], method, "{request}");
        assert_eq!(request["params"]["threadId"], thread, "{request}");
        self.answer(&request, json!({}));
        request
    }

    fn expect_followed(&mut self, thread: &str) {
        let resumed = self.expect("thread/resume", thread);
        assert_eq!(resumed["params"]["excludeTurns"], true);
        let read = self.expect("thread/read", thread);
        assert_eq!(read["params"]["includeTurns"], true);
    }

    fn closed_by_helm(&mut self) -> bool {
        loop {
            match self.ws.read() {
                Ok(Message::Close(_)) | Err(_) => return true,
                Ok(Message::Text(text)) => panic!("helm sent {text}"),
                Ok(_) => {}
            }
        }
    }
}

fn client(daemon: &FakeDaemon, bindings: &[(u64, &str)]) -> (CodexClient, Arc<Mutex<Bindings>>) {
    let shown = Arc::new(Mutex::new(bound(bindings)));
    let read = Arc::clone(&shown);
    let client = CodexClient::spawn(daemon.socket.clone(), move || read.lock().unwrap().clone());
    (client, shown)
}

fn bound(bindings: &[(u64, &str)]) -> Bindings {
    bindings
        .iter()
        .map(|(pane, thread)| (*pane, (*thread).to_owned()))
        .collect()
}

#[test]
fn a_pane_s_thread_is_resumed_then_read_on_an_initialized_connection() {
    let daemon = FakeDaemon::listen();
    let (_client, _) = client(&daemon, &[(PANE, THREAD)]);

    let mut connection = daemon.accept();

    connection.expect_followed(THREAD);
}

#[test]
fn a_thread_no_pane_shows_any_more_is_unsubscribed() {
    let daemon = FakeDaemon::listen();
    let (_client, shown) = client(&daemon, &[(PANE, THREAD), (OTHER_PANE, OTHER_THREAD)]);
    let mut connection = daemon.accept();
    let mut followed = Vec::new();
    for _ in 0..4 {
        let request = connection.next_message();
        connection.answer(&request, json!({}));
        if request["method"] == "thread/resume" {
            followed.push(request["params"]["threadId"].as_str().unwrap().to_owned());
        }
    }
    followed.sort();

    *shown.lock().unwrap() = bound(&[(PANE, THREAD)]);

    connection.expect("thread/unsubscribe", OTHER_THREAD);
    assert_eq!(followed, [THREAD, OTHER_THREAD]);
}

#[test]
fn the_connection_closes_once_no_pane_shows_a_thread() {
    let daemon = FakeDaemon::listen();
    let (_client, shown) = client(&daemon, &[(PANE, THREAD)]);
    let mut connection = daemon.accept();
    connection.expect_followed(THREAD);

    shown.lock().unwrap().clear();

    assert!(connection.closed_by_helm());
}

#[test]
fn a_restarted_daemon_is_reconnected_to_and_its_threads_followed_again() {
    let daemon = FakeDaemon::listen();
    let (_client, _) = client(&daemon, &[(PANE, THREAD)]);
    let mut connection = daemon.accept();
    connection.expect_followed(THREAD);

    drop(connection);
    let mut reconnected = daemon.accept();

    reconnected.expect_followed(THREAD);
}
