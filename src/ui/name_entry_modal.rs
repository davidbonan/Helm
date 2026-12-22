//! The name asked by the files sidebar's New file… / New folder… / Rename…
//! (specs/files.md §3.4). Pure rendering: the caller owns the form and the change.

use std::path::Path;

use crate::files::entry_change::{stem_len, EntryChange, NameError, Naming};
use crate::theme::Palette;

const MODAL_WIDTH: f32 = 380.0;

/// Modal state owned by `HelmApp`: what is named and the name being typed.
pub struct NameEntryForm {
    naming: Naming,
    name: String,
    focused: bool,
}

impl NameEntryForm {
    pub fn new(naming: Naming) -> Self {
        Self {
            name: naming.initial_name().to_owned(),
            naming,
            focused: false,
        }
    }
}

#[derive(Default)]
pub struct NameEntryAction {
    /// The change confirmed, by the button or `Enter`.
    pub change: Option<EntryChange>,
    /// Cancel, `Esc`, click outside.
    pub dismiss: bool,
}

pub fn name_entry_modal(
    ui: &mut egui::Ui,
    palette: &Palette,
    root: &Path,
    form: &mut NameEntryForm,
) -> NameEntryAction {
    let mut action = NameEntryAction::default();
    let modal = egui::Modal::new(egui::Id::new("name_entry_modal"))
        .frame(crate::ui::modal_frame(ui.style()))
        .show(ui.ctx(), |ui| {
            crate::ui::modal_controls_style(ui);
            ui.set_width(MODAL_WIDTH);
            ui.label(egui::RichText::new(title(&form.naming)).strong());
            ui.add_space(4.0);
            ui.label(egui::RichText::new(location(&form.naming)).color(palette.text_secondary));
            ui.add_space(12.0);
            name_field(ui, form);
            let change = form.naming.change(root, &form.name);
            if let Some(problem) = change.as_ref().err().and_then(|err| problem(*err)) {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(problem).color(palette.git_deleted));
            }
            ui.add_space(16.0);
            footer(ui, palette, form, change.ok(), &mut action);
        });
    if modal.should_close() {
        action.dismiss = true;
    }
    action
}

/// Focused on opening, the name selected up to its extension.
fn name_field(ui: &mut egui::Ui, form: &mut NameEntryForm) {
    let mut output = egui::TextEdit::singleline(&mut form.name)
        .desired_width(f32::INFINITY)
        .show(ui);
    if std::mem::replace(&mut form.focused, true) {
        return;
    }
    output.response.request_focus();
    let stem = form.name[..stem_len(&form.name)].chars().count();
    let selection =
        egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(stem));
    output.state.cursor.set_char_range(Some(selection));
    output.state.store(ui.ctx(), output.response.id);
}

fn footer(
    ui: &mut egui::Ui,
    palette: &Palette,
    form: &NameEntryForm,
    change: Option<EntryChange>,
    action: &mut NameEntryAction,
) {
    let confirmed_by_key = crate::ui::modal_confirm_pressed(ui);
    ui.horizontal(|ui| {
        if ui.button("Cancel").clicked() {
            action.dismiss = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label =
                egui::RichText::new(confirm_label(&form.naming)).color(egui::Color32::WHITE);
            let button = egui::Button::new(label).fill(palette.primary_button_fill());
            let clicked = ui.add_enabled(change.is_some(), button).clicked();
            if clicked || confirmed_by_key {
                action.change = change;
            }
        });
    });
}

fn title(naming: &Naming) -> String {
    match naming {
        Naming::NewFile { .. } => "New file".to_owned(),
        Naming::NewFolder { .. } => "New folder".to_owned(),
        Naming::Rename(_) => format!("Rename “{}”", naming.initial_name()),
    }
}

fn location(naming: &Naming) -> String {
    match naming.folder() {
        "" => "At the root of the worktree".to_owned(),
        folder => format!("In {folder}"),
    }
}

fn confirm_label(naming: &Naming) -> &'static str {
    match naming {
        Naming::NewFile { .. } | Naming::NewFolder { .. } => "Create",
        Naming::Rename(_) => "Rename",
    }
}

/// Nothing to say of a name not typed yet.
fn problem(error: NameError) -> Option<&'static str> {
    match error {
        NameError::Empty | NameError::Unchanged => None,
        NameError::Invalid => Some("This name cannot be used."),
        NameError::Taken => Some("This name is already taken."),
    }
}
