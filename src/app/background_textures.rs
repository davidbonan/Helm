//! Pictures read, fetched or encoded off the UI thread, kept as textures by key.

use std::collections::HashMap;

use crossbeam_channel::{Receiver, Sender};

type Picture = (String, egui::ColorImage);

pub(crate) struct BackgroundTextures {
    textures: HashMap<String, egui::TextureHandle>,
    sender: Sender<Picture>,
    receiver: Receiver<Picture>,
}

impl Default for BackgroundTextures {
    fn default() -> Self {
        let (sender, receiver) = crossbeam_channel::unbounded();
        Self {
            textures: HashMap::new(),
            sender,
            receiver,
        }
    }
}

impl BackgroundTextures {
    pub(crate) fn by_key(&self) -> &HashMap<String, egui::TextureHandle> {
        &self.textures
    }

    pub(crate) fn forget(&mut self, is_forgotten: impl Fn(&str) -> bool) {
        self.textures.retain(|key, _| !is_forgotten(key));
    }

    /// Runs `job` on a thread; `receive` brings its pictures in.
    pub(crate) fn spawn(
        &self,
        ctx: &egui::Context,
        job: impl FnOnce() -> Vec<Picture> + Send + 'static,
    ) {
        let (sender, ctx) = (self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            for picture in job() {
                let _ = sender.send(picture);
            }
            ctx.request_repaint();
        });
    }

    /// The pictures that came in since the last frame, made textures.
    pub(crate) fn receive(&mut self, ctx: &egui::Context) {
        for (key, image) in self.receiver.try_iter() {
            let texture = ctx.load_texture(&key, image, egui::TextureOptions::LINEAR);
            self.textures.insert(key, texture);
        }
    }
}
