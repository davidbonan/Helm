//! Over a chat's first message: the agent that runs it, where and since when
//! (conversation.md §14).

use std::time::SystemTime;

use super::ChatState;
use crate::conversation::agent::Agent;
use crate::conversation::background::ended_label;
use crate::theme::{medium_family, Palette};
use crate::ui::agent_mark::AgentMark;
use crate::ui::tones::Tones;

const MARK: f32 = 30.0;
const MARK_GAP: f32 = 12.0;
const NAME: f32 = 14.0;
const ABOUT: f32 = 12.5;
const LINE_GAP: f32 = 2.0;

pub(super) struct Head {
    agent: Agent,
    about: String,
}

impl Head {
    pub(super) fn of(agent: Agent, state: &ChatState) -> Self {
        let place = Some(state.place.clone()).filter(|place| !place.is_empty());
        let elapsed = |started| SystemTime::now().duration_since(started).ok();
        let started = state.started.and_then(elapsed);
        let started = started.map(|elapsed| format!("started {}", ended_label(elapsed)));
        let about: Vec<_> = [place, started].into_iter().flatten().collect();
        Self {
            agent,
            about: about.join(" · "),
        }
    }

    pub(super) fn show(&self, ui: &mut egui::Ui, palette: &Palette) {
        let size = egui::vec2(ui.available_width(), MARK);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(MARK_GAP, LINE_GAP);
            AgentMark::new(self.agent, MARK).show(ui, palette);
            ui.vertical(|ui| {
                let name = egui::RichText::new(self.agent.product())
                    .family(medium_family(ui.ctx()))
                    .size(NAME)
                    .color(palette.text_primary);
                ui.add(egui::Label::new(name).truncate());
                let about = egui::RichText::new(&self.about)
                    .size(ABOUT)
                    .color(Tones::of(palette).muted);
                ui.add(egui::Label::new(about).truncate());
            });
        });
    }
}
