//! The surfaces' syntax caches over [`crate::syntax`]: a diff's hunks, a conflicted
//! file's regions, and an editable buffer recolored as it is typed in.

use std::collections::HashSet;
use std::ops::Range;
use std::time::Duration;

use crate::git::conflict::{ConflictFile, Region};
use crate::git::diff::{DiffFingerprint, FileDiff, LineOrigin};
use crate::syntax::{self, HighlightJob, LineSpans};

/// How long the frame that opens a file waits for its colors: a file that highlights
/// within it never shows plain, a longer one shows its first lines colored and the
/// rest as they land.
pub const OPEN_SETTLE: Duration = Duration::from_millis(12);

/// How long a keystroke waits for the buffer's new colors before showing the edited
/// lines plain until they land.
const EDIT_SETTLE: Duration = Duration::from_millis(4);

/// Repaints `ctx` whenever a job's lines land.
pub fn repaint_on_landing(ctx: &egui::Context) -> impl Fn() + Send + 'static {
    let ctx = ctx.clone();
    move || ctx.request_repaint()
}

/// Per-line spans of the open diff, highlighted on a worker thread. Each hunk is
/// highlighted as two continuous texts — its new side (context and additions) and
/// its old side (context and deletions) — so a removed line reads in the code it
/// was removed from. Both whole files follow, when the diff carries the new one:
/// once they land, every line reads in its full file's context, extended context
/// lines included. A line not landed yet renders plain.
#[derive(Debug)]
pub struct HighlightedDiffCache {
    key: HighlightKey,
    job: HighlightJob,
    rows: Vec<Vec<Row>>,
    /// Job indexes of the new-side file's lines, when it is highlighted.
    new_file: Option<Range<usize>>,
}

/// Where a hunk line's spans sit in the job's lines.
#[derive(Debug, Clone, Copy)]
struct Row {
    in_hunk: usize,
    in_file: Option<usize>,
}

/// What the spans were computed from. The fingerprint covers the diff's path as
/// well as its content, so the key is the theme plus that one value.
#[derive(Debug, Clone, PartialEq, Eq)]
struct HighlightKey {
    syntax_theme: &'static str,
    fingerprint: DiffFingerprint,
}

/// The texts handed to the job, with where each one's lines start in its output.
#[derive(Default)]
struct JobTexts {
    texts: Vec<String>,
    lines: usize,
}

impl JobTexts {
    /// Adds `lines` as one text; returns the job index of its first line.
    fn push<'a>(&mut self, lines: impl Iterator<Item = &'a str>) -> usize {
        let first = self.lines;
        let lines: Vec<&str> = lines.collect();
        // An empty text still highlights into one line: skipped, not miscounted.
        if !lines.is_empty() {
            self.lines += lines.len();
            self.texts.push(lines.join("\n"));
        }
        first
    }
}

impl HighlightedDiffCache {
    /// Starts highlighting `diff`. `None` when the file has no syntax to apply
    /// (binary, oversize, unknown extension).
    pub fn new(
        diff: &FileDiff,
        fingerprint: DiffFingerprint,
        syntax_theme: &'static str,
        notify: impl Fn() + Send + 'static,
    ) -> Option<Self> {
        if diff.binary || diff.oversize {
            return None;
        }
        let mut texts = JobTexts::default();
        let mut rows: Vec<Vec<Row>> = Vec::with_capacity(diff.hunks.len());
        for hunk in &diff.hunks {
            let side = |shown: fn(LineOrigin) -> bool| {
                hunk.lines
                    .iter()
                    .filter(move |line| shown(line.origin))
                    .map(|line| display_text(&line.content))
            };
            let mut on_new = texts.push(side(|origin| origin != LineOrigin::Deletion));
            let mut on_old = texts.push(side(|origin| origin != LineOrigin::Addition));
            rows.push(
                hunk.lines
                    .iter()
                    .map(|line| {
                        let in_hunk = match line.origin {
                            LineOrigin::Deletion => on_old,
                            _ => on_new,
                        };
                        if line.origin != LineOrigin::Deletion {
                            on_new += 1;
                        }
                        if line.origin != LineOrigin::Addition {
                            on_old += 1;
                        }
                        Row {
                            in_hunk,
                            in_file: None,
                        }
                    })
                    .collect(),
            );
        }
        let new_file = new_side_file(diff);
        let new_file_lines = new_file.map(|file| {
            let start = texts.push(file.iter().map(String::as_str));
            start..start + file.len()
        });
        let file_start = new_file_lines.as_ref().map(|lines| lines.start);
        let old_file_start = new_file
            .and_then(|file| old_side_file(diff, file))
            .map(|file| texts.push(file.into_iter()));
        for (hunk, hunk_rows) in diff.hunks.iter().zip(&mut rows) {
            for (line, row) in hunk.lines.iter().zip(hunk_rows) {
                let (start, number) = match line.origin {
                    LineOrigin::Deletion => (old_file_start, line.old_lineno),
                    _ => (file_start, line.new_lineno),
                };
                row.in_file = start
                    .zip(number)
                    .map(|(start, number)| start + number as usize - 1);
            }
        }
        let job = HighlightJob::spawn(&diff.path, syntax_theme, texts.texts, notify)?;
        Some(Self {
            key: HighlightKey {
                syntax_theme,
                fingerprint,
            },
            job,
            rows,
            new_file: new_file_lines,
        })
    }

