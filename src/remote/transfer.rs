//! Files moving through the relay channel (specs/relay.md §7), where the LAN has
//! HTTP routes: a file sent to the phone in chunks under its acknowledgements, a
//! file the phone sends gathered from its chunks.

use std::io::Read;

use crate::remote::files::OpenedFile;
use crate::remote::uploads::MAX_UPLOAD_BYTES;

/// The largest file the phone opens through the relay: it loads whole.
pub const MAX_FILE_BYTES: u64 = 200 * 1024 * 1024;

/// File bytes per binary chunk, its request id put before them.
pub const CHUNK_BYTES: usize = 60 * 1024;

/// Bytes sent to the phone it has not acknowledged yet, at most.
pub const MAX_UNACKED: u64 = 4 * 1024 * 1024;

/// A binary chunk: `req (4 bytes BE) ‖ bytes`.
pub fn chunk_frame(req: u32, bytes: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(4 + bytes.len());
    frame.extend_from_slice(&req.to_be_bytes());
    frame.extend_from_slice(bytes);
    frame
}

/// The request id and the bytes of a binary chunk.
pub fn split_chunk(frame: &[u8]) -> Option<(u32, &[u8])> {
    let (req, bytes) = frame.split_first_chunk::<4>()?;
    Some((u32::from_be_bytes(*req), bytes))
}

/// What a download has to send next.
#[derive(Debug, PartialEq, Eq)]
pub enum Outgoing {
    Chunk(Vec<u8>),
    End { req: u32 },
    Failed { req: u32 },
}

struct Download {
    req: u32,
    body: Box<dyn Read + Send>,
    size: u64,
    sent: u64,
    acked: u64,
}

impl Download {
    fn may_send(&self) -> bool {
        self.sent < self.size && self.sent - self.acked < MAX_UNACKED
    }
}

/// The files on their way to the phone.
#[derive(Default)]
pub struct Downloads(Vec<Download>);

impl Downloads {
    /// `Err` with the status refusing it: past [`MAX_FILE_BYTES`].
    pub fn start(&mut self, req: u32, opened: OpenedFile) -> Result<(), u16> {
        self.start_reading(req, Box::new(opened.file), opened.len)
    }

    fn start_reading(
        &mut self,
        req: u32,
        body: Box<dyn Read + Send>,
        size: u64,
    ) -> Result<(), u16> {
        if size > MAX_FILE_BYTES {
            return Err(413);
        }
        self.cancel(req);
        self.0.push(Download {
            req,
            body,
            size,
            sent: 0,
            acked: 0,
        });
        Ok(())
    }

    pub fn ack(&mut self, req: u32, received: u64) {
        if let Some(download) = self.0.iter_mut().find(|d| d.req == req) {
            download.acked = received.clamp(download.acked, download.sent);
        }
    }

    pub fn cancel(&mut self, req: u32) {
        self.0.retain(|download| download.req != req);
    }

    /// The next chunk the window allows, the end of a file wholly sent, or nothing
    /// until an acknowledgement comes.
    pub fn next_to_send(&mut self) -> Option<Outgoing> {
        if let Some(index) = self.0.iter().position(|d| d.size == d.sent) {
            let req = self.0.remove(index).req;
            return Some(Outgoing::End { req });
        }
        let index = self.0.iter().position(Download::may_send)?;
        let download = &mut self.0[index];
        let want = (download.size - download.sent).min(CHUNK_BYTES as u64) as usize;
        let mut bytes = vec![0; want];
        match download.body.read_exact(&mut bytes) {
            Ok(()) => {
                download.sent += want as u64;
                Some(Outgoing::Chunk(chunk_frame(download.req, &bytes)))
            }
            Err(_) => {
                let req = self.0.remove(index).req;
                Some(Outgoing::Failed { req })
            }
        }
    }

    pub fn is_sending(&self) -> bool {
        self.0.iter().any(|d| d.may_send() || d.size == d.sent)
    }
}

/// A file the phone sends, gathered until its `upload_end`.
pub struct Upload {
    pub req: u32,
    pub pane: u64,
    pub name: String,
    pub size: u64,
    pub body: Vec<u8>,
}

/// The files on their way from the phone.
#[derive(Default)]
pub struct Uploads(Vec<Upload>);

impl Uploads {
    /// `Err` with the status refusing it: past the uploads cap.
    pub fn start(&mut self, req: u32, pane: u64, name: String, size: u64) -> Result<(), u16> {
        if size > MAX_UPLOAD_BYTES {
            return Err(413);
        }
        self.cancel(req);
        self.0.push(Upload {
            req,
            pane,
            name,
            size,
            body: Vec::new(),
        });
        Ok(())
    }

