//! Over the composer: the messages typed while Claude works, which Claude Code holds
//! until it is ready (conversation.md §14) — taken back to the draft, or cancelled.

use lucide_icons::Icon;

use super::column;
use super::composer::icon_button;
use crate::conversation::entry::Entry;
use crate::theme::{Palette, RADIUS_CARD};

const TEXT: f32 = 13.0;
const SMALL: f32 = 12.0;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum QueuedAction {
    /// Back to the draft, as `↑` in Claude Code's field.
    Edit,
    Cancel,
}

pub(super) fn queued_tray(
    ui: &mut egui::Ui,
    palette: &Palette,
    queued: &[Entry],
) -> Option<QueuedAction> {
    if queued.is_empty() {
        return None;
    }
    egui::Panel::bottom(ui.id().with("chat_queued"))
        .frame(egui::Frame::NONE)
        .resizable(false)
        .show_separator_line(false)
        .show_inside(ui, |ui| {
            column(ui, |ui| {
                let action = egui::Frame::new()
                    .fill(palette.bg_surface)
                    .stroke(egui::Stroke::new(1.0_f32, palette.border_subtle))
                    .corner_radius(RADIUS_CARD)
                    .inner_margin(egui::Margin::symmetric(12, 4))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let action = head(ui, palette);
                        for message in queued {
                            preview(ui, palette, message);
                        }
                        ui.add_space(4.0);
                        action
                    })
                    .inner;
                ui.add_space(8.0);
                action
            })
        })
        .inner
}

/// *Queued*, what becomes of the messages, and the two actions.
fn head(ui: &mut egui::Ui, palette: &Palette) -> Option<QueuedAction> {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            egui::RichText::new("Queued")
                .family(crate::theme::medium_family(ui.ctx()))
                .size(SMALL)
                .color(palette.text_muted),
        );
        ui.label(
            egui::RichText::new("· sent once Claude is ready")
                .size(SMALL)
                .color(palette.text_muted),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let cancel = icon_button(ui, palette, Icon::X, "Cancel queued messages");
            let edit = icon_button(ui, palette, Icon::Pencil, "Edit queued messages (↑)");
            match (cancel, edit) {
                (true, _) => Some(QueuedAction::Cancel),
                (false, true) => Some(QueuedAction::Edit),
                (false, false) => None,
            }
        })
        .inner
    })
    .inner
}

/// The message's first line, `…` when more follow; *Image* for one with no text.
fn preview(ui: &mut egui::Ui, palette: &Palette, message: &Entry) {
    let Entry::User { text, images } = message else {
        return;
    };
    let mut lines = text.lines();
    let shown = match lines.next() {
        Some(first) if lines.next().is_some() => format!("{first} …"),
        Some(first) => first.to_owned(),
        None if images.is_empty() => return,
        None => "Image".to_owned(),
    };
    ui.add(
        egui::Label::new(
            egui::RichText::new(shown)
                .size(TEXT)
                .color(palette.text_secondary),
        )
        .truncate(),
    );
}
