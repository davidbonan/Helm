//! How a phone session talks to its phone (specs/relay.md §8.1): the LAN's
//! WebSocket or a relay stream, behind one seam.

use std::io::{self, ErrorKind};
use std::net::TcpStream;
use std::time::Duration;

use tungstenite::{Message, WebSocket};

pub enum Received {
    Text(String),
    Binary(Vec<u8>),
    /// The transport heard from the phone (a pong), nothing to answer.
    Alive,
    Nothing,
}

pub trait PhoneLink {
    /// What the phone sent within `wait`; `Err` once the link is gone.
    fn receive(&mut self, wait: Duration) -> io::Result<Received>;
    fn send_text(&mut self, text: String) -> io::Result<()>;
    fn send_binary(&mut self, bytes: Vec<u8>) -> io::Result<()>;
    /// A transport-level ping, where the transport has one.
    fn keep_alive(&mut self) -> io::Result<()>;
    fn close(&mut self);
}

/// The LAN's WebSocket (specs/remote.md §6).
pub struct WebSocketLink {
    ws: WebSocket<TcpStream>,
    read_timeout: Option<Duration>,
}

impl WebSocketLink {
    pub fn new(ws: WebSocket<TcpStream>) -> Self {
        Self {
            ws,
            read_timeout: None,
        }
    }
}

impl PhoneLink for WebSocketLink {
    fn receive(&mut self, wait: Duration) -> io::Result<Received> {
        if self.read_timeout != Some(wait) {
            self.ws.get_ref().set_read_timeout(Some(wait))?;
            self.read_timeout = Some(wait);
        }
        match self.ws.read() {
            Ok(Message::Text(text)) => Ok(Received::Text(text.as_str().to_owned())),
            Ok(Message::Binary(bytes)) => Ok(Received::Binary(bytes.to_vec())),
            Ok(Message::Close(_)) => Err(ErrorKind::ConnectionAborted.into()),
            Ok(_) => Ok(Received::Alive),
            Err(tungstenite::Error::Io(err))
                if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                Ok(Received::Nothing)
            }
            Err(err) => Err(io::Error::other(err)),
        }
    }

    fn send_text(&mut self, text: String) -> io::Result<()> {
        self.ws.send(Message::text(text)).map_err(io::Error::other)
    }

    fn send_binary(&mut self, bytes: Vec<u8>) -> io::Result<()> {
        self.ws
            .send(Message::binary(bytes))
            .map_err(io::Error::other)
    }

    fn keep_alive(&mut self) -> io::Result<()> {
        self.ws
            .send(Message::Ping(Default::default()))
            .map_err(io::Error::other)
    }

    fn close(&mut self) {
        let _ = self.ws.close(None);
        let _ = self.ws.flush();
    }
}
