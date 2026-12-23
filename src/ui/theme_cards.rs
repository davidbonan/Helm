//! The theme picker of the Appearance section (preferences.md §4): one card per preset
//! of a mode, each a miniature of helm painted in that preset's own colors.

use crate::theme::{self, Palette, ThemePreset, PRESETS, RADIUS_BUTTON, RADIUS_PILL};
use crate::ui::{clickable, paint_icon, with_alpha};

const COLUMNS: usize = 3;
const GAP: f32 = 12.0;
const PREVIEW_HEIGHT: f32 = 84.0;
const CAPTION_HEIGHT: f32 = 32.0;
const CAPTION_PAD_X: f32 = 10.0;
const NAME_SIZE: f32 = 12.5;
const CHECK_SIZE: f32 = 13.0;
const SELECTED_BORDER: f32 = 2.0;

const SIDEBAR_SHARE: f32 = 0.32;
const MINIATURE_PAD: f32 = 9.0;
const STROKE_HEIGHT: f32 = 4.0;
const STROKE_PITCH: f32 = 12.0;
const ROW_WASH_ALPHA: u8 = 40;

/// Cards of every preset of one mode, `selected_id`'s marked. An unknown id marks Helm,
/// the preset it resolves to.
pub struct ThemeCards<'a> {
    dark: bool,
    selected_id: &'a str,
}

impl<'a> ThemeCards<'a> {
    pub fn new(dark: bool, selected_id: &'a str) -> Self {
        Self { dark, selected_id }
    }

    /// Returns the id clicked, only when it differs from the selected one.
    pub fn show(self, ui: &mut egui::Ui, palette: &Palette) -> Option<&'static str> {
        let selected = theme::preset(self.selected_id, self.dark);
        let presets: Vec<&'static ThemePreset> =
            PRESETS.iter().filter(|p| p.dark == self.dark).collect();
        let width = (ui.available_width() - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32;
        let size = egui::vec2(width, PREVIEW_HEIGHT + CAPTION_HEIGHT);
        let mut picked = None;
        ui.spacing_mut().item_spacing = egui::Vec2::splat(GAP);
        for row in presets.chunks(COLUMNS) {
            ui.horizontal(|ui| {
                for preset in row {
                    let is_selected = preset.id == selected.id;
                    if theme_card(ui, palette, preset, size, is_selected).clicked() && !is_selected
                    {
                        picked = Some(preset.id);
                    }
                }
            });
        }
        picked
    }
}

fn theme_card(
    ui: &mut egui::Ui,
    palette: &Palette,
    preset: &ThemePreset,
    size: egui::Vec2,
    selected: bool,
) -> egui::Response {
    let (rect, response, hovered) = clickable(ui, size, true);
    let radius = egui::CornerRadius::same(RADIUS_PILL);
    let (preview, caption) = rect.split_top_bottom_at_y(rect.top() + PREVIEW_HEIGHT);
    let fill = if hovered {
        palette.bg_surface_hover
    } else {
        palette.bg_surface
    };
    ui.painter().rect_filled(rect, radius, fill);
    paint_miniature(ui.painter(), preview, &preset.palette);
    let border = if selected {
        egui::Stroke::new(SELECTED_BORDER, palette.accent)
    } else if response.has_focus() {
        egui::Stroke::new(1.0_f32, palette.accent)
    } else if hovered {
        egui::Stroke::new(1.0_f32, palette.border_input)
    } else {
        egui::Stroke::new(1.0_f32, palette.border_subtle)
    };
    ui.painter()
        .rect_stroke(rect, radius, border, egui::StrokeKind::Inside);
    paint_caption(ui.painter(), palette, caption, preset.name, selected);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, selected, preset.name)
    });
    response
}

