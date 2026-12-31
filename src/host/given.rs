//! Files the user gives a hosted agent by their path, a drop or an image as a rule
//! (specs/hosts.md §8): there before the path is typed.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use super::ignored::{measure_up_to, LARGE_BYTES};
use super::{copy, Host};
use crate::remote::uploads::UploadsFolder;
use crate::terminal::file_drop::escaped_path;

const PASTE_START: &[u8] = b"\x1b[200~";
const PASTE_END: &[u8] = b"\x1b[201~";
/// Ctrl+V: Claude Code takes the image the clipboard of its own machine holds.
const IMAGE_KEY: &[u8] = b"\x16";
const CLIPBOARD_IMAGE: &str = "the clipboard as «class PNGf»";
const LIBRARY: &str = "Library";
/// Secrets that stay on this Mac.
const KEPT_HERE: [&str; 2] = [".ssh", "Library/Keychains"];
/// Folders of this Mac alone: a file of theirs has no such place there.
const PASSING: [&str; 5] = [
    "/tmp",
    "/private/tmp",
    "/var/folders",
    "/private/var/folders",
    "/Volumes",
];
/// Around a path in a sentence.
const PUNCTUATION: &str = "\"'`()[]<>,;:!?@";

/// What the user types to the agent, on its way there.
pub struct Given {
    host: Host,
    /// The folder the agent works in.
    cwd: PathBuf,
    uploads: UploadsFolder,
    /// A paste whose end has not come yet.
    open: Vec<u8>,
}

impl Given {
    pub fn to(host: Host) -> Self {
        Self {
            host,
            cwd: std::env::current_dir().unwrap_or_default(),
            uploads: UploadsFolder::in_cache(),
            open: Vec::new(),
        }
    }

    /// What to type for `keys`, the files they give being there.
    pub fn typed(&mut self, keys: &[u8]) -> Vec<u8> {
        if self.open.is_empty() && keys == IMAGE_KEY {
            return self.clipboard_image().unwrap_or_else(|| keys.to_vec());
        }
        self.open.extend(keys);
        let mut typed = Vec::new();
        while let Some(start) = position(&self.open, PASTE_START) {
            typed.extend(self.open.drain(..start));
            let Some(end) = position(&self.open, PASTE_END) else {
                return typed;
            };
            let paste: Vec<u8> = self.open.drain(..end + PASTE_END.len()).collect();
            match std::str::from_utf8(&paste[PASTE_START.len()..end]) {
                Ok(text) => typed.extend(pasted(&self.bring(text))),
                Err(_) => typed.extend(paste),
            }
        }
        typed.append(&mut self.open);
        typed
    }

    /// `text`, once the files it names are there; those of a folder this Mac alone has
    /// are named anew.
    fn bring(&self, text: &str) -> String {
        let named = self.named_in(text);
        let mut brought = text.to_owned();
        let mut files = Vec::new();
        for (written, path) in named {
            let is_passing = !path.starts_with(&self.host.home);
            if !is_passing {
                files.push(path);
            } else if let Ok(kept) = self.uploads.copy(&path, SystemTime::now()) {
                brought = brought.replace(written, &escaped_path(&kept));
                files.push(kept);
            }
        }
        self.send(&files);
        brought
    }

