use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

use syntect::highlighting::{HighlightIterator, HighlightState, Highlighter};
use syntect::parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet};

use super::colors::{egui_color, theme};
use super::{LineBuilder, LineSpans};

pub(super) fn syntax_for(path: &str) -> Option<&'static SyntaxReference> {
    syntaxes()
        .find_syntax_for_file(Path::new(path))
        .ok()
        .flatten()
}

pub(super) fn load() {
    syntaxes();
}

/// syntect's line-by-line highlighting. Its grammars are the `newlines` flavour: each
/// line is parsed with its `\n`, or a line comment would run on into the next line.
pub(super) fn highlight(
    syntax: &SyntaxReference,
    theme_name: &'static str,
    text: &str,
    cancel: &AtomicUsize,
    sink: &mut dyn FnMut(LineSpans),
) -> bool {
    let highlighter = Highlighter::new(theme(theme_name));
    let mut parse = ParseState::new(syntax);
    let mut state = HighlightState::new(&highlighter, ScopeStack::new());
    let mut line = LineBuilder::default();
    let mut with_newline = String::new();
    for text_line in text.split('\n') {
        if cancel.load(Ordering::Relaxed) != 0 {
            return false;
        }
        with_newline.clear();
        with_newline.push_str(text_line);
        with_newline.push('\n');
        let Ok(ops) = parse.parse_line(&with_newline, syntaxes()) else {
            return false;
        };
        for (style, piece) in HighlightIterator::new(&mut state, &ops, &with_newline, &highlighter)
        {
            line.append(piece.trim_end_matches('\n'), egui_color(style.foreground));
        }
        sink(line.take());
    }
    true
}

fn syntaxes() -> &'static SyntaxSet {
    static SYNTAXES: OnceLock<SyntaxSet> = OnceLock::new();
    SYNTAXES.get_or_init(two_face::syntax::extra_newlines)
}
