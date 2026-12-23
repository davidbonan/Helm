//! A row of the chat's lists and menus: a name, then what it is, muted.

use lucide_icons::Icon;

use super::surface::MENU_ROW_RADIUS;
use crate::theme::Palette;
use crate::ui::paint_icon;
use crate::ui::tones::Tones;

pub(super) const ROW_HEIGHT: f32 = 32.0;
const PADDING: f32 = 10.0;
const NAME: f32 = 13.5;
const DETAIL: f32 = 13.0;
const GAP: f32 = 11.0;
const CHECK: f32 = 14.0;

#[derive(Clone, Copy, Default)]
pub(super) struct MenuRow<'a> {
    pub name: &'a str,
    pub detail: &'a str,
    /// The row the keyboard takes.
    pub highlighted: bool,
    /// The session's own choice, ticked.
    pub current: bool,
}

impl MenuRow<'_> {
    pub fn show(self, ui: &mut egui::Ui, palette: &Palette) -> egui::Response {
        let tones = Tones::of(palette);
        let size = egui::vec2(ui.available_width(), ROW_HEIGHT);
        let (rect, response, hovered) = crate::ui::clickable(ui, size, true);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, self.current, self.name)
        });
        let painter = ui.painter();
        if hovered || self.highlighted {
            painter.rect_filled(rect, MENU_ROW_RADIUS, tones.tint);
        }
        let mut text = rect.shrink2(egui::vec2(PADDING, 0.0));
        if self.current {
            let center = egui::pos2(text.right() - CHECK / 2.0, rect.center().y);
            paint_icon(painter, center, CHECK, Icon::Check, palette.accent);
            text.max.x -= CHECK + GAP;
        }
        let name = painter.text(
            text.left_center(),
            egui::Align2::LEFT_CENTER,
            self.name,
            egui::FontId::proportional(NAME),
            palette.text_primary,
        );
        let detail = text.with_min_x((name.right() + GAP).min(text.right()));
        let label = egui::RichText::new(self.detail)
            .size(DETAIL)
            .color(tones.muted);
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(detail)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| ui.add(egui::Label::new(label).selectable(false).truncate()),
        );
        response
    }
}
