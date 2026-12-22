//! The logo of the agent a chat runs (conversation.md §14), inked by the theme.

use egui::emath::GuiRounding as _;

use crate::conversation::agent::Agent;
use crate::theme::{Palette, CLAUDE_CLAY};
use crate::ui::picture::decode_fitted;

pub(crate) struct AgentMark {
    agent: Agent,
    side: f32,
    strength: f32,
}

impl AgentMark {
    /// `side`: of the square the logo fits in, in points.
    pub fn new(agent: Agent, side: f32) -> Self {
        Self {
            agent,
            side,
            strength: 1.0,
        }
    }

    pub fn strength(self, strength: f32) -> Self {
        Self { strength, ..self }
    }

    pub fn show(&self, ui: &mut egui::Ui, palette: &Palette) {
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(self.side), egui::Sense::hover());
        let pixels_per_point = ui.pixels_per_point();
        let side_px = (self.side * pixels_per_point).round();
        let Some(stencil) = stencil(ui.ctx(), self.agent, side_px as usize) else {
            return;
        };
        let square = egui::Vec2::splat(side_px / pixels_per_point);
        ui.painter().image(
            stencil.id(),
            egui::Rect::from_center_size(rect.center(), square).round_to_pixels(pixels_per_point),
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            ink(self.agent, palette).gamma_multiply(self.strength),
        );
    }
}

fn ink(agent: Agent, palette: &Palette) -> egui::Color32 {
    match agent {
        Agent::Claude => CLAUDE_CLAY,
        Agent::Codex | Agent::Opencode => palette.text_primary,
    }
}

/// The logo in white at the size it is drawn, kept in egui's memory.
fn stencil(ctx: &egui::Context, agent: Agent, side_px: usize) -> Option<egui::TextureHandle> {
    let id = egui::Id::new(("agent_mark", agent.program(), side_px));
    if let Some(held) = ctx.data(|d| d.get_temp(id)) {
        return Some(held);
    }
    let mut image = decode_fitted(png(agent), side_px)?;
    for pixel in &mut image.pixels {
        *pixel = egui::Color32::from_white_alpha(pixel.a());
    }
    let name = format!("agent-mark-{}", agent.program());
    let texture = ctx.load_texture(name, image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}

fn png(agent: Agent) -> &'static [u8] {
    match agent {
        Agent::Claude => include_bytes!("../../assets/agents/claude.png"),
        Agent::Codex => include_bytes!("../../assets/agents/codex.png"),
        Agent::Opencode => include_bytes!("../../assets/agents/opencode.png"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_has_a_logo_to_draw() {
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            for agent in [Agent::Claude, Agent::Codex, Agent::Opencode] {
                AgentMark::new(agent, 14.0).show(ui, &Palette::dark());
            }
        });
        harness.run();

        let textures = harness.ctx.tex_manager();
        let textures = textures.read();
        let logos = textures
            .allocated()
            .filter(|(_, texture)| texture.name.starts_with("agent-mark-"));
        assert_eq!(logos.count(), 3);
    }
}
