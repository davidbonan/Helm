//! On a sheet tucked under the composer: what still runs in the session's background,
//! and what ended meanwhile (conversation.md §9, §14).

use std::time::{Duration, SystemTime};

use lucide_icons::Icon;

use super::surface::SHEET_PADDING;
use crate::conversation::background::{
    actions_label, elapsed_label, ended_label, BackgroundWork, FinishedTask, LiveTask, AGENT, SHELL,
};
use crate::theme::Palette;
use crate::ui::paint_icon;
use crate::ui::tones::Tones;

const TEXT: f32 = 13.0;
const DOT: f32 = 6.0;
const ICON: f32 = 15.0;
const GAP: f32 = 10.0;
const HEAD: f32 = 36.0;
const ROW: f32 = 32.0;
/// Durations line up, and what comes before them.
const TRAILING: f32 = 54.0;
const SCHEDULED: &str = "Scheduled";
/// The half row cut says the list scrolls.
const SHOWN_ROWS: f32 = 8.5;
const LIST_MAX_SHARE: f32 = 0.4;
/// How long a task that ended well stays in the list.
const DONE_SHOWN: Duration = Duration::from_secs(4);

/// What the user unfolded.
#[derive(Default)]
pub(super) struct Unfolded {
    list: bool,
    finished: bool,
}

pub(super) struct BackgroundStrip<'a> {
    pub work: &'a BackgroundWork,
    /// A turn runs: at rest, the agent waits on the tasks.
    pub working: bool,
    pub chat_height: f32,
}

impl BackgroundStrip<'_> {
    pub fn show(&self, ui: &mut egui::Ui, palette: &Palette, unfolded: &mut Unfolded) {
        ui.spacing_mut().item_spacing.y = 0.0;
        if self.head(ui, palette, unfolded.list) {
            unfolded.list = !unfolded.list;
        }
        if !unfolded.list {
            return;
        }
        let now = SystemTime::now();
        let (listed, put_away): (Vec<_>, Vec<_>) =
            (self.work.finished.iter()).partition(|finished| stays_listed(finished, now));
        let mut rows = self.rows(palette, &listed, now);
        if unfolded.finished {
            rows.extend((put_away.iter().rev()).map(|over| Row::put_away(palette, over, now)));
        }
        let height = (SHOWN_ROWS * ROW).min(self.chat_height * LIST_MAX_SHARE);
        egui::ScrollArea::vertical()
            .id_salt("chat_background_list")
            .max_height(height)
            // A panel just opened still offers its last height, not the room there is.
            .min_scrolled_height(height)
            .show(ui, |ui| {
                for row in &rows {
                    row.show(ui, palette);
                }
            });
        if !put_away.is_empty() {
            hairline(ui, palette);
            if finished_line(ui, palette, put_away.len(), unfolded.finished) {
                unfolded.finished = !unfolded.finished;
            }
        }
        if !self.work.tasks.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
    }

    /// The dot, the headline, what it is about and the chevron; `true` when clicked.
    fn head(&self, ui: &mut egui::Ui, palette: &Palette, unfolded: bool) -> bool {
        let tones = Tones::of(palette);
        let headline = if self.working {
            self.work.headline()
        } else {
            self.work.headline_at_rest()
        };
        let line = Line::new(ui, HEAD, &headline);
        let dot = if self.work.tasks.is_empty() {
            tones.muted
        } else {
            palette.accent
        };
        let painter = ui.painter();
        painter.circle_filled(line.icon_center(), DOT / 2.0, dot);
        let ink = line.ink(palette, tones.body);
        let mut left = line.text(painter, line.text_left(), &headline, ink);
        let failed = self.work.finished.iter().filter(|over| over.has_failed);
        let failed = failed.count();
        if failed > 0 {
            let said = format!("{failed} failed");
            left = line.text(painter, left + GAP, &said, palette.git_deleted);
        }
        if !unfolded {
            line.text(painter, left + GAP, &self.names(), tones.muted);
        }
        let chevron = if unfolded {
            Icon::ChevronDown
        } else {
            Icon::ChevronUp
        };
        let at = line.rect.right_center() - egui::vec2(SHEET_PADDING + ICON / 2.0, 0.0);
        paint_icon(painter, at, ICON, chevron, ink);
        line.clicked
    }

    /// What the folded sheet says of its list.
    fn names(&self) -> String {
        let tasks = self.work.tasks.iter().map(|task| task.description.as_str());
        tasks.collect::<Vec<_>>().join(", ")
    }

    /// The tasks oldest first, those just over still in their place, then the scheduled prompts.
    fn rows(&self, palette: &Palette, listed: &[&FinishedTask], now: SystemTime) -> Vec<Row> {
        let running = self.work.tasks.iter().map(|task| {
            let row = Row::running(palette, task, now);
            (task.opened_at, row)
        });
        let over = listed.iter().map(|over| {
            let row = Row::just_over(palette, over);
            (over.task.opened_at, row)
        });
        let mut tasks: Vec<(SystemTime, Row)> = running.chain(over).collect();
        tasks.sort_by_key(|&(opened_at, _)| opened_at);
        let scheduled = self.work.scheduled.iter().map(|prompt| Row {
            icon: Icon::Clock,
            kind: SCHEDULED.to_owned(),
            text: prompt.first_line().to_owned(),
            note: None,
            trailing: prompt.when(),
            icon_ink: Tones::of(palette).muted,
            ink: palette.text_primary,
        });
        tasks
            .into_iter()
            .map(|(_, row)| row)
            .chain(scheduled)
            .collect()
    }
}

