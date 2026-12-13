//! The real relay on the loopback (specs/relay.md §10, relay e2e): tungstenite
//! clients play the Mac and the phones, raw requests fetch the pages.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use helm_relay::server::{serve, Config};
use helm_relay::{
    hex, room_id, stream_frame, FromMac, ToMac, CLOSE_NO_MAC, CLOSE_TOO_MANY, MAX_PAYLOAD,
    MAX_PHONE_STREAMS,
};
use tungstenite::client::IntoClientRequest;
use tungstenite::handshake::HandshakeError;
use tungstenite::{Message, WebSocket};

const READ_TIMEOUT: Duration = Duration::from_secs(5);

struct Relay {
    addr: SocketAddr,
    dir: tempfile::TempDir,
}

impl Relay {
    fn start(allowed: &[&str]) -> Self {
        Self::start_at_rate(allowed, 8 * 1024 * 1024)
    }

    fn start_at_rate(allowed: &[&str], room_bytes_per_sec: u64) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = Self {
            addr: listener.local_addr().unwrap(),
            dir: tempfile::tempdir().unwrap(),
        };
        std::fs::create_dir(relay.pages()).unwrap();
        std::fs::write(relay.rooms_file(), allowed.join("\n")).unwrap();
        let mut config = Config::new(relay.pages(), relay.rooms_file());
        config.room_bytes_per_sec = room_bytes_per_sec;
        std::thread::spawn(move || serve(listener, config));
        relay
    }

    fn pages(&self) -> PathBuf {
        self.dir.path().join("pages")
    }

    fn rooms_file(&self) -> PathBuf {
        self.dir.path().join("rooms")
    }

    fn connect(
        &self,
        path: &str,
        secret: Option<&[u8]>,
    ) -> Result<WebSocket<TcpStream>, tungstenite::Error> {
        let stream = TcpStream::connect(self.addr).unwrap();
        stream.set_read_timeout(Some(READ_TIMEOUT)).unwrap();
        let mut request = format!("ws://{}{path}", self.addr)
            .into_client_request()
            .unwrap();
        if let Some(secret) = secret {
            let bearer = format!("Bearer {}", hex(secret)).parse().unwrap();
            request.headers_mut().insert("authorization", bearer);
        }
        match tungstenite::client(request, stream) {
            Ok((ws, _)) => Ok(ws),
            Err(HandshakeError::Failure(err)) => Err(err),
            Err(HandshakeError::Interrupted(_)) => {
                panic!("a blocking handshake is not interrupted")
            }
        }
    }

    fn mac(&self, secret: &[u8]) -> WebSocket<TcpStream> {
        self.connect(&format!("/mac/{}", room_id(secret)), Some(secret))
            .unwrap()
    }

    fn phone(&self, room: &str) -> WebSocket<TcpStream> {
        self.connect(&format!("/phone/{room}"), None).unwrap()
    }

    /// Status, head and body of a raw `method path` request.
    fn request(&self, method: &str, path: &str) -> (u16, String, String) {
        let mut stream = TcpStream::connect(self.addr).unwrap();
        stream.set_read_timeout(Some(READ_TIMEOUT)).unwrap();
        write!(stream, "{method} {path} HTTP/1.1\r\nHost: relay\r\n\r\n").unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        let (head, body) = response.split_once("\r\n\r\n").unwrap();
        let status = head[9..12].parse().unwrap();
        (status, head.to_owned(), body.to_owned())
    }

    fn get(&self, path: &str) -> (u16, String, String) {
        self.request("GET", path)
    }

    fn add_version(&self, version: &str, files: &[(&str, &str)]) {
        let dir = self.pages().join(version);
        std::fs::create_dir(&dir).unwrap();
        for (name, text) in files {
            std::fs::write(dir.join(name), text).unwrap();
        }
    }
}

fn secret(seed: u8) -> [u8; 32] {
    [seed; 32]
}

fn refusal_status(result: Result<WebSocket<TcpStream>, tungstenite::Error>) -> u16 {
    match result {
        Err(tungstenite::Error::Http(response)) => response.status().as_u16(),
        Err(err) => panic!("refused with {err}"),
        Ok(_) => panic!("accepted"),
    }
}

/// The next text or binary message: pings are the library's business.
fn next(ws: &mut WebSocket<TcpStream>) -> Message {
    loop {
        match ws.read().unwrap() {
            Message::Ping(_) | Message::Pong(_) => {}
            message => return message,
        }
    }
}

fn control(ws: &mut WebSocket<TcpStream>) -> ToMac {
    match next(ws) {
        Message::Text(text) => serde_json::from_str(&text).unwrap(),
        other => panic!("expected a control frame, got {other:?}"),
    }
}

fn opened(mac: &mut WebSocket<TcpStream>) -> u32 {
    match control(mac) {
        ToMac::Open { stream } => stream,
        other => panic!("expected open, got {other:?}"),
    }
}

