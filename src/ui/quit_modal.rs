//! Asked before helm closes while a host runs sessions the user wrote to
//! (specs/hosts.md §4).

use crate::theme::Palette;
use crate::ui::repo_sidebar::DeleteModalAction;

const MODAL_WIDTH: f32 = 340.0;

pub fn quit_modal(
    ui: &mut egui::Ui,
    palette: &Palette,
    hosts: &[String],
    out: &mut DeleteModalAction,
) {
    let modal = egui::Modal::new(egui::Id::new("quit_modal"))
        .frame(crate::ui::modal_frame(ui.style()))
        .show(ui.ctx(), |ui| {
            crate::ui::modal_controls_style(ui);
            ui.set_width(MODAL_WIDTH);
            ui.label(egui::RichText::new("Quit helm?").strong());
            ui.add_space(4.0);
            let hosts = hosts.join(" and ");
            let told = format!(
                "Your sessions on {hosts} stop with helm, even in the middle of a task. What \
                 they did so far comes back here first. To let them work, leave helm open: \
                 this Mac may sleep."
            );
            ui.label(egui::RichText::new(told).color(palette.text_secondary));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                out.dismiss = ui.button("Cancel").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let quit = crate::ui::danger_button(palette, "Stop them and quit");
                    out.confirm = ui.add(quit).clicked();
                });
            });
            out.confirm |= crate::ui::modal_confirm_pressed(ui);
        });
    out.dismiss |= modal.should_close();
}
