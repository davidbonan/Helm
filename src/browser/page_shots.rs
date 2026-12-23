//! Pictures of the favorites' pages (browser.md §7): the top of each page seen,
//! one JPEG per page in the support dir's `page-shots/`.

use std::path::Path;

use image::{imageops, RgbImage};

use super::{favicons, PageSnapshot};

pub const SHOTS_DIR: &str = "page-shots";
const SHOT_WIDTH: u32 = 480;
const SHOT_HEIGHT: u32 = 300;
const SITE_SEPARATOR: char = '~';
const EXTENSION: &str = ".jpg";

/// What a page's shot is kept under: its site, then its address less the
/// fragment, hashed; `None` for a page off the web.
pub fn key_of(page_url: &str) -> Option<String> {
    let site = favicons::site_of(page_url)?;
    let address = page_url.split('#').next().unwrap_or(page_url);
    let address = address.strip_suffix('/').unwrap_or(address);
    Some(format!("{site}{SITE_SEPARATOR}{:016x}", fnv1a(address)))
}

pub fn site_of_key(key: &str) -> &str {
    key.split(SITE_SEPARATOR).next().unwrap_or(key)
}

/// File names outlive the build, which `DefaultHasher` does not promise.
fn fnv1a(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The top of the page at the shots' shape, scaled down to it; `None` for an
/// empty snapshot.
pub fn shot_of(snapshot: &PageSnapshot) -> Option<RgbImage> {
    let (width, height) = (
        u32::try_from(snapshot.width).ok()?,
        u32::try_from(snapshot.height).ok()?,
    );
    let rgb: Vec<u8> = snapshot
        .rgba_premultiplied
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    let page = RgbImage::from_raw(width, height, rgb)?;
    let shown_height = (width * SHOT_HEIGHT / SHOT_WIDTH).min(height);
    if shown_height == 0 {
        return None;
    }
    let top = imageops::crop_imm(&page, 0, 0, width, shown_height).to_image();
    let shot_height = (SHOT_WIDTH * shown_height / width).max(1);
    Some(imageops::resize(
        &top,
        SHOT_WIDTH,
        shot_height,
        imageops::FilterType::Triangle,
    ))
}

pub fn save(dir: &Path, key: &str, shot: &RgbImage) -> image::ImageResult<()> {
    std::fs::create_dir_all(dir)?;
    shot.save_with_format(
        dir.join(format!("{key}{EXTENSION}")),
        image::ImageFormat::Jpeg,
    )
}

/// Every shot kept in `dir`, oldest first, by key.
pub fn load_saved(dir: &Path) -> Vec<(String, RgbImage)> {
    let mut files = saved_files(dir);
    files.sort_by_key(|(_, entry)| entry.metadata().and_then(|meta| meta.modified()).ok());
    files
        .into_iter()
        .filter_map(|(key, entry)| Some((key, image::open(entry.path()).ok()?.to_rgb8())))
        .collect()
}

/// Deletes the shots of `dir` whose key `is_kept` refuses.
pub fn prune(dir: &Path, is_kept: impl Fn(&str) -> bool) {
    for (key, entry) in saved_files(dir) {
        if is_kept(&key) {
            continue;
        }
        if let Err(err) = std::fs::remove_file(entry.path()) {
            eprintln!("helm: cannot delete the page shot {key}: {err}");
        }
    }
}

fn saved_files(dir: &Path) -> Vec<(String, std::fs::DirEntry)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let key = entry
                .file_name()
                .to_str()?
                .strip_suffix(EXTENSION)?
                .to_owned();
            Some((key, entry))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(width: usize, height: usize) -> PageSnapshot {
        PageSnapshot {
            width,
            height,
            rgba_premultiplied: [200, 40, 40, 255].repeat(width * height),
        }
    }

    #[test]
    fn a_page_keeps_one_shot_whatever_its_fragment_and_never_another_page_s() {
        let admin = key_of("http://localhost:3000/admin");
        assert_eq!(admin, key_of("http://localhost:3000/admin/#users"));
        assert_ne!(admin, key_of("http://localhost:3000/invoices"));
        assert_eq!(site_of_key(&admin.unwrap()), "localhost:3000");
        assert_eq!(key_of("about:blank"), None);
    }

    #[test]
    fn a_shot_is_the_top_of_the_page_at_its_own_shape() {
        let shape = |width, height| shot_of(&snapshot(width, height)).map(|shot| shot.dimensions());
        assert_eq!(shape(960, 2000), Some((480, 300)));
        assert_eq!(shape(960, 300), Some((480, 150)));
        assert_eq!(shape(0, 0), None);
    }

    #[test]
    fn saved_shots_load_back_until_pruned() {
        let dir = tempfile::tempdir().expect("tempdir");
        let shot = shot_of(&snapshot(48, 30)).expect("shot");
        for site in ["docs.rs~1", "jira.dev~2"] {
            save(dir.path(), site, &shot).expect("save");
        }
        prune(dir.path(), |key| site_of_key(key) == "docs.rs");
        let keys: Vec<String> = load_saved(dir.path())
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        assert_eq!(keys, ["docs.rs~1"]);
    }
}
