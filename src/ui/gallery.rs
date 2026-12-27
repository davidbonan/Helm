//! A chat's images (design-system.md §4, *Chat*): thumbnails in rows, one click away
//! from the viewer, a tile naming each one that cannot be shown.

use lucide_icons::Icon;

use crate::ui::embedded_images::{image_or_request, keep_in_view, MdImage};
use crate::ui::markdown::{open_image_viewer, QuietBlocks};
use crate::ui::paint_icon;

const ALONE: egui::Vec2 = egui::vec2(340.0, 220.0);
const AMONG_OTHERS: egui::Vec2 = egui::vec2(260.0, 150.0);
const GAP: f32 = 8.0;
const RADIUS: f32 = 14.0;
/// A small image keeps its shape: its corners round by this share of its side at most.
const RADIUS_SHARE: f32 = 0.18;
const TILE_HEIGHT: f32 = 34.0;
const TILE_RADIUS: f32 = 10.0;
const TILE_TEXT: f32 = 13.0;
const TILE_PADDING: f32 = 11.0;
const TILE_ICON: f32 = 14.0;

pub(crate) struct Picture {
    /// Where its bytes come from; `None` when no file is known.
    pub url: Option<String>,
    pub name: String,
}

enum Look {
    Image(egui::TextureHandle),
    /// Let go while out of view, on its way back.
    Returning,
    Tile(std::sync::Arc<egui::Galley>),
}

/// `pictures` in rows against the `align` side of the width `ui` has.
pub(crate) fn gallery(
    ui: &mut egui::Ui,
    tones: &QuietBlocks,
    pictures: &[Picture],
    align: egui::Align,
) {
    let width = ui.available_width();
    let most = if pictures.len() == 1 {
        ALONE
    } else {
        AMONG_OTHERS
    };
    let looks: Vec<(Look, egui::Vec2)> = pictures
        .iter()
        .map(|picture| look_of(ui, tones, picture, most.min(egui::vec2(width, most.y))))
        .collect();
    let sizes: Vec<egui::Vec2> = looks.iter().map(|(_, size)| *size).collect();
    let (places, height) = rows(&sizes, width, align);
    let (area, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    for (index, (picture, (look, size))) in pictures.iter().zip(looks).enumerate() {
        let rect = egui::Rect::from_min_size(area.min + places[index], size);
        let id = area_id(ui, index);
        match look {
            Look::Image(texture) => image(ui, tones, (picture, &texture), (rect, id)),
            Look::Returning => outline(ui, tones, rect, radius_of(rect)),
            Look::Tile(text) => tile(ui, tones, (picture, text), (rect, id)),
        }
        if let Some(url) = &picture.url {
            keep_in_view(ui, url, rect);
        }
    }
}

fn area_id(ui: &egui::Ui, index: usize) -> egui::Id {
    ui.next_auto_id().with(index)
}

fn look_of(
    ui: &egui::Ui,
    tones: &QuietBlocks,
    picture: &Picture,
    most: egui::Vec2,
) -> (Look, egui::Vec2) {
    let held = picture
        .url
        .as_deref()
        .map(|url| image_or_request(ui.ctx(), url));
    let text = match held {
        Some(MdImage::Ready(texture)) => {
            let size = thumbnail_size(texture.size_vec2(), most);
            return (Look::Image(texture), size);
        }
        Some(MdImage::Loading { size: Some(size) }) => {
            return (Look::Returning, thumbnail_size(size, most));
        }
        Some(MdImage::Failed(reason)) => format!("{}, {reason}", picture.name),
        Some(MdImage::Loading { size: None }) | None => picture.name.clone(),
    };
    let around = 2.0 * TILE_PADDING + TILE_ICON + 7.0;
    let mut job = egui::text::LayoutJob::simple_singleline(
        text,
        egui::FontId::proportional(TILE_TEXT),
        tones.muted,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(most.x - around);
    let galley = ui.painter().layout_job(job);
    let size = egui::vec2(galley.size().x + around, TILE_HEIGHT);
    (Look::Tile(galley), size)
}

fn thumbnail_size(size: egui::Vec2, most: egui::Vec2) -> egui::Vec2 {
    let size = size.max(egui::Vec2::splat(1.0));
    size * (most / size).min_elem().min(1.0)
}

fn radius_of(rect: egui::Rect) -> f32 {
    RADIUS.min(rect.size().min_elem() * RADIUS_SHARE)
}

/// Where each size goes, row after row within `width`, and the height they take.
fn rows(sizes: &[egui::Vec2], width: f32, align: egui::Align) -> (Vec<egui::Vec2>, f32) {
    let mut places: Vec<egui::Vec2> = Vec::with_capacity(sizes.len());
    let (mut top, mut start) = (0.0, 0);
    while start < sizes.len() {
        let mut end = start + 1;
        let mut taken = sizes[start].x;
        while end < sizes.len() && taken + GAP + sizes[end].x <= width {
            taken += GAP + sizes[end].x;
            end += 1;
        }
        let mut left = align.to_factor() * (width - taken);
        let mut height: f32 = 0.0;
        for size in &sizes[start..end] {
            places.push(egui::vec2(left, top));
            left += size.x + GAP;
            height = height.max(size.y);
        }
        top += height + GAP;
        start = end;
    }
    (places, (top - GAP).max(0.0))
}

fn image(
    ui: &mut egui::Ui,
    tones: &QuietBlocks,
    (picture, texture): (&Picture, &egui::TextureHandle),
    (rect, id): (egui::Rect, egui::Id),
) {
    let Some(url) = &picture.url else {
        return;
    };
    let response = ui
        .interact(rect, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(&picture.name);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, &picture.name));
    let radius = radius_of(rect);
    egui::Image::new(texture)
        .corner_radius(radius)
        .paint_at(ui, rect);
    outline(ui, tones, rect, radius);
    if response.clicked() {
        open_image_viewer(ui, url);
    }
}

fn tile(
    ui: &mut egui::Ui,
    tones: &QuietBlocks,
    (picture, text): (&Picture, std::sync::Arc<egui::Galley>),
    (rect, id): (egui::Rect, egui::Id),
) {
    let label = text.text().to_owned();
    let response = ui.interact(rect, id, egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &label));
    outline(ui, tones, rect, TILE_RADIUS);
    let middle = rect.center().y;
    let icon = egui::pos2(rect.left() + TILE_PADDING + TILE_ICON / 2.0, middle);
    paint_icon(ui.painter(), icon, TILE_ICON, Icon::Image, tones.muted);
    let start = egui::pos2(
        rect.right() - TILE_PADDING - text.size().x,
        middle - text.size().y / 2.0,
    );
    let elided = text.elided;
    ui.painter().galley(start, text, tones.muted);
    if elided {
        response.on_hover_text(&picture.name);
    }
}

/// A white image on a white canvas still has an edge.
fn outline(ui: &egui::Ui, tones: &QuietBlocks, rect: egui::Rect, radius: f32) {
    ui.painter().rect_stroke(
        rect,
        radius,
        egui::Stroke::new(1.0_f32, tones.hairline),
        egui::StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_past_the_width_starts_a_row_on_its_side() {
        let sizes = [(60.0, 40.0), (30.0, 50.0), (60.0, 20.0)].map(egui::Vec2::from);

        let (places, height) = rows(&sizes, 100.0, egui::Align::Max);

        let expected = [(2.0, 0.0), (70.0, 0.0), (40.0, 58.0)].map(egui::Vec2::from);
        assert_eq!(places, expected);
        assert_eq!(height, 78.0);
    }
}