    /// Each path as `text` writes it, and as it is. A folder goes only when the text is
    /// nothing but paths.
    fn named_in<'a>(&self, text: &'a str) -> Vec<(&'a str, PathBuf)> {
        let whole = Path::new(text.trim());
        if whole.is_absolute() && whole.exists() {
            let given = self.is_to_give(whole, true);
            return given
                .then(|| (text.trim(), whole.to_owned()))
                .into_iter()
                .collect();
        }
        let named: Vec<_> = words(text).map(|word| (word, self.path_of(word))).collect();
        let is_alone = named.iter().all(|(_, path)| path.is_some());
        let named = named
            .into_iter()
            .filter_map(|(word, path)| Some((word, path?)));
        named
            .filter(|(_, path)| self.is_to_give(path, is_alone))
            .collect()
    }

    fn path_of(&self, word: &str) -> Option<PathBuf> {
        let path = unescaped(word);
        let path = match path.strip_prefix("~/") {
            Some(relative) => self.host.home.join(relative),
            None => PathBuf::from(path),
        };
        (path.is_absolute() && path.exists()).then_some(path)
    }

    fn is_to_give(&self, path: &Path, is_alone: bool) -> bool {
        let is_kept_here = |kept: &&str| path.starts_with(self.host.home.join(kept));
        let is_folder = path.is_dir();
        let is_known = path.starts_with(&self.host.home);
        let is_passing = PASSING.iter().any(|folder| path.starts_with(folder)) && !is_folder;
        if KEPT_HERE.iter().any(is_kept_here) || !(is_known || is_passing) {
            return false;
        }
        if is_folder && (!is_alone || self.cwd.starts_with(path)) {
            return false;
        }
        let (bytes, is_cut_short) = measure_up_to(LARGE_BYTES, path);
        !is_cut_short && bytes <= LARGE_BYTES
    }

    /// The home's `Library` is a link there, which a copy from above would replace.
    fn send(&self, files: &[PathBuf]) {
        let library = self.host.home.join(LIBRARY);
        let (in_library, elsewhere): (Vec<&PathBuf>, Vec<&PathBuf>) =
            files.iter().partition(|file| file.starts_with(&library));
        for (root, files) in [(&library, in_library), (&self.host.home, elsewhere)] {
            let files = files.iter().filter_map(|file| file.strip_prefix(root).ok());
            let files: Vec<PathBuf> = files.map(Path::to_owned).collect();
            // Typed all the same: the agent says what it cannot find.
            let _ = copy::give(&self.host, root, &files);
        }
    }

    /// The path of this Mac's clipboard image, pasted.
    fn clipboard_image(&self) -> Option<Vec<u8>> {
        let told = Command::new("osascript")
            .args(["-e", CLIPBOARD_IMAGE])
            .output();
        let image = png_in(&String::from_utf8(told.ok()?.stdout).ok()?)?;
        let (now, len) = (SystemTime::now(), image.len() as u64);
        let kept = self
            .uploads
            .write_new("clipboard.png", now, &mut image.as_slice(), len)
            .ok()?;
        self.send(std::slice::from_ref(&kept));
        Some(pasted(&escaped_path(&kept)))
    }
}

fn pasted(text: &str) -> Vec<u8> {
    [PASTE_START, text.as_bytes(), PASTE_END].concat()
}

/// AppleScript writes it `«data PNGf89504E47…»`.
fn png_in(told: &str) -> Option<Vec<u8>> {
    let digits = told.split_once("PNGf")?.1.trim_end().trim_end_matches('»');
    let byte = |at| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok();
    (0..digits.len()).step_by(2).map(byte).collect()
}

/// Cut at the spaces no backslash precedes, without the punctuation around them.
fn words(text: &str) -> impl Iterator<Item = &str> {
    let mut is_escaped = false;
    let words = text.split(move |character: char| {
        let is_end = character.is_whitespace() && !is_escaped;
        is_escaped = character == '\\' && !is_escaped;
        is_end
    });
    let bare = words.map(|word| word.trim_matches(|mark| PUNCTUATION.contains(mark)));
    bare.filter(|word| !word.is_empty())
}

fn unescaped(word: &str) -> String {
    let mut is_escaped = false;
    word.chars()
        .filter(|character| {
            is_escaped = *character == '\\' && !is_escaped;
            !is_escaped
        })
        .collect()
}

fn position(bytes: &[u8], sought: &[u8]) -> Option<usize> {
    let mut windows = bytes.windows(sought.len());
    windows.position(|window| window == sought)
}
