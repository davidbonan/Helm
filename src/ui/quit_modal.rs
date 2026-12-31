//! Asked before helm closes while a host runs sessions the user wrote to
//! (specs/hosts.md §9.3).

use crate::theme::Palette;

const MODAL_WIDTH: f32 = 360.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitChoice {
    /// The sessions go on there, their tabs back at the next launch.
    LeaveThemWorking,
    StopThem,
    Cancel,
}

pub fn quit_modal(ui: &mut egui::Ui, palette: &Palette, hosts: &[String]) -> Option<QuitChoice> {
    let mut choice = None;
    let modal = egui::Modal::new(egui::Id::new("quit_modal"))
        .frame(crate::ui::modal_frame(ui.style()))
        .show(ui.ctx(), |ui| {
            crate::ui::modal_controls_style(ui);
            ui.set_width(MODAL_WIDTH);
            ui.label(egui::RichText::new("Quit helm?").strong());
            ui.add_space(4.0);
            let hosts = hosts.join(" and ");
            let told = format!(
                "Your sessions on {hosts} can go on without helm: their tabs come back when you \
                 open it again. A permission they ask for meanwhile waits for you."
            );
            ui.label(egui::RichText::new(told).color(palette.text_secondary));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    choice = Some(QuitChoice::Cancel);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Leave them working").clicked() {
                        choice = Some(QuitChoice::LeaveThemWorking);
                    }
                    let stop = crate::ui::danger_button(palette, "Stop them");
                    if ui.add(stop).clicked() {
                        choice = Some(QuitChoice::StopThem);
                    }
                });
            });
            if crate::ui::modal_confirm_pressed(ui) {
                choice = Some(QuitChoice::LeaveThemWorking);
            }
        });
    choice.or(modal.should_close().then_some(QuitChoice::Cancel))
}
