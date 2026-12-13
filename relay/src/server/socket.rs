//! One WebSocket, owned by its thread: the thread alternates between sending
//! what the room queued for it and reading with a short timeout. Reading pauses
//! while the room's byte budget is spent (backpressure, nothing dropped).

use std::io::{self, ErrorKind, Write};
use std::net::TcpStream;
use std::ops::ControlFlow;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::{CloseFrame, Role, WebSocketConfig};
use tungstenite::{Message, WebSocket};

use super::http::RequestHead;
use super::rooms::{Outgoing, Room};

const READ_POLL: Duration = Duration::from_millis(15);
const THROTTLE_POLL: Duration = Duration::from_millis(5);
/// Keeps the reverse proxy and NATs from dropping an idle socket.
const PING_EVERY: Duration = Duration::from_secs(20);
const SILENT_FOR: Duration = Duration::from_secs(60);
/// How long a closed socket waits for its peer's close reply.
const CLOSE_GRACE: Duration = Duration::from_secs(1);

/// The `101` answer, then a socket refusing messages over `max_message` bytes.
pub fn accept(
    mut stream: TcpStream,
    head: &RequestHead,
    max_message: usize,
) -> io::Result<WebSocket<TcpStream>> {
    let key = head
        .header("sec-websocket-key")
        .ok_or(ErrorKind::InvalidInput)?;
    let switching = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
        tungstenite::handshake::derive_accept_key(key.as_bytes())
    );
    stream.write_all(switching.as_bytes())?;
    stream.set_read_timeout(Some(READ_POLL))?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(max_message))
        .max_frame_size(Some(max_message));
    Ok(WebSocket::from_raw_socket(
        stream,
        Role::Server,
        Some(config),
    ))
}

/// Runs until the peer leaves, fails or stays silent, or the room closes the
/// socket; each text or binary message read goes to `on_message`.
pub fn pump(
    mut ws: WebSocket<TcpStream>,
    outgoing: &Receiver<Outgoing>,
    room: &Room,
    mut on_message: impl FnMut(Message),
) {
    let mut heard = Instant::now();
    let mut pinged = Instant::now();
    loop {
        match send_queued(&mut ws, outgoing) {
            Ok(ControlFlow::Continue(())) => {}
            Ok(ControlFlow::Break(code)) => return close(ws, code),
            Err(_) => return,
        }
        if !room.may_read() {
            thread::sleep(THROTTLE_POLL);
            continue;
        }
        match ws.read() {
            Ok(Message::Close(_)) => {
                let _ = ws.flush();
                return;
            }
            Ok(message @ (Message::Text(_) | Message::Binary(_))) => {
                heard = Instant::now();
                room.spend(message.len());
                on_message(message);
            }
            Ok(_) => heard = Instant::now(),
            Err(err) if is_idle(&err) => {}
            Err(_) => return,
        }
        if heard.elapsed() >= SILENT_FOR {
            return;
        }
        if pinged.elapsed() >= PING_EVERY {
            pinged = Instant::now();
            if ws.send(Message::Ping(Default::default())).is_err() {
                return;
            }
        }
    }
}

/// Breaks with the close code once the room closes the socket.
fn send_queued(
    ws: &mut WebSocket<TcpStream>,
    outgoing: &Receiver<Outgoing>,
) -> tungstenite::Result<ControlFlow<CloseCode>> {
    let flow = loop {
        match outgoing.try_recv() {
            Ok(Outgoing::Frame(message)) => ws.write(message)?,
            Ok(Outgoing::Close(code)) => break ControlFlow::Break(code),
            Err(TryRecvError::Empty) => break ControlFlow::Continue(()),
            Err(TryRecvError::Disconnected) => break ControlFlow::Break(CloseCode::Normal),
        }
    };
    ws.flush()?;
    Ok(flow)
}

/// Sends the close frame — its code is what the phone page reads — then waits
/// briefly for the reply, so the frame is not lost to a reset connection.
pub fn close(mut ws: WebSocket<TcpStream>, code: CloseCode) {
    let frame = CloseFrame {
        code,
        reason: Default::default(),
    };
    if ws.close(Some(frame)).is_err() {
        return;
    }
    let deadline = Instant::now() + CLOSE_GRACE;
    while Instant::now() < deadline {
        match ws.read() {
            Ok(Message::Close(_)) => return,
            Ok(_) => {}
            Err(err) if is_idle(&err) => {}
            Err(_) => return,
        }
    }
}

/// A read timing out: nothing arrived.
fn is_idle(err: &tungstenite::Error) -> bool {
    matches!(err, tungstenite::Error::Io(err) if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut))
}
