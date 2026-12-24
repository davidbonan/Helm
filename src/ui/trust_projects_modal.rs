//! Asked before a repository enters the workspace (specs/worktrees.md §2): git runs the
//! commands a repository's own config names, and helm fetches it on its own.

use std::path::PathBuf;

use crate::theme::Palette;

const MODAL_WIDTH: f32 = 420.0;
const LISTED: usize = 6;

const WARNING: &str = "Git can run commands this repository's own config names, and helm \
                       fetches it in the background. Open it only if you know where it comes from.";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct TrustProjectsAction {
    pub trust: bool,
    /// Cancel, `Esc`, click outside.
    pub dismiss: bool,
}

/// `Enter` does not confirm: a web page's `helm://` link can open this while the user types.
pub fn trust_projects_modal(
    ui: &mut egui::Ui,
    palette: &Palette,
    repositories: &[PathBuf],
) -> TrustProjectsAction {
    let mut action = TrustProjectsAction::default();
    let modal = egui::Modal::new(egui::Id::new("trust_projects_modal"))
        .frame(crate::ui::modal_frame(ui.style()))
        .show(ui.ctx(), |ui| {
            crate::ui::modal_controls_style(ui);
            ui.set_width(MODAL_WIDTH);
            ui.label(egui::RichText::new(title(repositories.len())).strong());
            ui.add_space(8.0);
            for repository in repositories.iter().take(LISTED) {
                ui.label(egui::RichText::new(repository.display().to_string()).monospace());
            }
            if repositories.len() > LISTED {
                ui.label(format!("and {} more", repositories.len() - LISTED));
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new(WARNING).color(palette.text_secondary));
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                action.dismiss = ui.button("Cancel").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = egui::RichText::new("Trust and open").color(egui::Color32::WHITE);
                    let button = egui::Button::new(label).fill(palette.primary_button_fill());
                    action.trust = ui.add(button).clicked();
                });
            });
        });
    action.dismiss |= modal.should_close();
    action
}

fn title(repositories: usize) -> String {
    match repositories {
        1 => "Do you trust this repository?".to_owned(),
        count => format!("Do you trust these {count} repositories?"),
    }
}
