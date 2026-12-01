//! A query field painted in a given rect: search glyph, text, clear button once
//! there is text to clear. The PR list's search (pull-requests.md §5), the files
//! sidebar's (files.md §3.2).

use lucide_icons::Icon;

use crate::theme::{Palette, RADIUS_BUTTON};
use crate::ui::paint_icon;

const ICON_SIZE: f32 = 15.0;
const CLEAR_HIT: f32 = 24.0;
const TEXT_SIZE: f32 = 12.0;
const PAD_X: f32 = 10.0;
const ICON_GAP: f32 = 6.0;
const CLEAR_PAD: f32 = 8.0;

pub struct SearchField<'a> {
    pub rect: egui::Rect,
    /// The text edit's own id, for callers that read or move its focus.
    pub id: egui::Id,
    pub hint: &'a str,
}

impl SearchField<'_> {
    /// The text edit's response.
    pub fn show(self, ui: &mut egui::Ui, palette: &Palette, query: &mut String) -> egui::Response {
        let rect = self.rect;
        ui.painter()
            .rect_filled(rect, RADIUS_BUTTON, palette.bg_canvas);
        ui.painter().rect_stroke(
            rect,
            RADIUS_BUTTON,
            egui::Stroke::new(1.0_f32, palette.border_subtle),
            egui::StrokeKind::Inside,
        );
        paint_icon(
            ui.painter(),
            egui::pos2(rect.left() + PAD_X + ICON_SIZE / 2.0, rect.center().y),
            ICON_SIZE,
            Icon::Search,
            palette.text_muted,
        );
        // The clear affordance only appears once there is something to clear, so the field
        // reads as a plain input at rest.
        let mut field_right = rect.right() - CLEAR_PAD;
        if !query.is_empty() {
            let hit = self.clear_button(ui, palette, query);
            field_right = hit.left() - 4.0;
        }
        let field = egui::Rect::from_x_y_ranges(
            egui::Rangef::new(rect.left() + PAD_X + ICON_SIZE + ICON_GAP, field_right),
            rect.y_range(),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(field)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        child.visuals_mut().extreme_bg_color = egui::Color32::TRANSPARENT;
        child.add(
            egui::TextEdit::singleline(query)
                .id(self.id)
                .frame(egui::Frame::NONE)
                .desired_width(field.width())
                .font(egui::FontId::proportional(TEXT_SIZE))
                .text_color(palette.text_primary)
                .hint_text(
                    egui::RichText::new(self.hint)
                        .size(TEXT_SIZE)
                        .color(palette.text_muted),
                ),
        )
    }

    /// Returns its hit rect.
    fn clear_button(&self, ui: &mut egui::Ui, palette: &Palette, query: &mut String) -> egui::Rect {
        let hit = egui::Rect::from_center_size(
            egui::pos2(
                self.rect.right() - CLEAR_PAD - ICON_SIZE / 2.0,
                self.rect.center().y,
            ),
            egui::Vec2::splat(CLEAR_HIT),
        );
        let clear = ui.interact(hit, self.id.with("clear"), egui::Sense::click());
        let ink = if clear.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            palette.text_primary
        } else {
            palette.text_muted
        };
        paint_icon(ui.painter(), hit.center(), ICON_SIZE, Icon::X, ink);
        clear.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Clear search")
        });
        if clear.clicked() {
            query.clear();
        }
        hit
    }
}
