//! Image bytes made into something the GPU takes: a texture wider or taller than
//! the renderer's `max_texture_side` aborts the whole app.

use image::imageops::FilterType;

/// The picture `bytes` hold, scaled down (aspect kept) until no side exceeds
/// `max_side`; `None` when helm cannot read it.
pub fn decode_fitted(bytes: &[u8], max_side: usize) -> Option<egui::ColorImage> {
    let mut decoded = image::load_from_memory(bytes).ok()?;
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
    fn a_picture_within_the_limit_keeps_its_size() {
        let image = decode_fitted(&png(30, 40), 100).expect("decoded");
        assert_eq!(image.size, [30, 40]);
    }
}
