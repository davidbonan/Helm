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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightedSpan<'a> {
    pub text: &'a str,
    pub color: egui::Color32,
}

/// A line cut into colored spans, its text kept in one piece: a review holds a hundred
/// thousand of them, where a string per word came to hundreds of megabytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineSpans {
    text: Box<str>,
    runs: Box<[ColorRun]>,
}

/// The color of the text from the previous run's end to this one's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ColorRun {
    end: u32,
    color: egui::Color32,
}

impl LineSpans {
    pub fn iter(&self) -> impl Iterator<Item = HighlightedSpan<'_>> {
        let mut start = 0;
        self.runs.iter().map(move |run| {
            let end = run.end as usize;
            let text = &self.text[std::mem::replace(&mut start, end)..end];
            HighlightedSpan {
                text,
                color: run.color,
            }
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }
}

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
    let mut line = LineBuilder::default();
    line.append(text, color);
    line.take()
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
    text: String,
    runs: Vec<ColorRun>,
}

impl LineBuilder {
    fn append(&mut self, piece: &str, color: egui::Color32) {
        if piece.is_empty() {
            return;
        }
        let is_blank = |text: &str| text.chars().all(char::is_whitespace);
        let last_start = match self.runs.as_slice() {
            [.., before, _] => before.end as usize,
            _ => 0,
        };
        let follows_blank = is_blank(&self.text[last_start..]);
        self.text.push_str(piece);
        let end = self.text.len() as u32;
        match self.runs.last_mut() {
            Some(last) if last.color == color || is_blank(piece) => last.end = end,
            Some(last) if follows_blank => *last = ColorRun { end, color },
            _ => self.runs.push(ColorRun { end, color }),
        }
    }

    fn take(&mut self) -> LineSpans {
        let line = LineSpans {
            text: self.text.as_str().into(),
            runs: self.runs.as_slice().into(),
        };
        self.text.clear();
        self.runs.clear();
        line
    }
}

#[cfg(test)]
mod tests;
