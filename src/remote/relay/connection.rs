//! The Mac's one socket to the relay (specs/relay.md §6.1, §6.2, §8.1): dialed
//! again with a jittered backoff while it fails, demultiplexed into a thread per
//! phone stream while it holds. The Mac stays awake while connected (§9).

use std::collections::HashMap;
use std::io::{self, ErrorKind};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use helm_relay::{hex, split_stream_frame, stream_frame, FromMac, ToMac};
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{HandshakeError, Message, WebSocket};

use crate::remote::awake::KeepAwake;
use crate::remote::relay::{stream, RelayState, Shared};

const MIN_BACKOFF: Duration = Duration::from_secs(1);
const MAX_BACKOFF: Duration = Duration::from_secs(30);
/// A refused Mac asks again this rarely: an allowlist entry added meanwhile takes
/// effect by itself (§9).
const REFUSED_RETRY: Duration = Duration::from_secs(5 * 60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a read waits before the queued frames go out.
const PUMP_WAIT: Duration = Duration::from_millis(10);
/// Keeps the reverse proxy and NATs on the way from dropping an idle socket.
const PING_EVERY: Duration = Duration::from_secs(20);
const SILENT_FOR: Duration = Duration::from_secs(60);
const STEP: Duration = Duration::from_millis(100);

type RelaySocket = WebSocket<MaybeTlsStream<TcpStream>>;

/// What a stream thread hands the socket.
pub(super) enum Outgoing {
    Frame { stream: u32, payload: Vec<u8> },
    Close { stream: u32 },
}

enum Failure {
    Refused,
    Unreachable,
}

pub(super) fn run(shared: &Arc<Shared>) {
    let mut backoff = MIN_BACKOFF;
    while !shared.is_stopped() {
        let wait = match connect(shared) {
            Ok(socket) => {
                backoff = MIN_BACKOFF;
                shared.set_state(RelayState::Connected);
                let _ = Mux::new(socket).pump(shared);
                shared.set_state(RelayState::Connecting);
                jittered(MIN_BACKOFF)
            }
            Err(Failure::Refused) => {
                shared.set_state(RelayState::Refused);
                REFUSED_RETRY
            }
            Err(Failure::Unreachable) => {
                let wait = jittered(backoff);
                backoff = (backoff * 2).min(MAX_BACKOFF);
                wait
            }
        };
        sleep_unless_stopped(shared, wait);
    }
}

fn connect(shared: &Shared) -> Result<RelaySocket, Failure> {
    let url = format!("{}/mac/{}", shared.url, shared.room_id);
    let mut request = url
        .into_client_request()
        .map_err(|_| Failure::Unreachable)?;
    let bearer = format!("Bearer {}", hex(&shared.room_secret));
    request.headers_mut().insert(
        "Authorization",
        bearer.parse().map_err(|_| Failure::Unreachable)?,
    );
    let uri = request.uri();
    let host = uri.host().ok_or(Failure::Unreachable)?;
    let port = uri
        .port_u16()
        .unwrap_or(if uri.scheme_str() == Some("wss") {
            443
        } else {
            80
        });
    let address = (host.trim_matches(['[', ']']), port)
        .to_socket_addrs()
        .ok()
        .and_then(|mut addresses| addresses.next())
        .ok_or(Failure::Unreachable)?;
    let tcp =
        TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).map_err(|_| Failure::Unreachable)?;
    tcp.set_read_timeout(Some(HANDSHAKE_TIMEOUT))
        .and_then(|()| tcp.set_write_timeout(Some(WRITE_TIMEOUT)))
        .and_then(|()| tcp.set_nodelay(true))
        .map_err(|_| Failure::Unreachable)?;
    match tungstenite::client_tls(request, tcp) {
        Ok((socket, _)) => Ok(socket),
        Err(HandshakeError::Failure(tungstenite::Error::Http(response)))
            if matches!(response.status().as_u16(), 401 | 403) =>
        {
            Err(Failure::Refused)
        }
        Err(_) => Err(Failure::Unreachable),
    }
}

fn tcp_of(socket: &RelaySocket) -> &TcpStream {
    match socket.get_ref() {
        MaybeTlsStream::Rustls(tls) => tls.get_ref(),
        MaybeTlsStream::Plain(tcp) => tcp,
        _ => unreachable!("helm builds tungstenite with rustls only"),
    }
}

