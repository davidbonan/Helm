//! The user's side of the feed: a message's images over its bubble, a shell command.

use super::links::{thumbnails, ChatLinks};
use crate::conversation::entry::Image;
use crate::conversation::shell::shown_line;
use crate::theme::Palette;
use crate::ui::markdown::{MdStyle, READING_TEXT_SIZE};
use crate::ui::tones::Tones;

/// The share of the column a bubble takes at most.
const BUBBLE_SHARE: f32 = 0.78;
const BUBBLE_RADIUS: u8 = 17;
/// A line taller than its face sets its glyphs over its middle: more room above.
const BUBBLE_MARGIN: egui::Margin = egui::Margin {
    left: 15,
    right: 15,
    top: 10,
    bottom: 7,
};
/// Inline code sets wider than the proportional face the bubble is measured in.
const CODE_SLACK: f32 = 16.0;
const SLACK: f32 = 2.0;
const SHELL_TEXT: f32 = 13.5;
/// Between a message's images and its bubble.
const IMAGE_GAP: f32 = 4.0;

pub(super) fn user_message(
    ui: &mut egui::Ui,
    palette: &Palette,
    links: &ChatLinks<'_>,
    (text, images): (&str, &[Image]),
) {
    thumbnails(ui, palette, images, egui::Align::Max);
    if text.is_empty() {
        return;
    }
    if !images.is_empty() {
        ui.add_space(IMAGE_GAP);
    }
    let style = MdStyle {
        text: palette.text_primary,
        ..Tones::of(palette).prose(palette)
    };
    let natural = widest_line(ui, text, &egui::FontId::proportional(READING_TEXT_SIZE))
        + widest_spacing(text, style.letter_spacing)
        + if text.contains('`') {
            CODE_SLACK
        } else {
            SLACK
        };
    bubble(ui, palette, natural, |ui| {
        links.styled_message(ui, palette, text, &style);
    });
}

/// A shell-mode command: `! command` in the code face, its lines kept.
pub(super) fn shell_message(ui: &mut egui::Ui, palette: &Palette, command: &str) {
    let text = shown_line(command);
    let font = egui::FontId::monospace(SHELL_TEXT);
    let natural = widest_line(ui, &text, &font);
    bubble(ui, palette, natural, |ui| {
        let text = egui::RichText::new(&text)
            .font(font)
            .color(palette.text_primary);
        ui.add(egui::Label::new(text).wrap());
    });
}

/// On the column's right edge, `natural` wide until it wraps.
fn bubble(ui: &mut egui::Ui, palette: &Palette, natural: f32, body: impl FnOnce(&mut egui::Ui)) {
    let width = natural.min(ui.available_width() * BUBBLE_SHARE);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
        egui::Frame::new()
            .fill(Tones::of(palette).bubble)
            .corner_radius(BUBBLE_RADIUS)
            .inner_margin(BUBBLE_MARGIN)
            .show(ui, |ui| {
                ui.set_width(width);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), body);
            });
    });
}

/// The width `text`'s longest line takes unwrapped.
fn widest_line(ui: &egui::Ui, text: &str, font: &egui::FontId) -> f32 {
    text.lines()
        .map(|line| {
            let galley = ui.painter().layout_no_wrap(
                line.to_owned(),
                font.clone(),
                egui::Color32::PLACEHOLDER,
            );
            galley.size().x
        })
        .fold(0.0, f32::max)
        .ceil()
}

fn widest_spacing(text: &str, letter_spacing: f32) -> f32 {
    let longest = text.lines().map(|line| line.chars().count()).max();
    longest.unwrap_or_default() as f32 * letter_spacing
}