    /// Takes in the lines that landed; the frame that opened the cache waits for
    /// them a little first (`OPEN_SETTLE`).
    pub fn poll(&mut self) {
        if !self.job.is_finished() {
            self.job.poll();
            self.drop_unread_lines();
        }
    }

    pub fn settle(&mut self, timeout: Duration) {
        self.job.settle(timeout);
        self.drop_unread_lines();
    }

    /// Once every line landed, a row reads one of its two highlights, and the old file's
    /// lines only its deletions.
    fn drop_unread_lines(&mut self) {
        if !self.job.is_finished() {
            return;
        }
        let read: HashSet<usize> = self
            .rows
            .iter()
            .flatten()
            .map(|row| self.index_of(*row))
            .collect();
        let new_file = self.new_file.clone().unwrap_or_default();
        self.job
            .retain_lines(|index| read.contains(&index) || new_file.contains(&index));
    }

    /// Where the job has `row`'s line: in its file once that landed.
    fn index_of(&self, row: Row) -> usize {
        row.in_file
            .filter(|&index| self.job.line(index).is_some())
            .unwrap_or(row.in_hunk)
    }

    pub fn is_current(&self, fingerprint: DiffFingerprint, syntax_theme: &'static str) -> bool {
        self.key
            == HighlightKey {
                syntax_theme,
                fingerprint,
            }
    }

    pub fn line(&self, hunk: usize, line: usize) -> Option<&LineSpans> {
        let row = *self.rows.get(hunk)?.get(line)?;
        self.job.line(self.index_of(row))
    }

    /// Spans of the new-side file's line `new_lineno` (1-based): an extended context
    /// line.
    pub fn file_line(&self, new_lineno: u32) -> Option<&LineSpans> {
        let index = self.new_file.as_ref()?.start + (new_lineno as usize).checked_sub(1)?;
        self.job.line(index)
    }

    /// Cache filled before returning — the shape the tests use.
    #[cfg(test)]
    fn for_diff(diff: &FileDiff, syntax_theme: &'static str) -> Option<Self> {
        let mut cache = Self::new(diff, diff.fingerprint(), syntax_theme, || {})?;
        cache.settle(Duration::MAX);
        Some(cache)
    }
}

/// The new-side file, when each new-side hunk line is the file's line at its number:
/// spans are painted as the row's text, so they must be cut from that very text.
fn new_side_file(diff: &FileDiff) -> Option<&[String]> {
    let file = diff.source_lines.as_slice();
    let matches = diff
        .hunks
        .iter()
        .flat_map(|hunk| &hunk.lines)
        .filter(|line| line.origin != LineOrigin::Deletion)
        .all(|line| {
            line.new_lineno
                .and_then(|number| file.get((number as usize).checked_sub(1)?))
                .is_some_and(|text| text == display_text(&line.content))
        });
    (!file.is_empty() && matches).then_some(file)
}

