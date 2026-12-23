//! The pictures kept of the favorites' pages (browser.md §7): the saved ones
//! loaded at launch, each page's renewed when it is seen again.

use std::collections::HashMap;
use std::path::PathBuf;

use super::background_textures::BackgroundTextures;
use crate::browser::library::Library;
use crate::browser::page_shots::{
    key_of, load_saved, prune, save, shot_of, site_of_key, SHOTS_DIR,
};
use crate::browser::PageSnapshot;

#[derive(Default)]
pub(crate) struct PageShots {
    /// `None` off the app (tests): nothing is read or written.
    dir: Option<PathBuf>,
    /// Each page's by key, and the last one of each site by the site alone.
    textures: BackgroundTextures,
}

impl PageShots {
    /// The support dir's shots, coming in from a background read; those of sites
    /// that hold no favorite any more are deleted.
    pub(crate) fn load(ctx: &egui::Context, library: &Library) -> Self {
        let shots = Self {
            dir: crate::persistence::support_file(SHOTS_DIR),
            ..Self::default()
        };
        if let Some(dir) = shots.dir.clone() {
            prune(&dir, |key| library.has_favorite_on(site_of_key(key)));
            shots.textures.spawn(ctx, move || {
                let saved = load_saved(&dir).into_iter();
                saved.flat_map(|(key, shot)| keyed(key, &shot)).collect()
            });
        }
        shots
    }

    pub(crate) fn textures(&self) -> &HashMap<String, egui::TextureHandle> {
        self.textures.by_key()
    }

    /// `snapshot` becomes the picture of `page_url`, saved.
    pub(crate) fn take_in(&self, page_url: &str, snapshot: PageSnapshot, ctx: &egui::Context) {
        let Some(key) = key_of(page_url) else {
            return;
        };
        let dir = self.dir.clone();
        self.textures.spawn(ctx, move || {
            let Some(shot) = shot_of(&snapshot) else {
                return Vec::new();
            };
            if let Some(Err(err)) = dir.map(|dir| save(&dir, &key, &shot)) {
                eprintln!("helm: cannot save the page shot {key}: {err}");
            }
            keyed(key, &shot).into()
        });
    }

    /// The shots of the sites `is_forgotten` names, deleted from disk too.
    pub(crate) fn forget(&mut self, is_forgotten: impl Fn(&str) -> bool) {
        self.textures.forget(|key| is_forgotten(site_of_key(key)));
        if let Some(dir) = &self.dir {
            prune(dir, |key| !is_forgotten(site_of_key(key)));
        }
    }

    pub(crate) fn receive(&mut self, ctx: &egui::Context) {
        self.textures.receive(ctx);
    }
}

/// `shot` under its page's key and its site's.
fn keyed(key: String, shot: &image::RgbImage) -> [(String, egui::ColorImage); 2] {
    let size = [shot.width() as usize, shot.height() as usize];
    let image = egui::ColorImage::from_rgb(size, shot.as_raw());
    [(site_of_key(&key).to_owned(), image.clone()), (key, image)]
}
