//! The files of an agent's worktree, as the phone opens them (specs/remote.md
//! §7.3), over HTTP or the relay (specs/relay.md §7); resolving and listing them
//! is [`crate::files`]'s.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::files::{list_newest, resolve, Listing};
use crate::remote::registry::Registry;

/// Read from a file of unknown extension to tell text from binary.
const SNIFFED_BYTES: u64 = 8 * 1024;

const TEXT: &str = "text/plain; charset=utf-8";
const BINARY: &str = "application/octet-stream";
const HTML: &str = "text/html; charset=utf-8";
const SVG: &str = "image/svg+xml";

/// What `relative` names inside the worktree of the agent in pane `pane`.
pub fn worktree_path(registry: &Registry, pane: u64, relative: &str) -> Option<PathBuf> {
    resolve(&registry.agent_worktree(pane)?, relative)
}

/// The folder's listing, newest first; `None` outside the agent's worktree.
pub fn listing(registry: &Registry, pane: u64, relative: &str) -> Option<Listing> {
    list_newest(&worktree_path(registry, pane, relative)?).ok()
}

/// Where a file the phone asks for lives: a worktree path, or a `grant` a tap gave
/// for a file elsewhere (§7.6).
pub enum FileAsked<'a> {
    Path(&'a str),
    Grant(&'a str),
}

/// The file the phone asks for, opened; `None` when out of reach.
pub fn open_asked(registry: &Registry, pane: u64, asked: FileAsked) -> Option<OpenedFile> {
    let path = match asked {
        FileAsked::Path(relative) => worktree_path(registry, pane, relative)?,
        FileAsked::Grant(token) => registry.granted(pane, token)?,
    };
    OpenedFile::open(&path)
}

/// A regular file ready to be sent, read from its start.
pub struct OpenedFile {
    pub file: File,
    pub len: u64,
    pub content_type: &'static str,
}

impl OpenedFile {
    /// `None` for a directory or a file that cannot be read.
    pub fn open(path: &Path) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        let metadata = file.metadata().ok()?;
        if !metadata.is_file() {
            return None;
        }
        let content_type = match native_type(path) {
            Some(native) => native,
            None => sniffed_type(&mut file).ok()?,
        };
        Some(Self {
            file,
            len: metadata.len(),
            content_type,
        })
    }

    /// Opened as a page, it would run its scripts in the phone page's origin.
    pub fn runs_scripts(&self) -> bool {
        matches!(self.content_type, HTML | SVG)
    }
}

/// What a browser shows by itself, from the extension.
fn native_type(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "heic" => "image/heic",
        "svg" => SVG,
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "pdf" => "application/pdf",
        "html" | "htm" => HTML,
        _ => return None,
    })
}

/// Text when the file's first bytes are UTF-8 without a NUL; leaves the file at its start.
fn sniffed_type(file: &mut File) -> io::Result<&'static str> {
    let mut head = Vec::new();
    file.by_ref().take(SNIFFED_BYTES).read_to_end(&mut head)?;
    file.seek(SeekFrom::Start(0))?;
    let is_utf8 = match std::str::from_utf8(&head) {
        Ok(_) => true,
        // A character cut by the sniffed length, not an invalid byte.
        Err(err) => err.error_len().is_none(),
    };
    Ok(if is_utf8 && !head.contains(&0) {
        TEXT
    } else {
        BINARY
    })
}
