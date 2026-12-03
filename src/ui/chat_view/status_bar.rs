//! Under the composer, what Claude Code's status line shows (conversation.md §15):
//! model and effort, a click switching the model; context, account; Chat ⇄ Terminal.

use lucide_icons::Icon;

use super::{column, view_switch, PAD};
use crate::agent_watch::claude_status::ClaudeStatus;
use crate::conversation::commands::{ModelChoice, MODEL_CHOICES};
use crate::theme::{Palette, RADIUS_MENU_ITEM, RADIUS_PILL};
use crate::ui::paint_icon;

const TEXT: f32 = 12.0;
const ICON: f32 = 12.0;
const METER: egui::Vec2 = egui::vec2(64.0, 6.0);
const SWITCH_MODEL: &str = "Switch model";
const MENU_WIDTH: f32 = 260.0;
const MENU_ROW: egui::Vec2 = egui::vec2(MENU_WIDTH, 40.0);
const MENU_INSET: f32 = 10.0;
const ACCOUNT_TINT: f32 = 0.14;
const ACCOUNT_TINT_BORDER: f32 = 0.45;

/// What the user did in the bar this frame.
pub(super) struct StatusBarOutput {
    /// The model alias picked in its menu.
    pub model: Option<&'static str>,
    pub to_terminal: bool,
}

/// The bar, with the space under the composer: the Chat ⇄ Terminal switch, and
/// the status line once there is one.
pub(super) fn status_bar(
    ui: &mut egui::Ui,
    palette: &Palette,
    status: Option<&ClaudeStatus>,
) -> StatusBarOutput {
    egui::Panel::bottom(ui.id().with("chat_status"))
        .frame(egui::Frame::NONE)
        .resizable(false)
        .show_separator_line(false)
        .show_inside(ui, |ui| {
            column(ui, |ui| {
                ui.add_space(6.0);
                let output = row(ui, palette, status);
                ui.add_space(PAD);
                output
            })
        })
        .inner
}

fn row(ui: &mut egui::Ui, palette: &Palette, status: Option<&ClaudeStatus>) -> StatusBarOutput {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let model = status.and_then(|status| {
            let model = status.model.as_deref()?;
            model_pill(ui, palette, model, status.effort.as_deref())
        });
        let to_terminal = ui
            .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let to_terminal = view_switch(ui, palette, true);
                if let Some(status) = status {
                    if let Some(account) = &status.account {
                        account_badge(ui, palette, account);
                    }
                    context(ui, palette, status);
                }
                to_terminal
            })
            .inner;
        StatusBarOutput { model, to_terminal }
    })
    .inner
}

/// The model and its effort; a click opens the models to switch to.
fn model_pill(
    ui: &mut egui::Ui,
    palette: &Palette,
    model: &str,
    effort: Option<&str>,
) -> Option<&'static str> {
    let mut pill = pill_frame(palette.border_subtle).begin(ui);
    pill.content_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        icon(ui, Icon::Sparkle, palette.accent_ai);
        ui.label(small(model).color(palette.text_secondary));
        if let Some(effort) = effort {
            ui.label(small(&format!("· {effort}")).color(palette.text_muted));
        }
        icon(ui, Icon::ChevronDown, palette.text_muted);
    });
    if ui.rect_contains_pointer(pill.content_ui.min_rect()) {
        pill.frame.fill = palette.bg_surface_hover;
    }
    let response = pill
        .end(ui)
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(SWITCH_MODEL);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, SWITCH_MODEL));
    let mut picked = None;
    egui::Popup::menu(&response)
        .style(crate::theme::menu_style)
        .width(MENU_WIDTH)
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for choice in &MODEL_CHOICES {
                if model_row(ui, palette, choice, model.starts_with(choice.label)) {
                    picked = Some(choice.alias);
                }
            }
        });
    picked
}

/// The model's name over its description, a check on the session's; `true` when
/// clicked.
fn model_row(ui: &mut egui::Ui, palette: &Palette, choice: &ModelChoice, current: bool) -> bool {
    let (rect, response, hovered) = crate::ui::clickable(ui, MENU_ROW, true);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, current, choice.label)
    });
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, RADIUS_MENU_ITEM, palette.bg_surface_hover);
    }
    let left = rect.left() + MENU_INSET;
    painter.text(
        egui::pos2(left, rect.center().y - 1.0),
        egui::Align2::LEFT_BOTTOM,
        choice.label,
        egui::FontId::proportional(13.0),
        palette.text_primary,
    );
    painter.text(
        egui::pos2(left, rect.center().y + 1.0),
        egui::Align2::LEFT_TOP,
        choice.description,
        egui::FontId::proportional(11.5),
        palette.text_muted,
    );
    if current {
        let center = egui::pos2(rect.right() - MENU_INSET - 7.0, rect.center().y);
        paint_icon(painter, center, 14.0, Icon::Check, palette.accent);
    }
    response.clicked()
}

fn icon(ui: &mut egui::Ui, icon: Icon, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ICON, ICON), egui::Sense::hover());
    paint_icon(ui.painter(), rect.center(), ICON, icon, color);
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
    let hue = palette.git_conflict;
    pill_frame(hue.gamma_multiply(ACCOUNT_TINT_BORDER))
        .fill(hue.gamma_multiply(ACCOUNT_TINT))
        .show(ui, |ui| {
            ui.label(small(account).strong().color(hue));
        });
}

fn pill_frame(border: egui::Color32) -> egui::Frame {
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0_f32, border))
        .corner_radius(RADIUS_PILL)
        .inner_margin(egui::Margin::symmetric(10, 3))
}

fn small(text: &str) -> egui::RichText {
    egui::RichText::new(text).size(TEXT)
}