fn paint_caption(
    painter: &egui::Painter,
    palette: &Palette,
    caption: egui::Rect,
    name: &str,
    selected: bool,
) {
    let ink = if selected {
        palette.text_primary
    } else {
        palette.text_secondary
    };
    painter.text(
        caption.left_center() + egui::vec2(CAPTION_PAD_X, 0.0),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(NAME_SIZE),
        ink,
    );
    if selected {
        let center = caption.right_center() - egui::vec2(CAPTION_PAD_X + CHECK_SIZE / 2.0, 0.0);
        paint_icon(
            painter,
            center,
            CHECK_SIZE,
            lucide_icons::Icon::Check,
            palette.accent,
        );
    }
}

/// The app in small, in the preset's own colors: a sidebar with its active row, then
/// text, a link and a diff on the canvas.
fn paint_miniature(painter: &egui::Painter, rect: egui::Rect, preset: &Palette) {
    let top = |nw, ne| egui::CornerRadius {
        nw,
        ne,
        sw: 0,
        se: 0,
    };
    painter.rect_filled(rect, top(RADIUS_PILL, RADIUS_PILL), preset.bg_canvas);
    let (sidebar, canvas) = rect.split_left_right_at_x(rect.left() + rect.width() * SIDEBAR_SHARE);
    painter.rect_filled(sidebar, top(RADIUS_PILL, 0), preset.bg_sidebar);
    painter.vline(
        sidebar.right(),
        sidebar.y_range(),
        egui::Stroke::new(1.0_f32, preset.border_subtle),
    );

    let nav = Strokes::inside(sidebar);
    nav.wash(painter, 1, preset.accent_subtle);
    nav.paint(painter, 0, &[(0.55, preset.text_muted)]);
    nav.paint(painter, 1, &[(0.8, preset.accent)]);
    nav.paint(painter, 2, &[(0.7, preset.text_secondary)]);
    nav.paint(painter, 3, &[(0.6, preset.text_secondary)]);

    let page = Strokes::inside(canvas);
    page.wash(painter, 3, with_alpha(preset.git_deleted, ROW_WASH_ALPHA));
    page.wash(painter, 4, with_alpha(preset.git_added, ROW_WASH_ALPHA));
    page.paint(painter, 0, &[(0.45, preset.text_primary)]);
    page.paint(
        painter,
        1,
        &[(0.5, preset.text_secondary), (0.25, preset.accent)],
    );
    page.paint(painter, 2, &[(0.35, preset.text_muted)]);
    page.paint(
        painter,
        3,
        &[(0.08, preset.git_deleted), (0.45, preset.text_secondary)],
    );
    page.paint(
        painter,
        4,
        &[(0.08, preset.git_added), (0.6, preset.text_secondary)],
    );
}

/// Lines of text reduced to strokes, on a fixed pitch inside one zone of the miniature.
struct Strokes {
    area: egui::Rect,
}

impl Strokes {
    fn inside(zone: egui::Rect) -> Self {
        Self {
            area: zone.shrink(MINIATURE_PAD),
        }
    }

    fn line_center(&self, line: usize) -> f32 {
        self.area.top() + STROKE_PITCH * (line as f32 + 0.5)
    }

    /// Left to right on `line`, each stroke a share of the zone's width.
    fn paint(&self, painter: &egui::Painter, line: usize, strokes: &[(f32, egui::Color32)]) {
        let mut left = self.area.left();
        for (share, color) in strokes {
            let stroke = egui::Rect::from_min_size(
                egui::pos2(left, self.line_center(line) - STROKE_HEIGHT / 2.0),
                egui::vec2(self.area.width() * share, STROKE_HEIGHT),
            );
            painter.rect_filled(stroke, STROKE_HEIGHT / 2.0, *color);
            left = stroke.right() + STROKE_HEIGHT;
        }
    }

    fn wash(&self, painter: &egui::Painter, line: usize, color: egui::Color32) {
        let row = egui::Rect::from_center_size(
            egui::pos2(self.area.center().x, self.line_center(line)),
            egui::vec2(self.area.width() + STROKE_HEIGHT * 2.0, STROKE_PITCH),
        );
        painter.rect_filled(row, f32::from(RADIUS_BUTTON) / 2.0, color);
    }
}
