//! The file viewer over the center zone (specs/files.md §4): the diff view's card,
//! highlighter and image preview over a worktree file, its inline editor over the
//! whole file (§4.1), its agent notes (§4.2) and a markdown file's preview (§4.3).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use crate::files::content::{Content, FileSnapshot, Stamp};
use crate::files::file_type::is_markdown;
use crate::git::edit::EditRequest;
use crate::git::status::ChangeKind;
use crate::review::{ReviewIntent, ReviewPool};
use crate::syntax::HighlightJob;
use crate::theme::{Palette, PILL_SIZE, RADIUS_PILL, TITLE_SIZE};
use crate::ui::diff_view::{
    close_button, gutter_icon_button, header_file_icon, header_icon_of, image_preview,
    overlay_card, paint_line_content, ImagePreview, CONTENT_TRAILING_PAD, GUTTER_SLOT_W,
    LINE_HEIGHT, LINE_PAD_X, LINE_SIZE, NUM_PAD_X, NUM_SIZE,
};
use crate::ui::file_list::{paint_status_icon, status_color, status_icon, status_label};
use crate::ui::git_panel::GitIntent;
use crate::ui::inline_editor::{
    divergence_notice, editor_spans, inline_editor, save_requested, EditSession, EditTarget,
    EditorColumns, EditorLook, InlineEdit,
};
use crate::ui::markdown::{md_image_viewer, md_viewer_open, WorktreeDoc};
use crate::ui::markdown_preview::{preview_pane, MarkdownView, PreviewPane, VIEW_SEGMENTS};
use crate::ui::review_notes::{
    note_block, review_recap, NoteAnchor, NoteBatch, NoteCtx, NoteLine, NoteSession,
};
use crate::ui::segmented::segmented;
use crate::ui::syntax_highlight::{repaint_on_landing, OPEN_SETTLE};
use crate::ui::text_selection::{
    clicked_selection, copy_requested, dragged_selection, paint_text_selection,
    text_click_position, TextPosition, TextRow, TextSelection,
};
use crate::ui::with_alpha;

const MIN_NUMBER_DIGITS: usize = 3;
const CHIP_ALPHA: u8 = 30;
/// Above this many lines the whole-file editor does not open (files.md §4.1): every
/// keystroke lays the whole buffer out again, ~6 ms a frame at this cap.
const MAX_EDIT_LINES: usize = 3_000;
/// Height a note block is laid out at until it is drawn once: a one-line card.
const NOTE_BLOCK_ESTIMATE: f32 = 33.0;

/// What the viewer derived from the file on screen, its selection and its editor.
#[derive(Debug, Default)]
pub struct FileViewerState {
    /// Path and stamp of the content everything below was derived from.
    shown: Option<(String, Option<Stamp>)>,
    /// Keyed by the syntax theme; `None` inside for a file with no known syntax.
    highlight: Option<(&'static str, Option<HighlightJob>)>,
    widest_line: usize,
    selection: Option<TextSelection>,
    image: Option<ImagePreview>,
    editing: EditSession<()>,
    /// What leaving the editor sent to disk, shown in place of the last read until a
    /// read of it lands: the edit never flashes back to the text it replaced.
    written: Option<Written>,
    /// The note editor open under a line, or in the recap popover (files.md §4.2).
    notes: NoteSession,
    /// Height of the note block under each line, as last drawn: the lines below it sit
    /// that much lower.
    note_heights: HashMap<usize, f32>,
    /// Back to `Code` on another file; kept across a re-read of the same one.
    mode: MarkdownView,
}

#[derive(Debug)]
struct Written {
    path: String,
    lines: Vec<String>,
}

impl FileViewerState {
    /// Whether the whole-file editor is open — it holds the text input, and the file's
    /// live re-read waits for it to close (files.md §4.1).
    pub fn is_editing(&self) -> bool {
        self.editing.edit().is_some()
    }

    /// Whether a note editor is open — it holds the text input, so the app disarms the
    /// sidebar keys, `Cmd+Enter` above all (keybindings.md §4).
    pub fn note_editing(&self) -> bool {
        self.notes.is_open()
    }

    /// The open whole-file editor, if any.
    pub fn editor(&self) -> Option<&InlineEdit<()>> {
        self.editing.edit()
    }