/// A failure stays listed until nothing runs, a success just long enough to be seen.
fn stays_listed(finished: &FinishedTask, now: SystemTime) -> bool {
    finished.has_failed || since(finished.ended_at, now) < DONE_SHOWN
}

fn since(then: SystemTime, now: SystemTime) -> Duration {
    now.duration_since(then).unwrap_or_default()
}

fn kind_icon(label: &str) -> Icon {
    match label {
        AGENT => Icon::UserRound,
        SHELL => Icon::Terminal,
        _ => Icon::Activity,
    }
}

/// A line across the sheet's text.
pub(super) fn hairline(ui: &mut egui::Ui, palette: &Palette) {
    let size = egui::vec2(ui.available_width(), 5.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let line = rect.x_range().shrink(SHEET_PADDING);
    let stroke = egui::Stroke::new(1.0_f32, Tones::of(palette).hairline);
    ui.painter().hline(line, rect.center().y, stroke);
}

/// *21 finished* and what a click does; `true` when clicked.
fn finished_line(ui: &mut egui::Ui, palette: &Palette, count: usize, unfolded: bool) -> bool {
    let muted = Tones::of(palette).muted;
    let said = format!("{count} finished");
    let line = Line::new(ui, HEAD, &said);
    let ink = line.ink(palette, muted);
    let painter = ui.painter();
    paint_icon(painter, line.icon_center(), ICON, Icon::Check, ink);
    line.text(painter, line.text_left(), &said, ink);
    painter.text(
        line.rect.right_center() - egui::vec2(SHEET_PADDING, 0.0),
        egui::Align2::RIGHT_CENTER,
        if unfolded { "Hide" } else { "Show" },
        egui::FontId::proportional(TEXT),
        ink,
    );
    line.clicked
}

/// A clickable line as wide as the sheet.
struct Line {
    rect: egui::Rect,
    hovered: bool,
    clicked: bool,
}

impl Line {
    fn new(ui: &mut egui::Ui, height: f32, label: &str) -> Self {
        let size = egui::vec2(ui.available_width(), height);
        let (rect, response, hovered) = crate::ui::clickable(ui, size, true);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        Self {
            rect,
            hovered: hovered || response.has_focus(),
            clicked: response.clicked(),
        }
    }

    fn ink(&self, palette: &Palette, at_rest: egui::Color32) -> egui::Color32 {
        if self.hovered {
            palette.text_primary
        } else {
            at_rest
        }
    }

    fn icon_center(&self) -> egui::Pos2 {
        self.rect.left_center() + egui::vec2(SHEET_PADDING + ICON / 2.0, 0.0)
    }

    fn text_left(&self) -> f32 {
        self.rect.left() + SHEET_PADDING + ICON + GAP
    }

    /// `text` from `left`, cut before the chevron; where it ends.
    fn text(&self, painter: &egui::Painter, left: f32, text: &str, ink: egui::Color32) -> f32 {
        let room = self.rect.right() - SHEET_PADDING - ICON - GAP - left;
        let format = egui::TextFormat::simple(egui::FontId::proportional(TEXT), ink);
        let mut job = egui::text::LayoutJob::single_section(text.to_owned(), format);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
        let galley = painter.layout_job(job);
        let size = galley.size();
        painter.galley(
            egui::pos2(left, self.rect.center().y - size.y / 2.0),
            galley,
            ink,
        );
        left + size.x
    }
}

struct Row {
    icon: Icon,
    /// What the icon stands for: *Shell*, *Agent*…
    kind: String,
    text: String,
    /// *9 actions*, *done*, *failed*, ahead of `trailing`.
    note: Option<(String, egui::Color32)>,
    trailing: String,
    icon_ink: egui::Color32,
    ink: egui::Color32,
}

impl Row {
    fn running(palette: &Palette, task: &LiveTask, now: SystemTime) -> Self {
        let muted = Tones::of(palette).muted;
        let actions = task.actions.filter(|&calls| calls > 0);
        Self {
            icon: kind_icon(&task.label),
            kind: task.label.clone(),
            text: task.description.clone(),
            note: actions.map(|calls| (actions_label(calls), muted)),
            trailing: elapsed_label(since(task.opened_at, now)),
            icon_ink: muted,
            ink: palette.text_primary,
        }
    }

    fn just_over(palette: &Palette, over: &FinishedTask) -> Self {
        let (icon, said, outcome, ink) = if over.has_failed {
            (Icon::X, "failed", palette.git_deleted, palette.text_primary)
        } else {
            let muted = Tones::of(palette).muted;
            (Icon::Check, "done", palette.git_added, muted)
        };
        Self {
            icon,
            note: Some((said.to_owned(), outcome)),
            icon_ink: outcome,
            ink,
            ..Self::running(palette, &over.task, over.ended_at)
        }
    }

    fn put_away(palette: &Palette, over: &FinishedTask, now: SystemTime) -> Self {
        Self {
            icon: Icon::Check,
            note: None,
            trailing: ended_label(since(over.ended_at, now)),
            ink: Tones::of(palette).muted,
            ..Self::running(palette, &over.task, over.ended_at)
        }
    }

    fn show(&self, ui: &mut egui::Ui, palette: &Palette) {
        let muted = Tones::of(palette).muted;
        let text = |text: &str, color| egui::RichText::new(text).size(TEXT).color(color);
        let size = egui::vec2(ui.available_width(), ROW);
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(SHEET_PADDING);
            let trailing = ui.label(text(&self.trailing, muted)).rect.width();
            ui.add_space((TRAILING - trailing).max(0.0) + GAP);
            if let Some((note, color)) = &self.note {
                ui.label(text(note, *color));
                ui.add_space(GAP);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add_space(SHEET_PADDING);
                self.icon(ui);
                ui.add_space(GAP);
                ui.add(egui::Label::new(text(&self.text, self.ink)).truncate());
            });
        });
    }

    fn icon(&self, ui: &mut egui::Ui) {
        let (rect, response) =
            ui.allocate_exact_size(egui::Vec2::splat(ICON), egui::Sense::hover());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, self.kind.as_str())
        });
        paint_icon(ui.painter(), rect.center(), ICON, self.icon, self.icon_ink);
        response.on_hover_text(self.kind.as_str());
    }
}
