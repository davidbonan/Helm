//! Claude's actions in the feed (conversation.md §14): a line each, what it did muted
//! before what it worked on, a run of them cut to its last ones.

use std::collections::HashSet;
use std::ops::Range;

use lucide_icons::Icon;

use super::activity::{activity_line, Sign};
use super::links::{file_context_menu, file_link, is_drawable, push_click, thumbnails};
use crate::conversation::background::{actions_label, BACKGROUND_TAG, MONITOR_EVENT, TASK_END};
use crate::conversation::entry::{Entry, Image, LineCount, Subject, TaskEnd, ToolCall, ToolStatus};
use crate::theme::Palette;
use crate::ui::paint_icon;
use crate::ui::tones::Tones;

/// The rows a folded run shows, beside those still at work: the last ones.
const SHOWN_ROWS: usize = 3;
const TEXT: f32 = 13.5;
const CODE: f32 = 12.5;
const HEIGHT: f32 = 26.0;
const GAP: f32 = 7.0;
const CHEVRON: f32 = 13.0;
const HOVER_RADIUS: f32 = 7.0;

/// What the user unfolded in the feed.
pub(super) struct Folds<'a> {
    /// Runs past their last rows, by the index of their first entry.
    pub unfolded: &'a mut HashSet<usize>,
    /// Rows showing what they hold, by entry index.
    pub details: &'a mut HashSet<usize>,
}

/// The last rows of a run of calls and those still at work, the others behind
/// *N more actions ›*.
pub(super) fn tool_group(
    ui: &mut egui::Ui,
    palette: &Palette,
    entries: &[Entry],
    range: Range<usize>,
    folds: Folds<'_>,
) {
    let Folds { unfolded, details } = folds;
    let rows = rows_of(entries, range.clone());
    let older = rows.len().saturating_sub(SHOWN_ROWS);
    let is_unfolded = unfolded.contains(&range.start);
    let (hidden, shown): (Vec<_>, Vec<_>) = rows
        .iter()
        .enumerate()
        .partition(|(n, row)| *n < older && !is_unfolded && !is_at_work(&entries[row.start]));
    let hidden_actions: usize = hidden.iter().map(|(_, row)| row.len()).sum();
    if hidden_actions > 0 && more_actions(ui, palette, hidden_actions) {
        unfolded.insert(range.start);
    }
    for (_, row) in shown {
        if row.len() > 1 {
            reads(ui, palette, (entries, row.clone()), details);
        } else {
            action(ui, palette, (&entries[row.start], row.start), details);
        }
    }
}

/// `range` as rows: one per entry, files read one after the other sharing theirs.
fn rows_of(entries: &[Entry], range: Range<usize>) -> Vec<Range<usize>> {
    let mut rows: Vec<Range<usize>> = Vec::new();
    for index in range {
        let joins = rows
            .last()
            .is_some_and(|row| is_file_read(&entries[row.start]) && is_file_read(&entries[index]));
        match rows.last_mut() {
            Some(row) if joins => row.end = index + 1,
            _ => rows.push(index..index + 1),
        }
    }
    rows
}

fn is_at_work(entry: &Entry) -> bool {
    matches!(entry, Entry::Tool(call) if call.is_at_work())
}

fn is_file_read(entry: &Entry) -> bool {
    matches!(entry, Entry::Tool(call)
        if call.name == "Read"
            && call.status == ToolStatus::Done
            && read_image(call).is_none()
            && matches!(call.subject, Some(Subject::File { .. })))
}

/// The image a `Read` returned, when helm can draw it.
fn read_image(call: &ToolCall) -> Option<&Image> {
    call.image
        .as_ref()
        .filter(|image| matches!(image, Image::File(path) if is_drawable(path)))
}