    /// The write the open editor still owes, read when the viewer is torn down without
    /// another frame to blur on (files.md §4.1).
    pub fn pending_write(&self) -> Option<EditRequest> {
        self.editing.pending_write()
    }

    /// The editor's buffer was written by whoever tears the viewer down: it closes.
    pub fn hand_off_editor(&mut self) {
        self.editing.drop_editor();
    }

    /// The write landed: an editor still open re-anchors on what it wrote.
    pub fn edit_written(&mut self, request: &EditRequest) {
        self.editing.written(request);
    }

    /// The worker refused the write: the file moved under it (git.md §4).
    pub fn edit_diverged(&mut self, request: EditRequest) {
        self.editing.diverged(request);
    }

    /// The write a divergence notice is currently offering to retry, if any.
    pub fn edit_divergence(&self) -> Option<&EditRequest> {
        self.editing.divergence()
    }

    /// The write did not land: the viewer goes back to what the disk holds.
    pub fn drop_written(&mut self) {
        if self.written.take().is_some() {
            self.shown = None;
        }
    }

    /// Opens the editor on `lines` of `path`, as a click would: the seam the app-side
    /// tests use to have one open without driving a render.
    #[cfg(test)]
    pub fn open_editor_for_test(&mut self, path: &str, lines: &[&str]) {
        let lines: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
        let caret = TextPosition { row: 0, col: 0 };
        self.editing.open(
            InlineEdit::new((), EditTarget::whole_file(path, &lines), caret),
            &mut Vec::new(),
        );
    }

    /// Types `text` into the open editor, as the field would.
    #[cfg(test)]
    pub fn type_for_test(&mut self, text: &str) {
        self.editing.type_for_test(text);
    }

    /// Re-derives what the content on screen feeds once another read of it lands.
    /// A new read of the same file keeps its selection where the lines still reach;
    /// another file starts with none, and with no note editor open. A read of what the
    /// editor just wrote keeps everything: it is already on screen.
    fn follow(&mut self, snapshot: &FileSnapshot) {
        let current = matches!(
            &self.shown,
            Some((path, stamp)) if *path == snapshot.path && *stamp == snapshot.stamp
        );
        if current {
            return;
        }
        let same_file = matches!(&self.shown, Some((path, _)) if *path == snapshot.path);
        let lines = text_lines(snapshot);
        self.shown = Some((snapshot.path.clone(), snapshot.stamp));
        if !same_file {
            self.notes.cancel();
            self.note_heights.clear();
            self.mode = MarkdownView::Code;
        }
        let landed = self
            .written
            .take()
            .is_some_and(|written| written.path == snapshot.path && written.lines == lines);
        if landed {
            return;
        }
        self.highlight = None;
        self.widest_line = widest_line(&lines);
        self.selection = self
            .selection
            .filter(|_| same_file)
            .and_then(|selection| selection.clamped_to(&lines));
    }

    /// Switches to `mode`; leaving the code writes an open editor first (§4.1).
    fn switch_mode(
        &mut self,
        mode: MarkdownView,
        syntax_theme: &'static str,
        intents: &mut Vec<GitIntent>,
    ) {
        if self.is_editing() {
            self.leave_editor(syntax_theme, intents);
        }
        self.selection = None;
        self.notes.cancel();
        self.mode = mode;
    }

    fn lines<'a>(&'a self, snapshot: &'a FileSnapshot) -> Option<&'a [String]> {
        shown_lines(self.written.as_ref(), snapshot)
    }

    fn selected_text(&self, snapshot: &FileSnapshot) -> Option<String> {
        let lines: Vec<&str> = self.lines(snapshot)?.iter().map(String::as_str).collect();
        self.selection?.text_of(&lines)
    }

    /// `Esc` cascade (files.md §4.2): the editor first, where it rolls the buffer back,
    /// then an open note editor, its draft dropped.
    fn escape(&mut self) {
        if self.is_editing() {
            self.editing.cancel();
        } else {
            self.notes.cancel();
        }
    }

    fn open_editor(
        &mut self,
        target: EditTarget,
        caret: TextPosition,
        intents: &mut Vec<GitIntent>,
    ) {
        self.selection = None;
        self.editing
            .open(InlineEdit::new((), target, caret), intents);
    }

