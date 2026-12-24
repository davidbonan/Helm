//! Site icons (browser.md §10): one PNG per site (`host:port`), at most 64 px,
//! in the support dir's `favicons/`.

use std::path::{Path, PathBuf};

use super::url;

pub const ICONS_DIR: &str = "favicons";
const ICON_SIZE: u32 = 64;
const FETCH_TIMEOUT_SECS: &str = "5";
const MAX_ICON_BYTES: &str = "1048576";

/// The site a page's icon is kept under; `None` for a page off the web.
pub fn site_of(page_url: &str) -> Option<&str> {
    let site = url::display_parts(page_url).0;
    (url::is_web(page_url) && !site.is_empty() && !site.contains(['/', '\\'])).then_some(site)
}

/// An icon file's bytes, at most 64 px wide; `None` when blank or not an image
/// helm decodes (SVG included).
pub fn decode(bytes: &[u8]) -> Option<image::RgbaImage> {
    let image = image::load_from_memory(bytes).ok()?;
    let fitted = if image.width().max(image.height()) > ICON_SIZE {
        image.resize(ICON_SIZE, ICON_SIZE, image::imageops::FilterType::Lanczos3)
    } else {
        image
    };
    Some(fitted.to_rgba8()).filter(|icon| !is_blank(icon))
}

/// One color all over: some sites serve a white square.
fn is_blank(icon: &image::RgbaImage) -> bool {
    let mut pixels = icon.pixels();
    let first = pixels.next();
    pixels.all(|pixel| Some(pixel) == first)
}

/// The icon at `icon_url`, through `curl`: nothing on a failure, a timeout or
/// a file over 1 MB.
pub fn download(icon_url: &str) -> Option<Vec<u8>> {
    let output = std::process::Command::new("curl")
        .args([
            "--globoff",
            "--proto",
            "=http,https",
            "--silent",
            "--fail",
            "--location",
            "--max-time",
            FETCH_TIMEOUT_SECS,
            "--max-filesize",
            MAX_ICON_BYTES,
            "--",
            icon_url,
        ])
        .output()
        .ok()?;
    (output.status.success() && !output.stdout.is_empty()).then_some(output.stdout)
}

/// `icon` filling a square of its own: one that does not already gets a white
/// ground around it, or a dark glyph is lost on a dark frame.
pub fn tile_of(icon: &image::RgbaImage) -> image::RgbaImage {
    if fills_its_square(icon) {
        return icon.clone();
    }
    let side = icon.width().max(icon.height());
    let inset = side / 6;
    let mut tile = image::RgbaImage::from_pixel(
        side + 2 * inset,
        side + 2 * inset,
        image::Rgba([255, 255, 255, 255]),
    );
    let (left, top) = (
        inset + (side - icon.width()) / 2,
        inset + (side - icon.height()) / 2,
    );
    image::imageops::overlay(&mut tile, icon, i64::from(left), i64::from(top));
    tile
}

/// Opaque near its corners, rounded ones included.
fn fills_its_square(icon: &image::RgbaImage) -> bool {
    const OPAQUE: u8 = 200;
    let near = |length: u32| [length / 10, length - 1 - length / 10];
    let (width, height) = icon.dimensions();
    width > 0
        && height > 0
        && near(width)
            .into_iter()
            .flat_map(|x| near(height).map(|y| (x, y)))
            .all(|(x, y)| icon.get_pixel(x, y)[3] >= OPAQUE)
}

fn icon_path(dir: &Path, site: &str) -> PathBuf {
    dir.join(format!("{site}.png"))
}

pub fn save(dir: &Path, site: &str, icon: &image::RgbaImage) -> image::ImageResult<()> {
    std::fs::create_dir_all(dir)?;
    icon.save_with_format(icon_path(dir, site), image::ImageFormat::Png)
}

/// Every icon kept in `dir`, by site, the blank ones left out.
pub fn load_saved(dir: &Path) -> Vec<(String, image::RgbaImage)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let site = path.file_name()?.to_str()?.strip_suffix(".png")?.to_owned();
            let icon = image::open(&path).ok()?.to_rgba8();
            (!is_blank(&icon)).then_some((site, icon))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(size: u32) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_fn(size, size, |x, _| {
            image::Rgba([0, 0, 0, (x * 255 / size) as u8])
        })
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("encode");
        bytes.into_inner()
    }

    #[test]
    fn an_icon_is_kept_per_host_and_port() {
        assert_eq!(
            site_of("http://localhost:5173/admin"),
            Some("localhost:5173")
        );
        assert_eq!(site_of("https://github.com/helm"), Some("github.com"));
        assert_eq!(site_of("about:blank"), None);
    }

    #[test]
    fn a_big_icon_shrinks_to_64_px_and_a_small_one_keeps_its_size() {
        assert_eq!(
            decode(&png(180)).map(|icon| icon.dimensions()),
            Some((64, 64))
        );
        assert_eq!(
            decode(&png(16)).map(|icon| icon.dimensions()),
            Some((16, 16))
        );
        assert_eq!(decode(b"<svg xmlns='http://www.w3.org/2000/svg'/>"), None);
    }

    #[test]
    fn a_blank_icon_is_no_icon() {
        let dir = tempfile::tempdir().expect("tempdir");
        let white = image::RgbaImage::from_pixel(16, 16, image::Rgba([255; 4]));
        save(dir.path(), "blank.dev", &white).expect("save");
        assert_eq!(load_saved(dir.path()), vec![]);
        let file = std::fs::read(dir.path().join("blank.dev.png")).expect("read");
        assert_eq!(decode(&file), None);
    }

    #[test]
    fn a_glyph_gets_a_white_ground_and_a_filled_icon_stays_as_it_is() {
        let filled = image::RgbaImage::from_pixel(32, 32, image::Rgba([20, 30, 40, 255]));
        assert_eq!(tile_of(&filled), filled);
        let mut glyph = image::RgbaImage::new(30, 30);
        glyph.put_pixel(15, 15, image::Rgba([0, 0, 0, 255]));
        let tile = tile_of(&glyph);
        assert_eq!(tile.dimensions(), (40, 40));
        assert_eq!(tile.get_pixel(0, 0).0, [255; 4]);
        assert_eq!(tile.get_pixel(20, 20).0, [0, 0, 0, 255]);
    }

    #[test]
    fn saved_icons_load_back_under_their_site() {
        let dir = tempfile::tempdir().expect("tempdir");
        let icon = decode(&png(32)).expect("decode");
        save(dir.path(), "localhost:5173", &icon).expect("save");
        let loaded = load_saved(dir.path());
        assert_eq!(loaded, vec![("localhost:5173".to_owned(), icon)]);
    }
}
