//! The chat's one raised surface and what sits on it: round and pill buttons, menus
//! (design-system.md §4, *Chat*).

use lucide_icons::Icon;

use crate::theme::{medium_family, Palette};
use crate::ui::paint_icon;
use crate::ui::tones::Tones;

const RADIUS: u8 = 22;
const MENU_RADIUS: u8 = 13;
const SHEET_RADIUS: u8 = 16;
/// How far in from the surface's sides the sheet tucked under it stands.
pub(super) const SHEET_SIDE: f32 = 16.0;
pub(super) const SHEET_PADDING: f32 = 14.0;
pub(super) const MENU_ROW_RADIUS: f32 = 8.0;
/// The surface's text sits this far in, over the feed's own edge.
pub(super) const INSET: f32 = 17.0;
/// The composer's round buttons.
pub(super) const ROUND: f32 = 30.0;
const ROUND_ICON: f32 = 16.0;
const PILL_HEIGHT: f32 = 32.0;
const PILL_PADDING: f32 = 14.0;
const PILL_TEXT: f32 = 13.5;

/// Where the surface stands at the bottom of the chat this frame.
pub(super) struct Stage {
    /// The height of the whole chat, which lists and waits take a share of.
    pub chat_height: f32,
    /// The pane has the focus.
    pub focused: bool,
}

/// The raised surface itself, as wide as the column.
pub(super) fn raised_surface<R>(
    ui: &mut egui::Ui,
    palette: &Palette,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let shown = raised(&Tones::of(palette), RADIUS).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        body(ui)
    });
    shown.inner
}

fn raised(tones: &Tones, radius: u8) -> egui::Frame {
    egui::Frame::new()
        .fill(tones.lift)
        .stroke(egui::Stroke::new(1.0_f32, tones.hairline))
        .corner_radius(radius)
}

/// The sheet a surface whose top is at `surface_top` covers the foot of, `shown` being
/// what stands clear of it.
pub(super) fn tucked_sheet(palette: &Palette, shown: egui::Rect, surface_top: f32) -> egui::Shape {
    let tones = Tones::of(palette);
    let foot = surface_top + f32::from(RADIUS);
    egui::Shape::Rect(egui::epaint::RectShape::new(
        shown.with_max_y(foot),
        egui::CornerRadius {
            nw: SHEET_RADIUS,
            ne: SHEET_RADIUS,
            sw: 0,
            se: 0,
        },
        tones.sheet,
        egui::Stroke::new(1.0_f32, tones.hairline),
        egui::StrokeKind::Inside,
    ))
}

/// A list over the surface, or a menu's content.
pub(super) fn menu_frame(palette: &Palette) -> egui::Frame {
    raised(&Tones::of(palette), MENU_RADIUS).inner_margin(egui::Margin::same(5))
}

/// Opens `rows` as a menu on `anchor`'s click, `width` wide.
pub(super) fn menu(
    anchor: &egui::Response,
    palette: &Palette,
    width: f32,
    rows: impl FnOnce(&mut egui::Ui),
) {
    egui::Popup::menu(anchor)
        .frame(menu_frame(palette))
        .gap(6.0)
        .width(width)
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            rows(ui);
        });
}

/// What a round button does with its circle.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Round {
    /// Nothing until hovered.
    Bare,
    /// A send with nothing to send.
    Idle,
    Send,
    Stop,
}

