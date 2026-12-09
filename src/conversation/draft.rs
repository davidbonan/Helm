//! The message being written to Claude in the chat (specs/conversation.md §14): an
//! image attached shows as Claude Code's own `[Image #n]` tag, its path typed in
//! its place once sent.

use std::path::PathBuf;

use crate::conversation::entry::{Entry, Image};
use crate::conversation::render::is_image;
use crate::terminal::file_drop::{drop_text, escaped_path};

#[derive(Debug, Default)]
pub struct Draft {
    pub text: String,
    /// The images the text's `[Image #n]` tags stand for, `n` from 1.
    images: Vec<PathBuf>,
}

impl Draft {
    /// Files after the text: an image as its tag, another file as its path.
    pub fn attach(&mut self, paths: &[PathBuf]) {
        if !(0..self.images.len()).any(|index| self.text.contains(&image_tag(index))) {
            self.images.clear();
        }
        for path in paths {
            let piece = if is_image(path) {
                self.images.push(path.clone());
                image_tag(self.images.len() - 1) + " "
            } else {
                drop_text([path.as_path()])
            };
            self.append(&piece);
        }
    }

    /// `text` after the draft, a space between.
    pub fn append(&mut self, text: &str) {
        if !self.text.is_empty() && !self.text.ends_with(char::is_whitespace) {
            self.text.push(' ');
        }
        self.text.push_str(text);
    }

    /// Messages taken back out of Claude Code's queue, ahead of the draft: their
    /// lines, then their images attached again — one pasted on the Mac has no path.
    pub fn put_back(&mut self, messages: &[Entry]) {
        let mut lines = Vec::new();
        let mut files = Vec::new();
        for message in messages {
            let Entry::User { text, images } = message else {
                continue;
            };
            lines.extend((!text.is_empty()).then_some(text.as_str()));
            files.extend(images.iter().filter_map(|image| match image {
                Image::File(path) => Some(path.clone()),
                Image::Pasted => None,
            }));
        }
        lines.extend((!self.text.is_empty()).then_some(self.text.as_str()));
        self.text = lines.join("\n");
        self.attach(&files);
    }

    /// The message as typed into the pane, each tag back to its image's path;
    /// nothing for a blank draft. The draft is emptied.
    pub fn take(&mut self) -> Option<String> {
        let images = std::mem::take(&mut self.images);
        let text = std::mem::take(&mut self.text);
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        Some(
            images
                .iter()
                .enumerate()
                .fold(text.to_owned(), |message, (index, path)| {
                    message.replace(&image_tag(index), &escaped_path(path))
                }),
        )
    }
}

/// The tag of the image at `index`, as Claude Code numbers them from 1.
fn image_tag(index: usize) -> String {
    format!("[Image #{}]", index + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attached(paths: &[&str]) -> Draft {
        let mut draft = Draft::default();
        draft.attach(&paths.iter().map(PathBuf::from).collect::<Vec<_>>());
        draft
    }

    #[test]
    fn an_image_shows_as_its_tag_and_is_sent_as_its_path() {
        let mut draft = attached(&["/tmp/a shot.png", "/tmp/notes.md"]);
        assert_eq!(draft.text, "[Image #1] /tmp/notes.md ");
        draft.text.push_str("what is it?");
        assert_eq!(
            draft.take().as_deref(),
            Some("/tmp/a\\ shot.png /tmp/notes.md what is it?")
        );
    }

    #[test]
    fn messages_put_back_come_before_the_draft_with_their_images() {
        let mut draft = Draft {
            text: "and this".to_owned(),
            ..Draft::default()
        };
        let queued = [
            Entry::User {
                text: "look".to_owned(),
                images: vec![Image::File("/tmp/a.png".into()), Image::Pasted],
            },
            Entry::User {
                text: "then that".to_owned(),
                images: Vec::new(),
            },
        ];

        draft.put_back(&queued);

        assert_eq!(draft.text, "look\nthen that\nand this [Image #1] ");
        assert_eq!(
            draft.take().as_deref(),
            Some("look\nthen that\nand this /tmp/a.png")
        );
    }

    #[test]
    fn tags_restart_once_the_draft_holds_none() {
        let mut draft = attached(&["/tmp/a.png", "/tmp/b.jpg"]);
        assert_eq!(draft.text, "[Image #1] [Image #2] ");
        draft.text.clear();
        draft.attach(&[PathBuf::from("/tmp/c.png")]);
        assert_eq!(draft.take().as_deref(), Some("/tmp/c.png"));
    }
}
