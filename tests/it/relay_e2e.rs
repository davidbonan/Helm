//! Business E2E for phone access through the relay (specs/relay.md §10): the real
//! `helm-relay` on the loopback, helm's relay client, real panes, and a `snow`
//! initiator playing the phone the way `relay.js` does.

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::Command;
use std::time::{Duration, Instant};

use helm::remote::access::AccessAlert;
use helm::remote::launch::Launcher;
use helm::remote::relay::channel::NOISE_PARAMS;
use helm::remote::relay::{RelayClient, RelayState};
use helm_relay::{hex, unhex, Opening, OpeningKind, ID_BYTES};
use serde_json::{json, Value};
use snow::TransportState;
use tungstenite::{Message, WebSocket};

use crate::agent_watch_e2e::wait_until_within;
use crate::remote_e2e::Fixture;

const TEXT: u8 = 0;
const BINARY: u8 = 1;
const TEXT_FRAGMENT: u8 = 2;

struct Relay {
    address: SocketAddr,
    _dir: tempfile::TempDir,
}

/// A relay serving `room` only.
fn relay_for(room: &str) -> Relay {
    let dir = tempfile::tempdir().unwrap();
    let rooms = dir.path().join("rooms");
    std::fs::write(&rooms, format!("{room}\n")).unwrap();
    std::fs::create_dir(dir.path().join("pages")).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let config = helm_relay::server::Config::new(dir.path().join("pages"), rooms);
    std::thread::spawn(move || helm_relay::server::serve(listener, config));
    Relay { address, _dir: dir }
}

struct Setup {
    fixture: Fixture,
    client: RelayClient,
    relay: Relay,
}

/// The fixture's agents reached through a relay that allowlists its room.
fn setup() -> Setup {
    let fixture = Fixture::new();
    let services = fixture.services(Launcher::channel(|| {}).0);
    let secret = services.devices.edit(|book| book.relay.room_secret());
    let relay = relay_for(&helm_relay::room_id(&secret));
    let client = RelayClient::start_at(&format!("ws://{}", relay.address), services).unwrap();
    let connected = wait_until_within(Duration::from_secs(5), || {
        client.state() == RelayState::Connected
    });
    assert!(connected, "helm connects to the relay");
    Setup {
        fixture,
        client,
        relay,
    }
}

/// The phone's end of the channel.
struct Phone {
    ws: WebSocket<TcpStream>,
    transport: TransportState,
    pending: Vec<u8>,
}

#[derive(Debug, PartialEq)]
enum Refused {
    /// The Mac's one-byte answer instead of message 2.
    Unpaired,
}

fn open_socket(setup: &Setup) -> WebSocket<TcpStream> {
    let url = format!(
        "ws://{}/phone/{}",
        setup.relay.address,
        setup.client.room_id()
    );
    let stream = TcpStream::connect(setup.relay.address).unwrap();
    let ws = tungstenite::client::client(url, stream).unwrap().0;
    ws.get_ref()
        .set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    ws
}

fn read_binary(ws: &mut WebSocket<TcpStream>, within: Duration) -> Option<Vec<u8>> {
    let until = Instant::now() + within;
    while Instant::now() < until {
        match ws.read() {
            Ok(Message::Binary(bytes)) => return Some(bytes.to_vec()),
            Ok(Message::Close(_)) => return None,
            Ok(_) => {}
            Err(tungstenite::Error::Io(err))
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => return None,
        }
    }
    None
}

impl Phone {
    fn connect(
        setup: &Setup,
        kind: OpeningKind,
        id: &[u8; ID_BYTES],
        psk: &[u8; 32],
    ) -> Result<Self, Refused> {
        let mut ws = open_socket(setup);
        let prologue = Opening::prologue(setup.client.room_id(), id);
        let mut handshake = snow::Builder::new(NOISE_PARAMS.parse().unwrap())
            .prologue(&prologue)
            .unwrap()
            .psk(0, psk)
            .unwrap()
            .build_initiator()
            .unwrap();
        let mut message1 = vec![0; 128];
        let len = handshake.write_message(&[], &mut message1).unwrap();
        let opening = Opening::encode(kind, id, &message1[..len]);
        ws.send(Message::binary(opening)).unwrap();
        let message2 = read_binary(&mut ws, Duration::from_secs(5)).expect("an answer");
        if message2 == [0] {
            return Err(Refused::Unpaired);
        }
        handshake.read_message(&message2, &mut [0; 128]).unwrap();
        Ok(Self {
            ws,
            transport: handshake.into_transport_mode().unwrap(),
            pending: Vec::new(),
        })
    }

    fn send_frame(&mut self, kind: u8, payload: &[u8]) {
        let plaintext = [&[kind], payload].concat();
        let mut message = vec![0; plaintext.len() + 16];
        let len = self
            .transport
            .write_message(&plaintext, &mut message)
            .unwrap();
        self.ws
            .send(Message::binary(message[..len].to_vec()))
            .unwrap();
    }

