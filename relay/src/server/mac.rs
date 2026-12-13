//! A Mac's socket (specs/relay.md §6.1, §6.2): authenticated by its room secret,
//! allowlisted, then the one socket every phone stream of its room goes through.

use std::net::TcpStream;

use tungstenite::Message;

use super::allowlist;
use super::http::{RequestHead, Response};
use super::rooms::Room;
use super::{socket, Relay};
use crate::{room_id, split_stream_frame, unhex, FromMac, MAX_PAYLOAD};

/// A stream id before each payload.
const MAX_MESSAGE: usize = MAX_PAYLOAD + 4;

pub fn serve(mut stream: TcpStream, head: &RequestHead, room: &str, relay: &Relay) {
    let refusal = if !holds_room_secret(head, room) {
        Some("401 Unauthorized")
    } else if !allowlist::allows(&relay.config.rooms, room) {
        Some("403 Forbidden")
    } else {
        None
    };
    if let Some(status) = refusal {
        eprintln!("mac {room} refused: {status}");
        let _ = Response::status(status).write_to(&mut stream);
        return;
    }
    let seat = relay.rooms.room_of_mac(room).seat_mac();
    let Ok(ws) = socket::accept(stream, head, MAX_MESSAGE) else {
        return;
    };
    eprintln!("mac {room} connected");
    socket::pump(ws, &seat.outgoing, seat.room(), |message| {
        receive(seat.room(), message)
    });
    eprintln!("mac {room} closed");
}

/// `Authorization: Bearer <room secret, hex>`, the secret hashing to the room id.
fn holds_room_secret(head: &RequestHead, room: &str) -> bool {
    head.header("authorization")
        .and_then(|value| value.strip_prefix("Bearer "))
        .and_then(|secret| unhex(secret.trim()))
        .is_some_and(|secret| room_id(&secret) == room)
}

/// A frame for a stream gone meanwhile, or unreadable, is dropped.
fn receive(room: &Room, message: Message) {
    match message {
        Message::Text(text) => match serde_json::from_str(&text) {
            Ok(FromMac::Hello { version }) => room.announce(version),
            Ok(FromMac::Close { stream }) => room.close_phone(stream),
            Err(_) => {}
        },
        Message::Binary(frame) => {
            if let Some((stream, payload)) = split_stream_frame(&frame) {
                room.send_to_phone(stream, payload);
            }
        }
        _ => {}
    }
}
