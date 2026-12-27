//! The images chats, PR bodies and documents embed (pull-requests.md §11), by URL:
//! asked for as they are drawn, fetched by the app, held as textures up to a budget.
//! They live in egui's memory: they are drawn from surfaces that share no state.

use std::collections::HashMap;

/// What the textures may take together before those out of view are let go.
const TEXTURE_BUDGET_BYTES: usize = 256 * 1024 * 1024;

#[derive(Clone)]
pub enum MdImage {
    /// `size` is known when it was loaded before: its place is kept while it returns.
    Loading {
        size: Option<egui::Vec2>,
    },
    Ready(egui::TextureHandle),
    Failed(String),
}

#[derive(Clone)]
struct Held {
    image: MdImage,
    is_evicted: bool,
    last_seen_frame: u64,
}

#[derive(Clone, Default)]
struct EmbeddedImages {
    by_url: HashMap<String, Held>,
    wanted: Vec<String>,
}

impl EmbeddedImages {
    /// `true` when `url` was not already asked for.
    fn want(&mut self, url: &str) -> bool {
        let is_new = !self.wanted.iter().any(|wanted| wanted == url);
        if is_new {
            self.wanted.push(url.to_owned());
        }
        is_new
    }

    /// Lets go of the textures out of view, the longest unseen first, until the rest
    /// fits `budget`.
    fn evict_unseen(&mut self, frame: u64, budget: usize) {
        let mut used: usize = self.by_url.values().map(|held| bytes_of(&held.image)).sum();
        let mut unseen: Vec<&mut Held> = self
            .by_url
            .values_mut()
            .filter(|held| held.last_seen_frame + 1 < frame)
            .collect();
        unseen.sort_by_key(|held| held.last_seen_frame);
        for held in unseen {
            if used <= budget {
                return;
            }
            let MdImage::Ready(texture) = &held.image else {
                continue;
            };
            used -= bytes_of(&held.image);
            held.image = MdImage::Loading {
                size: Some(texture.size_vec2()),
            };
            held.is_evicted = true;
        }
    }
}

/// RGBA, and a third more for the mipmaps.
fn bytes_of(image: &MdImage) -> usize {
    match image {
        MdImage::Ready(texture) => texture.size().iter().product::<usize>() * 16 / 3,
        MdImage::Loading { .. } | MdImage::Failed(_) => 0,
    }
}

fn with_images<R>(ctx: &egui::Context, access: impl FnOnce(&mut EmbeddedImages) -> R) -> R {
    let id = egui::Id::new("embedded_images");
    ctx.data_mut(|d| access(d.get_temp_mut_or_default(id)))
}

/// The image at `url` as it is held; one never seen is asked of the app.
pub(crate) fn image_or_request(ctx: &egui::Context, url: &str) -> MdImage {
    let (image, is_asked) = with_images(ctx, |images| match images.by_url.get(url) {
        Some(held) => (held.image.clone(), false),
        None => (MdImage::Loading { size: None }, images.want(url)),
    });
    if is_asked {
        ctx.request_repaint();
    }
    image
}

/// Holds on to the image drawn in `rect` while that is in view, and asks for it again
/// when it had been let go.
pub(crate) fn keep_in_view(ui: &egui::Ui, url: &str, rect: egui::Rect) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let frame = ui.ctx().cumulative_frame_nr();
    let is_asked = with_images(ui.ctx(), |images| {
        let Some(held) = images.by_url.get_mut(url) else {
            return false;
        };
        held.last_seen_frame = frame;
        held.is_evicted && images.want(url)
    });
    if is_asked {
        ui.ctx().request_repaint();
    }
}

/// The images asked for since the last call, loading from now on.
pub fn take_wanted(ctx: &egui::Context) -> Vec<String> {
    with_images(ctx, |images| {
        let wanted = std::mem::take(&mut images.wanted);
        for url in &wanted {
            images
                .by_url
                .entry(url.clone())
                .or_insert(Held {
                    image: MdImage::Loading { size: None },
                    is_evicted: false,
                    last_seen_frame: 0,
                })
                .is_evicted = false;
        }
        wanted
    })
}

/// Takes in what came of loading `url`.
pub fn adopt(ctx: &egui::Context, url: &str, image: MdImage) {
    let frame = ctx.cumulative_frame_nr();
    with_images(ctx, |images| {
        let last_seen_frame = images
            .by_url
            .get(url)
            .map_or(0, |held| held.last_seen_frame);
        images.by_url.insert(
            url.to_owned(),
            Held {
                image,
                is_evicted: false,
                last_seen_frame,
            },
        );
        images.evict_unseen(frame, TEXTURE_BUDGET_BYTES);
    });
}

/// An image a body asked for has not landed: what stands in for it will change size.
pub(crate) fn are_sizes_pending(ctx: &egui::Context) -> bool {
    with_images(ctx, |images| {
        let is_new = |url: &String| !images.by_url.contains_key(url);
        images.wanted.iter().any(is_new)
            || images
                .by_url
                .values()
                .any(|held| matches!(held.image, MdImage::Loading { size: None }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: usize = 4096;
    /// One more than the budget holds.
    const URLS: [&str; 4] = ["a", "b", "c", "d"];

    fn load_wanted(ctx: &egui::Context) -> Vec<String> {
        let wanted = take_wanted(ctx);
        for url in &wanted {
            let pixels = egui::ColorImage::filled([SIDE, SIDE], egui::Color32::RED);
            let texture = ctx.load_texture(url, pixels, egui::TextureOptions::LINEAR);
            adopt(ctx, url, MdImage::Ready(texture));
        }
        wanted
    }

    /// A frame of the app with `shown` in view: loads what was asked for, then draws.
    fn frame(ctx: &egui::Context, shown: &[&str]) -> Vec<String> {
        let mut loaded = Vec::new();
        let input = egui::RawInput {
            max_texture_side: Some(SIDE),
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| {
            loaded = load_wanted(ui.ctx());
            for url in shown {
                image_or_request(ui.ctx(), url);
                keep_in_view(ui, url, ui.max_rect());
            }
        });
        loaded
    }

    fn is_ready(ctx: &egui::Context, url: &str) -> bool {
        matches!(image_or_request(ctx, url), MdImage::Ready(_))
    }

    #[test]
    fn past_the_budget_the_image_longest_out_of_view_is_let_go_then_returns() {
        let ctx = egui::Context::default();
        for url in URLS {
            frame(&ctx, &[url]);
            frame(&ctx, &[url]);
        }
        frame(&ctx, &["d"]);

        assert_eq!(
            URLS.map(|url| is_ready(&ctx, url)),
            [false, true, true, true]
        );
        let size = Some(egui::Vec2::splat(SIDE as f32));
        assert!(
            matches!(image_or_request(&ctx, "a"), MdImage::Loading { size: held } if held == size)
        );
        assert!(!are_sizes_pending(&ctx), "its place is known");

        frame(&ctx, &["a"]);
        assert_eq!(frame(&ctx, &["a"]), ["a"]);
        assert!(is_ready(&ctx, "a"));
    }

    #[test]
    fn images_in_view_are_kept_past_the_budget() {
        let ctx = egui::Context::default();
        for _ in 0..4 {
            frame(&ctx, &URLS);
        }

        assert_eq!(URLS.map(|url| is_ready(&ctx, url)), [true; 4]);
        assert!(
            frame(&ctx, &URLS).is_empty(),
            "none is loaded over and over"
        );
    }
}
