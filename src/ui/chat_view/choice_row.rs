//! An option of a question: its radio or checkbox, its label over its description,
//! the whole row clickable.

use lucide_icons::Icon;

use crate::theme::Palette;
use crate::ui::paint_icon;
use crate::ui::tones::Tones;

const OUTER: f32 = 8.0;
const PADDING: egui::Vec2 = egui::vec2(9.0, 8.0);
const RADIUS: f32 = 10.0;
const MARK: f32 = 16.0;
const MARK_GAP: f32 = 12.0;
const CHECKBOX_RADIUS: f32 = 4.5;
const LABEL: f32 = 14.5;
const DESCRIPTION: f32 = 13.0;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum ChoiceMark {
    Radio,
    Checkbox,
}

pub(super) struct ChoiceRow<'a> {
    pub mark: ChoiceMark,
    pub label: &'a str,
    pub description: &'a str,
    pub picked: bool,
}

impl ChoiceRow<'_> {
    /// Where the labels start, from the surface's edge.
    pub const LABEL_INSET: f32 = OUTER + PADDING.x + MARK + MARK_GAP;

    pub fn show(&self, ui: &mut egui::Ui, palette: &Palette, index: usize) -> egui::Response {
        let tones = Tones::of(palette);
        let width = ui.available_width() - 2.0 * OUTER;
        let text_width = width - 2.0 * PADDING.x - MARK - MARK_GAP;
        let ink = if self.picked {
            palette.text_primary
        } else {
            tones.body
        };
        let label = ui.painter().layout(
            self.label.to_owned(),
            egui::FontId::proportional(LABEL),
            ink,
            text_width,
        );
        let description = (!self.description.is_empty()).then(|| {
            ui.painter().layout(
                self.description.to_owned(),
                egui::FontId::proportional(DESCRIPTION),
                tones.muted,
                text_width,
            )
        });
        let described = description
            .as_ref()
            .map_or(0.0, |galley| galley.size().y + 2.0);
        let height = label.size().y + described + 2.0 * PADDING.y;
        let (slot, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), height),
            egui::Sense::hover(),
        );
        let rect = slot.shrink2(egui::vec2(OUTER, 0.0));
        let response = ui
            .interact(rect, ui.id().with(("choice", index)), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let role = match self.mark {
            ChoiceMark::Radio => egui::WidgetType::RadioButton,
            ChoiceMark::Checkbox => egui::WidgetType::Checkbox,
        };
        response.widget_info(|| egui::WidgetInfo::selected(role, true, self.picked, self.label));
        if self.picked || response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect, RADIUS, tones.tint);
        }
        let text = rect.min + PADDING + egui::vec2(MARK + MARK_GAP, 0.0);
        let first_line = label.rows.first().map_or(LABEL, |row| row.height());
        let mark = rect.min + PADDING + egui::vec2(MARK / 2.0, first_line / 2.0);
        self.paint_mark(ui.painter(), palette, mark);
        let below = text + egui::vec2(0.0, label.size().y + 2.0);
        ui.painter().galley(text, label, ink);
        if let Some(description) = description {
            let at = egui::Rect::from_min_size(below, description.size());
            // Its own `Ui`: `put` would move the next row up to the description's end.
            ui.new_child(egui::UiBuilder::new().max_rect(at))
                .add(egui::Label::new(description).selectable(false));
        }
        response
    }

    fn paint_mark(&self, painter: &egui::Painter, palette: &Palette, center: egui::Pos2) {
        let outline = egui::Stroke::new(1.5_f32, Tones::of(palette).muted.gamma_multiply(0.75));
        let square = egui::Rect::from_center_size(center, egui::Vec2::splat(MARK));
        match (self.mark, self.picked) {
            (ChoiceMark::Radio, true) => {
                painter.circle_filled(center, MARK / 2.0, palette.accent);
                painter.circle_filled(center, 3.0, egui::Color32::WHITE);
            }
            (ChoiceMark::Radio, false) => {
                painter.circle_stroke(center, MARK / 2.0 - 0.75, outline);
            }
            (ChoiceMark::Checkbox, true) => {
                painter.rect_filled(square, CHECKBOX_RADIUS, palette.accent);
                paint_icon(painter, center, 12.0, Icon::Check, egui::Color32::WHITE);
            }
            (ChoiceMark::Checkbox, false) => {
                painter.rect_stroke(square, CHECKBOX_RADIUS, outline, egui::StrokeKind::Inside);
            }
        }
    }
}
