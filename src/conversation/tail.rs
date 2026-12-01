//! Following a transcript as Claude appends to it (specs/conversation.md §3.2):
//! each read returns the complete lines written since the last one; a partial
//! last line waits for its end.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

pub struct Tail {
    path: PathBuf,
    offset: u64,
    /// Bytes past the last newline read: a line Claude is still writing.
    partial: Vec<u8>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct NewLines {
    /// The file shrank: `lines` start over from its beginning, whatever was read
    /// before is stale.
    pub restarted: bool,
    pub lines: Vec<String>,
}

impl Tail {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            offset: 0,
            partial: Vec::new(),
        }
    }

    /// Lines completed since the last read; none when the file cannot be read.
    pub fn read_new_lines(&mut self) -> NewLines {
        let Ok(mut file) = File::open(&self.path) else {
            return NewLines::default();
        };
        let Ok(len) = file.metadata().map(|meta| meta.len()) else {
            return NewLines::default();
        };
        let restarted = len < self.offset;
        if restarted {
            self.offset = 0;
            self.partial.clear();
        }
        let mut bytes = Vec::new();
        if file.seek(SeekFrom::Start(self.offset)).is_err() || file.read_to_end(&mut bytes).is_err()
        {
            return NewLines {
                restarted,
                lines: Vec::new(),
            };
        }
        self.offset += bytes.len() as u64;
        self.partial.extend_from_slice(&bytes);
        NewLines {
            restarted,
            lines: self.take_complete_lines(),
        }
    }

    fn take_complete_lines(&mut self) -> Vec<String> {
        let Some(last_newline) = self.partial.iter().rposition(|&byte| byte == b'\n') else {
            return Vec::new();
        };
        let complete: Vec<u8> = self.partial.drain(..=last_newline).collect();
        String::from_utf8_lossy(&complete)
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn append(path: &std::path::Path, text: &str) {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }

    #[test]
    fn a_cut_last_line_waits_for_its_end() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        append(&path, "{\"a\":1}\n{\"b\":");
        let mut tail = Tail::new(path.clone());

        assert_eq!(tail.read_new_lines().lines, ["{\"a\":1}"]);
        append(&path, "2}\n");
        assert_eq!(tail.read_new_lines().lines, ["{\"b\":2}"]);
        assert!(tail.read_new_lines().lines.is_empty());
    }

    #[test]
    fn a_shrunk_file_is_read_again_from_the_start() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        append(&path, "{\"old\":1}\n{\"old\":2}\n");
        let mut tail = Tail::new(path.clone());
        tail.read_new_lines();

        std::fs::write(&path, "{\"new\":1}\n").unwrap();

        assert_eq!(
            tail.read_new_lines(),
            NewLines {
                restarted: true,
                lines: vec!["{\"new\":1}".to_owned()],
            }
        );
    }
}