/// The old-side file, rebuilt from the new one: outside the hunks both sides are the
/// same lines. `None` when a hunk's old lines do not sit where their numbers say.
fn old_side_file<'a>(diff: &'a FileDiff, new_file: &'a [String]) -> Option<Vec<&'a str>> {
    let unchanged = |old_index: usize, shift: i64| {
        usize::try_from(old_index as i64 + shift)
            .ok()
            .and_then(|index| new_file.get(index))
            .map(String::as_str)
    };
    let mut old: Vec<&str> = Vec::new();
    let mut shift = 0i64;
    for hunk in &diff.hunks {
        // An insertion's `old_start` is the line it follows.
        let first = hunk.old_start as usize + usize::from(hunk.old_lines == 0);
        while old.len() + 1 < first {
            old.push(unchanged(old.len(), shift)?);
        }
        old.extend(
            hunk.lines
                .iter()
                .filter(|line| line.origin != LineOrigin::Addition)
                .map(|line| display_text(&line.content)),
        );
        shift += i64::from(hunk.new_lines) - i64::from(hunk.old_lines);
    }
    while let Some(line) = unchanged(old.len(), shift) {
        old.push(line);
    }
    let lands = diff
        .hunks
        .iter()
        .flat_map(|hunk| &hunk.lines)
        .filter(|line| line.origin != LineOrigin::Addition)
        .all(|line| {
            line.old_lineno
                .and_then(|number| old.get((number as usize).checked_sub(1)?))
                .is_some_and(|text| *text == display_text(&line.content))
        });
    lands.then_some(old)
}

/// Syntax highlighting of a single conflicted file (conflicts.md §5): each side of
/// every region is highlighted once into spans, indexed by region then line — the
/// culled rows just index in, never re-highlight. `None` when the path has no known
/// syntax (plain fallback).
#[derive(Debug, Clone)]
pub struct ConflictHighlight {
    key: ConflictHighlightKey,
    regions: Vec<RegionSpans>,
}

/// Highlighted lines of one region, aligned to `ConflictFile.regions`: a `Stable`
/// region fills `stable`; a `Conflict` region fills `ours` / `theirs` / `base`.
#[derive(Debug, Clone, Default)]
pub struct RegionSpans {
    pub stable: Vec<LineSpans>,
    pub ours: Vec<LineSpans>,
    pub theirs: Vec<LineSpans>,
    pub base: Vec<LineSpans>,
}

#[derive(Debug, Clone)]
struct ConflictHighlightKey {
    path: String,
    syntax_theme: &'static str,
}

impl ConflictHighlight {
    pub fn for_file(file: &ConflictFile, syntax_theme: &'static str) -> Option<Self> {
        if !syntax::has_syntax(&file.path) {
            return None;
        }
        let block = |lines: &[String]| -> Option<Vec<LineSpans>> {
            if lines.is_empty() {
                return Some(Vec::new());
            }
            syntax::highlight_text(&file.path, syntax_theme, &lines.join("\n"))
        };
        let mut regions = Vec::with_capacity(file.regions.len());
        for region in &file.regions {
            regions.push(match region {
                Region::Stable(lines) => RegionSpans {
                    stable: block(lines)?,
                    ..Default::default()
                },
                Region::Conflict { ours, theirs, base } => RegionSpans {
                    stable: Vec::new(),
                    ours: block(ours)?,
                    theirs: block(theirs)?,
                    base: block(base)?,
                },
            });
        }
        Some(Self {
            key: ConflictHighlightKey {
                path: file.path.clone(),
                syntax_theme,
            },
            regions,
        })
    }

    pub fn is_current(&self, file: &ConflictFile, syntax_theme: &'static str) -> bool {
        self.key.path == file.path && self.key.syntax_theme == syntax_theme
    }

    pub fn region(&self, index: usize) -> Option<&RegionSpans> {
        self.regions.get(index)
    }
}

/// Colors of a buffer being edited (the inline editor, the conflict Output). Each
/// change is highlighted anew on a worker thread; until it lands, the lines the
/// change left alone keep their colors and the ones it touched show plain, so a
/// keystroke never waits on a whole-file parse.
#[derive(Debug, Default)]
pub struct BufferHighlighter {
    path: String,
    syntax_theme: &'static str,
    has_syntax: bool,
    /// The text `lines` are the spans of; `None` before the first highlight.
    text: Option<String>,
    lines: Vec<LineSpans>,
    /// Bumped whenever `lines` change: what a laid-out galley keys on.
    revision: u64,
    pending: Option<(String, HighlightJob)>,
}

