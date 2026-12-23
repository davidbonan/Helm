//! A line saying what goes on, behind its sign: the agent at work, a subagent's latest
//! call, the tasks a turn waits on.

use crate::conversation::agent::Agent;
use crate::theme::Palette;
use crate::ui::agent_mark::AgentMark;
use crate::ui::tones::Tones;

const TEXT: f32 = 13.5;
const DOT: f32 = 6.0;
const DOT_GAP: f32 = 9.0;
const MARK: f32 = 15.0;
const HEIGHT: f32 = 22.0;
const PULSE_PERIOD: f64 = 1.6;
const PULSE_FRAME: std::time::Duration = std::time::Duration::from_millis(50);

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Sign {
    /// The logo of the agent at work, pulsing.
    Agent(Agent),
    PulsingDot,
    StillDot,
}

pub(super) fn activity_line(ui: &mut egui::Ui, palette: &Palette, text: &str, sign: Sign) {
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let size = egui::vec2(ui.available_width(), HEIGHT);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.spacing_mut().item_spacing.x = DOT_GAP;
        match sign {
            Sign::Agent(agent) => {
                let mark = AgentMark::new(agent, MARK).strength(pulse(ui));
                mark.show(ui, palette);
            }
            Sign::PulsingDot => dot(ui, palette.accent.gamma_multiply(pulse(ui))),
            Sign::StillDot => dot(ui, palette.accent),
        }
        let text = egui::RichText::new(text)
            .size(TEXT)
            .color(Tones::of(palette).muted);
        ui.add(egui::Label::new(text).truncate());
    });
}

fn dot(ui: &mut egui::Ui, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(DOT), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), DOT / 2.0, color);
}

fn pulse(ui: &egui::Ui) -> f32 {
    ui.ctx().request_repaint_after(PULSE_FRAME);
    let turn = ui.input(|i| i.time) / PULSE_PERIOD * std::f64::consts::TAU;
    (0.675 + 0.325 * turn.cos()) as f32
}
