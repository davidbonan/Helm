//! What a session printed last: why it ended, when it did not end well.

use std::sync::Arc;

use alacritty_terminal::sync::FairMutex;

use crate::terminal::emu::{feed, new_term, tail_text};

const KEPT_BYTES: usize = 16 * 1024;
const LINES: usize = 12;
const ROWS: u16 = 24;
const COLUMNS: u16 = 200;
/// Before what helm itself says there.
const HELM: &str = "helm: ";

/// The end of its output.
#[derive(Default)]
pub struct LastWords(Vec<u8>);

impl LastWords {
    pub fn hear(&mut self, output: &[u8]) {
        self.0.extend(output);
        let excess = self.0.len().saturating_sub(KEPT_BYTES);
        self.0.drain(..excess);
    }

    /// Its last line, as a terminal shows it.
    pub fn told(&self) -> Option<String> {
        let terminal = Arc::new(FairMutex::new(new_term(ROWS, COLUMNS)));
        feed(&terminal, &self.0);
        let lines = tail_text(&terminal.lock(), LINES);
        let mut last = lines.iter().map(|line| line.trim());
        let last = last.rfind(|line| !line.is_empty())?;
        Some(last.strip_prefix(HELM).unwrap_or(last).to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_line_shown_is_kept_without_its_colours() {
        let mut said = LastWords::default();
        said.hear(b"starting\r\n\x1b[31mhelm: claude is not ");
        said.hear(b"installed there\x1b[0m\r\n\r\n");

        let told = said.told();

        assert_eq!(told.as_deref(), Some("claude is not installed there"));
        assert_eq!(LastWords::default().told(), None);
    }
}
