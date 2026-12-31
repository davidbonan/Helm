//! Shown the first time a session of a project goes to a host (specs/hosts.md §2): what
//! goes along, the largest ignored entries at the user's choice.

use std::path::PathBuf;

use lucide_icons::Icon;

use crate::host::ignored::Entry;
use crate::host::moving::Luggage;
use crate::theme::Palette;
use crate::ui::file_viewer::size_label;
use crate::ui::spinner::Spinner;

const MODAL_WIDTH: f32 = 440.0;
const LARGE_HEIGHT: f32 = 200.0;
const ROW_ICON_SIZE: f32 = 15.0;
const INTRO: &str = "The first time, helm copies there what your sessions need. While one runs, \
                     files stay the same on both sides.";
const COPIED: [(Icon, &str, &str); 4] = [
    (
        Icon::FolderGit2,
        "The project",
        "with your uncommitted changes and .env files",
    ),
    (
        Icon::SlidersHorizontal,
        "Your Claude setup",
        "settings, skills, memory, CLAUDE.md",
    ),
    (
        Icon::FileKey,
        "Your git, npm and gh settings",
        "their tokens among them",
    ),
    (
        Icon::KeyRound,
        "Your shell's variables",
        "API keys among them",
    ),
];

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
            let title = format!("Move “{}” to {}", view.project, view.host);
            ui.label(egui::RichText::new(title).strong());
            ui.add_space(8.0);
            let said = |text: &str| egui::RichText::new(text).color(palette.text_secondary);
            ui.label(said(INTRO));
            ui.add_space(12.0);
            for copied in COPIED {
                copied_row(ui, palette, copied);
            }
            ui.add_space(4.0);
            ui.label(said(&format!(
                "Files of the same name on {} are set aside there, not deleted.",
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

fn copied_row(ui: &mut egui::Ui, palette: &Palette, (icon, what, about): (Icon, &str, &str)) {
    ui.horizontal(|ui| {
        let size = egui::Vec2::splat(ROW_ICON_SIZE);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let ink = palette.text_secondary;
        crate::ui::paint_icon(ui.painter(), rect.center(), ROW_ICON_SIZE, icon, ink);
        ui.label(what);
        ui.label(egui::RichText::new(about).color(palette.text_muted));
    });
}

fn what_goes(ui: &mut egui::Ui, palette: &Palette, taken: &[Entry], ticked: &mut Vec<PathBuf>) {
    let (large, small): (Vec<&Entry>, Vec<&Entry>) =
        taken.iter().partition(|entry| entry.is_large());
    let bytes = small.iter().map(|entry| entry.bytes).sum();
    let ignored = format!("Files git ignores add {}.", size_label(bytes));
    ui.label(egui::RichText::new(ignored).color(palette.text_secondary));
    if large.is_empty() {
        return;
    }
    ui.add_space(8.0);
    ui.label("Over 500 MB: tick what your sessions need");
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
        egui::RichText::new("Asked once per project; Preferences › Project asks again.")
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
    format!("Not copied, built for this Mac: {names}; {installs}.")
}

fn large_label(entry: &Entry) -> String {
    let more = if entry.is_cut_short { "over " } else { "" };
    let size = size_label(entry.bytes);
    format!("{} — {more}{size}", entry.path.display())
}
