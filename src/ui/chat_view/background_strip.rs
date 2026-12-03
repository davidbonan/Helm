//! Over the composer: what still runs in the session's background (conversation.md §9, §14).

use std::time::{Duration, SystemTime};

use lucide_icons::Icon;

use super::column;
use crate::conversation::background::{actions_label, elapsed_label, BackgroundWork};
use crate::theme::{Palette, RADIUS_CARD};
use crate::ui::paint_icon;

const TEXT: f32 = 13.0;
const SMALL: f32 = 12.0;
const DOT: f32 = 7.0;
const CHEVRON: f32 = 12.0;
const HEAD: f32 = 22.0;
const SCHEDULED: &str = "Scheduled";

pub(super) fn background_strip(
    ui: &mut egui::Ui,
    palette: &Palette,
    work: &BackgroundWork,
    unfolded: &mut bool,
) {
    if work.is_empty() {
        return;
    }
    egui::Panel::bottom(ui.id().with("chat_background"))
        .frame(egui::Frame::NONE)
        .resizable(false)
        .show_separator_line(false)
        .show_inside(ui, |ui| {
            column(ui, |ui| {
                egui::Frame::new()
                    .fill(palette.bg_surface)
                    .stroke(egui::Stroke::new(1.0_f32, palette.border_subtle))
                    .corner_radius(RADIUS_CARD)
                    .inner_margin(egui::Margin::symmetric(12, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if head(ui, palette, work, *unfolded) {
                            *unfolded = !*unfolded;
                        }
                        if *unfolded {
                            list(ui, palette, work);
                        }
                    });
                ui.add_space(8.0);
            });
        });
}

/// The dot, the headline and the chevron; `true` when clicked.
fn head(ui: &mut egui::Ui, palette: &Palette, work: &BackgroundWork, unfolded: bool) -> bool {
    let headline = work.headline();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), HEAD), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, headline.as_str())
    });
    let dot = if work.tasks.is_empty() {
        palette.text_muted
    } else {
        palette.accent
    };
    let painter = ui.painter();
    painter.circle_filled(
        egui::pos2(rect.left() + DOT / 2.0, rect.center().y),
        DOT / 2.0,
        dot,
    );
    painter.text(
        egui::pos2(rect.left() + DOT + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        &headline,
        egui::FontId::proportional(TEXT),
        palette.text_secondary,
    );
    let chevron = if unfolded {
        Icon::ChevronUp
    } else {
        Icon::ChevronDown
    };
    paint_icon(
        painter,
        egui::pos2(rect.right() - CHEVRON / 2.0, rect.center().y),
        CHEVRON,
        chevron,
        palette.text_muted,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn list(ui: &mut egui::Ui, palette: &Palette, work: &BackgroundWork) {
    let now = SystemTime::now();
    for task in &work.tasks {
        let ran = now.duration_since(task.opened_at).unwrap_or_default();
        let actions = task.actions.filter(|&calls| calls > 0).map(actions_label);
        row(
            ui,
            palette,
            (&task.label, &task.description),
            actions.as_deref(),
            &elapsed_label(ran),
        );
    }
    for prompt in &work.scheduled {
        row(
            ui,
            palette,
            (SCHEDULED, prompt.first_line()),
            None,
            &prompt.schedule,
        );
    }
    if !work.tasks.is_empty() {
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }
}

/// Label, description, an agent's actions, and `trailing` on the right.
fn row(
    ui: &mut egui::Ui,
    palette: &Palette,
    (label, description): (&str, &str),
    actions: Option<&str>,
    trailing: &str,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let medium = crate::theme::medium_family(ui.ctx());
        ui.label(
            egui::RichText::new(label)
                .family(medium)
                .size(SMALL)
                .color(palette.text_muted),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(trailing)
                    .monospace()
                    .size(SMALL)
                    .color(palette.text_muted),
            );
            if let Some(actions) = actions {
                ui.label(
                    egui::RichText::new(format!("· {actions}"))
                        .size(SMALL)
                        .color(palette.text_muted),
                );
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(description)
                            .size(TEXT)
                            .color(palette.text_secondary),
                    )
                    .truncate(),
                );
            });
        });
    });
}