    /// Leaves the editor keeping its change: the buffer is written, and shown until the
    /// read of it lands, coloured as the editor coloured it.
    fn leave_editor(&mut self, syntax_theme: &'static str, intents: &mut Vec<GitIntent>) {
        if let Some(request) = self.editing.pending_write() {
            let spans = editor_spans(&request.path, syntax_theme, &request.replacement);
            let lines = buffer_lines(&request.replacement);
            self.highlight = Some((syntax_theme, spans.map(HighlightJob::finished)));
            self.widest_line = widest_line(&lines);
            self.written = Some(Written {
                path: request.path,
                lines,
            });
        }
        self.editing.leave(intents);
    }

    /// The rows and the notes under them; returns the caret a click asks the editor to
    /// open at. The notes' saves and sends land in `review`.
    fn show_text(
        &mut self,
        ui: &mut egui::Ui,
        text: &ShownText<'_>,
        review: &mut Vec<ReviewIntent>,
    ) -> Option<TextPosition> {
        let ShownText { file, lines } = *text;
        self.fill_highlight(ui, file, lines);
        let char_w = mono_char_width(ui);
        let gutter = Gutter::for_lines(lines.len(), char_w);
        let content_width =
            gutter.content_left(0.0) + self.widest_line as f32 * char_w + CONTENT_TRAILING_PAD;
        let saved = saved_notes(file, lines.len());
        let blocks = self.note_blocks(&saved, lines.len());
        let mut frame = TextFrame {
            rows: Rows {
                palette: file.palette,
                gutter,
                char_w,
                width: content_width.max(ui.available_width()),
                highlight: self
                    .highlight
                    .as_ref()
                    .and_then(|(_, cache)| cache.as_ref()),
                selection: self.selection,
                editable: is_editable(lines, file.snapshot.writable),
            },
            lines,
            path: &file.snapshot.path,
            saved: &saved,
            tops: LineTops { blocks: &blocks },
            notes_id: egui::Id::new(scroll_salt(file)).with("notes"),
            notes: NoteCtx {
                palette: file.palette,
                session: &mut self.notes,
                out: review,
            },
            measured: HashMap::new(),
            text_rows: Vec::new(),
        };
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut action = egui::ScrollArea::both()
            .id_salt(scroll_salt(file))
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, viewport| frame.show(ui, viewport))
            .inner;
        let TextFrame {
            measured,
            text_rows,
            ..
        } = frame;
        self.remeasure(&blocks, &measured, ui.ctx());
        if let Some(selection) = dragged_selection(ui, &text_rows) {
            action = Some(RowAction::Select(selection));
        }
        match action? {
            RowAction::Select(selection) if self.selection != Some(selection) => {
                self.selection = Some(selection);
                ui.ctx().request_repaint();
            }
            // The click only takes the focus off the open note, which saves it.
            RowAction::Edit(_) if self.notes.is_open() => {}
            RowAction::Edit(caret) => return Some(caret),
            RowAction::Note(index) => {
                self.notes
                    .open(line_anchor(index), saved.get(&index).copied());
            }
            RowAction::Select(_) => {}
            RowAction::Clear => self.selection = None,
        }
        None
    }

    /// The lines with a block under them — a saved note, or the note editor open there
    /// — at the height they were last drawn.
    fn note_blocks(&self, saved: &BTreeMap<usize, &str>, count: usize) -> BTreeMap<usize, f32> {
        let editing = self
            .notes
            .editing_line()
            .and_then(|anchor| line_index(anchor.new?))
            .filter(|index| *index < count);
        saved
            .keys()
            .copied()
            .chain(editing)
            .map(|index| {
                let height = self.note_heights.get(&index).copied();
                (index, height.unwrap_or(NOTE_BLOCK_ESTIMATE))
            })
            .collect()
    }

    /// Keeps the heights the blocks were drawn at; one that changed asks for another
    /// frame, so the lines below it follow.
    fn remeasure(
        &mut self,
        blocks: &BTreeMap<usize, f32>,
        measured: &HashMap<usize, f32>,
        ctx: &egui::Context,
    ) {
        let moved = measured.iter().any(|(index, height)| {
            blocks
                .get(index)
                .is_none_or(|laid| (laid - height).abs() > 0.5)
        });
        self.note_heights = blocks
            .iter()
            .map(|(&index, &laid)| (index, measured.get(&index).copied().unwrap_or(laid)))
            .collect();
        if moved {
            ctx.request_repaint();
        }
    }

