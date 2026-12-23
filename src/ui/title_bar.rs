//! The title bar over the whole window (design-system §4): window controls, where the
//! user is, the view switch, then the right-hand actions.

use super::{switch_width, TITLEBAR_HEIGHT, TOGGLE_HIT, TRAFFIC_LIGHTS_RESERVE};
use crate::theme::Palette;

const TITLE_BAR_ID: &str = "title_bar";
const CONTEXT_SIZE: f32 = 13.0;
const CONTEXT_GAP: f32 = 8.0;
/// Room kept between the context and what stands around it.
const CONTEXT_MARGIN: f32 = 12.0;
/// Narrower, only its ellipsis would show.
const CONTEXT_MIN_W: f32 = 32.0;
const FULLSCREEN_CONTROLS_X: f32 = 8.0;

/// Where the user is: the project, then its worktree or branch.
#[derive(Clone, Copy)]
pub struct TitleContext<'a> {
    pub project: &'a str,
    pub place: &'a str,
}

pub(super) fn title_bar(
    ui: &mut egui::Ui,
    palette: &Palette,
    contents: impl FnOnce(&mut egui::Ui),
) {
    egui::Panel::top(TITLE_BAR_ID)
        .exact_size(f32::from(TITLEBAR_HEIGHT))
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::new().fill(palette.bg_sidebar))
        .show_inside(ui, |ui| {
            contents(ui);
        });
}

/// Left edge of the window controls Helm draws: past the macOS lights, which
/// fullscreen hides.
pub(super) fn window_controls_x(ui: &egui::Ui) -> f32 {
    if ui.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
        FULLSCREEN_CONTROLS_X
    } else {
        TRAFFIC_LIGHTS_RESERVE
    }
}

/// The project and the place, between the window controls and the view switch. Short of
/// room the project gives way first: the place is what tells two worktrees apart.
pub fn title_context(ui: &mut egui::Ui, palette: &Palette, context: TitleContext<'_>) {
    let bar = ui.max_rect();
    let left = bar.left() + window_controls_x(ui) + TOGGLE_HIT.x + CONTEXT_MARGIN;
    let right = bar.center().x - switch_width(ui) / 2.0 - CONTEXT_MARGIN;
    if right - left < CONTEXT_MIN_W {
        return;
    }
    let room = egui::Rect::from_x_y_ranges(left..=right, bar.y_range());
    let place = place_galley(ui, palette, context.place, room.width());
    let place_w = if context.place.is_empty() {
        0.0
    } else {
        CONTEXT_GAP + place.size().x
    };
    let project_room = room.width() - place_w;

    let mut x = room.left();
    if project_room >= CONTEXT_MIN_W {
        let project = project_galley(ui, palette, context.project, project_room);
        x = paint_part(ui, egui::pos2(x, room.center().y), project);
        if place_w > 0.0 {
            x += CONTEXT_GAP;
        }
    }
    if place_w > 0.0 {
        x = paint_part(ui, egui::pos2(x, room.center().y), place);
    }

    let whole = if context.place.is_empty() {
        context.project.to_owned()
    } else {
        format!("{} / {}", context.project, context.place)
    };
    let painted = room.with_max_x(x);
    ui.interact(painted, ui.id().with("title_context"), egui::Sense::hover())
        .on_hover_text(&whole)
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &whole));
}

fn project_galley(
    ui: &egui::Ui,
    palette: &Palette,
    text: &str,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let font = egui::FontId::new(CONTEXT_SIZE, crate::theme::medium_family(ui.ctx()));
    elided(ui, text, font, palette.text_primary, max_width)
}

fn place_galley(
    ui: &egui::Ui,
    palette: &Palette,
    text: &str,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let font = egui::FontId::proportional(CONTEXT_SIZE);
    elided(ui, text, font, palette.text_muted, max_width)
}

fn elided(
    ui: &egui::Ui,
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_width);
    ui.painter().layout_job(job)
}

/// `text` from `left_center`; returns where it ends.
fn paint_part(ui: &egui::Ui, left_center: egui::Pos2, text: std::sync::Arc<egui::Galley>) -> f32 {
    let end = left_center.x + text.size().x;
    let top = left_center.y - text.size().y / 2.0;
    ui.painter().galley(
        egui::pos2(left_center.x, top),
        text,
        egui::Color32::PLACEHOLDER,
    );
    end
}