impl BufferHighlighter {
    /// Brings the spans in step with `text`.
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        path: &str,
        syntax_theme: &'static str,
        text: &str,
    ) {
        if self.path != path || self.syntax_theme != syntax_theme {
            self.reset(path, syntax_theme);
        }
        if !self.has_syntax {
            return;
        }
        self.adopt_landed(text);
        if self.text.as_deref() != Some(text) {
            self.start(ctx, text);
        }
    }

    /// Per-line spans of the text last `update`d, whose lines they always match.
    /// `None` when the path has no known syntax (the caller renders the buffer flat).
    pub fn lines(&self) -> Option<&[LineSpans]> {
        self.has_syntax.then_some(self.lines.as_slice())
    }

    /// The spans of `text` once all of them have landed: what a surface showing the
    /// buffer after the editor can take over as they are.
    pub fn settled_lines(
        &self,
        path: &str,
        syntax_theme: &'static str,
        text: &str,
    ) -> Option<&[LineSpans]> {
        let settled = self.has_syntax
            && self.pending.is_none()
            && self.path == path
            && self.syntax_theme == syntax_theme
            && self.text.as_deref() == Some(text);
        settled.then_some(self.lines.as_slice())
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn reset(&mut self, path: &str, syntax_theme: &'static str) {
        *self = Self {
            path: path.to_owned(),
            syntax_theme,
            has_syntax: syntax::has_syntax(path),
            revision: self.revision + 1,
            ..Self::default()
        };
    }

    /// Takes in the job's lines once it is done, if they are still `text`'s.
    fn adopt_landed(&mut self, text: &str) {
        let Some((highlighted, job)) = &mut self.pending else {
            return;
        };
        job.poll();
        if !job.is_finished() {
            return;
        }
        if highlighted == text {
            self.lines = job.take_lines();
            self.text = Some(text.to_owned());
            self.revision += 1;
        }
        self.pending = None;
    }

    /// Highlights `text` anew, carrying the old colors over meanwhile.
    fn start(&mut self, ctx: &egui::Context, text: &str) {
        let settle = if self.text.is_some() {
            EDIT_SETTLE
        } else {
            OPEN_SETTLE
        };
        let notify = repaint_on_landing(ctx);
        self.pending =
            HighlightJob::spawn(&self.path, self.syntax_theme, vec![text.to_owned()], notify).map(
                |mut job| {
                    job.settle(settle);
                    (text.to_owned(), job)
                },
            );
        self.adopt_landed(text);
        if self.text.as_deref() == Some(text) {
            return;
        }
        let plain = syntax::text_color(self.syntax_theme);
        self.lines = carry_over(self.text.as_deref().unwrap_or(""), &self.lines, text, plain);
        self.text = Some(text.to_owned());
        self.revision += 1;
    }
}

/// `new_text`'s lines colored as `old_lines` colored `old_text`: the lines before and
/// after the edited run keep their spans, the edited run is plain.
fn carry_over(
    old_text: &str,
    old_lines: &[LineSpans],
    new_text: &str,
    plain: egui::Color32,
) -> Vec<LineSpans> {
    let old: Vec<&str> = old_text.split('\n').collect();
    let new: Vec<&str> = new_text.split('\n').collect();
    if old.len() != old_lines.len() {
        return new
            .iter()
            .map(|line| syntax::plain_line(line, plain))
            .collect();
    }
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let max_suffix = old.len().min(new.len()) - prefix;
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a == b)
        .count();
    let edited = &new[prefix..new.len() - suffix];
    old_lines[..prefix]
        .iter()
        .cloned()
        .chain(edited.iter().map(|line| syntax::plain_line(line, plain)))
        .chain(old_lines[old.len() - suffix..].iter().cloned())
        .collect()
}

