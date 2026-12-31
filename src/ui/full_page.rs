//! A page over the whole window (preferences.md §3): a fixed nav on the left, a centered
//! column that scrolls, and, for a page with steps, a footer for what moves it on.

use super::{clickable, paint_icon, TITLEBAR_HEIGHT};
use crate::theme::{medium_family, Palette};

const NAV_WIDTH: f32 = 240.0;
const NAV_PAD: f32 = 12.0;
const NAV_ROW_HEIGHT: f32 = 32.0;
const NAV_ROW_RADIUS: u8 = 7;
const NAV_ROW_GAP: f32 = 2.0;
const NAV_ICON_SIZE: f32 = 15.0;
const NAV_LABEL_SIZE: f32 = 13.0;
const NAV_SECTIONS_GAP: f32 = 24.0;
pub(super) const TITLE_SIZE: f32 = 24.0;
pub(super) const TITLE_GAP: f32 = 24.0;
const CONTENT_PAD_X: f32 = 32.0;
const CONTENT_PAD_Y: f32 = 40.0;
const CONTENT_MAX_WIDTH: f32 = 640.0;
const FOOTER_HEIGHT: f32 = 64.0;

pub(super) struct FullPage {
    nav: egui::Rect,
    content: egui::Rect,
}

impl FullPage {
    pub fn over(ui: &egui::Ui, palette: &Palette) -> Self {
        let rect = ui.available_rect_before_wrap();
        let split_x = rect.left() + NAV_WIDTH;
        let nav = rect.with_max_x(split_x);
        let content = rect.with_min_x(split_x);
        ui.painter().rect_filled(nav, 0, palette.bg_sidebar);
        ui.painter().rect_filled(content, 0, palette.bg_canvas);
        ui.painter().vline(
            split_x,
            rect.y_range(),
            egui::Stroke::new(1.0_f32, palette.border_subtle),
        );
        Self { nav, content }
    }

    /// The nav, *Back to app* above its rows; `true` when it was clicked.
    pub fn nav(
        &self,
        ui: &mut egui::Ui,
        palette: &Palette,
        rows: impl FnOnce(&mut egui::Ui),
    ) -> bool {
        // The nav occupies the top-left corner: its content sits under the macOS traffic lights.
        let inner = egui::Rect::from_min_max(
            egui::pos2(
                self.nav.left() + NAV_PAD,
                self.nav.top() + f32::from(TITLEBAR_HEIGHT),
            ),
            self.nav.max - egui::Vec2::splat(NAV_PAD),
        );
        let mut nav = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        nav.spacing_mut().item_spacing.y = NAV_ROW_GAP;
        let back = nav_row(
            &mut nav,
            palette,
            lucide_icons::Icon::ArrowLeft,
            "Back to app",
            false,
        );
        nav.add_space(NAV_SECTIONS_GAP);
        rows(&mut nav);
        back.clicked()
    }

    /// Column bounded (~640pt) and **centered** in the content zone — it floats at the
    /// center full-screen instead of staying anchored left; the `min` bounds by the real
    /// space at widths near the minimum.
    fn column(&self) -> egui::Rangef {
        let width = CONTENT_MAX_WIDTH.min(self.content.width() - 2.0 * CONTENT_PAD_X);
        let center = self.content.center().x;
        egui::Rangef::new(center - width / 2.0, center + width / 2.0)
    }

    pub fn content(&self, ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
        // The scroll area spans the whole content zone, so its bar sits on the
        // window's edge rather than against the cards.
        let mut content = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(self.content)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        // The scroll's fade spills past its area, over the lines around it.
        content.set_clip_rect(self.content.shrink(1.0));
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(&mut content, |ui| {
                let column = egui::Rect::from_x_y_ranges(
                    self.column(),
                    ui.available_rect_before_wrap().y_range(),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
                    ui.set_width(ui.available_width());
                    ui.add_space(CONTENT_PAD_Y);
                    contents(ui);
                    ui.add_space(CONTENT_PAD_Y);
                });
            });
    }

    /// Takes the bottom of the content zone, laid out from the right.
    pub fn footer(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        contents: impl FnOnce(&mut egui::Ui),
    ) {
        let top = self.content.bottom() - FOOTER_HEIGHT;
        let footer = self.content.with_min_y(top);
        self.content.set_bottom(top);
        ui.painter().hline(
            footer.x_range(),
            top,
            egui::Stroke::new(1.0_f32, palette.border_subtle),
        );
        let mut inner = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_x_y_ranges(self.column(), footer.y_range()))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        contents(&mut inner);
    }
}

/// Title leading the content column (preferences.md §3): ~24pt weight-500 `text.primary`.
pub(super) fn page_title(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(TITLE_SIZE)
            .family(medium_family(ui.ctx()))
            .color(palette.text_primary),
    );
}

/// Page nav row: Lucide icon + label, active `accent.subtle` + `accent`
/// (design-system §4).
pub(super) fn nav_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: lucide_icons::Icon,
    label: &str,
    selected: bool,
) -> egui::Response {
    let size = egui::vec2(ui.available_width(), NAV_ROW_HEIGHT);
    let (rect, response, hovered) = clickable(ui, size, true);
    let fill = if selected {
        Some(palette.accent_subtle)
    } else if hovered {
        Some(palette.bg_surface_hover)
    } else {
        None
    };
    if let Some(fill) = fill {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(NAV_ROW_RADIUS), fill);
    }
    let color = if selected {
        palette.accent
    } else {
        palette.text_secondary
    };
    paint_icon(
        ui.painter(),
        egui::pos2(rect.left() + NAV_PAD + NAV_ICON_SIZE / 2.0, rect.center().y),
        NAV_ICON_SIZE,
        icon,
        color,
    );
    ui.painter().text(
        egui::pos2(rect.left() + NAV_PAD + NAV_ICON_SIZE + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(NAV_LABEL_SIZE),
        color,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, label)
    });
    response
}