    /// The editor in place of the rows, in the same scroll area: the view keeps its
    /// scroll as the editor opens and closes (files.md §4.1).
    fn show_editor(
        &mut self,
        ui: &mut egui::Ui,
        file: &ViewedFile<'_>,
        intents: &mut Vec<GitIntent>,
    ) {
        let char_w = mono_char_width(ui);
        let widest_line = self.widest_line;
        let Some(edit) = self.editing.edit_mut() else {
            return;
        };
        let gutter = Gutter::for_lines(edit.target.original.len(), char_w);
        let content_width =
            gutter.content_left(0.0) + widest_line as f32 * char_w + CONTENT_TRAILING_PAD;
        ui.spacing_mut().item_spacing.y = 0.0;
        let left = egui::ScrollArea::both()
            .id_salt(scroll_salt(file))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let look = EditorLook {
                    palette: file.palette,
                    columns: gutter.editor_columns(),
                    width: content_width.max(ui.available_width()),
                };
                inline_editor(ui, edit, &look)
            })
            .inner;
        if left {
            self.leave_editor(file.palette.syntax, intents);
        }
    }

    /// Opens the spans on the current theme — highlighted on a worker thread, the
    /// opening frame waiting for them a little — then takes in what landed since.
    fn fill_highlight(&mut self, ui: &egui::Ui, file: &ViewedFile<'_>, lines: &[String]) {
        let theme = file.palette.syntax;
        if let Some((shown, job)) = &mut self.highlight {
            if *shown == theme {
                if let Some(job) = job {
                    job.poll();
                }
                return;
            }
        }
        let notify = repaint_on_landing(ui.ctx());
        let job = HighlightJob::spawn(&file.snapshot.path, theme, vec![lines.join("\n")], notify)
            .map(|mut job| {
                job.settle(OPEN_SETTLE);
                job
            });
        self.highlight = Some((theme, job));
    }
}

/// The file as last read, the worktree it sits in, its change in the polled status
/// (`None` if clean), and the worktree's batch of agent notes.
pub struct ViewedFile<'a> {
    pub palette: &'a Palette,
    /// The worktree, absolute: a markdown preview's relative links lead into it.
    pub root: &'a Path,
    pub snapshot: &'a FileSnapshot,
    pub change: Option<ChangeKind>,
    pub batch: NoteBatch<'a>,
}

/// What the viewer asks the app for: the editor's writes, the notes' saves and sends.
#[derive(Debug, Default)]
pub struct ViewerIntents {
    pub git: Vec<GitIntent>,
    pub review: Vec<ReviewIntent>,
}

/// Renders the viewer; `true` when closing is asked (Close button or `Esc`).
pub fn file_viewer(
    ui: &mut egui::Ui,
    file: &ViewedFile<'_>,
    state: &mut FileViewerState,
    out: &mut ViewerIntents,
) -> bool {
    state.follow(file.snapshot);
    let screen = ui.max_rect();
    // The image viewer over the preview owns `Esc` while it is up.
    let escape =
        !md_viewer_open(ui.ctx()) && ui.input(|input| input.key_pressed(egui::Key::Escape));
    let close_on_escape = escape && !state.is_editing() && !state.notes.is_open();
    if escape {
        state.escape();
    }
    if state.is_editing() && save_requested(ui) {
        state.leave_editor(file.palette.syntax, &mut out.git);
    }
    if copy_requested(ui) {
        if let Some(text) = state.selected_text(file.snapshot) {
            ui.ctx().copy_text(text);
        }
    }
    let closed = overlay_card(file.palette)
        .show(ui, |ui| {
            let mut notes = NoteCtx {
                palette: file.palette,
                session: &mut state.notes,
                out: &mut out.review,
            };
            let action = header(ui, file, &mut notes, state.mode);
            if let Some(mode) = action.mode {
                state.switch_mode(mode, file.palette.syntax, &mut out.git);
            }
            ui.add_space(8.0);
            let notice = divergence_notice(ui, file.palette, &mut state.editing, &mut out.git);
            if let Some(request) = notice {
                state.drop_written();
                out.git.push(GitIntent::OpenFile(request.path));
            }
            body(ui, file, state, out);
            action.close
        })
        .inner;
    md_image_viewer(ui, file.palette, screen);
    close_on_escape || closed
}

