//! Phone access from any network (specs/relay.md): the Mac dials out to the relay,
//! which forwards each phone's ciphertext as a stream; a thread per stream runs the
//! Noise channel, then the same phone session as the LAN's. Nothing waits on the UI
//! thread, and nothing is joined there: the threads see `stopped` within
//! milliseconds and end by themselves.

pub mod book;
pub mod channel;
mod connection;
pub mod pairing;
mod stream;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::remote::access::AccessAlert;
use crate::remote::devices::wall_ms;
use crate::remote::relay::book::Secret;
use crate::remote::relay::pairing::{room_page, RelayPairing};
use crate::remote::server::PhoneServices;

/// The relay helm releases talk to (specs/relay.md §6.4).
pub const DEFAULT_RELAY_URL: &str = "wss://217.182.70.149";

/// Overrides the relay: a local `helm-relay`, the tests.
pub const RELAY_URL_ENV: &str = "HELM_RELAY_URL";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelayState {
    Connecting,
    Connected,
    /// The relay doesn't serve this Mac: wrong secret or room outside its allowlist.
    Refused,
}

pub struct RelayClient {
    shared: Arc<Shared>,
}

struct Shared {
    services: PhoneServices,
    /// `wss://host[:port]`, no trailing slash.
    url: String,
    room_secret: Secret,
    room_id: String,
    state: Mutex<RelayState>,
    pairing: Mutex<Option<RelayPairing>>,
    sessions: Mutex<Vec<LiveSession>>,
    stopped: AtomicBool,
}

/// A phone session open through the relay, by the device it serves.
#[derive(Clone, PartialEq, Eq)]
struct LiveSession {
    stream: u32,
    device: String,
    name: String,
}

impl RelayClient {
    /// Dials [`RELAY_URL_ENV`], else [`DEFAULT_RELAY_URL`].
    pub fn start(services: PhoneServices) -> std::io::Result<Self> {
        let url = std::env::var(RELAY_URL_ENV).unwrap_or_else(|_| DEFAULT_RELAY_URL.to_owned());
        Self::start_at(&url, services)
    }

    pub fn start_at(url: &str, services: PhoneServices) -> std::io::Result<Self> {
        let room_secret = services.devices.edit(|book| book.relay.room_secret());
        let shared = Arc::new(Shared {
            services,
            url: url.trim_end_matches('/').to_owned(),
            room_id: helm_relay::room_id(&room_secret),
            room_secret,
            state: Mutex::new(RelayState::Connecting),
            pairing: Mutex::new(None),
            sessions: Mutex::new(Vec::new()),
            stopped: AtomicBool::new(false),
        });
        let running = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("phone-relay".into())
            .spawn(move || connection::run(&running))?;
        Ok(Self { shared })
    }

    pub fn state(&self) -> RelayState {
        *lock(&self.shared.state)
    }

    /// What the relay's owner allowlists (specs/relay.md §6.1).
    pub fn room_id(&self) -> &str {
        &self.shared.room_id
    }

    /// Mints a fresh pairing code, replacing the previous one; its URL is what the
    /// QR code encodes.
    pub fn offer_pairing(&self) -> String {
        let pairing = RelayPairing::mint(wall_ms());
        let url = pairing.url(&self.shared.page_origin(), &self.shared.room_id);
        *lock(&self.shared.pairing) = Some(pairing);
        url
    }

    /// The offered code's URL while it can still pair: `None` once used or expired.
    pub fn pairing_url(&self) -> Option<String> {
        let pairing = lock(&self.shared.pairing);
        let pairing = pairing.as_ref().filter(|p| p.is_live(wall_ms()))?;
        Some(pairing.url(&self.shared.page_origin(), &self.shared.room_id))
    }

    /// The phones' bookmark.
    pub fn room_page(&self) -> String {
        room_page(&self.shared.page_origin(), &self.shared.room_id)
    }

    pub fn clients(&self) -> usize {
        lock(&self.shared.sessions).len()
    }

    /// The names of the devices with a session open, each device once.
    pub fn connected_devices(&self) -> Vec<String> {
        let sessions = lock(&self.shared.sessions);
        let mut seen: Vec<&str> = Vec::new();
        let mut names = Vec::new();
        for session in sessions.iter() {
            if !seen.contains(&session.device.as_str()) {
                seen.push(&session.device);
                names.push(session.name.clone());
            }
        }
        names
    }
}

impl Drop for RelayClient {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::Relaxed);
    }
}

impl Shared {
    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    fn set_state(&self, state: RelayState) {
        *lock(&self.state) = state;
    }

    /// `https://host` for `wss://host`: where the relay serves the page.
    fn page_origin(&self) -> String {
        match self.url.strip_prefix("wss://") {
            Some(host) => format!("https://{host}"),
            None => format!("http://{}", self.url.trim_start_matches("ws://")),
        }
    }

    /// The offered code's key, when `id` is its pairing id and it still lives.
    fn pairing_key(&self, id: &[u8; helm_relay::ID_BYTES]) -> Option<Secret> {
        let pairing = lock(&self.pairing);
        let pairing = pairing.as_ref().filter(|p| p.is_for(id, wall_ms()))?;
        Some(pairing.key)
    }

    /// The code is spent by the handshake that used it.
    fn spend_pairing(&self) {
        *lock(&self.pairing) = None;
    }

    fn is_paired(&self, device: &str) -> bool {
        self.services
            .devices
            .read(|book| book.relay.is_paired(device))
    }

    /// Alerts when the device has a session open already (specs/relay.md §5.3).
    fn open_session(&self, session: LiveSession) {
        let mut sessions = lock(&self.sessions);
        let twice = sessions.iter().any(|live| live.device == session.device);
        let device = session.name.clone();
        sessions.push(session);
        drop(sessions);
        if twice {
            (self.services.alert)(AccessAlert::ConnectedTwice { device });
        }
    }

    fn close_session(&self, stream: u32) {
        lock(&self.sessions).retain(|live| live.stream != stream);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
