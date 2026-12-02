//! What the chat's messages name, made clickable (conversation.md §7, §14): URLs
//! and existing paths from the session's cwd, image files as thumbnails. A click
//! becomes the [`LinkAction`] a Cmd+click on the terminal would run.

use std::cell::RefCell;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::conversation::entry::Image;
use crate::conversation::render::is_image;
use crate::terminal::links::{links_in_text, path_link, LinkAction};
use crate::theme::Palette;
use crate::ui::markdown::{
    linked_markdown, md_link_clicked_id, md_thumbnail, CHAT_FILE_SCHEME, LOCAL_SCHEME,
};

const THUMB_GAP: f32 = 6.0;

/// Links what a message names, from the session's cwd; the image files among them
/// are noted for the thumbnails under it.
pub(super) struct ChatLinks<'a> {
    cwd: &'a Path,
    images: RefCell<Vec<PathBuf>>,
}

impl<'a> ChatLinks<'a> {
    pub(super) fn new(cwd: &'a Path) -> Self {
        Self {
            cwd,
            images: RefCell::new(Vec::new()),
        }
    }

    fn linkify(&self, text: &str) -> Vec<(Range<usize>, String)> {
        links_in_text(text, self.cwd)
            .into_iter()
            .map(|(range, action)| {
                if let LinkAction::File { path, .. } = &action {
                    let mut images = self.images.borrow_mut();
                    if is_image(path) && !images.contains(path) {
                        images.push(path.clone());
                    }
                }
                (range, url_of(&action))
            })
            .collect()
    }

    /// `text` as markdown, then the images it names as thumbnails.
    pub(super) fn message(&self, ui: &mut egui::Ui, palette: &Palette, text: &str) {
        self.images.borrow_mut().clear();
        linked_markdown(ui, palette, text, &|text| self.linkify(text));
        let images: Vec<Image> = self.images.take().into_iter().map(Image::File).collect();
        thumbnails(ui, palette, &images);
    }

    /// The action a link clicked in the chat runs.
    fn action_of(&self, url: &str) -> Option<LinkAction> {
        if url.starts_with("https://") || url.starts_with("http://") {
            return Some(LinkAction::Url(url.to_owned()));
        }
        path_link(url, self.cwd)
    }

    /// Runs `body`, and returns what was clicked in it: the clicks before it stay
    /// for the surfaces that made them.
    pub(super) fn clicked_in(
        &self,
        ui: &mut egui::Ui,
        body: impl FnOnce(&mut egui::Ui),
    ) -> Vec<LinkAction> {
        let earlier = take_clicks(ui);
        body(ui);
        let clicked = take_clicks(ui);
        ui.data_mut(|d| d.insert_temp(md_link_clicked_id(), earlier));
        clicked
            .iter()
            .filter_map(|url| self.action_of(url))
            .collect()
    }
}

fn take_clicks(ui: &egui::Ui) -> Vec<String> {
    ui.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Vec<String>>(md_link_clicked_id())))
}

/// What a link opens, as its hover shows it: the URL, or the path at its line.
fn url_of(action: &LinkAction) -> String {
    match action {
        LinkAction::Url(url) => url.clone(),
        LinkAction::Folder(path) => format!("{LOCAL_SCHEME}{}", path.display()),
        LinkAction::File { path, line, column } => {
            let mut url = format!("{LOCAL_SCHEME}{}", path.display());
            for number in [line, column].into_iter().map_while(|n| *n) {
                url.push_str(&format!(":{number}"));
            }
            url
        }
    }
}

/// A file a row or a message names, clicked as a link of the chat.
pub(super) fn file_link(path: &Path) -> String {
    url_of(&LinkAction::File {
        path: path.to_owned(),
        line: None,
        column: None,
    })
}

/// The images of a message or a call in a row; one pasted without a path as a tile.
pub(super) fn thumbnails(ui: &mut egui::Ui, palette: &Palette, images: &[Image]) {
    if images.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = THUMB_GAP;
        for image in images {
            match image {
                Image::File(path) => {
                    ui.vertical(|ui| {
                        md_thumbnail(
                            ui,
                            palette,
                            &format!("{CHAT_FILE_SCHEME}{}", path.display()),
                        )
                    });
                }
                Image::Pasted => {
                    ui.label(egui::RichText::new("Image").color(palette.text_muted));
                }
            }
        }
    });
}