/// The socket and the phone streams it carries.
struct Mux {
    socket: RelaySocket,
    streams: HashMap<u32, Sender<Vec<u8>>>,
    outgoing: Sender<Outgoing>,
    queued: Receiver<Outgoing>,
}

impl Mux {
    fn new(socket: RelaySocket) -> Self {
        let (outgoing, queued) = crossbeam_channel::unbounded();
        Self {
            socket,
            streams: HashMap::new(),
            outgoing,
            queued,
        }
    }

    /// Until the socket fails, falls silent or access stops. Dropping the streams'
    /// senders ends their threads.
    fn pump(mut self, shared: &Arc<Shared>) -> io::Result<()> {
        let _awake = KeepAwake::begin();
        tcp_of(&self.socket).set_read_timeout(Some(PUMP_WAIT))?;
        self.send_control(&FromMac::Hello {
            version: env!("CARGO_PKG_VERSION").to_owned(),
        })?;
        let mut pinged = Instant::now();
        let mut heard = Instant::now();
        while !shared.is_stopped() {
            self.send_queued()?;
            if self.read(shared)? {
                heard = Instant::now();
            }
            if heard.elapsed() >= SILENT_FOR {
                return Ok(());
            }
            if pinged.elapsed() >= PING_EVERY {
                pinged = Instant::now();
                self.socket
                    .send(Message::Ping(Default::default()))
                    .map_err(io::Error::other)?;
            }
        }
        let _ = self.socket.close(None);
        let _ = self.socket.flush();
        Ok(())
    }

    fn send_queued(&mut self) -> io::Result<()> {
        while let Ok(outgoing) = self.queued.try_recv() {
            match outgoing {
                Outgoing::Frame { stream, payload } => {
                    let frame = Message::binary(stream_frame(stream, &payload));
                    self.socket.send(frame).map_err(io::Error::other)?;
                }
                Outgoing::Close { stream } => {
                    if self.streams.remove(&stream).is_some() {
                        self.send_control(&FromMac::Close { stream })?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether the relay was heard.
    fn read(&mut self, shared: &Arc<Shared>) -> io::Result<bool> {
        match self.socket.read() {
            Ok(Message::Binary(frame)) => {
                if let Some((stream, payload)) = split_stream_frame(&frame) {
                    self.forward(stream, payload.to_vec());
                }
            }
            Ok(Message::Text(text)) => match serde_json::from_str(text.as_str()) {
                Ok(ToMac::Open { stream }) => self.open(stream, shared),
                Ok(ToMac::Close { stream }) => {
                    self.streams.remove(&stream);
                }
                Err(_) => {}
            },
            Ok(Message::Close(_)) => return Err(ErrorKind::ConnectionAborted.into()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(err))
                if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                return Ok(false)
            }
            Err(err) => return Err(io::Error::other(err)),
        }
        Ok(true)
    }

    fn open(&mut self, stream: u32, shared: &Arc<Shared>) {
        let (sender, incoming) = crossbeam_channel::unbounded();
        let outgoing = self.outgoing.clone();
        let shared = Arc::clone(shared);
        let spawned = std::thread::Builder::new()
            .name("phone-relay-stream".into())
            .spawn(move || stream::serve(stream, &incoming, &outgoing, &shared));
        if spawned.is_ok() {
            self.streams.insert(stream, sender);
        }
    }

    fn forward(&mut self, stream: u32, payload: Vec<u8>) {
        let delivered = self
            .streams
            .get(&stream)
            .is_some_and(|sender| sender.send(payload).is_ok());
        if !delivered {
            self.streams.remove(&stream);
        }
    }

    fn send_control(&mut self, control: &FromMac) -> io::Result<()> {
        let json = serde_json::to_string(control).expect("control frames serialize");
        self.socket
            .send(Message::text(json))
            .map_err(io::Error::other)
    }
}

/// `base` ± 25 %: Macs restarted with the relay don't all dial at once.
fn jittered(base: Duration) -> Duration {
    let spread = u32::from_be_bytes(crate::remote::access::random_bytes()) as f64 / u32::MAX as f64;
    base.mul_f64(0.75 + spread / 2.0)
}

fn sleep_unless_stopped(shared: &Shared, wait: Duration) {
    let until = Instant::now() + wait;
    while !shared.is_stopped() && Instant::now() < until {
        std::thread::sleep(STEP.min(until.saturating_duration_since(Instant::now())));
    }
}
