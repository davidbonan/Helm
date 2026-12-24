//! What the chat's messages name, made clickable (conversation.md §7, §14): URLs
//! and existing paths from the session's cwd, image files as thumbnails. A click
//! becomes the [`LinkAction`] a Cmd+click on the terminal would run; a right-click
//! opens a menu that also copies it.

use std::cell::RefCell;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::conversation::entry::Image;
use crate::git::diff::is_image_path;
use crate::terminal::links::{links_in_text, path_link, LinkAction};
use crate::theme::Palette;
use crate::ui::gallery::{gallery, Picture};
use crate::ui::markdown::{
    chat_markdown, md_link_clicked_id, ChatText, MdStyle, CHAT_FILE_SCHEME, LOCAL_SCHEME,
};
use crate::ui::tones::Tones;

const THUMB_GAP: f32 = 8.0;

/// Links what a message names, from the session's cwd; the image files among them
/// are noted for the thumbnails under it, less those it embeds.
pub(super) struct ChatLinks<'a> {
    cwd: &'a Path,
    named_images: RefCell<Vec<PathBuf>>,
    embedded_images: RefCell<Vec<PathBuf>>,
}

impl<'a> ChatLinks<'a> {
    pub(super) fn new(cwd: &'a Path) -> Self {
        Self {
            cwd,
            named_images: RefCell::default(),
            embedded_images: RefCell::default(),
        }
    }

    fn linkify(&self, text: &str) -> Vec<(Range<usize>, String)> {
        links_in_text(text, self.cwd)
            .into_iter()
            .map(|(range, action)| {
                if let LinkAction::File { path, .. } = &action {
                    let mut images = self.named_images.borrow_mut();
                    if is_drawable(path) && !images.contains(path) {
                        images.push(path.clone());
                    }
                }
                (range, url_of(&action))
            })
            .collect()
    }

    /// Claude's `text`, then the images it names as thumbnails.
    pub(super) fn message(&self, ui: &mut egui::Ui, palette: &Palette, text: &str) {
        self.styled_message(ui, palette, text, &Tones::of(palette).prose(palette));
    }

    pub(super) fn styled_message(
        &self,
        ui: &mut egui::Ui,
        palette: &Palette,
        text: &str,
        style: &MdStyle,
    ) {
        self.named_images.borrow_mut().clear();
        self.embedded_images.borrow_mut().clear();
        let message = ChatText {
            text,
            linkify: Some(&|text| self.linkify(text)),
            link_menu: &|link, url| self.context_menu(link, url),
            resolve_image: &|url| self.embed_image(url),
            style,
        };
        chat_markdown(ui, palette, message);
        let embedded = self.embedded_images.take();
        let images: Vec<Image> = self
            .named_images
            .take()
            .into_iter()
            .filter(|path| !embedded.contains(path))
            .map(Image::File)
            .collect();
        if !images.is_empty() {
            ui.add_space(THUMB_GAP);
            thumbnails(ui, palette, &images, egui::Align::Min);
        }
    }

    /// Notes an image the markdown embeds, and returns where it is read from: the web,
    /// or the session's cwd.
    fn embed_image(&self, url: &str) -> String {
        if url.starts_with("https://") || url.starts_with("http://") {
            return url.to_owned();
        }
        let named = percent_encoding::percent_decode_str(url).decode_utf8_lossy();
        match path_link(&named, self.cwd) {
            Some(LinkAction::File { path, .. }) => {
                let source = image_url(&path);
                self.embedded_images.borrow_mut().push(path);
                source
            }
            _ => image_url(&self.cwd.join(named.trim_start_matches(LOCAL_SCHEME))),
        }
    }

    /// The action a link clicked in the chat runs.
    fn action_of(&self, url: &str) -> Option<LinkAction> {
        if url.starts_with("https://") || url.starts_with("http://") {
            return Some(LinkAction::Url(url.to_owned()));
        }
        path_link(url, self.cwd)
    }

    /// The right-click menu of a `link` to `url`.
    pub(super) fn context_menu(&self, link: &egui::Response, url: &str) {
        link_menu(link, |ui| match self.action_of(url) {
            Some(LinkAction::Url(url)) => url_entries(ui, &url),
            Some(LinkAction::File { path, .. } | LinkAction::Folder(path)) => {
                path_entries(ui, url, &path);
            }
            None => copy_entry(ui, "Copy link", url),
        });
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

/// The right-click menu of a `link` to the file at `path`.
pub(super) fn file_context_menu(link: &egui::Response, path: &Path) {
    link_menu(link, |ui| path_entries(ui, &file_link(path), path));
}

fn link_menu(link: &egui::Response, entries: impl FnOnce(&mut egui::Ui)) {
    egui::Popup::context_menu(link)
        .style(crate::theme::menu_style)
        .show(entries);
}

fn url_entries(ui: &mut egui::Ui, url: &str) {
    if ui.button("Open link").clicked() {
        push_click(ui, url.to_owned());
        ui.close();
    }
    if ui.button("Open in default browser").clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        ui.close();
    }
    ui.separator();
    copy_entry(ui, "Copy link", url);
}

/// `url` leads to `path`, at its line when it names one.
fn path_entries(ui: &mut egui::Ui, url: &str, path: &Path) {
    if ui.button("Open in editor").clicked() {
        push_click(ui, url.to_owned());
        ui.close();
    }
    if ui.button("Reveal in Finder").clicked() {
        ui.data_mut(|d| d.insert_temp(reveal_id(), path.to_owned()));
        ui.close();
    }
    ui.separator();
    copy_entry(ui, "Copy path", &path.to_string_lossy());
}

fn copy_entry(ui: &mut egui::Ui, label: &str, copied: &str) {
    if ui.button(label).clicked() {
        ui.ctx().copy_text(copied.to_owned());
        ui.close();
    }
}

fn reveal_id() -> egui::Id {
    egui::Id::new("chat_link_reveal")
}

/// The path a link's menu asked to show in Finder this frame.
pub(super) fn take_revealed(ui: &egui::Ui) -> Option<PathBuf> {
    ui.data_mut(|d| d.remove_temp(reveal_id()))
}

/// Reports a click on a link to `url`, for [`ChatLinks::clicked_in`].
pub(super) fn push_click(ui: &egui::Ui, url: String) {
    ui.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<String>>(md_link_clicked_id())
            .push(url);
    });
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

/// The images of a message or a call, against the `align` side of the column.
pub(super) fn thumbnails(
    ui: &mut egui::Ui,
    palette: &Palette,
    images: &[Image],
    align: egui::Align,
) {
    if images.is_empty() {
        return;
    }
    let pictures: Vec<Picture> = images.iter().map(picture_of).collect();
    gallery(ui, &Tones::of(palette).blocks(), &pictures, align);
}

fn picture_of(image: &Image) -> Picture {
    match image {
        Image::File(path) => Picture {
            url: Some(image_url(path)),
            name: path.file_name().map_or_else(
                || path.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            ),
        },
        Image::Pasted => Picture {
            url: None,
            name: "Image".to_owned(),
        },
    }
}

pub(super) fn image_url(path: &Path) -> String {
    format!("{CHAT_FILE_SCHEME}{}", path.display())
}

/// Whether helm can draw it: an SVG or a HEIC stays a link.
pub(super) fn is_drawable(path: &Path) -> bool {
    is_image_path(&path.to_string_lossy())
}
