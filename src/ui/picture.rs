//! Image bytes made into something the GPU takes: a texture wider or taller than
//! the renderer's `max_texture_side` aborts the whole app.

use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageReader};

/// The picture `bytes` hold, upright, scaled down (aspect kept) until no side exceeds
/// `max_side`; `None` when helm cannot read it.
pub fn decode_fitted(bytes: &[u8], max_side: usize) -> Option<egui::ColorImage> {
    let mut decoded = decode_upright(bytes)?;
    let max_side = u32::try_from(max_side).unwrap_or(u32::MAX);
    if decoded.width() > max_side || decoded.height() > max_side {
        decoded = decoded.resize(max_side, max_side, FilterType::Triangle);
    }
    let rgba = decoded.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(
        size,
        rgba.as_raw(),
    ))
}

/// A phone stores a photo as its sensor saw it, and how it was held beside it.
fn decode_upright(bytes: &[u8]) -> Option<DynamicImage> {
    let reader = ImageReader::new(std::io::Cursor::new(bytes));
    let mut decoder = reader.with_guessed_format().ok()?.into_decoder().ok()?;
    // `ImageReader::decode` reserves this itself; going through the decoder skips it.
    let mut limits = image::Limits::default();
    limits.reserve(decoder.total_bytes()).ok()?;
    decoder.set_limits(limits).ok()?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut decoded = DynamicImage::from_decoder(decoder).ok()?;
    decoded.apply_orientation(orientation);
    Some(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbaImage::new(width, height)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("encode png");
        bytes
    }

    #[test]
    fn a_picture_taller_than_the_gpu_takes_is_scaled_to_fit() {
        let image = decode_fitted(&png(30, 400), 100).expect("decoded");
        assert_eq!(image.size, [8, 100]);
    }

    #[test]
    fn a_photo_taken_upright_stands_upright() {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(40, 30)
            .write_to(&mut bytes, image::ImageFormat::Jpeg)
            .expect("encode jpeg");
        let turned_a_quarter = b"\xff\xe1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        let mut photo = bytes.into_inner();
        photo.splice(2..2, turned_a_quarter.iter().copied());

        let image = decode_fitted(&photo, 100).expect("decoded");

        assert_eq!(image.size, [30, 40]);
    }

    #[test]
    fn a_picture_within_the_limit_keeps_its_size() {
        let image = decode_fitted(&png(30, 40), 100).expect("decoded");
        assert_eq!(image.size, [30, 40]);
    }
}