/// What the header asks for: closing, or showing the file another way.
struct HeaderAction {
    close: bool,
    mode: Option<MarkdownView>,
}

/// Path, size, git change, the notes' recap and, on a markdown file, the Code |
/// Preview switch showing `mode`.
fn header(
    ui: &mut egui::Ui,
    file: &ViewedFile<'_>,
    notes: &mut NoteCtx<'_>,
    mode: MarkdownView,
) -> HeaderAction {
    let palette = file.palette;
    let snapshot = file.snapshot;
    ui.horizontal(|ui| {
        header_file_icon(
            ui,
            header_icon_of(palette, &snapshot.path),
            Some(palette.bg_surface),
        );
        ui.label(path_job(palette, &snapshot.path));
        if !matches!(snapshot.content, Content::Missing) {
            ui.label(
                egui::RichText::new(size_label(snapshot.size))
                    .size(PILL_SIZE)
                    .color(palette.text_muted),
            );
        }
        if let Some(kind) = file.change {
            change_chip(ui, palette, kind);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let close = close_button(ui, palette);
            review_recap(ui, notes, &file.batch);
            let mode = is_previewable(file.snapshot)
                .then(|| segmented(ui, palette, &VIEW_SEGMENTS, mode))
                .flatten();
            HeaderAction { close, mode }
        })
        .inner
    })
    .inner
}

/// The folder dimmed, the name standing out.
fn path_job(palette: &Palette, path: &str) -> egui::text::LayoutJob {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let mut job = egui::text::LayoutJob::default();
    let format = |color| egui::TextFormat::simple(egui::FontId::proportional(TITLE_SIZE), color);
    if !folder.is_empty() {
        job.append(&format!("{folder}/"), 0.0, format(palette.text_muted));
    }
    job.append(name, 0.0, format(palette.text_primary));
    job
}

fn change_chip(ui: &mut egui::Ui, palette: &Palette, kind: ChangeKind) {
    let color = status_color(palette, kind);
    egui::Frame::new()
        .fill(with_alpha(color, CHIP_ALPHA))
        .corner_radius(egui::CornerRadius::same(RADIUS_PILL))
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (icon, _) =
                ui.allocate_exact_size(egui::vec2(PILL_SIZE, PILL_SIZE), egui::Sense::hover());
            paint_status_icon(ui.painter(), icon, status_icon(kind), color);
            ui.label(
                egui::RichText::new(status_label(kind))
                    .size(PILL_SIZE)
                    .color(color),
            );
        });
}

fn body(
    ui: &mut egui::Ui,
    file: &ViewedFile<'_>,
    state: &mut FileViewerState,
    out: &mut ViewerIntents,
) {
    if state.is_editing() {
        state.show_editor(ui, file, &mut out.git);
        return;
    }
    if state.mode == MarkdownView::Preview && is_previewable(file.snapshot) {
        show_preview(ui, file, &mut out.git);
        return;
    }
    // Lent out for the frame: the rows read the lines while the state takes their clicks.
    let written = state.written.take();
    match shown_lines(written.as_ref(), file.snapshot) {
        Some([]) => placeholder(ui, file.palette, "Empty file"),
        Some(lines) => {
            let text = ShownText { file, lines };
            if let Some(caret) = state.show_text(ui, &text, &mut out.review) {
                let target = EditTarget::whole_file(&file.snapshot.path, lines);
                state.open_editor(target, caret, &mut out.git);
            }
        }
        None => placeholder_body(ui, file, &mut state.image),
    }
    state.written = written;
}

