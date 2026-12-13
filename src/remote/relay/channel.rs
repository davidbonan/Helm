//! The Mac's end of the Noise channel (specs/relay.md §4): `NNpsk0` responder, then
//! transport messages whose plaintext is a kind byte and its payload. A JSON text
//! too long for one Noise message goes in fragments.

use helm_relay::MAX_PAYLOAD;
use snow::{Builder, HandshakeState, TransportState};

use crate::remote::link::Received;
use crate::remote::relay::book::Secret;

pub const NOISE_PARAMS: &str = "Noise_NNpsk0_25519_AESGCM_SHA256";

const TAG_BYTES: usize = 16;

/// Plaintext bytes after the kind byte, at most.
pub const MAX_PIECE: usize = MAX_PAYLOAD - TAG_BYTES - 1;

const TEXT: u8 = 0;
const BINARY: u8 = 1;
const TEXT_FRAGMENT: u8 = 2;

#[derive(Debug)]
pub struct ChannelError;

impl From<snow::Error> for ChannelError {
    fn from(_: snow::Error) -> Self {
        Self
    }
}

/// The responder's handshake: message 1 read with the first of `keys` that opens
/// it, message 2 written. The key used, message 2 and the channel.
pub fn respond(
    prologue: &[u8],
    keys: &[Secret],
    message1: &[u8],
) -> Option<(Secret, Vec<u8>, Channel)> {
    keys.iter().find_map(|key| {
        let mut handshake = responder(prologue, key).ok()?;
        let mut payload = vec![0; MAX_PAYLOAD];
        handshake.read_message(message1, &mut payload).ok()?;
        let mut message2 = vec![0; MAX_PAYLOAD];
        let len = handshake.write_message(&[], &mut message2).ok()?;
        message2.truncate(len);
        let channel = Channel::new(handshake.into_transport_mode().ok()?);
        Some((*key, message2, channel))
    })
}

fn responder(prologue: &[u8], key: &Secret) -> Result<HandshakeState, snow::Error> {
    Builder::new(NOISE_PARAMS.parse()?)
        .prologue(prologue)?
        .psk(0, key)?
        .build_responder()
}

pub struct Channel {
    transport: TransportState,
    /// The fragments of a JSON text not ended yet.
    pending_text: Vec<u8>,
}

impl Channel {
    fn new(transport: TransportState) -> Self {
        Self {
            transport,
            pending_text: Vec::new(),
        }
    }

    /// The Noise messages carrying `text`.
    pub fn seal_text(&mut self, text: &str) -> Result<Vec<Vec<u8>>, ChannelError> {
        let bytes = text.as_bytes();
        let pieces: Vec<&[u8]> = match bytes.is_empty() {
            true => vec![bytes],
            false => bytes.chunks(MAX_PIECE).collect(),
        };
        let last = pieces.len() - 1;
        pieces
            .iter()
            .enumerate()
            .map(|(index, piece)| {
                let kind = if index == last { TEXT } else { TEXT_FRAGMENT };
                self.seal(kind, piece)
            })
            .collect()
    }

    /// One Noise message: `bytes` fit in [`MAX_PIECE`].
    pub fn seal_binary(&mut self, bytes: &[u8]) -> Result<Vec<u8>, ChannelError> {
        self.seal(BINARY, bytes)
    }

    fn seal(&mut self, kind: u8, payload: &[u8]) -> Result<Vec<u8>, ChannelError> {
        let plaintext = [&[kind], payload].concat();
        let mut message = vec![0; plaintext.len() + TAG_BYTES];
        let len = self.transport.write_message(&plaintext, &mut message)?;
        message.truncate(len);
        Ok(message)
    }

