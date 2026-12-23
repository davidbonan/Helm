//! A chat before its first message: the agent's logo and name, and where it works.

use crate::conversation::agent::Agent;
use crate::theme::{medium_family, Palette};
use crate::ui::agent_mark::AgentMark;
use crate::ui::tones::Tones;

const MARK: f32 = 52.0;
const MARK_GAP: f32 = 18.0;
const NAME: f32 = 19.0;
const PLACE: f32 = 13.0;
const LINE_GAP: f32 = 5.0;
/// The name and the place under it.
const TEXTS: f32 = 46.0;

pub(super) fn empty_chat(ui: &mut egui::Ui, palette: &Palette, (agent, place): (Agent, &str)) {
    let with_mark = MARK + MARK_GAP + TEXTS;
    let room = ui.available_height();
    let shows_mark = room >= with_mark;
    let height = if shows_mark { with_mark } else { TEXTS };
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(((room - height) / 2.0).max(0.0));
        if shows_mark {
            AgentMark::new(agent, MARK).show(ui, palette);
            ui.add_space(MARK_GAP);
        }
        let name = egui::RichText::new(agent.product())
            .family(medium_family(ui.ctx()))
            .size(NAME)
            .color(palette.text_primary);
        ui.add(egui::Label::new(name).truncate());
        ui.add_space(LINE_GAP);
        let place = egui::RichText::new(place)
            .size(PLACE)
            .color(Tones::of(palette).muted);
        ui.add(egui::Label::new(place).truncate());
    });
}
