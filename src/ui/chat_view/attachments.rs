//! The images a draft carries, over its text: each a tile, taken out by its cross.

use lucide_icons::Icon;

use super::links::image_url;
use super::surface::INSET;
use crate::conversation::draft::Draft;
use crate::theme::Palette;
use crate::ui::embedded_images::{image_or_request, keep_in_view, MdImage};
use crate::ui::paint_icon;
use crate::ui::tones::Tones;

const TILE: f32 = 64.0;
const RADIUS: u8 = 10;
const GAP: f32 = 8.0;
const CROSS: f32 = 18.0;

pub(super) fn attached_images(ui: &mut egui::Ui, palette: &Palette, draft: &mut Draft) {
    let tiles: Vec<(usize, String)> = draft
        .attached_images()
        .map(|(index, path)| (index, image_url(path)))
        .collect();
    if tiles.is_empty() {
        return;
    }
    let mut removed = None;
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: INSET as i8,
            right: INSET as i8,
            top: 12,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::splat(GAP);
                for (index, url) in &tiles {
                    if tile(ui, palette, *index, url) {
                        removed = Some(*index);
                    }
                }
            });
        });
    if let Some(index) = removed {
        draft.detach_image(index);
    }
}

/// The image's middle square, filling `rect`.
fn cropped(ui: &egui::Ui, texture: &egui::TextureHandle, rect: egui::Rect) {
    let size = texture.size_vec2();
    let shown = egui::Vec2::splat(size.min_elem()) / size;
    let uv = egui::Rect::from_center_size(egui::pos2(0.5, 0.5), shown);
    egui::Image::new(texture)
        .uv(uv)
        .corner_radius(RADIUS)
        .paint_at(ui, rect);
}

/// `true` when its cross is clicked.
fn tile(ui: &mut egui::Ui, palette: &Palette, index: usize, url: &str) -> bool {
    let tones = Tones::of(palette);
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(TILE), egui::Sense::hover());
    ui.painter().rect_filled(rect, RADIUS, tones.tint);
    match image_or_request(ui.ctx(), url) {
        MdImage::Ready(texture) => cropped(ui, &texture, rect),
        _ => paint_icon(ui.painter(), rect.center(), 18.0, Icon::Image, tones.muted),
    }
    keep_in_view(ui, url, rect);
    ui.painter().rect_stroke(
        rect,
        RADIUS,
        egui::Stroke::new(1.0_f32, tones.hairline),
        egui::StrokeKind::Inside,
    );
    let corner = egui::pos2(rect.right() - CROSS - 4.0, rect.top() + 4.0);
    let cross = egui::Rect::from_min_size(corner, egui::Vec2::splat(CROSS));
    let response = ui
        .interact(
            cross,
            ui.id().with(("remove_image", index)),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        let label = format!("Remove image {}", index + 1);
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label)
    });
    let painter = ui.painter();
    painter.circle_filled(
        cross.center(),
        CROSS / 2.0,
        egui::Color32::from_black_alpha(190),
    );
    paint_icon(painter, cross.center(), 11.0, Icon::X, egui::Color32::WHITE);
    response.clicked()
}
