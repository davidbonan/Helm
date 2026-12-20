//! Syntax highlighting of source text into colored spans per line (files.md §4,
//! git.md §4): tree-sitter for the languages helm ships a grammar for, syntect's
//! TextMate grammars for the rest. Both take their colors from the theme's syntect
//! theme, so the two read alike.

mod colors;
mod job;
mod language;
mod textmate;
mod tree_highlight;

use std::sync::atomic::AtomicUsize;

pub use job::HighlightJob;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightedSpan {
    pub text: String,
    pub color: egui::Color32,
}

pub type LineSpans = Vec<HighlightedSpan>;

/// How a path's text is highlighted.
#[derive(Clone, Copy)]
enum Engine {
    Tree(&'static language::Grammar),
    TextMate(&'static syntect::parsing::SyntaxReference),
}

impl Engine {
    fn for_path(path: &str) -> Option<Self> {
        language::for_path(path)
            .filter(|grammar| grammar.config().is_some())
            .map(Self::Tree)
            .or_else(|| textmate::syntax_for(path).map(Self::TextMate))
    }

    /// Feeds `sink` the spans of each of `text`'s `\n`-separated lines, in order;
    /// `false` when it stopped short — cancelled, or the text did not parse.
    fn highlight(
        self,
        theme: &'static str,
        text: &str,
        cancel: &AtomicUsize,
        sink: &mut dyn FnMut(LineSpans),
    ) -> bool {
        match self {
            Self::Tree(grammar) => tree_highlight::highlight(grammar, theme, text, cancel, sink),
            Self::TextMate(syntax) => textmate::highlight(syntax, theme, text, cancel, sink),
        }
    }
}

/// Whether `path` gets colored at all; text with no syntax renders plain.
pub fn has_syntax(path: &str) -> bool {
    Engine::for_path(path).is_some()
}

/// The path a fenced block's info string (`rust`, `src/main.rs`) highlights as.
pub fn fence_path(info: &str) -> String {
    let name = info.split_whitespace().next().unwrap_or_default();
    if name.contains('.') {
        return name.to_owned();
    }
    let extension = language::for_injection(name)
        .and_then(language::Grammar::extension)
        .unwrap_or(name);
    format!("fence.{extension}")
}

/// Spans of each of `text`'s `\n`-separated lines, highlighted on the calling
/// thread. `None` when `path` has no known syntax.
pub fn highlight_text(path: &str, theme: &'static str, text: &str) -> Option<Vec<LineSpans>> {
    let engine = Engine::for_path(path)?;
    let mut lines = Vec::new();
    engine
        .highlight(theme, text, &AtomicUsize::new(0), &mut |line| {
            lines.push(line)
        })
        .then_some(lines)
}

/// The color of text no capture colors, in `theme`.
pub fn text_color(theme: &'static str) -> egui::Color32 {
    colors::CaptureColors::of(theme).text
}

/// `text` as one span of `color`, for a line no highlighting reached.
pub fn plain_line(text: &str, color: egui::Color32) -> LineSpans {
    if text.is_empty() {
        return Vec::new();
    }
    vec![HighlightedSpan {
        text: text.to_owned(),
        color,
    }]
}

/// Compiles the grammars' queries and loads syntect's sets on a worker thread, so
/// the first file of each language opens as fast as the next one.
pub fn warm_up() {
    let _ = std::thread::Builder::new()
        .name("syntax-warm-up".to_owned())
        .spawn(|| {
            language::compile_all();
            textmate::load();
        });
}

/// A line's spans as they are built: adjacent pieces of one color share a span,
/// and blank pieces join their neighbour, whose color they cannot show.
#[derive(Default)]
struct LineBuilder {
    spans: LineSpans,
}

impl LineBuilder {
    fn append(&mut self, piece: &str, color: egui::Color32) {
        if piece.is_empty() {
            return;
        }
        let blank = piece.chars().all(char::is_whitespace);
        match self.spans.last_mut() {
            Some(last) if last.color == color || blank => last.text.push_str(piece),
            Some(last) if last.text.chars().all(char::is_whitespace) => {
                last.text.push_str(piece);
                last.color = color;
            }
            _ => self.spans.push(HighlightedSpan {
                text: piece.to_owned(),
                color,
            }),
        }
    }

    fn take(&mut self) -> LineSpans {
        std::mem::take(&mut self.spans)
    }
}

#[cfg(test)]
mod tests;