    fn send(&mut self, message: Value) {
        self.send_frame(TEXT, message.to_string().as_bytes());
    }

    /// The next whole message: a JSON text, or a binary payload as `{"binary": hex}`.
    fn receive(&mut self, within: Duration) -> Option<Value> {
        let until = Instant::now() + within;
        loop {
            let left = until.checked_duration_since(Instant::now())?;
            let message = read_binary(&mut self.ws, left)?;
            let mut plaintext = vec![0; message.len()];
            let len = self.transport.read_message(&message, &mut plaintext).ok()?;
            let (kind, payload) = plaintext[..len].split_first()?;
            match *kind {
                TEXT_FRAGMENT => self.pending.extend_from_slice(payload),
                TEXT => {
                    let mut text = std::mem::take(&mut self.pending);
                    text.extend_from_slice(payload);
                    return serde_json::from_slice(&text).ok();
                }
                BINARY => return Some(json!({ "binary": hex(payload) })),
                _ => return None,
            }
        }
    }

    fn wait_for(&mut self, kind: &str, accept: impl Fn(&Value) -> bool) -> Option<Value> {
        let until = Instant::now() + Duration::from_secs(5);
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            let message = self.receive(left)?;
            if message["type"] == kind && accept(&message) {
                return Some(message);
            }
        }
        None
    }

    /// The relay closed the socket within 5 s, whatever came before.
    fn is_closed(&mut self) -> bool {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            match self.ws.read() {
                Ok(Message::Close(_)) => return true,
                Ok(_) => {}
                Err(tungstenite::Error::Io(err))
                    if matches!(
                        err.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => return true,
            }
        }
        false
    }
}

/// The pairing id and key of a QR's URL.
fn pairing_code(url: &str) -> ([u8; ID_BYTES], [u8; 32]) {
    let fragment = url.split_once("#p=").unwrap().1;
    let (id, key) = fragment.split_once('.').unwrap();
    (
        unbase64url(id).try_into().unwrap(),
        unbase64url(key).try_into().unwrap(),
    )
}

fn unbase64url(text: &str) -> Vec<u8> {
    const ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let sextets: Vec<u32> = text
        .chars()
        .map(|c| ALPHABET.find(c).unwrap() as u32)
        .collect();
    let mut bytes = Vec::new();
    for group in sextets.chunks(4) {
        let bits = group
            .iter()
            .enumerate()
            .fold(0u32, |bits, (index, &sextet)| {
                bits | sextet << (18 - 6 * index)
            });
        for index in 0..group.len() - 1 {
            bytes.push((bits >> (16 - 8 * index)) as u8);
        }
    }
    bytes
}

struct Paired {
    id: [u8; ID_BYTES],
    secret: [u8; 32],
}

fn pair(setup: &Setup) -> Paired {
    let (id, key) = pairing_code(&setup.client.offer_pairing());
    let mut phone = Phone::connect(setup, OpeningKind::Pairing, &id, &key).expect("paired");
    phone.send(
        json!({"type": "hello", "user_agent": "Mozilla/5.0 (iPhone)", "page_version": "test"}),
    );
    let paired = phone
        .wait_for("paired", |_| true)
        .expect("a device id and secret");
    Paired {
        id: unhex(paired["device_id"].as_str().unwrap())
            .unwrap()
            .try_into()
            .unwrap(),
        secret: unhex(paired["secret"].as_str().unwrap())
            .unwrap()
            .try_into()
            .unwrap(),
    }
}

/// A session of `paired`; the secret its `rekey` carried.
fn session(setup: &Setup, paired: &Paired) -> (Phone, [u8; 32]) {
    let mut phone = Phone::connect(setup, OpeningKind::Session, &paired.id, &paired.secret)
        .expect("the secret opens a session");
    let rekey = phone.wait_for("rekey", |_| true).expect("a rekey");
    let next = unhex(rekey["secret"].as_str().unwrap()).unwrap();
    (phone, next.try_into().unwrap())
}

#[test]
fn a_qr_pairs_a_phone_which_then_drives_its_agents() {
    let setup = setup();
    let paired = pair(&setup);
    let (mut phone, _) = session(&setup, &paired);
    let agent_id = setup.fixture.agent.uid().get();

    let version = phone.wait_for("version", |_| true);
    let agents = phone.wait_for("agents", |m| {
        m["agents"].as_array().is_some_and(|a| !a.is_empty())
    });
    phone.send(json!({"type": "watch", "id": agent_id, "rows": 30, "cols": 50}));
    phone.send(json!({"type": "send", "id": agent_id, "text": "hello relay"}));
    let echoed = phone.wait_for("screen", |m| m.to_string().contains("hello relay"));

    let alerts = setup.fixture.alerts();
    let devices = setup.client.connected_devices();
    setup.fixture.close();
    assert_eq!(
        version.expect("the Mac tells its version")["version"],
        env!("CARGO_PKG_VERSION")
    );
    assert!(agents.is_some(), "the agents list arrives over the channel");
    assert!(echoed.is_some(), "the typed text reaches the agent's PTY");
    assert!(alerts.contains(&AccessAlert::Paired {
        device: "iPhone".into()
    }));
    assert_eq!(devices, ["iPhone"]);
}

