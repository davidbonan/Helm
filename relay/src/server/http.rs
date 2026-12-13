//! The relay's HTTP side: one request per connection, its head read up to its
//! end and no further — WebSocket frames follow on the same stream.

use std::io::{self, Read, Write};

const MAX_HEAD_BYTES: usize = 8 * 1024;
const MAX_HEADERS: usize = 32;

/// What the phone page may load and reach: its own origin only.
pub const CONTENT_SECURITY_POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob: data:; media-src blob:; connect-src 'self'; frame-src 'self' blob:; base-uri 'self'";

/// `/r/*`: a page that names the version to load, asked again at each visit.
pub const NO_CACHE: &str = "no-cache";

/// `/_v/*`: a version's files never change.
pub const IMMUTABLE: &str = "public, max-age=31536000, immutable";

const NO_STORE: &str = "no-store";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestHead {
    pub method: String,
    pub path: String,
    headers: Vec<(String, String)>,
}

impl RequestHead {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn is_websocket_upgrade(&self) -> bool {
        self.header("sec-websocket-key").is_some()
            && self
                .header("upgrade")
                .is_some_and(|value| value.eq_ignore_ascii_case("websocket"))
    }
}

/// `None` for a closed, oversized or malformed request.
pub fn read_head(stream: &mut impl Read) -> io::Result<Option<RequestHead>> {
    let mut raw = Vec::new();
    let mut byte = [0u8; 1];
    while !raw.ends_with(b"\r\n\r\n") {
        if raw.len() >= MAX_HEAD_BYTES || stream.read(&mut byte)? == 0 {
            return Ok(None);
        }
        raw.push(byte[0]);
    }
    Ok(parse_head(&raw))
}

fn parse_head(raw: &[u8]) -> Option<RequestHead> {
    let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
    let mut request = httparse::Request::new(&mut headers);
    if !request.parse(raw).ok()?.is_complete() {
        return None;
    }
    let target = request.path?;
    let path = target.split_once('?').map_or(target, |(path, _)| path);
    Some(RequestHead {
        method: request.method?.to_owned(),
        path: path.to_owned(),
        headers: request
            .headers
            .iter()
            .map(|h| {
                (
                    h.name.to_owned(),
                    String::from_utf8_lossy(h.value).into_owned(),
                )
            })
            .collect(),
    })
}

pub struct Response {
    status: &'static str,
    content_type: &'static str,
    cache_control: &'static str,
    body: Vec<u8>,
}

impl Response {
    /// Not to be stored: every answer but the pages.
    pub fn new(status: &'static str, content_type: &'static str, body: Vec<u8>) -> Self {
        Self {
            status,
            content_type,
            cache_control: NO_STORE,
            body,
        }
    }

    /// An empty answer of that status.
    pub fn status(status: &'static str) -> Self {
        Self::new(status, "text/plain", Vec::new())
    }

    pub fn cached(mut self, cache_control: &'static str) -> Self {
        self.cache_control = cache_control;
        self
    }

    /// Every response carries the page's security headers: one place, none forgotten.
    pub fn write_to(&self, stream: &mut impl Write) -> io::Result<()> {
        let head = format!(
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: {}\r\nContent-Security-Policy: {CONTENT_SECURITY_POLICY}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
            self.status,
            self.content_type,
            self.body.len(),
            self.cache_control,
        );
        stream.write_all(head.as_bytes())?;
        stream.write_all(&self.body)?;
        stream.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_is_read_up_to_its_end_and_no_further() {
        let mut stream: &[u8] =
            b"GET /mac/ab?x=1 HTTP/1.1\r\nHost: h\r\nAuthorization: Bearer 00\r\n\r\nFRAME";

        let head = read_head(&mut stream).unwrap().unwrap();

        assert_eq!(
            (head.method.as_str(), head.path.as_str()),
            ("GET", "/mac/ab")
        );
        assert_eq!(head.header("authorization"), Some("Bearer 00"));
        assert_eq!(stream, b"FRAME");
    }
}