/// *N more actions ›*; `true` when clicked.
fn more_actions(ui: &mut egui::Ui, palette: &Palette, hidden: usize) -> bool {
    let plural = if hidden == 1 { "" } else { "s" };
    let more = egui::RichText::new(format!("{hidden} more action{plural} ›"))
        .size(TEXT)
        .color(Tones::of(palette).muted);
    let clicked = ui
        .add(egui::Label::new(more).sense(egui::Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked();
    ui.add_space(3.0);
    clicked
}

/// *Read 5 files*; a click lists them.
fn reads(
    ui: &mut egui::Ui,
    palette: &Palette,
    (entries, range): (&[Entry], Range<usize>),
    details: &mut HashSet<usize>,
) {
    let files = Subject::Prose(format!("{} files", range.len()));
    let row = ActionRow {
        verb: Some("Read".to_owned()),
        subject: Some(&files),
        ..ActionRow::default()
    };
    if row.toggled(ui, palette, (range.start, details)) {
        ui.indent(("files_read", range.start), |ui| {
            for index in range {
                action(ui, palette, (&entries[index], index), details);
            }
        });
    }
}

fn action(
    ui: &mut egui::Ui,
    palette: &Palette,
    (entry, index): (&Entry, usize),
    details: &mut HashSet<usize>,
) {
    match entry {
        Entry::Tool(call) => tool_row(ui, palette, (call, index), details),
        Entry::Background(end) => task_end(ui, palette, end),
        Entry::MonitorEvent(event) => {
            let event = Subject::Prose(event.clone());
            let row = ActionRow {
                verb: Some(MONITOR_EVENT.to_owned()),
                subject: Some(&event),
                ..ActionRow::default()
            };
            row.show(ui, palette);
        }
        _ => {}
    }
}

fn task_end(ui: &mut egui::Ui, palette: &Palette, end: &TaskEnd) {
    let color = if end.outcome() == ToolStatus::Error {
        palette.git_deleted
    } else {
        Tones::of(palette).muted
    };
    let row = ActionRow {
        verb: Some(TASK_END.to_owned()),
        subject: end.subject.as_ref(),
        outcome: vec![(end.status.clone(), color)],
    };
    row.show(ui, palette);
}

/// A call, then its subagent's latest one, the image it read, its command once clicked.
fn tool_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    (call, index): (&ToolCall, usize),
    details: &mut HashSet<usize>,
) {
    let row = ActionRow {
        verb: call.verb(),
        subject: call.subject.as_ref(),
        outcome: outcome(call, palette),
    };
    let detail = call.detail.as_deref();
    let open = match detail {
        Some(_) => row.toggled(ui, palette, (index, details)),
        None => {
            row.show(ui, palette);
            false
        }
    };
    if let Some(latest) = call
        .subagent
        .as_ref()
        .and_then(|agent| agent.latest.as_ref())
    {
        activity_line(ui, palette, latest, Sign::PulsingDot);
    }
    if let Some(image) = read_image(call) {
        ui.add_space(4.0);
        thumbnails(ui, palette, std::slice::from_ref(image), egui::Align::Min);
        ui.add_space(4.0);
    }
    if let Some(detail) = detail.filter(|_| open) {
        sunk_detail(ui, palette, detail);
    }
}

type Tag = (String, egui::Color32);

/// What became of the call, after its subject.
fn outcome(call: &ToolCall, palette: &Palette) -> Vec<Tag> {
    let muted = Tones::of(palette).muted;
    let mut tags: Vec<Tag> = Vec::new();
    if let Some(LineCount { added, removed }) =
        call.lines.filter(|_| call.status == ToolStatus::Done)
    {
        tags.push((format!("+{added}"), palette.git_added));
        tags.push((format!("−{removed}"), palette.git_deleted));
    }
    if let Some(agent) = call.subagent.as_ref().filter(|agent| agent.calls > 0) {
        tags.push((actions_label(agent.calls), muted));
    }
    if call.background.is_some() {
        let color = if call.runs_in_background() {
            palette.accent
        } else {
            muted
        };
        tags.push((BACKGROUND_TAG.to_owned(), color));
    }
    if call.status == ToolStatus::Error {
        tags.push(("failed".to_owned(), palette.git_deleted));
    }
    tags.extend(call.status.tag().map(|tag| (tag.to_owned(), muted)));
    tags
}

fn sunk_detail(ui: &mut egui::Ui, palette: &Palette, detail: &str) {
    let tones = Tones::of(palette);
    ui.add_space(3.0);
    egui::Frame::new()
        .fill(tones.sunk)
        .corner_radius(9)
        .inner_margin(egui::Margin::symmetric(13, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new(detail)
                    .monospace()
                    .size(CODE)
                    .color(tones.body),
            );
        });
    ui.add_space(6.0);
}

/// A line of the run: the verb muted, its subject, what became of it.
#[derive(Default)]
struct ActionRow<'a> {
    verb: Option<String>,
    subject: Option<&'a Subject>,
    outcome: Vec<Tag>,
}