/// A round button named by `tip`.
pub(super) fn round_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    (icon, tip): (Icon, &str),
    look: Round,
) -> egui::Response {
    let tones = Tones::of(palette);
    let (rect, response, hovered) = crate::ui::clickable(ui, egui::Vec2::splat(ROUND), true);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
    let (fill, ink) = match look {
        Round::Bare if hovered => (tones.tint, palette.text_primary),
        Round::Bare => (egui::Color32::TRANSPARENT, tones.muted),
        Round::Idle => (tones.neutral, tones.muted),
        Round::Send if hovered => (palette.primary_button_hover(), egui::Color32::WHITE),
        Round::Send => (palette.primary_button_fill(), egui::Color32::WHITE),
        Round::Stop => (palette.text_primary, palette.bg_canvas),
    };
    let painter = ui.painter();
    painter.circle_filled(rect.center(), ROUND / 2.0, fill);
    if look == Round::Stop {
        let square = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(9.0));
        painter.rect_filled(square, 2.0, ink);
    } else {
        paint_icon(painter, rect.center(), ROUND_ICON, icon, ink);
    }
    response.on_hover_text(tip)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum PillLook {
    Primary,
    Neutral,
    Text,
    /// The way out: *Answer in terminal*.
    Muted,
}

pub(super) struct Pill<'a> {
    pub label: &'a str,
    pub look: PillLook,
    pub enabled: bool,
}

impl<'a> Pill<'a> {
    pub fn new(label: &'a str, look: PillLook) -> Self {
        Self {
            label,
            look,
            enabled: true,
        }
    }

    fn galley(&self, ui: &egui::Ui, max_width: f32) -> std::sync::Arc<egui::Galley> {
        let family = match self.look {
            PillLook::Muted => egui::FontFamily::Proportional,
            _ => medium_family(ui.ctx()),
        };
        let format = egui::TextFormat::simple(
            egui::FontId::new(PILL_TEXT, family),
            egui::Color32::PLACEHOLDER,
        );
        let mut job = egui::text::LayoutJob::single_section(self.label.to_owned(), format);
        job.wrap = egui::text::TextWrapping::truncate_at_width(max_width - 2.0 * PILL_PADDING);
        ui.painter().layout_job(job)
    }

    pub fn width(&self, ui: &egui::Ui) -> f32 {
        self.galley(ui, f32::INFINITY).size().x + 2.0 * PILL_PADDING
    }

    /// `true` when clicked.
    pub fn show(&self, ui: &mut egui::Ui, palette: &Palette) -> bool {
        let tones = Tones::of(palette);
        let galley = self.galley(ui, ui.available_width());
        let size = egui::vec2(galley.size().x + 2.0 * PILL_PADDING, PILL_HEIGHT);
        let (rect, response, hovered) = crate::ui::clickable(ui, size, self.enabled);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, self.enabled, self.label)
        });
        let lit = hovered || response.has_focus();
        let (fill, ink) = match self.look {
            _ if !self.enabled => (tones.neutral, tones.muted),
            PillLook::Primary if lit => (palette.primary_button_hover(), egui::Color32::WHITE),
            PillLook::Primary => (palette.primary_button_fill(), egui::Color32::WHITE),
            PillLook::Neutral if lit => (tones.neutral.gamma_multiply(1.5), palette.text_primary),
            PillLook::Neutral => (tones.neutral, palette.text_primary),
            PillLook::Text | PillLook::Muted if lit => (tones.tint, palette.text_primary),
            PillLook::Text => (egui::Color32::TRANSPARENT, tones.body),
            PillLook::Muted => (egui::Color32::TRANSPARENT, tones.muted),
        };
        ui.painter().rect_filled(rect, PILL_HEIGHT / 2.0, fill);
        let at = rect.center() - galley.size() / 2.0;
        ui.painter().galley(at, galley, ink);
        response.clicked()
    }
}

/// A word that acts on the line it ends: *Edit*; named by `tip`.
pub(super) fn text_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    (text, tip): (&str, &str),
    size: f32,
) -> bool {
    let tones = Tones::of(palette);
    let font = egui::FontId::proportional(size);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, egui::Color32::PLACEHOLDER);
    let (rect, response, hovered) = crate::ui::clickable(ui, galley.size(), true);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
    let ink = if hovered {
        palette.text_primary
    } else {
        tones.muted
    };
    ui.painter().galley(rect.min, galley, ink);
    response.on_hover_text(tip).clicked()
}
