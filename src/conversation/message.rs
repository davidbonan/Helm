//! A message on its way to Claude Code (specs/conversation.md §14): its images stand
//! in the text as Claude Code's own `[Image #n]` tags.

use std::path::{Path, PathBuf};

use crate::conversation::entry::{Entry, Image};

/// What opens and closes the tag Claude Code shows an image as.
pub const IMAGE_TAG: (&str, &str) = ("[Image #", "]");
/// The formats Claude Code attaches when their path is pasted; any other stays a path.
const ATTACHED_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Message {
    pub text: String,
    /// The images the text's `[Image #n]` tags stand for, `n` from 1.
    pub images: Vec<PathBuf>,
}

/// One paste into Claude Code's field.
#[derive(Debug, PartialEq, Eq)]
pub enum Paste<'a> {
    Text(&'a str),
    Image(&'a Path),
}

/// As the feed shows it once sent.
impl From<Message> for Entry {
    fn from(message: Message) -> Self {
        let images = message.images.into_iter().map(Image::File).collect();
        Self::User {
            text: message.text,
            images,
        }
    }
}

impl Message {
    /// The message in pastes: Claude Code attaches an image only when its path is
    /// pasted alone.
    pub fn pastes(&self) -> Vec<Paste<'_>> {
        let mut pastes = Vec::new();
        let mut rest = self.text.as_str();
        while let Some((before, image, after)) = self.split_at_image(rest) {
            pastes.extend((!before.is_empty()).then_some(Paste::Text(before)));
            pastes.push(Paste::Image(image));
            rest = after;
        }
        pastes.extend((!rest.is_empty()).then_some(Paste::Text(rest)));
        pastes
    }

    /// `text` around its first tag that stands for an image.
    fn split_at_image<'a>(&'a self, text: &'a str) -> Option<(&'a str, &'a Path, &'a str)> {
        self.images
            .iter()
            .enumerate()
            .filter_map(|(index, image)| {
                let (before, after) = text.split_once(&image_tag(index))?;
                Some((before, image.as_path(), after))
            })
            .min_by_key(|(before, ..)| before.len())
    }
}

impl From<String> for Message {
    fn from(text: String) -> Self {
        Self {
            text,
            images: Vec::new(),
        }
    }
}

/// The tag of the image at `index`, as Claude Code numbers them from 1.
pub fn image_tag(index: usize) -> String {
    format!("{}{}{}", IMAGE_TAG.0, index + 1, IMAGE_TAG.1)
}

/// The numbers of the image tags in `text`.
pub fn image_numbers(text: &str) -> impl Iterator<Item = u32> + '_ {
    text.split(IMAGE_TAG.0)
        .skip(1)
        .filter_map(|after| after.split_once(IMAGE_TAG.1)?.0.parse().ok())
}

pub fn is_attached_by_claude(path: &Path) -> bool {
    path.extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .is_some_and(|extension| ATTACHED_EXTENSIONS.contains(&extension.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_image_is_pasted_alone_where_its_tag_stands() {
        let message = Message {
            text: "compare [Image #2] with [Image #1], not [Image #3]".to_owned(),
            images: vec!["/tmp/a.png".into(), "/tmp/b.png".into()],
        };

        assert_eq!(
            message.pastes(),
            [
                Paste::Text("compare "),
                Paste::Image(Path::new("/tmp/b.png")),
                Paste::Text(" with "),
                Paste::Image(Path::new("/tmp/a.png")),
                Paste::Text(", not [Image #3]"),
            ]
        );
    }
}
