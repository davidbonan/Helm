//! The chat's tones (design-system.md §4, *Chat*): the canvas, one surface raised over
//! it and one sunk under it, each a step of the theme's own canvas and text.

use crate::theme::{blend, Palette};
use crate::ui::markdown::{BlockStyle, MdStyle, QuietBlocks, CHAT_TEXT_SIZE};
use crate::ui::with_alpha;

const LINE_SPACING: f32 = 1.6;
const LETTER_SPACING: f32 = 0.1;
/// How much of a link is the accent, the rest the text's own tone.
const LINK_ACCENT: f32 = 0.72;

pub(super) struct Tones {
    /// The one raised surface: composer, waits, menus.
    pub lift: egui::Color32,
    /// The user's messages.
    pub bubble: egui::Color32,
    /// Code and commands.
    pub sunk: egui::Color32,
    pub hairline: egui::Color32,
    /// Prose; emphasis takes the theme's `text_primary`.
    pub body: egui::Color32,
    pub muted: egui::Color32,
    pub link: egui::Color32,
    /// Over a row or a button, hovered or selected.
    pub tint: egui::Color32,
    /// A neutral button at rest.
    pub neutral: egui::Color32,
}

impl Tones {
    pub fn of(palette: &Palette) -> Self {
        let Palette {
            bg_canvas: canvas,
            text_primary: text,
            ..
        } = *palette;
        let tint = |alpha| with_alpha(text, alpha);
        let shared = Self {
            lift: blend(canvas, text, 0.052),
            bubble: blend(canvas, text, 0.052),
            sunk: blend(canvas, egui::Color32::BLACK, 0.18),
            hairline: tint(22),
            body: blend(text, canvas, 0.14),
            muted: blend(text, canvas, 0.43),
            link: blend(text, palette.accent, LINK_ACCENT),
            tint: tint(17),
            neutral: tint(22),
        };
        if palette.dark {
            return shared;
        }
        Self {
            lift: blend(canvas, egui::Color32::WHITE, 0.5),
            bubble: blend(canvas, text, 0.08),
            sunk: blend(canvas, text, 0.045),
            hairline: tint(28),
            body: blend(text, canvas, 0.1),
            muted: blend(text, canvas, 0.34),
            ..shared
        }
    }

    /// How a message sets its markdown.
    pub fn prose(&self, palette: &Palette) -> MdStyle {
        MdStyle {
            text_size: CHAT_TEXT_SIZE,
            code_size: CHAT_TEXT_SIZE - 1.5,
            line_spacing: LINE_SPACING,
            letter_spacing: LETTER_SPACING,
            family: egui::FontFamily::Proportional,
            text: self.body,
            strong: palette.text_primary,
            link: self.link,
            paragraph_gap: 14.0,
            item_gap: 5.0,
            blocks: BlockStyle::Quiet(self.blocks()),
        }
    }

    pub fn blocks(&self) -> QuietBlocks {
        QuietBlocks {
            sunk: self.sunk,
            hairline: self.hairline,
            muted: self.muted,
            code_tint: self.tint,
        }
    }
}