#[test]
fn the_phone_page_pairs_from_the_qr_and_opens_its_session() {
    let setup = setup();
    let url = setup.client.offer_pairing();
    let Ok(output) = Command::new("node")
        .args(["tests/js/relay_page.mjs", &url])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
    else {
        eprintln!("node not found: the page's pairing skipped");
        return;
    };

    setup.fixture.close();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "open",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn a_pairing_code_is_single_use() {
    let setup = setup();
    let url = setup.client.offer_pairing();
    let (id, key) = pairing_code(&url);
    let mut first = Phone::connect(&setup, OpeningKind::Pairing, &id, &key).unwrap();
    first.send(json!({"type": "hello", "user_agent": "iPhone"}));
    first.wait_for("paired", |_| true).unwrap();

    let second = Phone::connect(&setup, OpeningKind::Pairing, &id, &key);
    let pairing_left = setup.client.pairing_url();
    setup.fixture.close();
    assert_eq!(second.err(), Some(Refused::Unpaired));
    assert_eq!(pairing_left, None);
}

#[test]
fn the_old_secret_opens_until_the_rekeyed_one_is_used() {
    let setup = setup();
    let paired = pair(&setup);
    let (lost_rekey, _) = session(&setup, &paired);
    drop(lost_rekey);
    let (second, next) = session(&setup, &paired);
    drop(second);
    let rekeyed = Paired {
        id: paired.id,
        secret: next,
    };
    let (_third, _) = session(&setup, &rekeyed);

    let old = Phone::connect(&setup, OpeningKind::Session, &paired.id, &paired.secret);
    setup.fixture.close();
    assert_eq!(old.err(), Some(Refused::Unpaired));
}

#[test]
fn files_go_both_ways_in_chunks() {
    let setup = setup();
    let paired = pair(&setup);
    let (mut phone, _) = session(&setup, &paired);
    let pane = setup.fixture.agent.uid().get();
    let report: Vec<u8> = (0..150_000u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(setup.fixture.worktree().join("report.bin"), &report).unwrap();
    phone.wait_for("agents", |m| {
        m["agents"].as_array().is_some_and(|a| !a.is_empty())
    });

    phone.send(json!({"type": "files", "req": 1, "pane": pane, "path": ""}));
    let listing = phone.wait_for("files", |m| m["req"] == 1);
    phone.send(json!({"type": "file", "req": 2, "pane": pane, "path": "report.bin"}));
    let head = phone.wait_for("file_head", |m| m["req"] == 2);
    let mut received = Vec::new();
    let mut ended = false;
    while let Some(message) = phone.receive(Duration::from_secs(5)) {
        if let Some(chunk) = message["binary"].as_str() {
            received.extend_from_slice(&unhex(chunk).unwrap()[4..]);
            phone.send(json!({"type": "file_ack", "req": 2, "received": received.len()}));
        } else if message["type"] == "file_end" {
            ended = true;
            break;
        }
    }
    let photo = b"not really a png";
    phone.send(
        json!({"type": "upload", "req": 3, "pane": pane, "name": "shot.png", "size": photo.len()}),
    );
    phone.send_frame(BINARY, &[&3u32.to_be_bytes()[..], photo].concat());
    phone.send(json!({"type": "upload_end", "req": 3}));
    let uploaded = phone.wait_for("uploaded", |m| m["req"] == 3);
    phone.send(json!({"type": "file", "req": 4, "pane": pane, "path": "../outside"}));
    let refused = phone.wait_for("error", |m| m["req"] == 4);

    let stored = std::fs::read_dir(setup.fixture.uploads())
        .map(|entries| entries.count())
        .unwrap_or(0);
    setup.fixture.close();
    let listing = listing.expect("the worktree's listing");
    assert!(listing.to_string().contains("report.bin"));
    assert_eq!(head.expect("the file's head")["size"], report.len());
    assert!(ended, "the file ends");
    assert_eq!(received, report);
    assert!(uploaded.expect("the upload lands")["name"]
        .as_str()
        .unwrap()
        .ends_with("shot.png"));
    assert_eq!(stored, 1);
    assert_eq!(refused.expect("outside the worktree")["status"], 404);
}

#[test]
fn revoking_a_device_closes_its_session() {
    let setup = setup();
    let paired = pair(&setup);
    let (mut phone, _) = session(&setup, &paired);
    phone.wait_for("agents", |_| true);

    let services = setup.fixture.services(Launcher::channel(|| {}).0);
    services.devices.edit(|book| book.revoke(&hex(&paired.id)));
    let closed = phone.is_closed();
    let again = Phone::connect(&setup, OpeningKind::Session, &paired.id, &paired.secret);
    setup.fixture.close();
    assert!(closed);
    assert_eq!(again.err(), Some(Refused::Unpaired));
}
