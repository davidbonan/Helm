//! `/resume` in the chat (conversation.md §14): the folder's other sessions over
//! the composer, filtered as typed; a pick types `/resume <id>`.

use std::time::SystemTime;

use lucide_icons::Icon;

use super::column;
use crate::conversation::resume::{resume_command, PastSession};
use crate::theme::{Palette, RADIUS_CARD, RADIUS_MENU_ITEM};
use crate::ui::paint_icon;

const LIST_MAX_H: f32 = 320.0;
/// Past this share of the chat's height, the list scrolls.
const LIST_MAX_SHARE: f32 = 0.45;
const ROW_H: f32 = 44.0;
const ROW_INSET: f32 = 10.0;
const CLOSE: f32 = 22.0;

/// The picker while it shows.
pub(super) struct SessionPicker {
    sessions: Vec<PastSession>,
    query: String,
    /// The row `Enter` picks, among the matches.
    highlighted: usize,
    /// The search field takes the keyboard on the frame the picker opens.
    focus: bool,
}

impl SessionPicker {
    pub(super) fn new(sessions: Vec<PastSession>) -> Self {
        Self {
            sessions,
            query: String::new(),
            highlighted: 0,
            focus: true,
        }
    }
}

/// What the user did in the picker this frame.
#[derive(Default)]
pub(super) struct PickerOutput {
    /// The message that resumes the picked session.
    pub resume: Option<String>,
    pub close: bool,
    /// The search field holds the keyboard.
    pub typing: bool,
}

pub(super) fn session_picker(
    ui: &mut egui::Ui,
    palette: &Palette,
    picker: &mut SessionPicker,
) -> PickerOutput {
    let mut output = PickerOutput::default();
    if picker.focus {
        ui.ctx().request_discard("the session picker opened");
    }
    let list_max_h = (ui.available_height() * LIST_MAX_SHARE).min(LIST_MAX_H);
    egui::Panel::bottom(ui.id().with("chat_sessions"))
        .frame(egui::Frame::NONE)
        .resizable(false)
        .show_separator_line(false)
        .show_inside(ui, |ui| {
            column(ui, |ui| {
                ui.add_space(4.0);
                egui::Frame::new()
                    .fill(palette.bg_surface)
                    .stroke(egui::Stroke::new(1.0_f32, palette.border_subtle))
                    .corner_radius(RADIUS_CARD)
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        output.close = header(ui, palette);
                        ui.add_space(8.0);
                        let keys = search(ui, palette, picker);
                        output.close |= keys.escape;
                        output.typing = keys.typing;
                        ui.add_space(6.0);
                        output.resume = list(ui, palette, picker, keys, list_max_h);
                    });
                ui.add_space(8.0);
            });
        });
    output
}

fn header(ui: &mut egui::Ui, palette: &Palette) -> bool {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Resume a session")
                .size(13.0)
                .strong()
                .color(palette.text_primary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (rect, response, hovered) =
                crate::ui::clickable(ui, egui::vec2(CLOSE, CLOSE), true);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Close (Esc)")
            });
            if hovered {
                ui.painter()
                    .rect_filled(rect, RADIUS_MENU_ITEM, palette.bg_surface_hover);
            }
            paint_icon(
                ui.painter(),
                rect.center(),
                14.0,
                Icon::X,
                palette.text_muted,
            );
            response.on_hover_text("Close (Esc)").clicked()
        })
        .inner
    })
    .inner
}

/// The keys the search field passes on to the list.
#[derive(Default, Clone, Copy)]
struct Keys {
    up: bool,
    down: bool,
    enter: bool,
    escape: bool,
    typing: bool,
}

fn search(ui: &mut egui::Ui, palette: &Palette, picker: &mut SessionPicker) -> Keys {
    let id = ui.id().with("chat_sessions_search");
    let focused = ui.memory(|memory| memory.has_focus(id));
    let consume = |ui: &mut egui::Ui, key| {
        focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key))
    };
    let keys = Keys {
        up: consume(ui, egui::Key::ArrowUp),
        down: consume(ui, egui::Key::ArrowDown),
        enter: consume(ui, egui::Key::Enter),
        // egui drops the field's focus on `Esc` before the field sees it.
        escape: ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)),
        typing: focused,
    };
    let field = egui::Frame::new()
        .stroke(egui::Stroke::new(1.0_f32, palette.border_input))
        .corner_radius(RADIUS_MENU_ITEM)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut picker.query)
                    .id(id)
                    .hint_text("Search sessions…")
                    .frame(egui::Frame::NONE)
                    .desired_width(f32::INFINITY),
            )
        })
        .inner;
    if field.changed() {
        picker.highlighted = 0;
    }
    if std::mem::take(&mut picker.focus) {
        field.request_focus();
    }
    keys
}

fn list(
    ui: &mut egui::Ui,
    palette: &Palette,
    picker: &mut SessionPicker,
    keys: Keys,
    max_h: f32,
) -> Option<String> {
    let matches: Vec<&PastSession> = picker
        .sessions
        .iter()
        .filter(|session| session.matches(&picker.query))
        .collect();
    if matches.is_empty() {
        let empty = if picker.sessions.is_empty() {
            "No other session in this folder"
        } else {
            "No session matches"
        };
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(empty)
                .size(12.0)
                .color(palette.text_muted),
        );
        return None;
    }
    let last = matches.len() - 1;
    if keys.down {
        picker.highlighted = (picker.highlighted + 1).min(last);
    }
    if keys.up {
        picker.highlighted = picker.highlighted.saturating_sub(1);
    }
    picker.highlighted = picker.highlighted.min(last);
    if keys.enter {
        return Some(resume_command(matches[picker.highlighted]));
    }
    let now = SystemTime::now();
    let height = (matches.len() as f32 * ROW_H).min(max_h);
    let mut picked = None;
    egui::ScrollArea::vertical()
        .id_salt("chat_sessions_list")
        .min_scrolled_height(height)
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (index, session) in matches.iter().enumerate() {
                let highlighted = index == picker.highlighted;
                let row = row(ui, palette, session, now, highlighted);
                if highlighted && (keys.up || keys.down) {
                    row.scroll_to_me(None);
                }
                if row.clicked() {
                    picked = Some(resume_command(session));
                }
            }
        });
    picked
}

/// The session's title over its age and branch.
fn row(
    ui: &mut egui::Ui,
    palette: &Palette,
    session: &PastSession,
    now: SystemTime,
    highlighted: bool,
) -> egui::Response {
    let size = egui::vec2(ui.available_width(), ROW_H);
    let (rect, response, hovered) = crate::ui::clickable(ui, size, true);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &session.title));
    let painter = ui.painter();
    if hovered || highlighted {
        painter.rect_filled(rect, RADIUS_MENU_ITEM, palette.bg_surface_hover);
    }
    let left = rect.left() + ROW_INSET;
    let width = rect.width() - 2.0 * ROW_INSET;
    let mut title = egui::text::LayoutJob::single_section(
        session.title.clone(),
        egui::TextFormat::simple(egui::FontId::proportional(13.0), palette.text_primary),
    );
    title.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let title = painter.layout_job(title);
    painter.galley(
        egui::pos2(left, rect.center().y - 1.0 - title.size().y),
        title,
        palette.text_primary,
    );
    painter.text(
        egui::pos2(left, rect.center().y + 2.0),
        egui::Align2::LEFT_TOP,
        session.age_and_branch(now),
        egui::FontId::proportional(11.5),
        palette.text_muted,
    );
    response
}
