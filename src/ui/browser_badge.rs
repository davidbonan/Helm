//! The badge standing for a page in the browser's tabs, tiles and suggestions
//! (browser.md §10), and the elided line of text beside it.

use std::sync::Arc;

use lucide_icons::Icon;

use crate::theme::Palette;

const RADIUS_SCALE: f32 = 0.28;
const INITIAL_SCALE: f32 = 15.0 / 32.0;

pub(crate) struct Badge<'a> {
    pub(crate) center: egui::Pos2,
    pub(crate) size: f32,
    /// The page's host and port: its hue; empty for a tab without a page.
    pub(crate) site: &'a str,
    /// Its title, else host: its initial.
    pub(crate) name: &'a str,
    /// The site's icon (browser.md §10), drawn instead of the initial.
    pub(crate) icon: Option<egui::TextureId>,
}

/// The site's icon (a tile already, `favicons::tile_of`), else the name's initial on a hue drawn from
/// the site, else a globe.
pub(crate) fn paint_badge(painter: &egui::Painter, palette: &Palette, badge: &Badge<'_>) {
    let rect = egui::Rect::from_center_size(badge.center, egui::Vec2::splat(badge.size));
    let radius = egui::CornerRadius::same((RADIUS_SCALE * badge.size).round() as u8);
    if let Some(icon) = badge.icon {
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let tile = egui::epaint::RectShape::filled(rect, radius, egui::Color32::WHITE);
        painter.add(tile.with_texture(icon, uv));
        return;
    }
    if badge.site.is_empty() {
        painter.rect_filled(rect, radius, palette.text_muted);
        let globe = badge.size * 0.6;
        crate::ui::paint_icon(
            painter,
            badge.center,
            globe,
            Icon::Globe,
            egui::Color32::WHITE,
        );
        return;
    }
    painter.rect_filled(rect, radius, palette.avatar_fill(badge.site));
    let initial = badge
        .name
        .trim_start_matches("www.")
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(String::new, |initial| initial.to_uppercase().to_string());
    painter.text(
        badge.center,
        egui::Align2::CENTER_CENTER,
        initial,
        egui::FontId::proportional(badge.size * INITIAL_SCALE),
        egui::Color32::WHITE,
    );
}

/// One line of text, cut to `width`.
pub(crate) struct Line<'a> {
    pub(crate) text: &'a str,
    pub(crate) font: egui::FontId,
    pub(crate) color: egui::Color32,
    pub(crate) width: f32,
}

impl Line<'_> {
    pub(crate) fn galley(self, painter: &egui::Painter) -> Arc<egui::Galley> {
        let mut job =
            egui::text::LayoutJob::simple_singleline(self.text.to_owned(), self.font, self.color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(self.width.max(0.0));
        painter.layout_job(job)
    }

    /// From `left_center`, vertically centered on it; where it ends.
    pub(crate) fn paint(self, painter: &egui::Painter, left_center: egui::Pos2) -> f32 {
        let color = self.color;
        let galley = self.galley(painter);
        let end = left_center.x + galley.size().x;
        let at = egui::pos2(left_center.x, left_center.y - galley.size().y / 2.0);
        painter.galley(at, galley, color);
        end
    }
}
