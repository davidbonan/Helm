//! Site icons of the browser panes (browser.md §10): the saved ones loaded at
//! launch, each site's fetched once a launch, all decoded off the UI thread and
//! kept as textures.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use super::background_textures::BackgroundTextures;
use crate::browser::favicons;

#[derive(Default)]
pub(crate) struct SiteIcons {
    /// `None` off the app (tests): nothing is read or written.
    dir: Option<PathBuf>,
    textures: BackgroundTextures,
    /// Sites already fetched this launch.
    fetched: HashSet<String>,
}

impl SiteIcons {
    /// The support dir's icons, coming in from a background read.
    pub(crate) fn load(ctx: &egui::Context) -> Self {
        let icons = Self {
            dir: crate::persistence::support_file(favicons::ICONS_DIR),
            ..Self::default()
        };
        if let Some(dir) = icons.dir.clone() {
            icons.textures.spawn(ctx, move || {
                let saved = favicons::load_saved(&dir).into_iter();
                saved
                    .map(|(site, icon)| (site, color_image(&icon)))
                    .collect()
            });
        }
        icons
    }

    pub(crate) fn textures(&self) -> &HashMap<String, egui::TextureHandle> {
        self.textures.by_key()
    }

    /// Fetches the icon `page_url` names, once a launch for its site.
    pub(crate) fn fetch(&mut self, page_url: &str, icon_url: &str, ctx: &egui::Context) {
        let (Some(dir), Some(site)) = (self.dir.clone(), favicons::site_of(page_url)) else {
            return;
        };
        if !self.fetched.insert(site.to_owned()) {
            return;
        }
        let (site, icon_url) = (site.to_owned(), icon_url.to_owned());
        self.textures.spawn(ctx, move || {
            favicons::download(&icon_url)
                .and_then(|bytes| keep(&dir, site, &bytes))
                .into_iter()
                .collect()
        });
    }

    /// Icons an import brought, as image files by site.
    pub(crate) fn take_in(&self, icons: Vec<(String, Vec<u8>)>, ctx: &egui::Context) {
        let Some(dir) = self.dir.clone() else {
            return;
        };
        self.textures.spawn(ctx, move || {
            icons
                .into_iter()
                .filter_map(|(site, bytes)| keep(&dir, site, &bytes))
                .collect()
        });
    }

    pub(crate) fn receive(&mut self, ctx: &egui::Context) {
        self.textures.receive(ctx);
    }
}

fn color_image(icon: &image::RgbaImage) -> egui::ColorImage {
    let icon = favicons::tile_of(icon);
    let size = [icon.width() as usize, icon.height() as usize];
    egui::ColorImage::from_rgba_unmultiplied(size, icon.as_raw())
}

/// Decodes and saves an icon file; the icon, when it is one.
fn keep(dir: &std::path::Path, site: String, bytes: &[u8]) -> Option<(String, egui::ColorImage)> {
    let icon = favicons::decode(bytes)?;
    if let Err(err) = favicons::save(dir, &site, &icon) {
        eprintln!("helm: cannot save the icon of {site}: {err}");
    }
    Some((site, color_image(&icon)))
}