/// A markdown file rendered (files.md §4.3): a click on a link into the worktree
/// opens that file here, a bare anchor goes nowhere, any other URL is the app's.
fn show_preview(ui: &mut egui::Ui, file: &ViewedFile<'_>, intents: &mut Vec<GitIntent>) {
    let Content::Text(lines) = &file.snapshot.content else {
        return;
    };
    let text = lines.join("\n");
    let doc = WorktreeDoc {
        text: &text,
        root: file.root,
        dir: crate::files::parent_of(&file.snapshot.path),
    };
    let pane = PreviewPane {
        doc,
        scroll_salt: egui::Id::new((scroll_salt(file), "preview")),
        changes: None,
    };
    for relative in preview_pane(ui, file.palette, pane) {
        intents.push(GitIntent::OpenFile(relative));
    }
}

/// A markdown file with lines to render: an empty one keeps its placeholder.
fn is_previewable(snapshot: &FileSnapshot) -> bool {
    is_markdown(&snapshot.path)
        && matches!(&snapshot.content, Content::Text(lines) if !lines.is_empty())
}

/// Everything the viewer shows for a file it has no lines of.
fn placeholder_body(ui: &mut egui::Ui, file: &ViewedFile<'_>, image: &mut Option<ImagePreview>) {
    let palette = file.palette;
    let size = size_label(file.snapshot.size);
    match &file.snapshot.content {
        Content::Image(blob) => image_preview(ui, palette, blob, image),
        Content::Symlink(target) => placeholder(ui, palette, &format!("Symlink to {target}")),
        Content::Binary => placeholder(ui, palette, &format!("Binary file · {size}")),
        Content::TooLarge => {
            placeholder(ui, palette, &format!("File too large to display · {size}"))
        }
        Content::Unreadable => placeholder(ui, palette, "File can't be read"),
        Content::Missing => placeholder(ui, palette, "File no longer exists"),
        Content::Text(_) => {}
    }
}

fn placeholder(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(LINE_SIZE)
            .color(palette.text_muted),
    );
}

/// What a click or a key on a row asks for.
enum RowAction {
    Select(TextSelection),
    Clear,
    /// Open the editor with its caret there.
    Edit(TextPosition),
    /// Open the note editor under this line.
    Note(usize),
}

/// The note button's slot, then the line-number column: as wide as the last number,
/// three digits at least.
#[derive(Clone, Copy)]
struct Gutter {
    width: f32,
}

impl Gutter {
    fn for_lines(count: usize, char_w: f32) -> Self {
        let digits = count.to_string().len().max(MIN_NUMBER_DIGITS);
        Self {
            width: digits as f32 * char_w + NUM_PAD_X * 2.0,
        }
    }

    fn number_right(self, left: f32) -> f32 {
        left + GUTTER_SLOT_W + self.width - NUM_PAD_X
    }

    fn content_left(self, left: f32) -> f32 {
        left + GUTTER_SLOT_W + self.width + LINE_PAD_X
    }

    /// The editor numbers its rows where the rows did; the viewer has no sign column.
    fn editor_columns(self) -> EditorColumns {
        EditorColumns {
            number_right: self.number_right(0.0),
            sign_left: None,
            content_left: self.content_left(0.0),
        }
    }
}

struct Rows<'a> {
    palette: &'a Palette,
    gutter: Gutter,
    char_w: f32,
    width: f32,
    highlight: Option<&'a HighlightJob>,
    selection: Option<TextSelection>,
    editable: bool,
}

