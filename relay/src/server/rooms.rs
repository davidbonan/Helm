//! Rooms in memory (specs/relay.md §6): per room, the Mac's socket, the phone
//! streams, the version its Mac announced and the byte budget its sockets share.
//! A room exists once its Mac has connected; a restart forgets them all.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::Message;

use super::bucket::TokenBucket;
use crate::{ToMac, CLOSE_NO_MAC, CLOSE_TOO_MANY, MAX_PHONE_STREAMS};

/// What a socket's thread is handed to send.
#[derive(Debug)]
pub enum Outgoing {
    Frame(Message),
    Close(CloseCode),
}

pub struct Rooms {
    rooms: Mutex<HashMap<String, Arc<Room>>>,
    bytes_per_sec: u64,
}

impl Rooms {
    pub fn new(bytes_per_sec: u64) -> Self {
        Self {
            rooms: Mutex::new(HashMap::new()),
            bytes_per_sec,
        }
    }

    /// The room of an authenticated Mac, created on its first connection.
    pub fn room_of_mac(&self, id: &str) -> Arc<Room> {
        let mut rooms = lock(&self.rooms);
        let room = rooms
            .entry(id.to_owned())
            .or_insert_with(|| Arc::new(Room::new(self.bytes_per_sec)));
        Arc::clone(room)
    }

    pub fn find(&self, id: &str) -> Option<Arc<Room>> {
        lock(&self.rooms).get(id).cloned()
    }
}

pub struct Room {
    state: Mutex<RoomState>,
}

struct RoomState {
    mac: Option<MacLink>,
    macs_seated: u64,
    phones: HashMap<u32, Sender<Outgoing>>,
    next_stream: u32,
    version: Option<String>,
    bucket: TokenBucket,
}

struct MacLink {
    serial: u64,
    outgoing: Sender<Outgoing>,
}

/// The Mac's place in its room, given up when dropped — unless a newer Mac
/// took it meanwhile.
pub struct MacSeat {
    room: Arc<Room>,
    serial: u64,
    pub outgoing: Receiver<Outgoing>,
}

/// A phone stream's place in its room, given up when dropped.
pub struct PhoneSeat {
    room: Arc<Room>,
    pub stream: u32,
    pub outgoing: Receiver<Outgoing>,
}

impl Room {
    fn new(bytes_per_sec: u64) -> Self {
        Self {
            state: Mutex::new(RoomState {
                mac: None,
                macs_seated: 0,
                phones: HashMap::new(),
                next_stream: 1,
                version: None,
                bucket: TokenBucket::new(bytes_per_sec, Instant::now()),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, RoomState> {
        lock(&self.state)
    }

    /// The newer Mac wins: the previous one is closed, and its streams with it.
    pub fn seat_mac(self: &Arc<Self>) -> MacSeat {
        let (sender, outgoing) = mpsc::channel();
        let mut state = self.state();
        state.unseat_mac();
        state.macs_seated += 1;
        let serial = state.macs_seated;
        state.mac = Some(MacLink {
            serial,
            outgoing: sender,
        });
        MacSeat {
            room: Arc::clone(self),
            serial,
            outgoing,
        }
    }

    /// The phone's stream, announced to the Mac; else the close code refusing it.
    pub fn seat_phone(self: &Arc<Self>) -> Result<PhoneSeat, u16> {
        let mut state = self.state();
        let Some(mac) = &state.mac else {
            return Err(CLOSE_NO_MAC);
        };
        if state.phones.len() >= MAX_PHONE_STREAMS {
            return Err(CLOSE_TOO_MANY);
        }
        let mac = mac.outgoing.clone();
        let stream = state.free_stream();
        let (sender, outgoing) = mpsc::channel();
        state.phones.insert(stream, sender);
        let _ = mac.send(control(&ToMac::Open { stream }));
        Ok(PhoneSeat {
            room: Arc::clone(self),
            stream,
            outgoing,
        })
    }

    pub fn announce(&self, version: String) {
        self.state().version = Some(version);
    }

    pub fn announced_version(&self) -> Option<String> {
        self.state().version.clone()
    }

    /// The Mac asked: closed without telling it back.
    pub fn close_phone(&self, stream: u32) {
        if let Some(phone) = self.state().phones.remove(&stream) {
            let _ = phone.send(Outgoing::Close(CloseCode::Normal));
        }
    }

    /// A payload for a stream gone meanwhile is dropped.
    pub fn send_to_phone(&self, stream: u32, payload: &[u8]) {
        if let Some(phone) = self.state().phones.get(&stream) {
            let _ = phone.send(Outgoing::Frame(Message::binary(payload.to_vec())));
        }
    }

    pub fn send_to_mac(&self, frame: Vec<u8>) {
        if let Some(mac) = &self.state().mac {
            let _ = mac.outgoing.send(Outgoing::Frame(Message::binary(frame)));
        }
    }

    pub fn may_read(&self) -> bool {
        self.state().bucket.has_tokens(Instant::now())
    }

    pub fn spend(&self, bytes: usize) {
        self.state().bucket.spend(bytes, Instant::now());
    }
}

impl RoomState {
    fn unseat_mac(&mut self) {
        if let Some(mac) = self.mac.take() {
            let _ = mac.outgoing.send(Outgoing::Close(CloseCode::Normal));
        }
        for (_, phone) in self.phones.drain() {
            let _ = phone.send(Outgoing::Close(CloseCode::from(CLOSE_NO_MAC)));
        }
    }

    fn free_stream(&mut self) -> u32 {
        while self.phones.contains_key(&self.next_stream) {
            self.next_stream = self.next_stream.wrapping_add(1);
        }
        let stream = self.next_stream;
        self.next_stream = stream.wrapping_add(1);
        stream
    }
}

impl MacSeat {
    pub fn room(&self) -> &Room {
        &self.room
    }
}

impl Drop for MacSeat {
    fn drop(&mut self) {
        let mut state = self.room.state();
        if state
            .mac
            .as_ref()
            .is_some_and(|mac| mac.serial == self.serial)
        {
            state.unseat_mac();
        }
    }
}

impl PhoneSeat {
    pub fn room(&self) -> &Room {
        &self.room
    }
}

/// The Mac hears of a stream it did not close itself.
impl Drop for PhoneSeat {
    fn drop(&mut self) {
        let mut state = self.room.state();
        if state.phones.remove(&self.stream).is_none() {
            return;
        }
        if let Some(mac) = &state.mac {
            let stream = self.stream;
            let _ = mac.outgoing.send(control(&ToMac::Close { stream }));
        }
    }
}

fn control(message: &ToMac) -> Outgoing {
    let json = serde_json::to_string(message).expect("a control frame serializes");
    Outgoing::Frame(Message::text(json))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
