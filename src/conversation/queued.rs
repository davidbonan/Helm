//! Messages typed while Claude works, which Claude Code queues (conversation.md §4.2):
//! the keys that take them back out of its queue, its turn running on.

use crate::conversation::entry::Entry;

/// Claude Code's `↑` takes its queued messages back into its field…
const UP: &[u8] = b"\x1b[A";
/// …where `Ctrl+U` clears a row and `Backspace` steps back onto the one above; on
/// an empty field both do nothing, so rows are counted generously.
const CLEAR_ROW: &[u8] = b"\x15\x7f";
/// The fewest columns a row of Claude Code's field is assumed to hold.
const NARROWEST_ROW: usize = 20;

/// `↑`, then enough cleared rows for the messages' lines, however they wrap.
pub fn withdraw_keys(queued: &[Entry]) -> Vec<u8> {
    let rows: usize = queued
        .iter()
        .filter_map(|message| match message {
            Entry::User { text, images } => Some(field_rows(text) + images.len()),
            _ => None,
        })
        .sum();
    [UP, &CLEAR_ROW.repeat(rows)].concat()
}

fn field_rows(text: &str) -> usize {
    let rows: usize = text
        .lines()
        .map(|line| 1 + line.chars().count() / NARROWEST_ROW)
        .sum();
    rows.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(text: &str) -> Entry {
        Entry::User {
            text: text.to_owned(),
            images: Vec::new(),
        }
    }

    #[test]
    fn a_line_wrapping_in_the_field_is_cleared_row_by_row() {
        let keys = withdraw_keys(&[message("go"), message(&"x".repeat(45))]);

        assert_eq!(keys, [UP, &CLEAR_ROW.repeat(1 + 3)].concat());
    }
}