impl Rows<'_> {
    /// Paints line `index`; returns what its click asks for.
    fn line(
        &self,
        ui: &mut egui::Ui,
        index: usize,
        text: &str,
        text_rows: &mut Vec<TextRow>,
    ) -> Option<RowAction> {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(self.width, LINE_HEIGHT),
            egui::Sense::click_and_drag(),
        );
        let content_left = self.gutter.content_left(rect.left());
        let text_len = text.chars().count();
        let text_row = TextRow {
            row: index,
            rect,
            content_left,
            scroll_x: 0.0,
            char_w: self.char_w,
            text_len,
        };
        text_rows.push(text_row);
        if let Some((from, to)) = self.selection.and_then(|s| s.range_for_row(index, text)) {
            paint_text_selection(ui, self.palette, rect, content_left, self.char_w, from, to);
        }
        let number = (index + 1).to_string();
        ui.painter().text(
            egui::pos2(self.gutter.number_right(rect.left()), rect.center().y),
            egui::Align2::RIGHT_CENTER,
            &number,
            egui::FontId::monospace(NUM_SIZE),
            self.palette.text_muted,
        );
        let spans = self.highlight.and_then(|cache| cache.line(index));
        paint_line_content(
            ui,
            content_left,
            rect,
            text,
            spans,
            self.palette.text_secondary,
        );
        if response
            .hover_pos()
            .is_some_and(|pos| pos.x >= content_left)
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        let label = format!("{number} {text}");
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &label));

        let note_clicked = gutter_icon_button(
            ui,
            self.palette,
            rect,
            response.hovered(),
            0,
            lucide_icons::Icon::Sparkles,
            "Comment line",
        );
        let at = text_click_position(&response, text_row);
        if note_clicked {
            return Some(RowAction::Note(index));
        }
        if response.triple_clicked() || response.double_clicked() {
            return at
                .and_then(|at| clicked_selection(&response, at))
                .map(RowAction::Select);
        }
        response
            .clicked()
            .then(|| self.click_action(&response, index, text_len))
    }

    /// A plain click in the text opens the editor there (files.md §4.1); anywhere else
    /// on the row, or on a file that cannot be edited, it clears the selection.
    fn click_action(&self, response: &egui::Response, index: usize, text_len: usize) -> RowAction {
        let content_left = self.gutter.content_left(response.rect.left());
        let Some(pos) = response
            .interact_pointer_pos()
            .filter(|pos| self.editable && pos.x >= content_left)
        else {
            return RowAction::Clear;
        };
        let col = ((pos.x - content_left) / self.char_w).floor() as usize;
        RowAction::Edit(TextPosition {
            row: index,
            col: col.min(text_len),
        })
    }
}

/// The lines on screen, and the file they belong to.
#[derive(Clone, Copy)]
struct ShownText<'a> {
    file: &'a ViewedFile<'a>,
    lines: &'a [String],
}

/// One frame of the text: its rows, and the note blocks under some of them.
struct TextFrame<'a> {
    rows: Rows<'a>,
    lines: &'a [String],
    path: &'a str,
    saved: &'a BTreeMap<usize, &'a str>,
    tops: LineTops<'a>,
    /// Root of the note blocks' ids: a block keeps its editor's focus whatever scrolled
    /// past above it.
    notes_id: egui::Id,
    notes: NoteCtx<'a>,
    /// Height each block drawn this frame took.
    measured: HashMap<usize, f32>,
    text_rows: Vec<TextRow>,
}

impl TextFrame<'_> {
    /// Lays the whole text out and draws the lines `viewport` reaches, each followed by
    /// its note block; returns what a row asked for.
    fn show(&mut self, ui: &mut egui::Ui, viewport: egui::Rect) -> Option<RowAction> {
        let count = self.lines.len();
        ui.set_height(self.tops.top(count));
        let first = self.tops.line_at(viewport.min.y, count);
        let content_top = ui.max_rect().top();
        let bottom = content_top + viewport.max.y;
        let visible = egui::Rect::from_x_y_ranges(
            ui.max_rect().x_range(),
            content_top + self.tops.top(first)..=bottom,
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(visible), |ui| {
            // Same ids whatever is scrolled off above: one per line, one per block.
            ui.skip_ahead_auto_ids(first + self.tops.blocks.range(..first).count());
            let mut action = None;
            for index in first..count {
                if ui.cursor().top() >= bottom {
                    break;
                }
                action = self
                    .rows
                    .line(ui, index, &self.lines[index], &mut self.text_rows)
                    .or(action);
                self.note_under(ui, index);
            }
            action
        })
        .inner
    }

    /// The note block under line `index`, if it has one, measured for the next frame.
    fn note_under(&mut self, ui: &mut egui::Ui, index: usize) {
        if !self.tops.blocks.contains_key(&index) {
            return;
        }
        let line = NoteLine {
            path: self.path,
            anchor: line_anchor(index),
            code: &self.lines[index],
            saved: self.saved.get(&index).copied(),
        };
        let top = ui.cursor().top();
        let block = egui::UiBuilder::new().id(self.notes_id.with(index));
        ui.scope_builder(block, |ui| note_block(ui, &line, &mut self.notes));
        self.measured.insert(index, ui.cursor().top() - top);
    }
}