    /// What a Noise message brings: nothing yet for a text fragment. A failed
    /// decryption, an out-of-order message or an unknown kind ends the channel.
    pub fn open(&mut self, message: &[u8]) -> Result<Received, ChannelError> {
        let mut plaintext = vec![0; message.len()];
        let len = self.transport.read_message(message, &mut plaintext)?;
        plaintext.truncate(len);
        let (&kind, payload) = plaintext.split_first().ok_or(ChannelError)?;
        match kind {
            BINARY => Ok(Received::Binary(payload.to_vec())),
            TEXT_FRAGMENT => {
                self.pending_text.extend_from_slice(payload);
                Ok(Received::Nothing)
            }
            TEXT => {
                let mut bytes = std::mem::take(&mut self.pending_text);
                bytes.extend_from_slice(payload);
                String::from_utf8(bytes)
                    .map(Received::Text)
                    .map_err(|_| ChannelError)
            }
            _ => Err(ChannelError),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The phone's end, as `relay.js` plays it.
    pub(crate) fn initiator(prologue: &[u8], key: &Secret) -> HandshakeState {
        Builder::new(NOISE_PARAMS.parse().unwrap())
            .prologue(prologue)
            .unwrap()
            .psk(0, key)
            .unwrap()
            .build_initiator()
            .unwrap()
    }

    pub(crate) fn handshake(key: &Secret, keys: &[Secret]) -> Option<(TransportState, Channel)> {
        let mut phone = initiator(b"prologue", key);
        let mut message1 = vec![0; 1024];
        let len = phone.write_message(&[], &mut message1).unwrap();
        let (_, message2, mac) = respond(b"prologue", keys, &message1[..len])?;
        phone.read_message(&message2, &mut [0; 1024]).unwrap();
        Some((phone.into_transport_mode().unwrap(), mac))
    }

    fn phone_seal(phone: &mut TransportState, kind: u8, payload: &[u8]) -> Vec<u8> {
        let plaintext = [&[kind], payload].concat();
        let mut message = vec![0; plaintext.len() + TAG_BYTES];
        let len = phone.write_message(&plaintext, &mut message).unwrap();
        message.truncate(len);
        message
    }

    fn phone_open(phone: &mut TransportState, message: &[u8]) -> Vec<u8> {
        let mut plaintext = vec![0; message.len()];
        let len = phone.read_message(message, &mut plaintext).unwrap();
        plaintext.truncate(len);
        plaintext
    }

    #[test]
    fn the_handshake_takes_the_key_that_opens_message_1() {
        let (old, new) = ([1; 32], [2; 32]);
        assert!(handshake(&new, &[old, new]).is_some());
        assert!(handshake(&[3; 32], &[old, new]).is_none());
    }

    #[test]
    fn a_long_text_goes_in_fragments_the_phone_joins() {
        let (mut phone, mut mac) = handshake(&[1; 32], &[[1; 32]]).unwrap();
        let text = "✓".repeat(MAX_PIECE);
        let messages = mac.seal_text(&text).unwrap();
        assert_eq!(messages.len(), 3);
        let joined: Vec<u8> = messages
            .iter()
            .flat_map(|message| phone_open(&mut phone, message)[1..].to_vec())
            .collect();
        assert_eq!(String::from_utf8(joined).unwrap(), text);
    }

    #[test]
    fn fragments_from_the_phone_open_as_one_text() {
        let (mut phone, mut mac) = handshake(&[1; 32], &[[1; 32]]).unwrap();
        let first = phone_seal(&mut phone, TEXT_FRAGMENT, "{\"type\":".as_bytes());
        let last = phone_seal(&mut phone, TEXT, "\"pong\"}".as_bytes());
        assert!(matches!(mac.open(&first), Ok(Received::Nothing)));
        assert!(
            matches!(mac.open(&last), Ok(Received::Text(text)) if text == r#"{"type":"pong"}"#)
        );
    }

    #[test]
    fn a_tampered_or_replayed_message_ends_the_channel() {
        let (mut phone, mut mac) = handshake(&[1; 32], &[[1; 32]]).unwrap();
        let message = phone_seal(&mut phone, BINARY, b"chunk");
        assert!(matches!(mac.open(&message), Ok(Received::Binary(b)) if b == b"chunk"));
        assert!(mac.open(&message).is_err());

        let mut tampered = phone_seal(&mut phone, BINARY, b"chunk");
        tampered[0] ^= 1;
        assert!(mac.open(&tampered).is_err());
    }
}
