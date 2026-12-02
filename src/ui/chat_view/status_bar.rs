//! Under the composer, what Claude Code's status line shows (conversation.md §15):
//! model and effort, the permission mode `Shift+Tab` moves on, context, account.

use lucide_icons::Icon;

use super::{column, PAD};
use crate::agent_watch::claude_status::ClaudeStatus;
use crate::theme::{Palette, RADIUS_PILL};
use crate::ui::paint_icon;

const TEXT: f32 = 12.0;
const ICON: f32 = 12.0;
const METER: egui::Vec2 = egui::vec2(64.0, 6.0);

/// The bar, with the space under the composer; `true` when the mode was clicked.
pub(super) fn status_bar(
    ui: &mut egui::Ui,
    palette: &Palette,
    status: Option<&ClaudeStatus>,
) -> bool {
    let mut next_mode = false;
    let id = ui.id().with("chat_status");
    let shown_id = id.with("shown");
    let shown = status.is_some();
    let was_shown = ui.data_mut(|data| {
        let was = data.get_temp::<bool>(shown_id);
        data.insert_temp(shown_id, shown);
        was
    });
    if was_shown.is_some_and(|was| was != shown) {
        ui.ctx().request_discard("the status bar came or went");
    }
    egui::Panel::bottom(id)
        .frame(egui::Frame::NONE)
        .resizable(false)
        .show_separator_line(false)
        .show_inside(ui, |ui| {
            column(ui, |ui| {
                if let Some(status) = status {
                    ui.add_space(6.0);
                    next_mode = row(ui, palette, status);
                }
                ui.add_space(PAD);
            });
        });
    next_mode
}

fn row(ui: &mut egui::Ui, palette: &Palette, status: &ClaudeStatus) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if let Some(model) = status.model_label() {
            model_pill(ui, palette, &model, status.effort.as_deref());
        }
        let next_mode = mode_pill(ui, palette, status);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(account) = &status.account {
                account_badge(ui, palette, account);
            }
            context(ui, palette, status);
        });
        next_mode
    })
    .inner
}

fn pill<R>(ui: &mut egui::Ui, stroke: egui::Color32, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0_f32, stroke))
        .corner_radius(RADIUS_PILL)
        .inner_margin(egui::Margin::symmetric(10, 3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.horizontal(body).inner
        })
        .inner
}

fn model_pill(ui: &mut egui::Ui, palette: &Palette, model: &str, effort: Option<&str>) {
    pill(ui, palette.border_subtle, |ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ICON, ICON), egui::Sense::hover());
        paint_icon(
            ui.painter(),
            rect.center(),
            ICON,
            Icon::Sparkle,
            palette.accent_ai,
        );
        ui.label(small(model).color(palette.text_secondary));
        if let Some(effort) = effort {
            ui.label(small(&format!("· {effort}")).color(palette.text_muted));
        }
    });
}

/// The mode's pill, coloured as Claude colours it; `true` when clicked.
fn mode_pill(ui: &mut egui::Ui, palette: &Palette, status: &ClaudeStatus) -> bool {
    let Some(label) = status.mode_label() else {
        return false;
    };
    let color = mode_color(palette, status.permission_mode.as_deref());
    let response = ui
        .add(
            egui::Button::new(small(label).color(color))
                .fill(color.gamma_multiply(0.1))
                .stroke(egui::Stroke::new(1.0_f32, color.gamma_multiply(0.4)))
                .corner_radius(RADIUS_PILL),
        )
        .on_hover_text("Next permission mode (Shift+Tab)");
    response.clicked()
}

fn mode_color(palette: &Palette, mode: Option<&str>) -> egui::Color32 {
    match mode {
        Some("auto") => palette.git_modified,
        Some("acceptEdits") => palette.accent_ai,
        Some("plan") => palette.git_renamed,
        Some("bypassPermissions") => palette.git_deleted,
        _ => palette.text_muted,
    }
}

/// Right to left: the tokens, the share, the meter.
fn context(ui: &mut egui::Ui, palette: &Palette, status: &ClaudeStatus) {
    let Some(tokens) = status.context_label() else {
        return;
    };
    let color = if status.is_context_high() {
        palette.git_modified
    } else {
        palette.text_secondary
    };
    ui.label(small(&tokens).color(palette.text_muted));
    let Some(percent) = status.context_percent() else {
        return;
    };
    ui.label(small(&format!("{percent}%")).color(color));
    let (rect, _) = ui.allocate_exact_size(METER, egui::Sense::hover());
    let radius = METER.y / 2.0;
    ui.painter()
        .rect_filled(rect, radius, palette.border_subtle);
    let filled = rect.width() * (percent.min(100) as f32 / 100.0);
    let fill = egui::Rect::from_min_size(rect.min, egui::vec2(filled, rect.height()));
    ui.painter().rect_filled(fill, radius, color);
}

fn account_badge(ui: &mut egui::Ui, palette: &Palette, account: &str) {
    egui::Frame::new()
        .fill(palette.git_conflict)
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(small(account).strong().color(palette.bg_canvas));
        });
}

fn small(text: &str) -> egui::RichText {
    egui::RichText::new(text).size(TEXT)
}
