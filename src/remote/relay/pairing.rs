//! The relay's pairing code (specs/relay.md §5.2): a pairing id and a pairing key,
//! carried in the QR's fragment — which never leaves the phone — single use, live 5
//! minutes like the LAN's.

use helm_relay::ID_BYTES;

use crate::remote::access::{constant_time_eq, random_bytes, PAIRING_CODE_LIFETIME_MS};
use crate::remote::relay::book::Secret;

pub struct RelayPairing {
    pub id: [u8; ID_BYTES],
    pub key: Secret,
    expires_ms: u64,
}

impl RelayPairing {
    pub fn mint(now_ms: u64) -> Self {
        Self {
            id: random_bytes(),
            key: random_bytes(),
            expires_ms: now_ms + PAIRING_CODE_LIFETIME_MS,
        }
    }

    pub fn is_live(&self, now_ms: u64) -> bool {
        now_ms < self.expires_ms
    }

    /// A stream opening with `id` may try this code's key.
    pub fn is_for(&self, id: &[u8; ID_BYTES], now_ms: u64) -> bool {
        self.is_live(now_ms) && constant_time_eq(&base64url(&self.id), &base64url(id))
    }

    /// What the QR encodes: `<page>/r/<room id>#p=<pairing id>.<pairing key>`.
    pub fn url(&self, page_origin: &str, room_id: &str) -> String {
        format!(
            "{}#p={}.{}",
            room_page(page_origin, room_id),
            base64url(&self.id),
            base64url(&self.key)
        )
    }
}

/// The phone's bookmark: the same at home and away.
pub fn room_page(page_origin: &str, room_id: &str) -> String {
    format!("{page_origin}/r/{room_id}")
}

/// Base64url without padding (RFC 4648 §5).
pub fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let bits = group.iter().enumerate().fold(0u32, |bits, (index, &byte)| {
            bits | (byte as u32) << (16 - 8 * index)
        });
        for sextet in 0..=group.len() {
            text.push(ALPHABET[(bits >> (18 - 6 * sextet) & 0x3f) as usize] as char);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_follows_rfc_4648_without_padding() {
        assert_eq!(base64url(b""), "");
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
        assert_eq!(base64url(b"foo"), "Zm9v");
        assert_eq!(base64url(b"foob"), "Zm9vYg");
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
    }

    #[test]
    fn the_url_carries_the_code_in_its_fragment_only() {
        let pairing = RelayPairing::mint(0);
        let url = pairing.url("https://217.182.70.149", "ab12");
        let (page, fragment) = url.split_once('#').unwrap();
        assert_eq!(page, "https://217.182.70.149/r/ab12");
        assert_eq!(
            fragment,
            format!("p={}.{}", base64url(&pairing.id), base64url(&pairing.key))
        );
    }

    #[test]
    fn a_code_dies_after_5_minutes() {
        let pairing = RelayPairing::mint(1_000);
        assert!(pairing.is_for(&pairing.id, 1_000));
        assert!(!pairing.is_for(&pairing.id, 1_000 + PAIRING_CODE_LIFETIME_MS));
        assert!(!pairing.is_for(&[0; ID_BYTES], 1_000));
    }
}
