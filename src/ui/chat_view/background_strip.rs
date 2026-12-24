//! Over the composer: what still runs in the session's background (conversation.md §9, §14).

use std::time::{Duration, SystemTime};

use lucide_icons::Icon;

use super::surface::{menu_frame, INSET};
use crate::conversation::background::{actions_label, elapsed_label, BackgroundWork};
use crate::theme::Palette;
use crate::ui::paint_icon;
use crate::ui::tones::Tones;

const TEXT: f32 = 13.0;
const DOT: f32 = 6.0;
const CHEVRON: f32 = 13.0;
const HEAD: f32 = 22.0;
const ROW: f32 = 30.0;
const SCHEDULED: &str = "Scheduled";
/// The half row cut says the list scrolls.
const SHOWN_ROWS: f32 = 8.5;
const LIST_MAX_SHARE: f32 = 0.4;

pub(super) struct BackgroundStrip<'a> {
    pub work: &'a BackgroundWork,
    /// A turn runs: at rest, the agent waits on the tasks.
    pub working: bool,
    pub chat_height: f32,
}

impl BackgroundStrip<'_> {
    pub fn show(&self, ui: &mut egui::Ui, palette: &Palette, unfolded: &mut bool) {
        if self.head(ui, palette, *unfolded) {
            *unfolded = !*unfolded;
        }
        ui.add_space(6.0);
        if !*unfolded {
            return;
        }
        let height = (SHOWN_ROWS * ROW).min(self.chat_height * LIST_MAX_SHARE);
        menu_frame(palette).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical()
                .id_salt("chat_background_list")
                .max_height(height)
                // A panel just opened still offers its last height, not the room there is.
                .min_scrolled_height(height)
                .show(ui, |ui| list(ui, palette, self.work));
        });
        ui.add_space(6.0);
    }

    /// The dot, the headline and the chevron; `true` when clicked.
    fn head(&self, ui: &mut egui::Ui, palette: &Palette, unfolded: bool) -> bool {
        let tones = Tones::of(palette);
        let headline = if self.working {
            self.work.headline()
        } else {
            self.work.headline_at_rest()
        };
        let galley = ui.painter().layout_no_wrap(
            headline.clone(),
            egui::FontId::proportional(TEXT),
            egui::Color32::PLACEHOLDER,
        );
        let text_left = INSET + DOT + 9.0;
        let width = text_left + galley.size().x + 5.0 + CHEVRON;
        let (rect, response, hovered) = crate::ui::clickable(ui, egui::vec2(width, HEAD), true);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, headline.as_str())
        });
        let (dot, ink) = (
            if self.work.tasks.is_empty() {
                tones.muted
            } else {
                palette.accent
            },
            if hovered {
                palette.text_primary
            } else {
                tones.muted
            },
        );
        let painter = ui.painter();
        let left = rect.left_center();
        painter.circle_filled(left + egui::vec2(INSET + DOT / 2.0, 0.0), DOT / 2.0, dot);
        let text = left + egui::vec2(text_left, -galley.size().y / 2.0);
        painter.galley(text, galley, ink);
        let chevron = if unfolded {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        };
        let at = rect.right_center() - egui::vec2(CHEVRON / 2.0, 0.0);
        paint_icon(painter, at, CHEVRON, chevron, ink);
        response.clicked()
    }
}

fn list(ui: &mut egui::Ui, palette: &Palette, work: &BackgroundWork) {
    let now = SystemTime::now();
    for task in &work.tasks {
        let ran = elapsed_label(now.duration_since(task.opened_at).unwrap_or_default());
        let trailing = match task.actions.filter(|&calls| calls > 0) {
            Some(calls) => format!("{}, {ran}", actions_label(calls)),
            None => ran,
        };
        row(ui, palette, (&task.label, &task.description), &trailing);
    }
    for prompt in &work.scheduled {
        row(
            ui,
            palette,
            (SCHEDULED, prompt.first_line()),
            &prompt.when(),
        );
    }
    if !work.tasks.is_empty() {
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }
}

/// Label, description, and `trailing` on the right.
fn row(ui: &mut egui::Ui, palette: &Palette, (label, description): (&str, &str), trailing: &str) {
    let tones = Tones::of(palette);
    let text = |text: &str, color| egui::RichText::new(text).size(TEXT).color(color);
    let size = egui::vec2(ui.available_width(), ROW);
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_space(10.0);
        ui.label(text(trailing, tones.muted));
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add_space(10.0);
            ui.label(text(label, tones.muted));
            ui.add(egui::Label::new(text(description, palette.text_primary)).truncate());
        });
    });
}