fn binary(ws: &mut WebSocket<TcpStream>) -> Vec<u8> {
    match next(ws) {
        Message::Binary(bytes) => bytes.to_vec(),
        other => panic!("expected a binary frame, got {other:?}"),
    }
}

/// The code the relay closed the socket with; `None` for a dropped connection.
fn close_code(ws: &mut WebSocket<TcpStream>) -> Option<u16> {
    loop {
        match ws.read() {
            Ok(Message::Close(frame)) => return frame.map(|frame| frame.code.into()),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
}

fn send_text(ws: &mut WebSocket<TcpStream>, message: &FromMac) {
    let json = serde_json::to_string(message).unwrap();
    ws.send(Message::text(json)).unwrap();
}

fn eventually(what: &str, holds: impl Fn() -> bool) {
    let deadline = Instant::now() + READ_TIMEOUT;
    while !holds() {
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_mac_needs_its_room_secret_and_an_allowlisted_room() {
    let allowed = room_id(&secret(1));
    let relay = Relay::start(&[&allowed]);

    let wrong_secret = relay.connect(&format!("/mac/{allowed}"), Some(&secret(2)));
    assert_eq!(refusal_status(wrong_secret), 401);
    let no_secret = relay.connect(&format!("/mac/{allowed}"), None);
    assert_eq!(refusal_status(no_secret), 401);

    let unlisted = room_id(&secret(2));
    let refused = relay.connect(&format!("/mac/{unlisted}"), Some(&secret(2)));
    assert_eq!(refusal_status(refused), 403);

    let allowlist = format!("# my Macs\n{allowed}\n{unlisted}  # added later\n");
    std::fs::write(relay.rooms_file(), allowlist).unwrap();
    relay.mac(&secret(2));
}

#[test]
fn a_second_mac_replaces_the_first_and_its_streams() {
    let room = room_id(&secret(1));
    let relay = Relay::start(&[&room]);
    let mut first = relay.mac(&secret(1));
    let mut phone = relay.phone(&room);
    opened(&mut first);

    let mut second = relay.mac(&secret(1));

    assert_eq!(close_code(&mut first), Some(1000));
    assert_eq!(close_code(&mut phone), Some(CLOSE_NO_MAC));
    let _phone = relay.phone(&room);
    opened(&mut second);
}

#[test]
fn streams_carry_each_phone_payloads_to_and_from_the_mac() {
    let room = room_id(&secret(1));
    let relay = Relay::start(&[&room]);
    let mut mac = relay.mac(&secret(1));
    let mut a = relay.phone(&room);
    let stream_a = opened(&mut mac);
    let mut b = relay.phone(&room);
    let stream_b = opened(&mut mac);
    assert_ne!(stream_a, stream_b);

    a.send(Message::binary(b"from a".to_vec())).unwrap();
    assert_eq!(binary(&mut mac), stream_frame(stream_a, b"from a"));
    a.send(Message::text("ignored")).unwrap();
    mac.send(Message::binary(stream_frame(stream_b, b"to b")))
        .unwrap();
    assert_eq!(binary(&mut b), b"to b");

    send_text(&mut mac, &FromMac::Close { stream: stream_a });
    assert_eq!(close_code(&mut a), Some(1000));
    b.close(None).unwrap();
    assert_eq!(
        control(&mut mac),
        ToMac::Close { stream: stream_b },
        "a stream the Mac closed is not told back, one the phone closed is"
    );
}

#[test]
fn a_phone_is_closed_4404_while_its_room_has_no_mac() {
    let room = room_id(&secret(1));
    let relay = Relay::start(&[&room]);

    assert_eq!(close_code(&mut relay.phone(&room)), Some(CLOSE_NO_MAC));

    let mut mac = relay.mac(&secret(1));
    let mut phone = relay.phone(&room);
    opened(&mut mac);
    mac.close(None).unwrap();
    assert_eq!(close_code(&mut phone), Some(CLOSE_NO_MAC));
    assert_eq!(close_code(&mut relay.phone(&room)), Some(CLOSE_NO_MAC));
}

#[test]
fn a_room_holds_8_phone_streams_then_closes_new_ones_4429() {
    let room = room_id(&secret(1));
    let relay = Relay::start(&[&room]);
    let mut mac = relay.mac(&secret(1));
    let _phones: Vec<_> = (0..MAX_PHONE_STREAMS)
        .map(|_| {
            let phone = relay.phone(&room);
            opened(&mut mac);
            phone
        })
        .collect();

    assert_eq!(close_code(&mut relay.phone(&room)), Some(CLOSE_TOO_MANY));
}

#[test]
fn a_frame_past_the_cap_closes_its_socket() {
    let room = room_id(&secret(1));
    let relay = Relay::start(&[&room]);
    let mut mac = relay.mac(&secret(1));
    let mut phone = relay.phone(&room);
    let stream = opened(&mut mac);

    phone.send(Message::binary(vec![7; MAX_PAYLOAD])).unwrap();
    assert_eq!(binary(&mut mac).len(), 4 + MAX_PAYLOAD);
    phone
        .send(Message::binary(vec![7; MAX_PAYLOAD + 1]))
        .unwrap();
    assert_eq!(control(&mut mac), ToMac::Close { stream });

    let mut phone = relay.phone(&room);
    let stream = opened(&mut mac);
    mac.send(Message::binary(stream_frame(stream, &[7; MAX_PAYLOAD + 1])))
        .unwrap();
    assert_eq!(close_code(&mut phone), Some(CLOSE_NO_MAC));
}

#[test]
fn a_room_past_its_byte_rate_is_slowed_without_losing_a_byte() {
    const RATE: u64 = 512 * 1024;
    const FRAME: usize = 64_000;
    const FRAMES: usize = 16;
    let room = room_id(&secret(1));
    let relay = Relay::start_at_rate(&[&room], RATE);
    let mut mac = relay.mac(&secret(1));
    let mut phone = relay.phone(&room);
    let stream = opened(&mut mac);
    let start = Instant::now();

    let sending = std::thread::spawn(move || {
        for index in 0..FRAMES {
            phone
                .send(Message::binary(vec![index as u8; FRAME]))
                .unwrap();
        }
        phone
    });
    for index in 0..FRAMES {
        assert_eq!(
            binary(&mut mac),
            stream_frame(stream, &[index as u8; FRAME])
        );
    }

    let elapsed = start.elapsed();
    let _phone = sending.join().unwrap();
    let past_the_burst = (FRAMES - 1) * FRAME - RATE as usize;
    let least = Duration::from_secs_f64(past_the_burst as f64 / RATE as f64);
    assert!(elapsed >= least, "{elapsed:?} < {least:?}");
}

#[test]
fn a_room_page_is_its_mac_version_else_the_latest_present() {
    let room = room_id(&secret(1));
    let relay = Relay::start(&[&room]);
    let other_room = room_id(&secret(2));
    assert_eq!(relay.get(&format!("/r/{room}")).0, 503);
    let page = |version: &str| format!("<html><head><title>{version}</title></head></html>");
    relay.add_version(
        "4.3.0",
        &[("index.html", &page("4.3.0")), ("app.js", "go()")],
    );
    relay.add_version("4.10.0", &[("index.html", &page("4.10.0"))]);
    std::fs::create_dir(relay.pages().join("drafts")).unwrap();

    let mut mac = relay.mac(&secret(1));
    send_text(
        &mut mac,
        &FromMac::Hello {
            version: "4.3.0".into(),
        },
    );
    eventually("the announced version is served", || {
        relay.get(&format!("/r/{room}")).2.contains("<title>4.3.0")
    });
    let (status, head, body) = relay.get(&format!("/r/{room}"));
    assert_eq!(status, 200);
    assert!(
        body.starts_with("<html><head><base href=\"/_v/4.3.0/\"><title>"),
        "{body}"
    );
    assert!(head.contains("Cache-Control: no-cache"), "{head}");
    assert!(
        head.contains("Content-Security-Policy: default-src 'none';"),
        "{head}"
    );
    assert!(head.contains("X-Content-Type-Options: nosniff"), "{head}");
    assert!(relay
        .get(&format!("/r/{other_room}"))
        .2
        .contains("<title>4.10.0"));

    relay.add_version("5.0.0", &[("index.html", &page("5.0.0"))]);
    assert!(relay
        .get(&format!("/r/{other_room}"))
        .2
        .contains("<title>5.0.0"));
    assert!(relay.get(&format!("/r/{room}")).2.contains("<title>4.3.0"));
    send_text(
        &mut mac,
        &FromMac::Hello {
            version: "6.0.0".into(),
        },
    );
    eventually("a missing version falls back to the latest", || {
        relay.get(&format!("/r/{room}")).2.contains("<title>5.0.0")
    });
}

#[test]
fn a_version_file_is_served_immutable_and_nothing_outside_the_pages() {
    let relay = Relay::start(&[]);
    relay.add_version("4.3.0", &[("app.js", "go()")]);
    std::fs::write(relay.dir.path().join("secret.txt"), "secret").unwrap();
    std::os::unix::fs::symlink(
        relay.dir.path().join("secret.txt"),
        relay.pages().join("4.3.0").join("linked.txt"),
    )
    .unwrap();

    let (status, head, body) = relay.get("/_v/4.3.0/app.js");
    assert_eq!((status, body.as_str()), (200, "go()"));
    assert!(head.contains("Content-Type: text/javascript"), "{head}");
    assert!(
        head.contains("Cache-Control: public, max-age=31536000, immutable"),
        "{head}"
    );

    for outside in [
        "/_v/../secret.txt",
        "/_v/4.3.0/../../secret.txt",
        "/_v/4.3.0/%2e%2e/%2e%2e/secret.txt",
        "/_v/4.3.0/linked.txt",
        "/_v/4.3.0/",
        "/_v/4.3.0",
        "/secret.txt",
    ] {
        assert_eq!(relay.get(outside).0, 404, "{outside}");
    }
    assert_eq!(relay.request("POST", "/_v/4.3.0/app.js").0, 405);
}
