use helm_relay::{hex, room_id, Opening, OpeningKind, ID_BYTES, MAX_PAYLOAD, SECRET_BYTES};
use serde_json::{json, Value};
use snow::params::DHChoice;
use snow::resolvers::{CryptoResolver, DefaultResolver};
use snow::{Builder, HandshakeState, TransportState};

pub const PROTOCOL: &str = "Noise_NNpsk0_25519_AESGCM_SHA256";
const TEXT: u8 = 0;
const BINARY: u8 = 1;
const CHUNK_BYTES: usize = 60 * 1024;

pub fn generate() -> Value {
    let psk = pattern(0x50);
    let id: [u8; ID_BYTES] = std::array::from_fn(|i| 0xa0 + i as u8);
    let room = room_id(&[7; SECRET_BYTES]);
    let prologue = Opening::prologue(&room, &id);
    let phone_ephemeral = pattern(0x11);
    let mac_ephemeral = pattern(0x22);
    let builder = || {
        Builder::new(PROTOCOL.parse().expect("protocol name"))
            .psk(0, &psk)
            .expect("psk")
            .prologue(&prologue)
            .expect("prologue")
    };
    let mut phone = builder()
        .fixed_ephemeral_key_for_testing_only(&phone_ephemeral)
        .build_initiator()
        .expect("initiator");
    let mut mac = builder()
        .fixed_ephemeral_key_for_testing_only(&mac_ephemeral)
        .build_responder()
        .expect("responder");

    let message1_payload: &[u8] = b"";
    let message1 = handshake_step(&mut phone, &mut mac, message1_payload);
    let message2_payload: &[u8] = b"helm";
    let message2 = handshake_step(&mut mac, &mut phone, message2_payload);
    let mut phone = phone.into_transport_mode().expect("phone transport");
    let mut mac = mac.into_transport_mode().expect("mac transport");

    let mut chunk = 7u32.to_be_bytes().to_vec();
    chunk.extend((0..CHUNK_BYTES).map(|i| (i * 31 % 251) as u8));
    let from_phone = [
        framed(
            TEXT,
            br#"{"type":"hello","user_agent":"iPhone","page_version":"1"}"#,
        ),
        framed(BINARY, &[0, 0, 0, 3, 0xff, 0x00, 0x7f]),
        framed(TEXT, br#"{"type":"ping"}"#),
    ];
    let from_mac = [
        framed(
            TEXT,
            br#"{"type":"paired","device_id":"00112233445566778899aabbccddeeff"}"#,
        ),
        framed(BINARY, &chunk),
        framed(TEXT, "{\"type\":\"pong\",\"note\":\"é→✓\"}".as_bytes()),
    ];

    json!({
        "protocol": PROTOCOL,
        "psk": hex(&psk),
        "room_id": room,
        "id": hex(&id),
        "prologue": hex(&prologue),
        "initiator_ephemeral": keypair(&phone_ephemeral),
        "responder_ephemeral": keypair(&mac_ephemeral),
        "message1": { "payload": hex(message1_payload), "bytes": hex(&message1) },
        "pairing_opening": hex(&Opening::encode(OpeningKind::Pairing, &id, &message1)),
        "message2": { "payload": hex(message2_payload), "bytes": hex(&message2) },
        "phone_to_mac": transport_messages(&mut phone, &mut mac, &from_phone),
        "mac_to_phone": transport_messages(&mut mac, &mut phone, &from_mac),
    })
}

fn pattern(seed: u8) -> [u8; 32] {
    std::array::from_fn(|i| seed.wrapping_add(i as u8 * 7))
}

fn framed(kind: u8, payload: &[u8]) -> Vec<u8> {
    [&[kind], payload].concat()
}

fn keypair(private: &[u8; 32]) -> Value {
    let mut dh = DefaultResolver
        .resolve_dh(&DHChoice::Curve25519)
        .expect("x25519");
    dh.set(private);
    json!({ "private": hex(private), "public": hex(dh.pubkey()) })
}

fn handshake_step(
    writer: &mut HandshakeState,
    reader: &mut HandshakeState,
    payload: &[u8],
) -> Vec<u8> {
    let mut message = vec![0; MAX_PAYLOAD];
    let written = writer
        .write_message(payload, &mut message)
        .expect("write handshake");
    message.truncate(written);
    let mut read = vec![0; MAX_PAYLOAD];
    let len = reader
        .read_message(&message, &mut read)
        .expect("read handshake");
    assert_eq!(&read[..len], payload);
    message
}

fn transport_messages(
    writer: &mut TransportState,
    reader: &mut TransportState,
    plaintexts: &[Vec<u8>],
) -> Value {
    plaintexts
        .iter()
        .map(|plaintext| {
            let mut ciphertext = vec![0; MAX_PAYLOAD];
            let written = writer
                .write_message(plaintext, &mut ciphertext)
                .expect("encrypt");
            ciphertext.truncate(written);
            let mut read = vec![0; MAX_PAYLOAD];
            let len = reader
                .read_message(&ciphertext, &mut read)
                .expect("decrypt");
            assert_eq!(&read[..len], plaintext.as_slice());
            json!({ "plaintext": hex(plaintext), "ciphertext": hex(&ciphertext) })
        })
        .collect()
}
