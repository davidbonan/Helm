//! Under the composer, what Claude Code's status line shows (conversation.md §15):
//! model and effort, a click switching either; context, account.

use lucide_icons::Icon;

use super::{column, PAD};
use crate::agent_watch::claude_status::ClaudeStatus;
use crate::conversation::commands::{effort_command, model_command, EFFORT_CHOICES, MODEL_CHOICES};
use crate::theme::{Palette, RADIUS_MENU_ITEM, RADIUS_PILL};
use crate::ui::paint_icon;

const TEXT: f32 = 12.0;
const ICON: f32 = 12.0;
const METER: egui::Vec2 = egui::vec2(64.0, 6.0);
const SWITCH_MODEL: &str = "Switch model";
const SET_EFFORT: &str = "Set effort";
/// The pills before the session's first answer name what they switch.
const UNREAD_MODEL: &str = "Model";
const UNREAD_EFFORT: &str = "Effort";
const MODEL_MENU_WIDTH: f32 = 260.0;
/// Claude's effort descriptions run longer than its model ones.
const EFFORT_MENU_WIDTH: f32 = 400.0;
const MENU_ROW_HEIGHT: f32 = 40.0;
const MENU_INSET: f32 = 10.0;
const ACCOUNT_TINT: f32 = 0.14;
const ACCOUNT_TINT_BORDER: f32 = 0.45;

/// What the user did in the bar this frame.
pub(super) struct StatusBarOutput {
    /// The message a pick in the model or effort menu sends.
    pub command: Option<String>,
}

/// The bar, with the space under the composer: the status line once there is one.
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
        let Some(status) = status else {
            return StatusBarOutput { command: None };
        };
        let model = model_pill(ui, palette, status.model.as_deref());
        let effort = effort_pill(ui, palette, status.effort.as_deref());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(account) = &status.account {
                account_badge(ui, palette, account);
            }
            context(ui, palette, status);
        });
        StatusBarOutput {
            command: model.or(effort),
        }
    })
    .inner
}

/// A pill naming the session's setting, opening the choices to switch it to.
struct ChoicePill<'a> {
    icon: Icon,
    text: &'a str,
    hint: &'static str,
    menu_width: f32,
}

/// One choice of a pill's menu: its name over its description.
struct Choice {
    label: &'static str,
    description: &'static str,
    current: bool,
}

/// The model; a click opens the models to switch to, `/model <alias>` the pick.
fn model_pill(ui: &mut egui::Ui, palette: &Palette, model: Option<&str>) -> Option<String> {
    let pill = ChoicePill {
        icon: Icon::Sparkle,
        text: model.unwrap_or(UNREAD_MODEL),
        hint: SWITCH_MODEL,
        menu_width: MODEL_MENU_WIDTH,
    };
    let choices = MODEL_CHOICES.iter().map(|choice| Choice {
        label: choice.label,
        description: choice.description,
        current: model.is_some_and(|model| model.starts_with(choice.label)),
    });
    let picked = choice_pill(ui, palette, &pill, choices)?;
    Some(model_command(MODEL_CHOICES[picked].alias))
}

/// The effort; a click opens the levels to set, `/effort <level>` the pick.
fn effort_pill(ui: &mut egui::Ui, palette: &Palette, effort: Option<&str>) -> Option<String> {
    let pill = ChoicePill {
        icon: Icon::Gauge,
        text: effort.unwrap_or(UNREAD_EFFORT),
        hint: SET_EFFORT,
        menu_width: EFFORT_MENU_WIDTH,
    };
    let choices = EFFORT_CHOICES.iter().map(|choice| Choice {
        label: choice.level,
        description: choice.description,
        current: effort == Some(choice.level),
    });
    let picked = choice_pill(ui, palette, &pill, choices)?;
    Some(effort_command(EFFORT_CHOICES[picked].level))
}

/// The pill and its menu; the index of the choice clicked.
fn choice_pill(
    ui: &mut egui::Ui,
    palette: &Palette,
    pill: &ChoicePill,
    choices: impl Iterator<Item = Choice>,
) -> Option<usize> {
    let mut frame = pill_frame(palette.border_subtle).begin(ui);
    frame.content_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        icon(ui, pill.icon, palette.accent_ai);
        ui.label(small(pill.text).color(palette.text_secondary));
        icon(ui, Icon::ChevronDown, palette.text_muted);
    });
    if ui.rect_contains_pointer(frame.content_ui.min_rect()) {
        frame.frame.fill = palette.bg_surface_hover;
    }
    let response = frame
        .end(ui)
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(pill.hint);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, pill.hint));
    let mut picked = None;
    egui::Popup::menu(&response)
        .style(crate::theme::menu_style)
        .width(pill.menu_width)
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (index, choice) in choices.enumerate() {
                if choice_row(ui, palette, &choice, pill.menu_width) {
                    picked = Some(index);
                }
            }
        });
    picked
}

/// The choice's name over its description, a check on the session's; `true` when
/// clicked.
fn choice_row(ui: &mut egui::Ui, palette: &Palette, choice: &Choice, width: f32) -> bool {
    let size = egui::vec2(width, MENU_ROW_HEIGHT);
    let (rect, response, hovered) = crate::ui::clickable(ui, size, true);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, choice.current, choice.label)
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
    if choice.current {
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
