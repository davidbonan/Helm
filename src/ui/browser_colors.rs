//! The browser's surfaces in its worktree's color (browser.md §4): the frame
//! around the page, and the light toolbar on it.

use std::f32::consts::{FRAC_PI_2, PI};

use crate::theme::{darken, WorktreeHue};
use crate::ui::with_alpha;

const TOOLBAR_INK: egui::Color32 = egui::Color32::from_rgb(21, 24, 42);
const CORNER_STEPS: u32 = 10;
const START_PAGE_SHADE: f32 = 0.66;
const SEARCH_SHADE: f32 = 0.84;

pub(super) struct BarColors {
    pub(super) fill: egui::Color32,
    pub(super) ink: egui::Color32,
    pub(super) secondary: egui::Color32,
    pub(super) muted: egui::Color32,
    pub(super) disabled: egui::Color32,
    pub(super) hover: egui::Color32,
    /// A text field set in the surface.
    pub(super) field: egui::Color32,
    pub(super) accent: egui::Color32,
}

impl BarColors {
    /// The dark surface around the page: white ink.
    pub(super) fn frame(hue: &WorktreeHue) -> Self {
        let white = |alpha| with_alpha(egui::Color32::WHITE, alpha);
        Self {
            fill: hue.frame,
            ink: egui::Color32::WHITE,
            secondary: white(217),
            muted: white(180),
            disabled: white(90),
            hover: white(43),
            field: white(38),
            accent: hue.toolbar,
        }
    }

    /// The light surface the shown tab and the address share.
    pub(super) fn toolbar(hue: &WorktreeHue) -> Self {
        let ink = |alpha| with_alpha(TOOLBAR_INK, alpha);
        Self {
            fill: hue.toolbar,
            ink: TOOLBAR_INK,
            secondary: ink(215),
            muted: ink(165),
            disabled: ink(80),
            hover: ink(23),
            field: egui::Color32::WHITE,
            accent: hue.frame,
        }
    }

    /// The start page's card: the frame darkened, its white ink kept.
    pub(super) fn start_page(hue: &WorktreeHue) -> Self {
        Self {
            fill: darken(hue.frame, START_PAGE_SHADE),
            hover: with_alpha(egui::Color32::WHITE, 22),
            field: darken(hue.frame, SEARCH_SHADE),
            secondary: with_alpha(egui::Color32::WHITE, 200),
            ..Self::frame(hue)
        }
    }

    /// The white card suggestions show on, whatever they hang from.
    pub(super) fn card(hue: &WorktreeHue) -> Self {
        Self {
            fill: egui::Color32::WHITE,
            hover: hue.toolbar,
            ..Self::toolbar(hue)
        }
    }
}

/// Paints `ground` over each of `corners` of `rect` outside its rounding.
pub(super) fn paint_corner_masks(
    painter: &egui::Painter,
    rect: egui::Rect,
    corners: egui::epaint::CornerRadiusF32,
    ground: egui::Color32,
) {
    for (corner, radius) in [
        (rect.left_top(), corners.nw),
        (rect.right_top(), corners.ne),
        (rect.right_bottom(), corners.se),
        (rect.left_bottom(), corners.sw),
    ] {
        if radius > 0.0 {
            let inward = rect.center() - corner;
            let to_center = egui::vec2(radius.copysign(inward.x), radius.copysign(inward.y));
            paint_corner(painter, corner, corner + to_center, ground);
        }
    }
}

/// What a right-angled `corner` keeps outside the arc drawn around `center`.
pub(super) fn paint_corner(
    painter: &egui::Painter,
    corner: egui::Pos2,
    center: egui::Pos2,
    color: egui::Color32,
) {
    let outward = corner - center;
    let radius = outward.x.abs();
    let start = match (outward.x < 0.0, outward.y < 0.0) {
        (true, true) => PI,
        (false, true) => 1.5 * PI,
        (false, false) => 0.0,
        (true, false) => FRAC_PI_2,
    };
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(corner, color);
    for step in 0..=CORNER_STEPS {
        let angle = start + FRAC_PI_2 * step as f32 / CORNER_STEPS as f32;
        mesh.colored_vertex(center + radius * egui::Vec2::angled(angle), color);
    }
    for step in 0..CORNER_STEPS {
        mesh.add_triangle(0, 1 + step, 2 + step);
    }
    painter.add(mesh);
}
