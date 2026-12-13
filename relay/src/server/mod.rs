//! `helm-relay` (specs/relay.md §6): forwards ciphertext between a Mac and its
//! phones, and hosts the phone page. Plain HTTP and WebSocket on the loopback —
//! TLS is the reverse proxy's. A thread per connection, no async runtime.

mod allowlist;
mod bucket;
mod http;
mod mac;
mod pages;
mod phone;
mod rooms;
mod socket;

use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::{is_room_id, ROOM_BYTES_PER_SEC};
use http::{read_head, Response};
use rooms::Rooms;

const HEAD_TIMEOUT: Duration = Duration::from_secs(5);
/// A peer that stops reading must not pin its thread.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// Out of file descriptors, `accept` fails at once: no busy loop.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);

pub struct Config {
    /// `<pages>/<version>/` per released phone page.
    pub pages: PathBuf,
    /// The allowlist of rooms.
    pub rooms: PathBuf,
    /// Each room's budget, both directions together.
    pub room_bytes_per_sec: u64,
}

impl Config {
    pub fn new(pages: PathBuf, rooms: PathBuf) -> Self {
        Self {
            pages,
            rooms,
            room_bytes_per_sec: ROOM_BYTES_PER_SEC,
        }
    }
}

struct Relay {
    config: Config,
    rooms: Rooms,
}

/// Serves `listener`'s connections for good, each on its own thread.
pub fn serve(listener: TcpListener, config: Config) {
    let relay = Arc::new(Relay {
        rooms: Rooms::new(config.room_bytes_per_sec),
        config,
    });
    for connection in listener.incoming() {
        let Ok(stream) = connection else {
            std::thread::sleep(ACCEPT_BACKOFF);
            continue;
        };
        let relay = Arc::clone(&relay);
        let _ = std::thread::Builder::new()
            .name("relay-connection".into())
            .spawn(move || answer(stream, &relay));
    }
}

enum Route<'a> {
    Mac { room: &'a str },
    Phone { room: &'a str },
    RoomPage { room: &'a str },
    VersionedFile { path: &'a str },
    NotFound,
}

impl<'a> Route<'a> {
    fn of(path: &'a str) -> Self {
        let room = |prefix| path.strip_prefix(prefix).filter(|room| is_room_id(room));
        if let Some(room) = room("/mac/") {
            Self::Mac { room }
        } else if let Some(room) = room("/phone/") {
            Self::Phone { room }
        } else if let Some(room) = room("/r/") {
            Self::RoomPage { room }
        } else if let Some(path) = path.strip_prefix("/_v/") {
            Self::VersionedFile { path }
        } else {
            Self::NotFound
        }
    }
}

fn answer(mut stream: TcpStream, relay: &Relay) {
    if stream.set_read_timeout(Some(HEAD_TIMEOUT)).is_err()
        || stream.set_write_timeout(Some(WRITE_TIMEOUT)).is_err()
    {
        return;
    }
    let Ok(Some(head)) = read_head(&mut stream) else {
        return;
    };
    if head.method != "GET" {
        let _ = Response::status("405 Method Not Allowed").write_to(&mut stream);
        return;
    }
    let response = match Route::of(&head.path) {
        Route::Mac { room } if head.is_websocket_upgrade() => {
            return mac::serve(stream, &head, room, relay)
        }
        Route::Phone { room } if head.is_websocket_upgrade() => {
            return phone::serve(stream, &head, room, relay)
        }
        Route::Mac { .. } | Route::Phone { .. } => Response::status("400 Bad Request"),
        Route::RoomPage { room } => room_page(room, relay),
        Route::VersionedFile { path } => pages::versioned_file(&relay.config.pages, path),
        Route::NotFound => Response::status("404 Not Found"),
    };
    let _ = response.write_to(&mut stream);
}

fn room_page(room: &str, relay: &Relay) -> Response {
    let announced = relay
        .rooms
        .find(room)
        .and_then(|room| room.announced_version());
    pages::room_page(&relay.config.pages, announced.as_deref())
}
