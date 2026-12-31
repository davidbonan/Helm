//! The window's islands (design-system §4): the workspace and each right sidebar are
//! rounded blocks standing on the window's ground, and the sidebar's active entry
//! is a tab opening onto the workspace.

use std::f32::consts::{FRAC_PI_2, PI};

use super::browser_colors::paint_corner_masks;
use crate::theme::Palette;

/// Ground left between two islands, and between them and the window's edges.
pub(super) const GAP: f32 = 10.0;
/// Each side's part of the ground between two islands, their resize edge in the middle.
pub(super) const HALF_GAP: f32 = GAP / 2.0;
pub(super) const RADIUS: f32 = 14.0;
pub(super) const BORDER: f32 = 1.0;
/// Rounding of a rectangle filling an island up to its border.
const INNER_RADIUS: f32 = RADIUS - BORDER;
/// Rounding of the worktree tab's closed end.
const TAB_RADIUS: f32 = 18.0;
/// Reach of the curves joining the worktree tab to the workspace.
const TAB_FLARE: f32 = 16.0;
const ARC_STEPS: usize = 12;

/// Paints `contents` on an island filling `ui`; what overflows is cut at its edge.
pub(super) fn show(ui: &mut egui::Ui, palette: &Palette, contents: impl FnOnce(&mut egui::Ui)) {
    let island = ui.available_rect_before_wrap();
    ui.painter().rect_filled(island, RADIUS, palette.bg_canvas);
    let inside = island.shrink(BORDER);
    let mut contents_ui = ui.new_child(egui::UiBuilder::new().max_rect(inside));
    contents_ui.set_clip_rect(inside.intersect(ui.clip_rect()));
    contents(&mut contents_ui);
    ui.advance_cursor_after_rect(island);
    paint_edge(ui, palette, island);
}

/// Rounds an island over its contents, which paint square corners.
fn paint_edge(ui: &egui::Ui, palette: &Palette, island: egui::Rect) {
    // The second pass ends under the border, whose soft edge would let the contents show.
    for inset in [0.0, BORDER / 2.0] {
        paint_corner_masks(
            ui.painter(),
            island.shrink(inset),
            egui::epaint::CornerRadiusF32::same(RADIUS - inset),
            palette.bg_sidebar,
        );
    }
    ui.painter()
        .rect_stroke(island, RADIUS, border(palette), egui::StrokeKind::Inside);
}

/// The sidebar's active entry (a worktree with its open agent list, Agents or Pull Requests),
/// reaching the sidebar's right edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SidebarTab {
    pub rect: egui::Rect,
    /// The part of the window its list shows through.
    pub clip: egui::Rect,
}

impl SidebarTab {
    /// The tab's ground, open on its right side.
    pub(super) fn shape(&self, palette: &Palette) -> egui::Shape {
        let rect = self.rect;
        let radius = TAB_RADIUS.min(rect.height() / 2.0);
        let corners = egui::CornerRadius {
            nw: radius as u8,
            sw: radius as u8,
            ne: 0,
            se: 0,
        };
        let line = rect.shrink(BORDER / 2.0);
        let radius = radius - BORDER / 2.0;
        let mut outline = vec![egui::pos2(rect.right() - TAB_FLARE, line.top())];
        outline.extend(arc(
            line.left_top() + egui::vec2(radius, radius),
            radius,
            1.5 * PI,
            -FRAC_PI_2,
        ));
        outline.extend(arc(
            line.left_bottom() + egui::vec2(radius, -radius),
            radius,
            PI,
            -FRAC_PI_2,
        ));
        outline.push(egui::pos2(rect.right() - TAB_FLARE, line.bottom()));
        egui::Shape::Vec(vec![
            egui::Shape::rect_filled(rect, corners, palette.bg_canvas),
            egui::Shape::line(outline, border(palette)),
        ])
    }

    /// Opens `workspace`'s border onto the tab, once both are painted.
    pub(super) fn join(&self, painter: &egui::Painter, palette: &Palette, workspace: egui::Rect) {
        let line = self.rect.shrink(BORDER / 2.0);
        let continues_the_top = (self.rect.top() - workspace.top()).abs() < BORDER;
        let opening = egui::Rect::from_x_y_ranges(
            workspace.left()..=workspace.left() + BORDER,
            if continues_the_top {
                self.rect.top() + BORDER
            } else {
                line.top() - TAB_FLARE
            }..=line.bottom() + TAB_FLARE,
        );
        let edge = painter.with_clip_rect(self.clip.with_max_x(opening.right()));
        edge.rect_filled(opening, 0.0, palette.bg_canvas);
        paint_flare(&edge, palette, opening.center().x, (line.bottom(), 1.0));
        if continues_the_top {
            let corner = painter.with_clip_rect(self.clip.with_max_x(workspace.left() + RADIUS));
            square_top_left(&corner, palette, workspace);
        } else {
            paint_flare(&edge, palette, opening.center().x, (line.top(), -1.0));
        }
    }
}

/// The curve from a tab's line at `y` to the workspace's border at `edge`, going up or down
/// with `outward`.
fn paint_flare(painter: &egui::Painter, palette: &Palette, edge: f32, (y, outward): (f32, f32)) {
    let center = egui::pos2(edge - TAB_FLARE, y + outward * TAB_FLARE);
    let curve = arc(center, TAB_FLARE, 0.0, -outward * FRAC_PI_2);
    painter.add(fan(egui::pos2(edge, y), &curve, palette.bg_canvas));
    painter.add(egui::Shape::line(curve, border(palette)));
}

/// Fills `workspace`'s rounded corner, its top border running on from the tab's.
fn square_top_left(painter: &egui::Painter, palette: &Palette, workspace: egui::Rect) {
    let center = workspace.left_top() + egui::Vec2::splat(RADIUS);
    // One point past the border, whose soft edge would show as a ghost of the corner.
    let mut inner_corner = vec![egui::pos2(workspace.left(), center.y)];
    inner_corner.extend(arc(center, INNER_RADIUS - 1.0, PI, FRAC_PI_2));
    inner_corner.push(egui::pos2(center.x, workspace.top()));
    painter.add(fan(workspace.left_top(), &inner_corner, palette.bg_canvas));
    painter.hline(
        workspace.left() - TAB_FLARE..=center.x,
        workspace.top() + BORDER / 2.0,
        border(palette),
    );
}

fn border(palette: &Palette) -> egui::Stroke {
    egui::Stroke::new(BORDER, palette.border_subtle)
}

fn arc(center: egui::Pos2, radius: f32, start: f32, sweep: f32) -> Vec<egui::Pos2> {
    (0..=ARC_STEPS)
        .map(|step| {
            let angle = start + sweep * step as f32 / ARC_STEPS as f32;
            center + radius * egui::vec2(angle.cos(), angle.sin())
        })
        .collect()
}

/// Fills the area between `hub` and `curve`, which bends toward it.
fn fan(hub: egui::Pos2, curve: &[egui::Pos2], fill: egui::Color32) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(hub, fill);
    for point in curve {
        mesh.colored_vertex(*point, fill);
    }
    for step in 1..curve.len() as u32 {
        mesh.add_triangle(0, step, step + 1);
    }
    mesh
}
