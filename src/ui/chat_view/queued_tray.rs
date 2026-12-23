//! Over the composer: the messages typed while Claude works, which Claude Code holds
//! until it is ready (conversation.md §14) — taken back to the draft, or cancelled.

use super::surface::{text_button, INSET};
use crate::conversation::entry::Entry;
use crate::theme::Palette;
use crate::ui::tones::Tones;

const TEXT: f32 = 13.0;
const ROW_HEIGHT: f32 = 22.0;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum QueuedAction {
    /// Back to the draft, as `↑` in Claude Code's field.
    Edit,
    Cancel,
}

/// A line per message, the first one's carrying what acts on them all.
pub(super) fn queued_tray(
    ui: &mut egui::Ui,
    palette: &Palette,
    queued: &[Entry],
) -> Option<QueuedAction> {
    let previews: Vec<String> = queued.iter().filter_map(preview).collect();
    let mut action = None;
    for (index, text) in previews.iter().enumerate() {
        let size = egui::vec2(ui.available_width(), ROW_HEIGHT);
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            ui.add_space(INSET);
            if index == 0 {
                action = actions(ui, palette);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add_space(INSET);
                message(ui, palette, (index, text));
            });
        });
    }
    if !previews.is_empty() {
        ui.add_space(6.0);
    }
    action
}

/// Right to left.
fn actions(ui: &mut egui::Ui, palette: &Palette) -> Option<QueuedAction> {
    let cancel = text_button(ui, palette, ("Cancel", "Cancel queued messages"), TEXT);
    let edit = text_button(ui, palette, ("Edit", "Edit queued messages (↑)"), TEXT);
    match (cancel, edit) {
        (true, _) => Some(QueuedAction::Cancel),
        (false, true) => Some(QueuedAction::Edit),
        (false, false) => None,
    }
}

fn message(ui: &mut egui::Ui, palette: &Palette, (index, text): (usize, &str)) {
    let tones = Tones::of(palette);
    let turn = if index == 0 { "Next:" } else { "Then:" };
    ui.label(egui::RichText::new(turn).size(TEXT).color(tones.muted));
    let text = egui::RichText::new(text).size(TEXT).color(tones.body);
    ui.add(egui::Label::new(text).truncate());
}

/// The message's first line, `…` when more follow; *Image* for one with no text.
fn preview(message: &Entry) -> Option<String> {
    let text = message.prompt().unwrap_or_default();
    let mut lines = text.lines();
    match lines.next() {
        Some(first) if lines.next().is_some() => Some(format!("{first} …")),
        Some(first) => Some(first.to_owned()),
        None if message.images().is_empty() => None,
        None => Some("Image".to_owned()),
    }
}
