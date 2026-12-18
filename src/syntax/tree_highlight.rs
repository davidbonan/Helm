use std::sync::atomic::AtomicUsize;

use tree_sitter_highlight::{HighlightEvent, Highlighter};

use super::colors::CaptureColors;
use super::language::{self, Grammar};
use super::{LineBuilder, LineSpans};

/// tree-sitter's highlight events cut into lines. The innermost capture the theme
/// colors wins; injected languages (a fenced block, a `<script>`) are highlighted
/// with their own grammar.
pub(super) fn highlight(
    grammar: &'static Grammar,
    theme: &'static str,
    text: &str,
    cancel: &AtomicUsize,
    sink: &mut dyn FnMut(LineSpans),
) -> bool {
    let Some(config) = grammar.config() else {
        return false;
    };
    let colors = CaptureColors::of(theme);
    let mut highlighter = Highlighter::new();
    let Ok(events) = highlighter.highlight(config, text.as_bytes(), None, Some(cancel), |name| {
        language::for_injection(name).and_then(Grammar::config)
    }) else {
        return false;
    };
    let mut line = LineBuilder::default();
    let mut captures: Vec<usize> = Vec::new();
    for event in events {
        match event {
            Ok(HighlightEvent::HighlightStart(capture)) => captures.push(capture.0),
            Ok(HighlightEvent::HighlightEnd) => {
                captures.pop();
            }
            Ok(HighlightEvent::Source { start, end }) => {
                let color = captures
                    .iter()
                    .rev()
                    .find_map(|&capture| colors.captures[capture])
                    .unwrap_or(colors.text);
                let mut pieces = text[start..end].split('\n');
                if let Some(first) = pieces.next() {
                    line.append(first, color);
                }
                for piece in pieces {
                    sink(line.take());
                    line.append(piece, color);
                }
            }
            Err(_) => return false,
        }
    }
    sink(line.take());
    true
}
