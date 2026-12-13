//! One phone stream (specs/relay.md §5, §7): its opening says pairing or session;
//! the Noise handshake authenticates it, then a pairing records a device and a
//! session runs the phone session over the channel.

use std::io::{self, ErrorKind};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use helm_relay::{hex, Opening, OpeningKind};
use serde::Deserialize;
use serde_json::json;

use crate::remote::access::AccessAlert;
use crate::remote::devices::{device_name, wall_ms};
use crate::remote::link::{PhoneLink, Received};
use crate::remote::protocol::ToPhone;
use crate::remote::relay::book::DeviceId;
use crate::remote::relay::channel::{respond, Channel};
use crate::remote::relay::connection::Outgoing;
use crate::remote::relay::{LiveSession, Shared};
use crate::remote::socket::PhoneSocket;

/// No handshake, or no `hello` after a pairing one, within this ⇒ the stream closes.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// What the Mac answers a handshake it refuses instead of message 2: one byte the
/// page reads as *no longer paired* (a message 2 is 48 bytes at least).
const REFUSED: [u8; 1] = [0];

pub(super) fn serve(
    stream: u32,
    incoming: &Receiver<Vec<u8>>,
    outgoing: &Sender<Outgoing>,
    shared: &Arc<Shared>,
) {
    if let Ok(first) = incoming.recv_timeout(HANDSHAKE_TIMEOUT) {
        if let Some(opening) = Opening::parse(&first) {
            let link = RelayLink::new(stream, incoming.clone(), outgoing.clone());
            let _ = match opening.kind {
                OpeningKind::Pairing => pair(link, &opening, shared),
                OpeningKind::Session => run_session(link, &opening, shared),
            };
        }
    }
    let _ = outgoing.send(Outgoing::Close { stream });
}

/// A QR code's pairing: the phone's `hello` becomes a device, whose id and first
/// secret go back; the phone then opens a session with them.
fn pair(link: RelayLink, opening: &Opening, shared: &Shared) -> io::Result<()> {
    let prologue = Opening::prologue(&shared.room_id, &opening.id);
    let keys: Vec<_> = shared.pairing_key(&opening.id).into_iter().collect();
    let Some((_, message2, channel)) = respond(&prologue, &keys, opening.handshake) else {
        return link.send_raw(REFUSED.to_vec());
    };
    shared.spend_pairing();
    link.send_raw(message2)?;
    let mut link = link.secured(channel);
    let hello = link.receive_hello()?;
    let name = device_name(Some(&hello.user_agent));
    let (id, secret) = shared
        .services
        .devices
        .edit(|book| book.relay.pair(name, wall_ms()));
    let paired = json!({ "type": "paired", "device_id": hex(&id), "secret": hex(&secret) });
    link.send_text(paired.to_string())?;
    (shared.services.alert)(AccessAlert::Paired {
        device: name.to_owned(),
    });
    Ok(())
}

/// A paired device's session: the key it used rotated (`rekey`), the Mac's version
/// told, then the phone session until it ends, access stops or the device is revoked.
fn run_session(link: RelayLink, opening: &Opening, shared: &Arc<Shared>) -> io::Result<()> {
    let devices = &shared.services.devices;
    let now_ms = wall_ms();
    let keys = devices.read(|book| book.relay.session_keys(&opening.id, now_ms));
    let prologue = Opening::prologue(&shared.room_id, &opening.id);
    let Some((used, message2, channel)) = respond(&prologue, &keys, opening.handshake) else {
        return link.send_raw(REFUSED.to_vec());
    };
    let mut link = link.secured(channel);
    link.send_raw(message2)?;
    let Some(next) = devices.edit(|book| book.relay.rekey(&opening.id, &used, now_ms)) else {
        return Ok(());
    };
    link.send_text(json!({ "type": "rekey", "secret": hex(&next) }).to_string())?;
    let version = ToPhone::Version {
        version: env!("CARGO_PKG_VERSION"),
    };
    link.send_text(serde_json::to_string(&version).expect("wire messages serialize"))?;
    let stream = link.stream;
    let session = live_session(stream, &opening.id, shared);
    let device = session.device.clone();
    shared.open_session(session);
    PhoneSocket::new(link, &shared.services)
        .run(|| shared.is_stopped() || !shared.is_paired(&device));
    shared.close_session(stream);
    Ok(())
}

fn live_session(stream: u32, id: &DeviceId, shared: &Shared) -> LiveSession {
    let name = shared
        .services
        .devices
        .read(|book| book.relay.name_of(id).map(str::to_owned))
        .unwrap_or_default();
    LiveSession {
        stream,
        device: hex(id),
        name,
    }
}

#[derive(Deserialize)]
struct Hello {
    #[serde(default)]
    user_agent: String,
}

/// A relay stream as a phone link: Noise messages in and out of the socket's
/// thread, once the handshake gave a channel.
pub struct RelayLink {
    stream: u32,
    channel: Option<Channel>,
    incoming: Receiver<Vec<u8>>,
    outgoing: Sender<Outgoing>,
}

impl RelayLink {
    fn new(stream: u32, incoming: Receiver<Vec<u8>>, outgoing: Sender<Outgoing>) -> Self {
        Self {
            stream,
            channel: None,
            incoming,
            outgoing,
        }
    }

    fn secured(self, channel: Channel) -> Self {
        Self {
            channel: Some(channel),
            ..self
        }
    }

    /// A handshake message, outside the channel.
    fn send_raw(&self, payload: Vec<u8>) -> io::Result<()> {
        self.outgoing
            .send(Outgoing::Frame {
                stream: self.stream,
                payload,
            })
            .map_err(|_| ErrorKind::ConnectionAborted.into())
    }

    fn channel(&mut self) -> io::Result<&mut Channel> {
        self.channel
            .as_mut()
            .ok_or_else(|| io::Error::other("no channel before the handshake"))
    }

    fn receive_hello(&mut self) -> io::Result<Hello> {
        let until = Instant::now() + HANDSHAKE_TIMEOUT;
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            if let Received::Text(text) = self.receive(left)? {
                return serde_json::from_str(&text).map_err(io::Error::other);
            }
        }
        Err(ErrorKind::TimedOut.into())
    }
}

impl PhoneLink for RelayLink {
    fn receive(&mut self, wait: Duration) -> io::Result<Received> {
        match self.incoming.recv_timeout(wait) {
            Ok(message) => self
                .channel()?
                .open(&message)
                .map_err(|_| io::Error::other("noise message refused")),
            Err(RecvTimeoutError::Timeout) => Ok(Received::Nothing),
            Err(RecvTimeoutError::Disconnected) => Err(ErrorKind::ConnectionAborted.into()),
        }
    }

    fn send_text(&mut self, text: String) -> io::Result<()> {
        let messages = self
            .channel()?
            .seal_text(&text)
            .map_err(|_| io::Error::other("noise"))?;
        messages
            .into_iter()
            .try_for_each(|message| self.send_raw(message))
    }

    fn send_binary(&mut self, bytes: Vec<u8>) -> io::Result<()> {
        let message = self
            .channel()?
            .seal_binary(&bytes)
            .map_err(|_| io::Error::other("noise"))?;
        self.send_raw(message)
    }

    fn keep_alive(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn close(&mut self) {
        let _ = self.outgoing.send(Outgoing::Close {
            stream: self.stream,
        });
    }
}
