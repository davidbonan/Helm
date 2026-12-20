//! Files the phone sends to an agent (specs/remote.md §7.5): written new, under a
//! name helm picks, in one folder outside every worktree, then pasted into the
//! agent's prompt — whether they came over HTTP or the relay (specs/relay.md §7).
//! Screenshots dropped on the Mac land there too (specs/terminal.md §7).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::conversation::render::is_image;
use crate::remote::registry::Registry;
use crate::terminal::file_drop::drop_text;

pub const MAX_UPLOAD_BYTES: u64 = 50 * 1024 * 1024;

const KEPT_FOR: Duration = Duration::from_secs(7 * 24 * 3600);

/// Past it the phone's name keeps its tail, extension included.
const MAX_NAME_CHARS: usize = 100;

const UNNAMED: &str = "file";

/// Where macOS puts a screenshot dragged from its floating thumbnail.
const DRAGGED_CAPTURES: &str = "TemporaryItems";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadsFolder {
    dir: PathBuf,
}

impl UploadsFolder {
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// In helm's cache dir, the temporary dir without a home.
    pub fn in_cache() -> Self {
        let cache = crate::persistence::cache_dir().unwrap_or_else(std::env::temp_dir);
        Self::at(cache.join("uploads"))
    }

    /// `len` bytes of `body` in a new file named after `phone_name`, sent `at`; a
    /// body that ends early leaves no file behind.
    pub fn write_new(
        &self,
        phone_name: &str,
        at: SystemTime,
        body: &mut impl Read,
        len: u64,
    ) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        let (path, mut file) =
            self.create_new(&format!("{}-{}", local_stamp(at), safe_name(phone_name)))?;
        let written = io::copy(&mut body.take(len), &mut file);
        if written.as_ref().is_ok_and(|&written| written == len) {
            return Ok(path);
        }
        let _ = fs::remove_file(&path);
        written.and(Err(io::ErrorKind::UnexpectedEof.into()))
    }

    /// A path the agent can read for a file dropped `at`: macOS opens a dragged
    /// screenshot to helm alone, not to its child processes, so helm copies it.
    pub fn copy_if_private(&self, dropped: PathBuf, at: SystemTime) -> PathBuf {
        if !dropped.iter().any(|part| part == DRAGGED_CAPTURES) {
            return dropped;
        }
        self.purge(at);
        self.copy_new(&dropped, at).unwrap_or(dropped)
    }

    fn copy_new(&self, source: &Path, at: SystemTime) -> io::Result<PathBuf> {
        let mut file = File::open(source)?;
        let len = file.metadata()?.len();
        let name = source.file_name().unwrap_or_default().to_string_lossy();
        self.write_new(&name, at, &mut file, len)
    }

    /// `name`, else `name` suffixed `-2`, `-3`… before its extension.
    fn create_new(&self, name: &str) -> io::Result<(PathBuf, File)> {
        let name = Path::new(name);
        let stem = name.file_stem().unwrap_or_default().to_string_lossy();
        let extension = name
            .extension()
            .map_or(String::new(), |ext| format!(".{}", ext.to_string_lossy()));
        for suffix in 1.. {
            let candidate = match suffix {
                1 => self.dir.join(name),
                n => self.dir.join(format!("{stem}-{n}{extension}")),
            };
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(file) => return Ok((candidate, file)),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            }
        }
        unreachable!("an unbounded range ends only by returning")
    }

    /// Deletes the files sent more than 7 days before `now`.
    pub fn purge(&self, now: SystemTime) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        let Some(oldest_kept) = now.checked_sub(KEPT_FOR) else {
            return;
        };
        for entry in entries.flatten() {
            let stale = entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .is_ok_and(|modified| modified < oldest_kept);
            if stale {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// Why a file the phone sent went nowhere: the status the LAN route answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadRefused {
    /// No writable agent pane by that id.
    NoAgent,
    TooLarge,
    /// The body ended short or could not be stored.
    Unreadable,
    /// The pane would not take the paste.
    NotPasted,
}

impl UploadRefused {
    pub fn status(self) -> &'static str {
        match self {
            Self::NoAgent => "404 Not Found",
            Self::TooLarge => "413 Content Too Large",
            Self::Unreadable => "400 Bad Request",
            Self::NotPasted => "500 Internal Server Error",
        }
    }

    pub fn code(self) -> u16 {
        match self {
            Self::NoAgent => 404,
            Self::TooLarge => 413,
            Self::Unreadable => 400,
            Self::NotPasted => 500,
        }
    }
}

