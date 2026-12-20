//! The message being written to Claude in the chat (specs/conversation.md §14): an
//! image attached shows as Claude Code's own `[Image #n]` tag.

use std::borrow::Cow;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::conversation::entry::{Entry, Image};
use crate::conversation::message::{image_tag, is_attached_by_claude, Message};
use crate::conversation::shell::is_shell_mode;
use crate::terminal::file_drop::{drop_text, escaped_path};

#[derive(Debug, Default)]
pub struct Draft {
    pub text: String,
    /// The images the text's `[Image #n]` tags stand for, `n` from 1.
    images: Vec<PathBuf>,
}

impl Draft {
    /// Files after the text: an image Claude Code attaches as its tag, another file
    /// as its path.
    pub fn attach(&mut self, paths: &[PathBuf]) {
        if !(0..self.images.len()).any(|index| self.text.contains(&image_tag(index))) {
            self.images.clear();
        }
        for path in paths {
            let piece = if is_attached_by_claude(path) {
                self.images.push(path.clone());
                image_tag(self.images.len() - 1) + " "
            } else {
                drop_text([path.as_path()])
            };
            self.append(&piece);
        }
    }

    /// The images whose tag still stands in the text, by the index of their tag.
    pub fn attached_images(&self) -> impl Iterator<Item = (usize, &Path)> {
        self.images
            .iter()
            .enumerate()
            .filter(|(index, _)| self.text.contains(&image_tag(*index)))
            .map(|(index, path)| (index, path.as_path()))
    }

    /// Takes an image's tag, and the space after it, out of the text.
    pub fn detach_image(&mut self, index: usize) {
        let tag = image_tag(index);
        let Some(start) = self.text.find(&tag) else {
            return;
        };
        let end = start + tag.len();
        let spaced = self.text[end..].starts_with(' ');
        self.text
            .replace_range(start..end + usize::from(spaced), "");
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
            lines.extend(message.prompt());
            files.extend(message.images().iter().filter_map(|image| match image {
                Image::File(path) => Some(path.clone()),
                Image::Pasted => None,
            }));
        }
        lines.extend((!self.text.is_empty()).then_some(Cow::Borrowed(self.text.as_str())));
        self.text = lines.join("\n");
        self.attach(&files);
    }

    /// The message to send, nothing for a blank draft; a shell command names its
    /// images by path. The draft is emptied.
    pub fn take(&mut self) -> Option<Message> {
        let images = std::mem::take(&mut self.images);
        let text = std::mem::take(&mut self.text);
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if !is_shell_mode(text) {
            return Some(Message {
                text: text.to_owned(),
                images,
            });
        }
        let command = images
            .iter()
            .enumerate()
            .fold(text.to_owned(), |command, (index, path)| {
                command.replace(&image_tag(index), &escaped_path(path))
            });
        Some(command.into())
    }
}

/// A word of the draft that opens on a sigil (`/command`, `@file`), at the
/// draft's start or after whitespace.
#[derive(Debug, PartialEq, Eq)]
pub struct SigilWord<'a> {
    /// Byte range in the draft, sigil included.
    pub range: Range<usize>,
    /// The word after its sigil.
    pub query: &'a str,
}

/// The word opening on `sigil` that the caret (a byte offset) stands in, past its sigil.
pub fn sigil_word_at(draft: &str, caret: usize, sigil: char) -> Option<SigilWord<'_>> {
    let start = draft[..caret]
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(index, c)| index + c.len_utf8());
    if start == caret {
        return None;
    }
    let end = draft[caret..]
        .find(char::is_whitespace)
        .map_or(draft.len(), |offset| caret + offset);
    let query = draft[start..end].strip_prefix(sigil)?;
    Some(SigilWord {
        range: start..end,
        query,
    })
}

/// Replaces the word at `word` with `completion` and a space; returns the caret
/// (a byte offset) after that space.
pub fn complete_word(draft: &mut String, word: Range<usize>, completion: &str) -> usize {
    let spaced = draft[word.end..].starts_with(' ');
    let caret = word.start + completion.len() + 1;
    draft.replace_range(word, completion);
    if !spaced {
        draft.insert(caret - 1, ' ');
    }
    caret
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
    fn the_sigil_word_is_the_one_under_the_caret_anywhere_in_the_draft() {
        let query = |draft: &'static str, caret| sigil_word_at(draft, caret, '/').map(|w| w.query);
        assert_eq!(query("/pr", 3), Some("pr"));
        assert_eq!(query("fix it then /rev now", 15), Some("rev"));
        assert_eq!(query("fix it then /rev now", 14), Some("rev"));
        assert_eq!(query("fix it then /rev now", 20), None);
        assert_eq!(query("open src/main.rs", 10), None);
        assert_eq!(query("/compact ", 9), None);
    }

    #[test]
    fn completing_a_word_replaces_it_and_puts_the_caret_after_a_space() {
        let mut draft = "fix it then /rev now".to_owned();
        let caret = complete_word(&mut draft, 12..16, "/review-pr");
        assert_eq!(draft, "fix it then /review-pr now");
        assert_eq!(&draft[..caret], "fix it then /review-pr ");

        let mut draft = "@ma".to_owned();
        let caret = complete_word(&mut draft, 0..3, "@src/main.rs");
        assert_eq!(draft, "@src/main.rs ");
        assert_eq!(caret, draft.len());
    }

    #[test]
    fn an_image_claude_attaches_shows_as_its_tag_and_any_other_file_as_its_path() {
        let mut draft = attached(&["/tmp/a shot.png", "/tmp/logo.svg", "/tmp/notes.md"]);
        draft.text.push_str("what is it?");
        assert_eq!(
            draft.take(),
            Some(Message {
                text: "[Image #1] /tmp/logo.svg /tmp/notes.md what is it?".to_owned(),
                images: vec!["/tmp/a shot.png".into()],
            })
        );
    }

    #[test]
    fn a_shell_command_names_its_images_by_path() {
        let mut draft = Draft::default();
        draft.text.push_str("!open");
        draft.attach(&["/tmp/a shot.png".into()]);
        assert_eq!(
            draft.take(),
            Some("!open /tmp/a\\ shot.png".to_owned().into())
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
        assert_eq!(draft.images, [PathBuf::from("/tmp/a.png")]);
    }

    #[test]
    fn a_queued_shell_command_comes_back_with_its_bang() {
        let mut draft = Draft::default();

        draft.put_back(&[Entry::Shell("git status".to_owned())]);

        assert_eq!(draft.text, "!git status");
    }

    #[test]
    fn tags_restart_once_the_draft_holds_none() {
        let mut draft = attached(&["/tmp/a.png", "/tmp/b.jpg"]);
        assert_eq!(draft.text, "[Image #1] [Image #2] ");
        draft.text.clear();
        draft.attach(&[PathBuf::from("/tmp/c.png")]);
        assert_eq!(draft.text, "[Image #1] ");
        assert_eq!(draft.images, [PathBuf::from("/tmp/c.png")]);
    }
}