    /// A chunk added to its upload; `Err((req, status))` drops an upload that
    /// outgrows its announced size.
    pub fn receive(&mut self, frame: &[u8]) -> Result<(), (u32, u16)> {
        let Some((req, bytes)) = split_chunk(frame) else {
            return Ok(());
        };
        let Some(index) = self.0.iter().position(|u| u.req == req) else {
            return Ok(());
        };
        let upload = &mut self.0[index];
        if upload.body.len() as u64 + bytes.len() as u64 > upload.size {
            self.0.remove(index);
            return Err((req, 413));
        }
        upload.body.extend_from_slice(bytes);
        Ok(())
    }

    /// The upload, once every announced byte came; `Err(400)` when some are missing.
    pub fn finish(&mut self, req: u32) -> Option<Result<Upload, u16>> {
        let index = self.0.iter().position(|u| u.req == req)?;
        let upload = self.0.remove(index);
        Some(match upload.body.len() as u64 == upload.size {
            true => Ok(upload),
            false => Err(400),
        })
    }

    pub fn cancel(&mut self, req: u32) {
        self.0.retain(|upload| upload.req != req);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn downloads_of(req: u32, size: usize) -> Downloads {
        let mut downloads = Downloads::default();
        let body = std::io::Cursor::new(vec![7u8; size]);
        downloads
            .start_reading(req, Box::new(body), size as u64)
            .unwrap();
        downloads
    }

    fn drain(downloads: &mut Downloads) -> Vec<Outgoing> {
        std::iter::from_fn(|| downloads.next_to_send()).collect()
    }

    #[test]
    fn a_file_goes_in_chunks_then_its_end() {
        let mut downloads = downloads_of(3, CHUNK_BYTES + 10);
        let sent = drain(&mut downloads);
        assert_eq!(sent.len(), 3);
        let Outgoing::Chunk(first) = &sent[0] else {
            panic!("a chunk first");
        };
        assert_eq!(
            split_chunk(first).map(|(req, b)| (req, b.len())),
            Some((3, CHUNK_BYTES))
        );
        assert_eq!(sent[2], Outgoing::End { req: 3 });
        assert!(!downloads.is_sending());
    }

    #[test]
    fn sending_waits_for_acks_past_the_window() {
        let size = 2 * MAX_UNACKED as usize;
        let mut downloads = downloads_of(1, size);
        let first_window: u64 = drain(&mut downloads)
            .iter()
            .map(|out| match out {
                Outgoing::Chunk(frame) => frame.len() as u64 - 4,
                _ => 0,
            })
            .sum();
        assert!((MAX_UNACKED..MAX_UNACKED + CHUNK_BYTES as u64).contains(&first_window));
        assert!(!downloads.is_sending());

        downloads.ack(1, first_window);
        assert!(matches!(downloads.next_to_send(), Some(Outgoing::Chunk(_))));
    }

    #[test]
    fn an_ack_never_counts_bytes_not_sent() {
        let mut downloads = downloads_of(1, 2 * MAX_UNACKED as usize);
        downloads.ack(1, u64::MAX);
        let sent = drain(&mut downloads).len() as u64;
        assert!(sent * CHUNK_BYTES as u64 <= MAX_UNACKED + CHUNK_BYTES as u64);
    }

    #[test]
    fn a_cancelled_file_sends_nothing_more() {
        let mut downloads = downloads_of(1, 3 * CHUNK_BYTES);
        downloads.next_to_send();
        downloads.cancel(1);
        assert_eq!(downloads.next_to_send(), None);
    }

    #[test]
    fn a_file_past_the_cap_is_refused() {
        let mut downloads = Downloads::default();
        let body = Box::new(std::io::empty());
        assert_eq!(
            downloads.start_reading(1, body, MAX_FILE_BYTES + 1),
            Err(413)
        );
    }

    #[test]
    fn an_upload_is_whole_once_every_announced_byte_came() {
        let mut uploads = Uploads::default();
        uploads.start(5, 9, "a.png".into(), 6).unwrap();
        uploads.receive(&chunk_frame(5, b"abc")).unwrap();
        uploads.receive(&chunk_frame(5, b"def")).unwrap();
        let upload = uploads.finish(5).unwrap().unwrap();
        assert_eq!((upload.pane, upload.body.as_slice()), (9, &b"abcdef"[..]));
    }

    #[test]
    fn an_upload_short_of_its_size_is_refused() {
        let mut uploads = Uploads::default();
        uploads.start(5, 9, "a.png".into(), 6).unwrap();
        uploads.receive(&chunk_frame(5, b"abc")).unwrap();
        assert!(matches!(uploads.finish(5), Some(Err(400))));
    }

    #[test]
    fn an_upload_outgrowing_its_size_or_the_cap_is_refused() {
        let mut uploads = Uploads::default();
        assert_eq!(
            uploads.start(1, 9, "big".into(), MAX_UPLOAD_BYTES + 1),
            Err(413)
        );
        uploads.start(5, 9, "a".into(), 2).unwrap();
        assert_eq!(uploads.receive(&chunk_frame(5, b"abc")), Err((5, 413)));
        assert!(uploads.finish(5).is_none());
    }
}
