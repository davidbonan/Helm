//! The rooms this relay serves (specs/relay.md §6.1): one room id per line, `#`
//! comments, blank lines ignored. Read at each Mac connection, so an added room
//! needs no restart.

use std::path::Path;

/// An unreadable file allows no room.
pub fn allows(rooms_file: &Path, room: &str) -> bool {
    match std::fs::read_to_string(rooms_file) {
        Ok(text) => lists(&text, room),
        Err(err) => {
            eprintln!("rooms file {}: {err}", rooms_file.display());
            false
        }
    }
}

fn lists(allowlist: &str, room: &str) -> bool {
    !room.is_empty()
        && allowlist.lines().any(|line| {
            let entry = line.split_once('#').map_or(line, |(entry, _)| entry);
            entry.trim() == room
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_room_is_listed_on_a_line_of_its_own_comments_and_blanks_aside() {
        let allowlist = "# my Macs\n\n  aa11  # laptop\nbb22\n#cc33\n";

        assert!(lists(allowlist, "aa11"));
        assert!(lists(allowlist, "bb22"));
        assert!(!lists(allowlist, "cc33"));
        assert!(!lists(allowlist, ""));
        assert!(!lists(allowlist, "aa"));
    }
}