/// Where each line sits once the note blocks under some lines push the rest down.
struct LineTops<'a> {
    /// Height of the block under a line, by line index.
    blocks: &'a BTreeMap<usize, f32>,
}

impl LineTops<'_> {
    /// Top of line `line` from the top of the text; of `count`, the text's height.
    fn top(&self, line: usize) -> f32 {
        let pushed: f32 = self.blocks.range(..line).map(|(_, height)| height).sum();
        line as f32 * LINE_HEIGHT + pushed
    }

    /// The line at height `y` of the text, a block counting as its line's.
    fn line_at(&self, y: f32, count: usize) -> usize {
        let mut pushed = 0.0;
        for (&line, &height) in self.blocks {
            let block_top = (line + 1) as f32 * LINE_HEIGHT + pushed;
            if y < block_top {
                break;
            }
            if y < block_top + height {
                return line;
            }
            pushed += height;
        }
        let line = ((y - pushed) / LINE_HEIGHT).floor().max(0.0) as usize;
        line.min(count.saturating_sub(1))
    }
}

/// The batch's notes on this file's working-tree lines, by line index (files.md §4.2).
fn saved_notes<'a>(file: &ViewedFile<'a>, count: usize) -> BTreeMap<usize, &'a str> {
    let Some(comments) = file.batch.comments.get(&file.snapshot.path) else {
        return BTreeMap::new();
    };
    comments
        .iter()
        .filter_map(|comment| Some((line_index(comment.new_lineno?)?, comment.note.as_str())))
        .filter(|(index, _)| *index < count)
        .collect()
}

/// A viewer note sits where a WIP diff note on an added or context line does: on the
/// working-tree line, so both surfaces share one batch (files.md §4.2).
fn line_anchor(index: usize) -> NoteAnchor {
    NoteAnchor {
        pool: ReviewPool::Agent,
        old: None,
        new: u32::try_from(index + 1).ok(),
    }
}

fn line_index(lineno: u32) -> Option<usize> {
    usize::try_from(lineno).ok()?.checked_sub(1)
}

fn text_lines(snapshot: &FileSnapshot) -> Vec<&str> {
    match &snapshot.content {
        Content::Text(lines) => lines.iter().map(String::as_str).collect(),
        _ => Vec::new(),
    }
}

/// The lines on screen: those the editor just wrote while the read of them is on its
/// way, else the last read's; `None` for a file shown as a placeholder.
fn shown_lines<'a>(
    written: Option<&'a Written>,
    snapshot: &'a FileSnapshot,
) -> Option<&'a [String]> {
    if let Some(written) = written.filter(|written| written.path == snapshot.path) {
        return Some(&written.lines);
    }
    match &snapshot.content {
        Content::Text(lines) => Some(lines),
        _ => None,
    }
}

/// Whether the editor can open on the lines shown (files.md §4.1).
fn is_editable(lines: &[String], writable: bool) -> bool {
    writable && !lines.is_empty() && lines.len() <= MAX_EDIT_LINES
}

/// The buffer's lines as the write lays them on disk: an emptied buffer is no line.
fn buffer_lines(buffer: &str) -> Vec<String> {
    if buffer.is_empty() {
        return Vec::new();
    }
    buffer.split('\n').map(str::to_owned).collect()
}

fn widest_line<S: AsRef<str>>(lines: &[S]) -> usize {
    lines
        .iter()
        .map(|line| line.as_ref().chars().count())
        .max()
        .unwrap_or(0)
}

fn mono_char_width(ui: &egui::Ui) -> f32 {
    ui.ctx().fonts_mut(|fonts| {
        fonts
            .glyph_width(&egui::FontId::monospace(LINE_SIZE), ' ')
            .max(1.0)
    })
}

/// One scroll position per file, shared by the rows and the editor.
fn scroll_salt<'a>(file: &'a ViewedFile<'_>) -> (&'static str, &'a str) {
    ("file_viewer", file.snapshot.path.as_str())
}

/// `840 B`, `1.4 KB`, `12 MB` — the phone's file sizes.
fn size_label(bytes: u64) -> String {
    const UNITS: [&str; 3] = ["KB", "MB", "GB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value < 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{} {}", value.round(), UNITS[unit])
    }
}
