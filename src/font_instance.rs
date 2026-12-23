//! Glyph advances of a variable font's instance. epaint draws the outlines at the
//! coordinates it is given but spaces them with the default instance's advances: an SF
//! set for text would come out as tight as SF set for titles.

use skrifa::instance::{LocationRef, Size};
use skrifa::raw::{types::Tag, FontRef, TableProvider};
use skrifa::{GlyphId, MetadataProvider};

const HMTX: Tag = Tag::new(b"hmtx");
/// Advance then left side bearing, two bytes each.
const LONG_METRIC_BYTES: usize = 4;

/// `font` with the default advances replaced by those of the instance at `axes`; `None`
/// when it cannot be read.
pub fn with_instance_advances(font: &[u8], axes: &[(&str, f32)]) -> Option<Vec<u8>> {
    let parsed = FontRef::new(font).ok()?;
    let location = parsed.axes().location(axes.iter().copied());
    let metrics = parsed.glyph_metrics(Size::unscaled(), LocationRef::from(&location));
    let advances = parsed.hhea().ok()?.number_of_h_metrics();
    let records = parsed.table_directory().table_records();
    let hmtx = records.iter().find(|record| record.tag() == HMTX)?.offset() as usize;

    let mut instance = font.to_vec();
    for glyph in 0..advances {
        let advance = metrics.advance_width(GlyphId::from(glyph))?.round() as u16;
        let at = hmtx + usize::from(glyph) * LONG_METRIC_BYTES;
        instance
            .get_mut(at..at + 2)?
            .copy_from_slice(&advance.to_be_bytes());
    }
    Some(instance)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    fn default_advance(font: &[u8], letter: char) -> f32 {
        let font = FontRef::new(font).unwrap();
        let glyph = font.charmap().map(letter).unwrap();
        font.glyph_metrics(Size::unscaled(), LocationRef::default())
            .advance_width(glyph)
            .unwrap()
    }

    #[test]
    fn text_size_spaces_its_letters_wider_than_the_default_instance() {
        let font = std::fs::read("/System/Library/Fonts/SFNS.ttf").unwrap();
        let text = with_instance_advances(&font, &[("opsz", 17.0)]).unwrap();
        assert!(default_advance(&text, 'e') > default_advance(&font, 'e'));
    }
}
