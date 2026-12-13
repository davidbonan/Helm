//! What the Mac keeps of the relay (specs/relay.md §5): the room secret, and per
//! phone paired through it the Noise PSKs — raw, Noise needs them — beside the LAN
//! devices in `phone_devices.toml` (mode `0600`).

use helm_relay::{hex, unhex, ID_BYTES, SECRET_BYTES};
use serde::{Deserialize, Serialize};

use crate::remote::access::{constant_time_eq, random_bytes};
use crate::remote::devices::UNSEEN_DROP_MS;

pub type Secret = [u8; SECRET_BYTES];
pub type DeviceId = [u8; ID_BYTES];

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayBook {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    room_secret: Option<String>,
    #[serde(default)]
    pub devices: Vec<RelayDevice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayDevice {
    pub id: String,
    pub name: String,
    pub paired_at_ms: u64,
    pub last_seen_ms: u64,
    secret: String,
    /// Sent in the last `rekey`: the current one opens until a handshake uses it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    next_secret: Option<String>,
}

impl RelayDevice {
    fn is_unseen(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.last_seen_ms) >= UNSEEN_DROP_MS
    }
}

impl RelayBook {
    /// The room secret, minted on first use.
    pub fn room_secret(&mut self) -> Secret {
        if let Some(secret) = self.room_secret.as_deref().and_then(secret_of) {
            return secret;
        }
        let secret = random_bytes();
        self.room_secret = Some(hex(&secret));
        secret
    }

    /// `None` until the relay was first used.
    pub fn room_id(&self) -> Option<String> {
        let secret = secret_of(self.room_secret.as_deref()?)?;
        Some(helm_relay::room_id(&secret))
    }

    /// A new device: its id and the secret of its first session.
    pub fn pair(&mut self, name: &str, now_ms: u64) -> (DeviceId, Secret) {
        let id: DeviceId = random_bytes();
        let secret: Secret = random_bytes();
        self.devices.push(RelayDevice {
            id: hex(&id),
            name: name.to_owned(),
            paired_at_ms: now_ms,
            last_seen_ms: now_ms,
            secret: hex(&secret),
            next_secret: None,
        });
        (id, secret)
    }

    /// The PSKs a session handshake of device `id` may use: its current secret, then
    /// the one its last `rekey` carried.
    pub fn session_keys(&self, id: &DeviceId, now_ms: u64) -> Vec<Secret> {
        let Some(device) = self.find(id).filter(|d| !d.is_unseen(now_ms)) else {
            return Vec::new();
        };
        [Some(device.secret.as_str()), device.next_secret.as_deref()]
            .into_iter()
            .flatten()
            .filter_map(secret_of)
            .collect()
    }

    /// A handshake of device `id` succeeded with `used`: the rekeyed secret, once
    /// used, replaces the old one for good. The secret of the next session,
    /// returned, is what the `rekey` carries.
    pub fn rekey(&mut self, id: &DeviceId, used: &Secret, now_ms: u64) -> Option<Secret> {
        let device = self.devices.iter_mut().find(|d| d.id == hex(id))?;
        let used = hex(used);
        if device
            .next_secret
            .as_deref()
            .is_some_and(|next| constant_time_eq(next, &used))
        {
            device.secret = used;
        }
        let next: Secret = random_bytes();
        device.next_secret = Some(hex(&next));
        device.last_seen_ms = now_ms;
        Some(next)
    }

    pub fn name_of(&self, id: &DeviceId) -> Option<&str> {
        self.find(id).map(|device| device.name.as_str())
    }

    pub fn is_paired(&self, id: &str) -> bool {
        self.devices.iter().any(|device| device.id == id)
    }

    pub fn revoke(&mut self, id: &str) {
        self.devices.retain(|device| device.id != id);
    }

    pub fn drop_unseen(&mut self, now_ms: u64) {
        self.devices.retain(|device| !device.is_unseen(now_ms));
    }

    fn find(&self, id: &DeviceId) -> Option<&RelayDevice> {
        let id = hex(id);
        self.devices.iter().find(|device| device.id == id)
    }
}

fn secret_of(text: &str) -> Option<Secret> {
    unhex(text)?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    fn paired() -> (RelayBook, DeviceId, Secret) {
        let mut book = RelayBook::default();
        let (id, secret) = book.pair("iPhone", NOW);
        (book, id, secret)
    }

    #[test]
    fn the_room_secret_is_minted_once() {
        let mut book = RelayBook::default();
        let secret = book.room_secret();
        assert_eq!(book.room_secret(), secret);
    }

    #[test]
    fn a_new_device_opens_with_its_first_secret() {
        let (book, id, secret) = paired();
        assert_eq!(book.session_keys(&id, NOW), vec![secret]);
        assert!(book.session_keys(&[0; ID_BYTES], NOW).is_empty());
    }

    #[test]
    fn the_old_secret_opens_until_a_handshake_uses_the_new_one() {
        let (mut book, id, first) = paired();
        let second = book.rekey(&id, &first, NOW).unwrap();
        assert_eq!(book.session_keys(&id, NOW), vec![first, second]);

        let third = book.rekey(&id, &second, NOW).unwrap();
        assert_eq!(book.session_keys(&id, NOW), vec![second, third]);
    }

    #[test]
    fn a_lost_rekey_leaves_the_phone_paired() {
        let (mut book, id, first) = paired();
        book.rekey(&id, &first, NOW).unwrap();
        let fresh = book.rekey(&id, &first, NOW).unwrap();
        assert_eq!(book.session_keys(&id, NOW), vec![first, fresh]);
    }

    #[test]
    fn a_copied_secret_is_worth_one_session() {
        let (mut book, id, first) = paired();
        let phones = book.rekey(&id, &first, NOW).unwrap();
        let thiefs = book.rekey(&id, &first, NOW).unwrap();
        book.rekey(&id, &thiefs, NOW).unwrap();
        assert!(!book.session_keys(&id, NOW).contains(&phones));
        assert!(!book.session_keys(&id, NOW).contains(&first));
    }

    #[test]
    fn a_device_unseen_for_30_days_opens_no_more_and_is_dropped() {
        let (mut book, id, _) = paired();
        let later = NOW + UNSEEN_DROP_MS;
        assert!(book.session_keys(&id, later).is_empty());
        book.drop_unseen(later);
        assert!(book.devices.is_empty());
    }

    #[test]
    fn revoking_forgets_the_secrets() {
        let (mut book, id, _) = paired();
        book.revoke(&hex(&id));
        assert!(book.session_keys(&id, NOW).is_empty());
    }
}