pub fn display_text(content: &str) -> &str {
    content.trim_end_matches(['\n', '\r'])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::diff::{DiffLine, Hunk};

    const THEME: &str = "OneHalfDark";

    fn line(origin: LineOrigin, content: &str) -> DiffLine {
        DiffLine {
            origin,
            content: format!("{content}\n"),
            old_lineno: None,
            new_lineno: None,
        }
    }

    fn diff(path: &str, lines: Vec<DiffLine>) -> FileDiff {
        FileDiff {
            path: path.to_owned(),
            binary: false,
            oversize: false,
            hunks: vec![Hunk {
                header: "@@ -1 +1 @@".to_owned(),
                old_start: 1,
                old_lines: 1,
                new_start: 1,
                new_lines: 1,
                lines,
            }],
            source_lines: Vec::new(),
            image: None,
            editable: false,
        }
    }

    fn first_color(line: Option<&LineSpans>) -> egui::Color32 {
        line.and_then(|line| line.iter().next())
            .expect("a colored line")
            .color
    }

    #[test]
    fn every_diff_line_gets_its_own_spans() {
        let diff = diff(
            "src/main.rs",
            vec![
                line(LineOrigin::Context, "fn main() {"),
                line(LineOrigin::Deletion, "    let a = 1;"),
                line(LineOrigin::Addition, "    let b = 2;"),
                line(LineOrigin::Addition, "    let c = 3;"),
                line(LineOrigin::Context, "}"),
            ],
        );
        let cache = HighlightedDiffCache::for_diff(&diff, THEME).unwrap();

        for (index, diff_line) in diff.hunks[0].lines.iter().enumerate() {
            let spans = cache.line(0, index).expect("every line landed");
            assert_eq!(spans.text(), display_text(&diff_line.content));
        }
    }

    #[test]
    fn a_removed_line_reads_in_the_code_it_was_removed_from() {
        // Alone on the new side, the closing `*/` would end no comment.
        let diff = diff(
            "src/main.rs",
            vec![
                line(LineOrigin::Deletion, "/* old"),
                line(LineOrigin::Deletion, "   still old */"),
                line(LineOrigin::Addition, "fn new() {}"),
            ],
        );
        let cache = HighlightedDiffCache::for_diff(&diff, THEME).unwrap();

        let comment = first_color(cache.line(0, 0));
        assert_eq!(first_color(cache.line(0, 1)), comment);
        assert_ne!(first_color(cache.line(0, 2)), comment);
    }

    #[test]
    fn a_deleted_file_keeps_each_line_on_its_own_text() {
        let diff = diff(
            "src/main.rs",
            vec![
                line(LineOrigin::Deletion, "fn gone() {"),
                line(LineOrigin::Deletion, "}"),
            ],
        );
        let cache = HighlightedDiffCache::for_diff(&diff, THEME).unwrap();

        assert_eq!(cache.line(0, 0).unwrap().text(), "fn gone() {");
        assert_eq!(cache.line(0, 1).unwrap().text(), "}");
    }

    /// A one-hunk diff of `file` whose line `number` used to read `was`.
    fn replacing(file: &[&str], number: u32, was: &str) -> FileDiff {
        let mut diff = diff(
            "src/main.rs",
            vec![
                DiffLine {
                    old_lineno: Some(number),
                    ..line(LineOrigin::Deletion, was)
                },
                DiffLine {
                    new_lineno: Some(number),
                    ..line(LineOrigin::Addition, file[number as usize - 1])
                },
            ],
        );
        let hunk = &mut diff.hunks[0];
        (hunk.old_start, hunk.new_start) = (number, number);
        diff.source_lines = file.iter().map(|line| line.to_string()).collect();
        diff
    }

    #[test]
    fn every_line_reads_in_its_whole_file() {
        let file = [
            "/* opened above",
            "   the hunk",
            "   closed below */",
            "fn main() {}",
        ];
        let diff = replacing(&file, 2, "   was here");
        let cache = HighlightedDiffCache::for_diff(&diff, THEME).unwrap();

        let comment = first_color(cache.file_line(1));
        assert_eq!(cache.file_line(3).unwrap().text(), "   closed below */");
        assert_eq!(first_color(cache.line(0, 0)), comment);
        assert_eq!(first_color(cache.line(0, 1)), comment);
        assert_ne!(first_color(cache.file_line(4)), comment);
    }

    #[test]
    fn a_file_that_no_longer_matches_its_hunks_is_not_painted_over_them() {
        let mut diff = replacing(&["let a = 1;", "let b = 2;"], 2, "let b = 0;");
        diff.source_lines = vec!["let a = 1;".to_owned(), "rewritten since".to_owned()];
        let cache = HighlightedDiffCache::for_diff(&diff, THEME).unwrap();

        assert_eq!(cache.line(0, 1).unwrap().text(), "let b = 2;");
        assert!(cache.file_line(1).is_none());
    }

    #[test]
    fn cache_key_changes_when_content_or_theme_changes() {
        let original = diff(
            "src/main.rs",
            vec![line(LineOrigin::Context, "fn main() {}")],
        );
        let changed = diff(
            "src/main.rs",
            vec![line(LineOrigin::Context, "fn other() {}")],
        );
        let cache = HighlightedDiffCache::for_diff(&original, THEME).unwrap();

        assert!(cache.is_current(original.fingerprint(), THEME));
        assert!(!cache.is_current(changed.fingerprint(), THEME));
        assert!(
            !cache.is_current(original.fingerprint(), "Catppuccin Mocha"),
            "changing the theme must invalidate the cache"
        );
    }

    #[test]
    fn a_diff_with_no_syntax_has_no_cache() {
        let plain = diff(
            "notes.unknownsyntax",
            vec![line(LineOrigin::Context, "plain")],
        );

        assert!(HighlightedDiffCache::for_diff(&plain, THEME).is_none());
    }

    fn conflict(path: &str) -> ConflictFile {
        ConflictFile {
            path: path.to_owned(),
            kind: crate::git::conflict::ConflictKind::BothModified,
            ours_label: "Current · ours".to_owned(),
            theirs_label: "Incoming · theirs".to_owned(),
            regions: vec![
                Region::Stable(vec!["fn run() {".to_owned()]),
                Region::Conflict {
                    ours: vec!["    let x = 1;".to_owned()],
                    theirs: vec!["    let x = 2;".to_owned()],
                    base: Vec::new(),
                },
                Region::Stable(vec!["}".to_owned()]),
            ],
            has_base: false,
            eol: crate::git::conflict::LineEnding::default(),
            disk_divergence: None,
        }
    }

    #[test]
    fn conflict_file_highlights_each_side_per_region() {
        let cache = ConflictHighlight::for_file(&conflict("src/main.rs"), THEME).unwrap();

        let region = cache.region(1).expect("the conflict region");
        assert_eq!(region.ours[0].text(), "    let x = 1;");
        assert_eq!(region.theirs[0].text(), "    let x = 2;");
        assert!(region.base.is_empty());
        assert_eq!(cache.region(0).unwrap().stable.len(), 1);
    }

    #[test]
    fn conflict_highlight_key_tracks_path_and_theme() {
        let file = conflict("src/main.rs");
        let cache = ConflictHighlight::for_file(&file, THEME).unwrap();

        assert!(cache.is_current(&file, THEME));
        assert!(!cache.is_current(&conflict("src/other.rs"), THEME));
        assert!(!cache.is_current(&file, "Catppuccin Mocha"));
        assert!(ConflictHighlight::for_file(&conflict("a.unknownsyntax"), THEME).is_none());
    }

    /// `update`s until the worker's colors for `text` have landed.
    fn settled<'a>(
        highlighter: &'a mut BufferHighlighter,
        ctx: &egui::Context,
        text: &str,
    ) -> &'a [LineSpans] {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while highlighter.pending.is_some() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
            highlighter.update(ctx, "src/main.rs", THEME, text);
        }
        highlighter.lines().unwrap()
    }

    #[test]
    fn a_buffer_always_matches_its_text_and_settles_on_the_full_colors() {
        let ctx = egui::Context::default();
        let mut highlighter = BufferHighlighter::default();
        let versions = [
            "fn main() {\n    let x = 1;\n}\n",
            "fn main() {\n    let x = 42;\n}\n",
            "fn main() {\n    /* open\n    let x = 42;\n}\n",
            "",
            "fn main() {}",
        ];
        for text in versions {
            highlighter.update(&ctx, "src/main.rs", THEME, text);
            let shown: Vec<&str> = text.split('\n').collect();
            let lines = highlighter.lines().unwrap();
            assert_eq!(
                lines.iter().map(|spans| spans.text()).collect::<Vec<_>>(),
                shown,
                "the spans spell the text at once"
            );
            assert_eq!(
                settled(&mut highlighter, &ctx, text),
                crate::syntax::highlight_text("src/main.rs", THEME, text).unwrap(),
            );
        }
    }

    #[test]
    fn an_edit_keeps_the_colors_of_the_lines_it_left_alone() {
        let old_text = "fn a() {}\nfn b() {}\nfn c() {}";
        let old = crate::syntax::highlight_text("lib.rs", THEME, old_text).unwrap();
        let plain = egui::Color32::GRAY;

        let lines = carry_over(
            old_text,
            &old,
            "fn a() {}\nfn bb() {}\nnew\nfn c() {}",
            plain,
        );

        assert_eq!(lines[0], old[0]);
        assert_eq!(lines[1], crate::syntax::plain_line("fn bb() {}", plain));
        assert_eq!(lines[2], crate::syntax::plain_line("new", plain));
        assert_eq!(lines[3], old[2]);
    }

    #[test]
    fn a_buffer_with_no_syntax_renders_flat() {
        let mut highlighter = BufferHighlighter::default();
        highlighter.update(
            &egui::Context::default(),
            "notes.unknownsyntax",
            THEME,
            "plain",
        );

        assert!(highlighter.lines().is_none());
    }
}