impl ActionRow<'_> {
    /// A row that opens on a click, `true` while it is open.
    fn toggled(
        &self,
        ui: &mut egui::Ui,
        palette: &Palette,
        (index, details): (usize, &mut HashSet<usize>),
    ) -> bool {
        let tones = Tones::of(palette);
        let under = ui.painter().add(egui::Shape::Noop);
        let text = self.show(ui, palette);
        let row = text.with_max_x(text.right() + GAP + CHEVRON);
        let response = ui
            .interact(row, ui.id().with(("tool_row", index)), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() && !details.remove(&index) {
            details.insert(index);
        }
        let open = details.contains(&index);
        if response.hovered() {
            let hover = row.expand2(egui::vec2(8.0, 0.0));
            let tint = egui::Shape::rect_filled(hover, HOVER_RADIUS, tones.tint);
            ui.painter().set(under, tint);
        }
        if open || response.hovered() {
            let icon = if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            let at = egui::pos2(row.right() - CHEVRON / 2.0, row.center().y);
            paint_icon(ui.painter(), at, CHEVRON, icon, tones.muted);
        }
        open
    }

    /// Where its text landed.
    fn show(&self, ui: &mut egui::Ui, palette: &Palette) -> egui::Rect {
        let tones = Tones::of(palette);
        let size = egui::vec2(ui.available_width(), HEIGHT);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let row = ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            if let Some(verb) = &self.verb {
                ui.label(egui::RichText::new(verb).size(TEXT).color(tones.muted));
            }
            let outcome: Vec<egui::RichText> = self
                .outcome
                .iter()
                .map(|(text, color)| egui::RichText::new(text).size(TEXT).color(*color))
                .collect();
            if let Some(subject) = self.subject {
                let reserved: f32 = outcome.iter().map(|tag| width(ui, tag) + GAP).sum();
                ui.scope(|ui| {
                    let room = ui.available_width() - reserved - GAP - CHEVRON;
                    ui.set_max_width(room.max(0.0));
                    subject_label(ui, palette, (subject, self.verb.is_none()));
                });
            }
            for tag in outcome {
                ui.label(tag);
            }
        });
        row.response.rect
    }
}

fn width(ui: &egui::Ui, text: &egui::RichText) -> f32 {
    egui::WidgetText::from(text.clone())
        .into_galley(ui, None, f32::INFINITY, egui::TextStyle::Body)
        .size()
        .x
}

/// What a call works on; a file it names opens on a click. A subject that `opens` the
/// row starts with its own verb.
fn subject_label(ui: &mut egui::Ui, palette: &Palette, (subject, opens): (&Subject, bool)) {
    let tones = Tones::of(palette);
    let path = match subject {
        Subject::Code(code) => {
            let code = egui::RichText::new(code)
                .monospace()
                .size(CODE)
                .color(tones.body);
            ui.add(egui::Label::new(code).truncate());
            return;
        }
        Subject::Prose(text) => {
            let verb = if opens {
                text.find(' ').unwrap_or_default()
            } else {
                0
            };
            let text = in_two_tones(&tones, text, verb);
            ui.add(egui::Label::new(text).truncate());
            return;
        }
        Subject::File { path, .. } => path,
    };
    let shown = subject.text();
    let folder = shown.rfind('/').map_or(0, |slash| slash + 1);
    let label = egui::Label::new(in_two_tones(&tones, shown, folder))
        .truncate()
        .sense(egui::Sense::click());
    let label = ui
        .add(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if label.hovered() {
        let line = label.rect.bottom() - 2.0;
        let stroke = egui::Stroke::new(1.0_f32, tones.muted);
        ui.painter().hline(label.rect.x_range(), line, stroke);
    }
    if label.clicked() {
        push_click(ui, file_link(path));
    }
    file_context_menu(&label, path);
}

/// `text` muted up to `split` (a byte offset), then in the prose's tone.
fn in_two_tones(tones: &Tones, text: &str, split: usize) -> egui::text::LayoutJob {
    let font = egui::FontId::proportional(TEXT);
    let mut job = egui::text::LayoutJob::default();
    let (before, after) = text.split_at(split);
    for (part, color) in [(before, tones.muted), (after, tones.body)] {
        if !part.is_empty() {
            job.append(part, 0.0, egui::TextFormat::simple(font.clone(), color));
        }
    }
    job
}
