//! A page's picture in a rounded frame (browser.md §7): its last snapshot from
//! the top, else its badge on a color of its own.

use crate::browser::url;
use crate::ui::browser_badge::{paint_badge, Badge};
use crate::ui::browser_panel::BrowserChrome;
use crate::ui::with_alpha;

const COVER_BADGE_SCALE: f32 = 0.42;
const COVER_BADGE_MAX: f32 = 48.0;

pub(super) struct Frame {
    pub(super) rect: egui::Rect,
    pub(super) radius: u8,
    /// Clockwise tilt, in radians.
    pub(super) angle: f32,
}

pub(super) struct Picture<'a> {
    pub(super) frame: Frame,
    pub(super) url: &'a str,
    pub(super) name: &'a str,
    /// The open tab's own snapshot, before the shot kept for its address.
    pub(super) snapshot: Option<&'a egui::TextureHandle>,
}

pub(super) fn paint_picture(ui: &egui::Ui, chrome: &BrowserChrome<'_>, picture: &Picture<'_>) {
    let frame = &picture.frame;
    let shadow = egui::Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: with_alpha(egui::Color32::BLACK, 76),
    };
    let radius = egui::CornerRadius::same(frame.radius);
    ui.painter().add(shadow.as_shape(frame.rect, radius));
    let shown = picture.snapshot.or_else(|| chrome.page_shot(picture.url));
    if let Some(texture) = shown {
        paint_from_top(ui, frame, texture);
        return;
    }
    let site = url::display_parts(picture.url).0;
    let ground =
        egui::epaint::RectShape::filled(frame.rect, radius, chrome.palette.avatar_fill(site));
    ui.painter().add(ground.with_angle(frame.angle));
    if frame.angle != 0.0 {
        return;
    }
    let badge = Badge {
        center: frame.rect.center(),
        size: (frame.rect.height() * COVER_BADGE_SCALE).min(COVER_BADGE_MAX),
        site,
        name: picture.name,
        icon: chrome.site_icon(picture.url),
    };
    paint_badge(ui.painter(), chrome.palette, &badge);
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
    if frame.angle == 0.0 {
        ui.painter().add(image);
        return;
    }
    // A tilted textured rect would tilt its outline alone.
    let mut mesh = egui::Mesh::with_texture(texture.id());
    egui::epaint::Tessellator::new(
        ui.ctx().pixels_per_point(),
        egui::epaint::TessellationOptions::default(),
        [1, 1],
        Vec::new(),
    )
    .tessellate_rect(&image, &mut mesh);
    mesh.rotate(
        egui::emath::Rot2::from_angle(frame.angle),
        frame.rect.center(),
    );
    ui.painter().add(mesh);
}
