//! A JSON-RPC connection to the user's Codex app-server daemon: a WebSocket over
//! its Unix socket (specs/conversation-agents.md §4.2).

use std::io::ErrorKind;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tungstenite::{Message, WebSocket};

/// Where the daemon listens, under the user's home.
const SOCKET: &str = ".codex/app-server-control/app-server-control.sock";
/// Connecting and `initialize` get this long; reads after them return this often.
const SETUP_TIMEOUT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(100);

pub fn socket_path(home: &Path) -> PathBuf {
    home.join(SOCKET)
}

/// What the daemon sends.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// The answer to one of helm's requests: its result, or its error.
    Response {
        id: u64,
        answer: Result<Value, Value>,
    },
    /// A request the daemon waits on helm's answer to (an approval).
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
}

/// The connection is over: the daemon closed it, restarted or went away.
#[derive(Debug)]
pub struct Closed;

pub struct AppServer {
    ws: WebSocket<UnixStream>,
    next_id: u64,
}

impl AppServer {
    /// Connected and initialized, with the experimental API helm reads.
    pub fn connect(socket: &Path) -> Result<Self, Closed> {
        let stream = UnixStream::connect(socket).map_err(|_| Closed)?;
        stream
            .set_read_timeout(Some(SETUP_TIMEOUT))
            .map_err(|_| Closed)?;
        let (ws, _) = tungstenite::client("ws://localhost/", stream).map_err(|_| Closed)?;
        let mut server = Self { ws, next_id: 0 };
        let initialize = server.request(
            "initialize",
            json!({
                "clientInfo": {"name": "helm", "version": env!("CARGO_PKG_VERSION")},
                "capabilities": {"experimentalApi": true},
            }),
        )?;
        server.answer_to(initialize)?;
        server.send(&json!({"method": "initialized"}))?;
        server
            .ws
            .get_ref()
            .set_read_timeout(Some(POLL))
            .map_err(|_| Closed)?;
        Ok(server)
    }

    /// Sends a request; its answer comes back as a [`Incoming::Response`] with the id returned.
    pub fn request(&mut self, method: &str, params: Value) -> Result<u64, Closed> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"id": id, "method": method, "params": params}))?;
        Ok(id)
    }

    /// Answers the daemon's request `id`.
    pub fn respond(&mut self, id: &Value, result: Value) -> Result<(), Closed> {
        self.send(&json!({"id": id, "result": result}))
    }

    /// The next message, `None` when none came within a short poll.
    pub fn receive(&mut self) -> Result<Option<Incoming>, Closed> {
        match self.ws.read() {
            Ok(Message::Text(text)) => {
                Ok(serde_json::from_str(text.as_str()).ok().and_then(incoming))
            }
            Ok(_) => Ok(None),
            Err(tungstenite::Error::Io(error))
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                Ok(None)
            }
            Err(_) => Err(Closed),
        }
    }

    fn send(&mut self, message: &Value) -> Result<(), Closed> {
        self.ws
            .send(Message::text(message.to_string()))
            .map_err(|_| Closed)
    }

    /// Reads until request `id`'s answer, during setup only: whatever else comes
    /// first is of no use yet.
    fn answer_to(&mut self, id: u64) -> Result<Value, Closed> {
        let deadline = Instant::now() + SETUP_TIMEOUT;
        while Instant::now() < deadline {
            if let Some(Incoming::Response {
                id: answered,
                answer,
            }) = self.receive()?
            {
                if answered == id {
                    return answer.map_err(|_| Closed);
                }
            }
        }
        Err(Closed)
    }
}

fn incoming(mut message: Value) -> Option<Incoming> {
    let method = message
        .get("method")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let params = message
        .get_mut("params")
        .map(Value::take)
        .unwrap_or_default();
    match (message.get_mut("id").map(Value::take), method) {
        (Some(id), Some(method)) => Some(Incoming::Request { id, method, params }),
        (None, Some(method)) => Some(Incoming::Notification { method, params }),
        (Some(id), None) => {
            let answer = match message.get_mut("error") {
                Some(error) => Err(error.take()),
                None => Ok(message
                    .get_mut("result")
                    .map(Value::take)
                    .unwrap_or_default()),
            };
            Some(Incoming::Response {
                id: id.as_u64()?,
                answer,
            })
        }
        (None, None) => None,
    }
}
