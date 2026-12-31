//! Shown the first time a session of a project goes to a host (specs/hosts.md §2): what
//! goes along, the largest ignored entries at the user's choice.

use std::path::PathBuf;

use crate::host::ignored::Entry;
use crate::host::moving::Luggage;
use crate::theme::Palette;
use crate::ui::file_viewer::size_label;
use crate::ui::spinner::Spinner;

const MODAL_WIDTH: f32 = 440.0;
const LARGE_HEIGHT: f32 = 200.0;

pub struct FirstMoveView<'a> {
    pub host: &'a str,
    pub project: &'a str,
    /// `None` while it is measured.
    pub luggage: Option<&'a Luggage>,
    /// The project has a script that installs it.
    pub has_post_create: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct FirstMoveAction {
    pub go: bool,
    /// Cancel, `Esc`, click outside.
    pub dismiss: bool,
}

/// `ticked`: the large entries to copy.
pub fn first_move_modal(
    ui: &mut egui::Ui,
    palette: &Palette,
    view: &FirstMoveView<'_>,
    ticked: &mut Vec<PathBuf>,
) -> FirstMoveAction {
    let mut action = FirstMoveAction::default();
    let modal = egui::Modal::new(egui::Id::new("first_move_modal"))
        .frame(crate::ui::modal_frame(ui.style()))
        .show(ui.ctx(), |ui| {
            crate::ui::modal_controls_style(ui);
            ui.set_width(MODAL_WIDTH);
            let title = format!("Run “{}” sessions on {}", view.project, view.host);
            ui.label(egui::RichText::new(title).strong());
            ui.add_space(8.0);
            let said = |text: &str| egui::RichText::new(text).color(palette.text_secondary);
            ui.label(said(&format!(
                "{} gets a copy of the project, uncommitted changes and .env files included, of \
                 Claude's settings and your skills, and your shell's variables, API keys among \
                 them. What it had in their place is kept aside there. Files then follow both \
                 ways while the session runs.",
                view.host
            )));
            ui.add_space(12.0);
            match view.luggage {
                Some(luggage) => {
                    what_goes(ui, palette, &luggage.taken, ticked);
                    if !luggage.left.is_empty() {
                        ui.add_space(8.0);
                        ui.label(said(&what_stays(view, &luggage.left)));
                    }
                }
                None => {
                    ui.horizontal(|ui| {
                        ui.add(Spinner::new().size(14.0).color(palette.accent));
                        ui.label(said(&format!("Looking at the project and {}…", view.host)));
                    });
                }
            }
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                action.dismiss = ui.button("Cancel").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = format!("Move to {}", view.host);
                    let label = egui::RichText::new(label).color(egui::Color32::WHITE);
                    let button = egui::Button::new(label).fill(palette.primary_button_fill());
                    action.go = ui.add_enabled(view.luggage.is_some(), button).clicked();
                });
            });
        });
    action.dismiss |= modal.should_close();
    action
}

fn what_goes(ui: &mut egui::Ui, palette: &Palette, taken: &[Entry], ticked: &mut Vec<PathBuf>) {
    let (large, small): (Vec<&Entry>, Vec<&Entry>) =
        taken.iter().partition(|entry| entry.is_large());
    let bytes = small.iter().map(|entry| entry.bytes).sum();
    ui.label(format!("{} of ignored files", size_label(bytes)));
    if large.is_empty() {
        return;
    }
    ui.add_space(8.0);
    ui.label("Over 500 MB, copied only when ticked:");
    egui::ScrollArea::vertical()
        .max_height(LARGE_HEIGHT)
        .show(ui, |ui| {
            for entry in large {
                let mut is_ticked = ticked.contains(&entry.path);
                if ui.checkbox(&mut is_ticked, large_label(entry)).changed() {
                    ticked.retain(|path| path != &entry.path);
                    if is_ticked {
                        ticked.push(entry.path.clone());
                    }
                }
            }
        });
    ui.label(
        egui::RichText::new("Kept for this project; Preferences › Project asks again.")
            .color(palette.text_muted),
    );
}

fn what_stays(view: &FirstMoveView<'_>, left: &[Entry]) -> String {
    let names: Vec<_> = left
        .iter()
        .map(|entry| entry.path.display().to_string())
        .collect();
    let names = crate::host::check::few_of(&names);
    let host = view.host;
    let installs = if view.has_post_create {
        format!("the project's post-create script runs on {host} instead")
    } else {
        "Claude installs what it needs there, or a post-create script does: Preferences › Project"
            .to_owned()
    };
    format!("Built for this Mac, so left here: {names}; {installs}.")
}

fn large_label(entry: &Entry) -> String {
    let more = if entry.is_cut_short { "over " } else { "" };
    let size = size_label(entry.bytes);
    format!("{} — {more}{size}", entry.path.display())
}
