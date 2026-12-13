//! What helm and `helm-relay` agree on (specs/relay.md §5.1, §6): the room id,
//! the Mac socket's framing and control frames, the caps. The relay never looks
//! into a payload; helm reads the first one of each stream ([`Opening`]).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[cfg(feature = "server")]
pub mod server;

/// Bytes of a room secret, a pairing key and a device secret.
pub const SECRET_BYTES: usize = 32;

/// Bytes of a pairing id and a device id.
pub const ID_BYTES: usize = 16;

/// The largest payload a relay frame carries: one Noise message.
pub const MAX_PAYLOAD: usize = 65_535;

/// Phone sockets one room holds at once.
pub const MAX_PHONE_STREAMS: usize = 8;

/// Bytes a room forwards per second, both directions together.
pub const ROOM_BYTES_PER_SEC: u64 = 8 * 1024 * 1024;

/// A phone socket's close code: the room's Mac is not connected.
pub const CLOSE_NO_MAC: u16 = 4404;

/// A phone socket's close code: the room holds [`MAX_PHONE_STREAMS`] already.
pub const CLOSE_TOO_MANY: u16 = 4429;

/// The Noise prologue's prefix (§4).
pub const PROLOGUE: &[u8] = b"helm-relay-v1";

/// What the relay checks a Mac against: the first 16 bytes of
/// `SHA-256("helm-room" ‖ secret)`, hex.
pub fn room_id(secret: &[u8]) -> String {
    let digest = Sha256::new()
        .chain_update(b"helm-room")
        .chain_update(secret)
        .finalize();
    hex(&digest[..ID_BYTES])
}

/// Lowercase hex.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The bytes `text` spells in hex, either case; `None` on anything else.
pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}

/// A room id as the relay accepts it in a path: 32 lowercase hex digits.
pub fn is_room_id(text: &str) -> bool {
    text.len() == 2 * ID_BYTES && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A binary frame on the Mac's socket: `stream id (4 bytes BE) ‖ payload`.
pub fn stream_frame(stream: u32, payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(4 + payload.len());
    frame.extend_from_slice(&stream.to_be_bytes());
    frame.extend_from_slice(payload);
    frame
}

/// The stream id and the payload of a binary frame on the Mac's socket.
pub fn split_stream_frame(frame: &[u8]) -> Option<(u32, &[u8])> {
    let (id, payload) = frame.split_first_chunk::<4>()?;
    Some((u32::from_be_bytes(*id), payload))
}

/// Relay → Mac, as JSON text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToMac {
    Open { stream: u32 },
    Close { stream: u32 },
}

/// Mac → relay, as JSON text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromMac {
    /// The helm version whose page `/r/<room>` serves (§6.3).
    Hello {
        version: String,
    },
    Close {
        stream: u32,
    },
}

/// What a phone stream opens with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpeningKind {
    /// A paired device: the id is its device id.
    Session,
    /// A QR code: the id is its pairing id.
    Pairing,
}

/// A stream's first payload: `kind (1 byte) ‖ id (16 bytes) ‖ Noise message 1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opening<'a> {
    pub kind: OpeningKind,
    pub id: [u8; ID_BYTES],
    pub handshake: &'a [u8],
}

impl<'a> Opening<'a> {
    pub fn parse(payload: &'a [u8]) -> Option<Self> {
        let (&kind, rest) = payload.split_first()?;
        let kind = match kind {
            1 => OpeningKind::Session,
            2 => OpeningKind::Pairing,
            _ => return None,
        };
        let (id, handshake) = rest.split_first_chunk::<ID_BYTES>()?;
        Some(Self {
            kind,
            id: *id,
            handshake,
        })
    }

    pub fn encode(kind: OpeningKind, id: &[u8; ID_BYTES], handshake: &[u8]) -> Vec<u8> {
        let mut payload = Vec::with_capacity(1 + ID_BYTES + handshake.len());
        payload.push(match kind {
            OpeningKind::Session => 1,
            OpeningKind::Pairing => 2,
        });
        payload.extend_from_slice(id);
        payload.extend_from_slice(handshake);
        payload
    }

    /// The Noise prologue: `helm-relay-v1 ‖ room id ‖ id`, the room id as its hex text.
    pub fn prologue(room_id: &str, id: &[u8; ID_BYTES]) -> Vec<u8> {
        [PROLOGUE, room_id.as_bytes(), id].concat()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_room_id_is_the_hashed_secret_cut_to_16_bytes() {
        let id = room_id(&[7u8; SECRET_BYTES]);
        assert!(is_room_id(&id));
        assert_eq!(id, room_id(&[7u8; SECRET_BYTES]));
        assert_ne!(id, room_id(&[8u8; SECRET_BYTES]));
    }

    #[test]
    fn a_room_id_in_a_path_is_32_lowercase_hex_digits() {
        assert!(!is_room_id("ABCDEF0123456789abcdef0123456789"));
        assert!(!is_room_id("abc"));
        assert!(!is_room_id("../../../../../../../etc/passwd00"));
    }

    #[test]
    fn hex_round_trips_and_rejects_odd_or_foreign_text() {
        assert_eq!(
            unhex(&hex(&[0, 1, 0xab, 0xff])),
            Some(vec![0, 1, 0xab, 0xff])
        );
        assert_eq!(unhex("abc"), None);
        assert_eq!(unhex("zz"), None);
        assert_eq!(unhex("é1"), None);
    }

    #[test]
    fn a_stream_frame_carries_its_id_big_endian_before_the_payload() {
        let frame = stream_frame(0x0102_0304, b"hi");
        assert_eq!(frame, [1, 2, 3, 4, b'h', b'i']);
        assert_eq!(split_stream_frame(&frame), Some((0x0102_0304, &b"hi"[..])));
        assert_eq!(split_stream_frame(&[1, 2, 3]), None);
    }

    #[test]
    fn control_frames_are_tagged_json() {
        let open = serde_json::to_string(&ToMac::Open { stream: 3 }).unwrap();
        assert_eq!(open, r#"{"type":"open","stream":3}"#);
        let hello: FromMac = serde_json::from_str(r#"{"type":"hello","version":"4.4.0"}"#).unwrap();
        assert_eq!(
            hello,
            FromMac::Hello {
                version: "4.4.0".into()
            }
        );
    }

    #[test]
    fn an_opening_round_trips_and_rejects_an_unknown_kind_or_a_short_id() {
        let id = [9u8; ID_BYTES];
        let payload = Opening::encode(OpeningKind::Pairing, &id, b"noise");
        let opening = Opening::parse(&payload).unwrap();
        assert_eq!(opening.kind, OpeningKind::Pairing);
        assert_eq!(opening.id, id);
        assert_eq!(opening.handshake, b"noise");
        assert_eq!(Opening::parse(&[3; 20]), None);
        assert_eq!(Opening::parse(&[1; 10]), None);
    }
}
