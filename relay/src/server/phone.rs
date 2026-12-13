//! A phone's socket (specs/relay.md §6.1, §6.2): no auth at the relay — the
//! Noise handshake with the Mac is. One stream of its room's Mac socket.

use std::net::TcpStream;

use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::Message;

use super::http::RequestHead;
use super::{socket, Relay};
use crate::{stream_frame, CLOSE_NO_MAC, MAX_PAYLOAD};

/// Refused after the upgrade: the page reads a close code, not an HTTP status.
pub fn serve(stream: TcpStream, head: &RequestHead, room: &str, relay: &Relay) {
    let Ok(ws) = socket::accept(stream, head, MAX_PAYLOAD) else {
        return;
    };
    let seated = relay
        .rooms
        .find(room)
        .ok_or(CLOSE_NO_MAC)
        .and_then(|room| room.seat_phone());
    let seat = match seated {
        Ok(seat) => seat,
        Err(code) => {
            eprintln!("phone {room} refused: {code}");
            return socket::close(ws, CloseCode::from(code));
        }
    };
    let stream = seat.stream;
    eprintln!("phone {room}/{stream} opened");
    socket::pump(ws, &seat.outgoing, seat.room(), |message| {
        if let Message::Binary(payload) = message {
            seat.room().send_to_mac(stream_frame(stream, &payload));
        }
    });
    eprintln!("phone {room}/{stream} closed");
}
