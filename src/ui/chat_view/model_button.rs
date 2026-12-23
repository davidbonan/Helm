//! The session's model and effort under the composer (conversation.md §15): a click
//! opens what either switches to.

use lucide_icons::Icon;

use super::menu_row::MenuRow;
use super::status_line::HEIGHT;
use super::surface::menu;
use crate::agent_watch::claude_status::SessionStatus;
use crate::conversation::commands::{effort_command, model_command, EFFORT_CHOICES, MODEL_CHOICES};
use crate::theme::Palette;
use crate::ui::paint_icon;
use crate::ui::tones::Tones;

const TEXT: f32 = 12.5;
const PADDING: f32 = 9.0;
const CHEVRON: f32 = 13.0;
const GAP: f32 = 5.0;
const MENU_WIDTH: f32 = 440.0;
const TIP: &str = "Switch model or effort";
/// Before the session's first answer, the button names what it switches.
const UNREAD: &str = "Model";

/// The command a pick sends: `/model <alias>`, `/effort <level>`; at most `room` wide.
pub(super) fn model_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    status: &SessionStatus,
    room: f32,
) -> Option<String> {
    let label = with_effort(status.model.as_deref().unwrap_or(UNREAD), status);
    let anchor = button(ui, palette, &label, room);
    let mut command = None;
    let width = MENU_WIDTH.min(ui.ctx().content_rect().width() - 40.0);
    menu(&anchor, palette, width, |ui| {
        command = choices(ui, palette, status);
    });
    command
}

/// `Opus 5.5, high`.
pub(super) fn with_effort(model: &str, status: &SessionStatus) -> String {
    match &status.effort {
        Some(effort) => format!("{model}, {effort}"),
        None => model.to_owned(),
    }
}

/// As much of `label` as fits, and its chevron.
fn button(ui: &mut egui::Ui, palette: &Palette, label: &str, room: f32) -> egui::Response {
    let around = 2.0 * PADDING + GAP + CHEVRON;
    let mut job = egui::text::LayoutJob::simple_singleline(
        label.to_owned(),
        egui::FontId::proportional(TEXT),
        egui::Color32::PLACEHOLDER,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(room - around);
    let galley = ui.painter().layout_job(job);
    let size = egui::vec2(galley.size().x + around, HEIGHT);
    let (rect, response, hovered) = crate::ui::clickable(ui, size, true);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let tones = Tones::of(palette);
    let ink = if hovered {
        palette.text_primary
    } else {
        tones.muted
    };
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, HEIGHT / 2.0, tones.tint);
    }
    let text = egui::pos2(
        rect.left() + PADDING,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(text, galley, ink);
    let chevron = egui::pos2(rect.right() - PADDING - CHEVRON / 2.0, rect.center().y);
    paint_icon(painter, chevron, CHEVRON, Icon::ChevronDown, ink);
    response.on_hover_text(TIP)
}

/// The models over the efforts, a check on the session's.
fn choices(ui: &mut egui::Ui, palette: &Palette, status: &SessionStatus) -> Option<String> {
    let mut command = None;
    for choice in &MODEL_CHOICES {
        let row = MenuRow {
            name: choice.label,
            detail: choice.description,
            current: status
                .model
                .as_ref()
                .is_some_and(|model| model.starts_with(choice.label)),
            ..MenuRow::default()
        };
        if row.show(ui, palette).clicked() {
            command = Some(model_command(choice.alias));
        }
    }
    rule(ui, palette);
    for choice in &EFFORT_CHOICES {
        let row = MenuRow {
            name: choice.level,
            detail: choice.description,
            current: status.effort.as_deref() == Some(choice.level),
            ..MenuRow::default()
        };
        if row.show(ui, palette).clicked() {
            command = Some(effort_command(choice.level));
        }
    }
    command
}

fn rule(ui: &mut egui::Ui, palette: &Palette) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 9.0), egui::Sense::hover());
    let stroke = egui::Stroke::new(1.0_f32, Tones::of(palette).hairline);
    ui.painter()
        .hline(rect.x_range().shrink(PADDING), rect.center().y, stroke);
}