/// `len` bytes of `body` stored under the phone's name, their path pasted into the
/// prompt of the agent in pane `pane`, as a Finder drop would (§7.5); the stored name.
pub fn hand_to_agent(
    registry: &Registry,
    folder: &UploadsFolder,
    pane: u64,
    phone_name: &str,
    body: &mut impl Read,
    len: u64,
) -> Result<String, UploadRefused> {
    let pane = Some(pane)
        .filter(|&id| registry.is_writable(id))
        .and_then(|id| registry.pane(id))
        .ok_or(UploadRefused::NoAgent)?;
    if len > MAX_UPLOAD_BYTES {
        return Err(UploadRefused::TooLarge);
    }
    let path = folder
        .write_new(phone_name, SystemTime::now(), body, len)
        .map_err(|_| UploadRefused::Unreadable)?;
    pane.handle
        .paste(&drop_text([path.as_path()]))
        .map_err(|_| UploadRefused::NotPasted)?;
    if let Some(conversations) = registry.conversations().filter(|_| is_image(&path)) {
        conversations.record_pasted_image(pane.uid.get(), path.clone());
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Ok(name.into_owned())
}

/// The basename the phone gave, every char but an ASCII letter, a digit, `.`, `-`
/// and `_` turned to `-`.
fn safe_name(phone_name: &str) -> String {
    let base = phone_name.rsplit(['/', '\\']).next().unwrap_or_default();
    let safe: String = base
        .chars()
        .map(|c| match c {
            c if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') => c,
            _ => '-',
        })
        .collect();
    if safe.chars().all(|c| c == '.') {
        return UNNAMED.to_owned();
    }
    let skipped = safe.chars().count().saturating_sub(MAX_NAME_CHARS);
    safe.chars().skip(skipped).collect()
}

/// `yyyymmdd-hhmmss` in the Mac's time zone.
fn local_stamp(at: SystemTime) -> String {
    let secs = at
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs()) as libc::time_t;
    // SAFETY: `localtime_r` only writes the `tm` it is given.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&secs, &mut tm);
        tm
    };
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `yyyymmdd-hhmmss-`
    const STAMP_LEN: usize = 16;

    fn sent(folder: &UploadsFolder, phone_name: &str) -> String {
        let at = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let path = folder
            .write_new(phone_name, at, &mut &b"bytes"[..], 5)
            .unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        name[STAMP_LEN..].to_owned()
    }

    #[test]
    fn a_sent_file_keeps_a_safe_form_of_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let folder = UploadsFolder::at(dir.path().join("uploads"));

        assert_eq!(sent(&folder, "IMG_0001.JPG"), "IMG_0001.JPG");
        assert_eq!(
            sent(&folder, "../Capture d'écran (2).png"),
            "Capture-d--cran--2-.png"
        );
        assert_eq!(sent(&folder, ".."), "file");
        assert_eq!(sent(&folder, ""), "file-2");
        let long = format!("{}.pdf", "a".repeat(200));
        assert_eq!(sent(&folder, &long).len(), MAX_NAME_CHARS);
    }

    #[test]
    fn a_taken_name_is_suffixed_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let folder = UploadsFolder::at(dir.path().to_path_buf());

        let first = sent(&folder, "shot.png");
        let second = sent(&folder, "shot.png");
        let third = sent(&folder, "shot.png");

        assert_eq!(
            [first, second, third],
            ["shot.png", "shot-2.png", "shot-3.png"]
        );
    }

    #[test]
    fn a_body_that_ends_early_leaves_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let folder = UploadsFolder::at(dir.path().to_path_buf());

        let cut = folder.write_new("shot.png", SystemTime::now(), &mut &b"abc"[..], 10);

        assert!(cut.is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_dragged_screenshot_is_copied_where_the_agent_can_read_it() {
        let dir = tempfile::tempdir().unwrap();
        let folder = UploadsFolder::at(dir.path().join("uploads"));
        let captures = dir.path().join("TemporaryItems/NSIRD_screencaptureui_x");
        fs::create_dir_all(&captures).unwrap();
        let capture = captures.join("shot.png");
        fs::write(&capture, b"pixels").unwrap();

        let copy = folder.copy_if_private(capture, SystemTime::now());

        assert!(copy.starts_with(dir.path().join("uploads")));
        assert_eq!(fs::read(copy).unwrap(), b"pixels");
    }

    #[test]
    fn any_other_dropped_file_keeps_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let folder = UploadsFolder::at(dir.path().join("uploads"));
        let photo = dir.path().join("photo.png");
        fs::write(&photo, b"pixels").unwrap();

        assert_eq!(
            folder.copy_if_private(photo.clone(), SystemTime::now()),
            photo
        );
    }

    #[test]
    fn an_unreadable_screenshot_keeps_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let folder = UploadsFolder::at(dir.path().join("uploads"));
        let gone = dir.path().join("TemporaryItems/gone.png");

        assert_eq!(
            folder.copy_if_private(gone.clone(), SystemTime::now()),
            gone
        );
    }

    #[test]
    fn the_purge_keeps_a_week_of_files() {
        let dir = tempfile::tempdir().unwrap();
        let folder = UploadsFolder::at(dir.path().to_path_buf());
        let now = SystemTime::now();
        for (name, days) in [("old.png", 8), ("recent.png", 6)] {
            let path = dir.path().join(name);
            File::create(&path)
                .unwrap()
                .set_modified(now - Duration::from_secs(days * 24 * 3600))
                .unwrap();
        }

        folder.purge(now);

        let left: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, ["recent.png"]);
    }
}
