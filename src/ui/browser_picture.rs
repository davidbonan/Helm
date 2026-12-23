//! A page's picture in a rounded frame (browser.md §7).

pub(super) struct Frame {
    pub(super) rect: egui::Rect,
    pub(super) radius: u8,
}

/// `texture` filling `frame` from its top-left corner, cut on the right or below.
pub(super) fn paint_from_top(ui: &egui::Ui, frame: &Frame, texture: &egui::TextureHandle) {
    let shape = frame.rect.aspect_ratio();
    let page = texture.aspect_ratio();
    let shown = egui::vec2((shape / page).min(1.0), (page / shape).min(1.0));
    let uv = egui::Rect::from_min_size(egui::Pos2::ZERO, shown);
    let image = egui::epaint::RectShape::filled(
        frame.rect,
        egui::CornerRadius::same(frame.radius),
        egui::Color32::WHITE,
    )
    .with_texture(texture.id(), uv);
    ui.painter().add(image);
}
