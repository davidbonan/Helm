//! The title bar over the whole window (design-system §4): window controls, where the
//! user is, the view switch, then the right-hand actions.

use lucide_icons::Icon;

use super::{switch_width, TITLEBAR_HEIGHT, TOGGLE_HIT, TRAFFIC_LIGHTS_RESERVE};
use crate::theme::Palette;

const TITLE_BAR_ID: &str = "title_bar";
const CONTEXT_SIZE: f32 = 13.0;
const CONTEXT_ICON: f32 = 15.0;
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
            let bar = ui.max_rect();
            ui.painter().hline(
                bar.x_range(),
                bar.bottom() - 0.5,
                egui::Stroke::new(1.0_f32, palette.border_subtle),
            );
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
    let icon_w = CONTEXT_ICON + CONTEXT_GAP;
    let place = context_galley(ui, palette, context.place, room.width() - icon_w);
    let separator = context_galley(ui, palette, "/", f32::INFINITY);
    let place_w = if context.place.is_empty() {
        0.0
    } else {
        separator.size().x + 2.0 * CONTEXT_GAP + icon_w + place.size().x
    };
    let project_room = room.width() - icon_w - place_w;

    let mut x = room.left();
    if project_room >= CONTEXT_MIN_W {
        let project = context_galley(ui, palette, context.project, project_room);
        x = paint_part(
            ui,
            palette,
            egui::pos2(x, room.center().y),
            Icon::Folder,
            project,
        );
        if place_w > 0.0 {
            x += CONTEXT_GAP;
            let top = room.center().y - separator.size().y / 2.0;
            let separator_w = separator.size().x;
            ui.painter()
                .galley(egui::pos2(x, top), separator, palette.text_muted);
            x += separator_w + CONTEXT_GAP;
        }
    }
    if place_w > 0.0 {
        x = paint_part(
            ui,
            palette,
            egui::pos2(x, room.center().y),
            Icon::GitBranch,
            place,
        );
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

fn context_galley(
    ui: &egui::Ui,
    palette: &Palette,
    text: &str,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(
        text.to_owned(),
        egui::FontId::proportional(CONTEXT_SIZE),
        palette.text_muted,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_width);
    ui.painter().layout_job(job)
}

/// An icon and its text from `left_center`; returns where they end.
fn paint_part(
    ui: &egui::Ui,
    palette: &Palette,
    left_center: egui::Pos2,
    icon: Icon,
    text: std::sync::Arc<egui::Galley>,
) -> f32 {
    let icon_center = left_center + egui::vec2(CONTEXT_ICON / 2.0, 0.0);
    super::paint_icon(
        ui.painter(),
        icon_center,
        CONTEXT_ICON,
        icon,
        palette.text_muted,
    );
    let text_left = left_center.x + CONTEXT_ICON + CONTEXT_GAP;
    let end = text_left + text.size().x;
    let top = left_center.y - text.size().y / 2.0;
    ui.painter()
        .galley(egui::pos2(text_left, top), text, palette.text_muted);
    end
}
