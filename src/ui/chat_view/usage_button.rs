//! How full the context is, at the end of the composer's line (conversation.md §15): a
//! ring whose click details the context and the account's usage limits.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::SystemTime;

use super::status_line::HEIGHT;
use super::surface::menu_frame;
use crate::agent_watch::claude_status::SessionStatus;
use crate::theme::{medium_family, Palette};
use crate::ui::tones::Tones;

const TEXT: f32 = 12.5;
const PADDING: f32 = 9.0;
const GAP: f32 = 6.0;
const RING: f32 = 15.5;
const RING_STROKE: f32 = 2.5;
const RING_STEPS: usize = 48;
const DETAILS_WIDTH: f32 = 268.0;
const DETAILS_MARGIN: egui::Margin = egui::Margin::symmetric(16, 14);
const DETAILS_GAP: f32 = 14.0;
const METER_HEIGHT: f32 = 4.0;
/// Between a gauge's name, its meter and its detail.
const GAUGE_GAP: f32 = 7.0;
const TIP: &str = "Context and usage limits";
/// Before the session's first answer, the limits alone are known.
const NO_CONTEXT: &str = "Usage";

pub(super) struct UsageButton<'a> {
    pub status: &'a SessionStatus,
}

impl UsageButton<'_> {
    /// Laid out right to left.
    pub fn show(&self, ui: &mut egui::Ui, palette: &Palette) {
        let Some(label) = self.label() else {
            return;
        };
        // The label ends where the line does, its hover fill past it.
        ui.add_space(-PADDING);
        let anchor = self.button(ui, palette, &label);
        egui::Popup::menu(&anchor)
            .frame(menu_frame(palette).inner_margin(DETAILS_MARGIN))
            .align(egui::RectAlign::TOP_END)
            .gap(6.0)
            .width(DETAILS_WIDTH)
            .show(|ui| self.details(ui, palette));
    }

    /// `50%`, or `226k` without a known window; nothing when nothing is known.
    fn label(&self) -> Option<String> {
        let status = self.status;
        status
            .context_percent()
            .map(|percent| format!("{percent}%"))
            .or_else(|| status.context_label())
            .or_else(|| (!status.limits.is_empty()).then(|| NO_CONTEXT.to_owned()))
    }

    fn button(&self, ui: &mut egui::Ui, palette: &Palette, label: &str) -> egui::Response {
        let percent = self.status.context_percent();
        let ring = percent.map_or(0.0, |_| RING + GAP);
        let galley = ui.painter().layout_no_wrap(
            label.to_owned(),
            egui::FontId::proportional(TEXT),
            egui::Color32::PLACEHOLDER,
        );
        let size = egui::vec2(2.0 * PADDING + ring + galley.size().x, HEIGHT);
        let (rect, response, hovered) = crate::ui::clickable(ui, size, true);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        let tones = Tones::of(palette);
        let lit = hovered
            || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
        let ink = match (self.status.is_context_high(), lit) {
            (true, _) => palette.git_modified,
            (false, true) => palette.text_primary,
            (false, false) => tones.muted,
        };
        let painter = ui.painter();
        if lit {
            painter.rect_filled(rect, HEIGHT / 2.0, tones.tint);
        }
        let left = rect.left() + PADDING;
        if let Some(percent) = percent {
            let center = egui::pos2(left + RING / 2.0, rect.center().y);
            paint_ring(painter, center, percent, (tones.neutral, ink));
        }
        let text = egui::pos2(left + ring, rect.center().y - galley.size().y / 2.0);
        painter.galley(text, galley, ink);
        response.on_hover_text(TIP)
    }

    fn details(&self, ui: &mut egui::Ui, palette: &Palette) {
        ui.spacing_mut().item_spacing.y = DETAILS_GAP;
        let status = self.status;
        if let Some(tokens) = status.context_label() {
            let gauge = Gauge {
                name: "Context",
                percent: status.context_percent(),
                high: status.is_context_high(),
                detail: Some(format!("{tokens} tokens")),
            };
            gauge.show(ui, palette);
            if !status.limits.is_empty() {
                rule(ui, palette);
            }
        }
        for limit in &status.limits {
            let gauge = Gauge {
                name: limit.name(),
                percent: Some(limit.percent),
                high: limit.is_high(),
                detail: limit
                    .time_to_reset(SystemTime::now())
                    .map(|left| format!("Resets in {left}")),
            };
            gauge.show(ui, palette);
        }
        if let Some(account) = status
            .account
            .as_ref()
            .filter(|_| !status.limits.is_empty())
        {
            let shared = format!("Limits shared by every {account} session");
            label(ui, &shared, Tones::of(palette).muted);
        }
    }
}

/// A share of something: its name and percentage over a meter, what it stands for under it.
struct Gauge<'a> {
    name: &'a str,
    percent: Option<u64>,
    high: bool,
    detail: Option<String>,
}

impl Gauge<'_> {
    fn show(self, ui: &mut egui::Ui, palette: &Palette) {
        let tones = Tones::of(palette);
        let ink = if self.high {
            palette.git_modified
        } else {
            tones.muted
        };
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = GAUGE_GAP;
            ui.horizontal(|ui| {
                let name = egui::RichText::new(self.name)
                    .size(TEXT)
                    .family(medium_family(ui.ctx()))
                    .color(palette.text_primary);
                ui.add(egui::Label::new(name).selectable(false));
                if let Some(percent) = self.percent {
                    let end = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(end, |ui| label(ui, &format!("{percent}%"), ink));
                }
            });
            if let Some(percent) = self.percent {
                meter(ui, percent, (tones.neutral, ink));
            }
            if let Some(detail) = &self.detail {
                label(ui, detail, tones.muted);
            }
        });
    }
}

fn label(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    let text = egui::RichText::new(text).size(TEXT).color(color);
    ui.add(egui::Label::new(text).selectable(false));
}

fn meter(ui: &mut egui::Ui, percent: u64, (track, ink): (egui::Color32, egui::Color32)) {
    let size = egui::vec2(ui.available_width(), METER_HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let radius = METER_HEIGHT / 2.0;
    let filled = rect.width() * share(percent);
    ui.painter().rect_filled(rect, radius, track);
    ui.painter()
        .rect_filled(rect.with_max_x(rect.left() + filled), radius, ink);
}

/// Filled clockwise from the top.
fn paint_ring(
    painter: &egui::Painter,
    center: egui::Pos2,
    percent: u64,
    (track, ink): (egui::Color32, egui::Color32),
) {
    let radius = (RING - RING_STROKE) / 2.0;
    painter.circle_stroke(center, radius, egui::Stroke::new(RING_STROKE, track));
    let swept = TAU * share(percent);
    let filled = (0..=RING_STEPS)
        .map(|step| swept * step as f32 / RING_STEPS as f32 - FRAC_PI_2)
        .map(|angle| center + radius * egui::Vec2::angled(angle))
        .collect();
    painter.line(filled, egui::Stroke::new(RING_STROKE, ink));
}

fn share(percent: u64) -> f32 {
    percent.min(100) as f32 / 100.0
}

fn rule(ui: &mut egui::Ui, palette: &Palette) {
    let size = egui::vec2(ui.available_width(), 1.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, 0.0, Tones::of(palette).hairline);
}
