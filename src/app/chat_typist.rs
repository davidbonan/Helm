//! Types the chat's messages into a pane's Claude Code (conversation.md §14), off the
//! UI thread: it loads a pasted image before it takes the next key.

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};

use alacritty_terminal::grid::Dimensions;
use crossbeam_channel::Sender;

use crate::conversation::message::{image_numbers, Message, Paste};
use crate::conversation::store::Conversations;
use crate::terminal::emu::tail_text;
use crate::terminal::file_drop::escaped_path;
use crate::terminal::pane::{Pane, PaneHandle, PaneUid};

/// How long an image may load: past it the message goes without waiting more.
const IMAGE_LOAD: Duration = Duration::from_secs(5);
const TAG_POLL: Duration = Duration::from_millis(20);

/// One thread, so a message waits for the images of the one before it.
pub(crate) struct ChatTypist {
    messages: Sender<Typing>,
}

struct Typing {
    uid: PaneUid,
    pane: PaneHandle,
    conversations: Conversations,
    message: Message,
}

impl ChatTypist {
    pub fn spawn() -> Self {
        let (messages, sent) = crossbeam_channel::unbounded::<Typing>();
        std::thread::spawn(move || {
            for typing in sent {
                // A pane that is gone takes no message.
                let _ = typing.run();
            }
        });
        Self { messages }
    }

    /// Types `message` into `pane`, then `Enter`.
    pub fn send(&self, pane: &Pane, conversations: &Conversations, message: Message) {
        let _ = self.messages.send(Typing {
            uid: pane.uid(),
            pane: pane.handle(),
            conversations: conversations.clone(),
            message,
        });
    }
}

impl Typing {
    fn run(&self) -> anyhow::Result<()> {
        for paste in self.message.pastes() {
            match paste {
                Paste::Text(text) => self.pane.paste(text)?,
                Paste::Image(path) => self.attach(path)?,
            }
        }
        self.pane.feed(b"\r")
    }

    /// Pastes an image's path, then waits for the tag Claude Code shows once it has
    /// loaded it: an `Enter` pressed before is lost.
    fn attach(&self, path: &Path) -> anyhow::Result<()> {
        let shown = self.images_shown();
        self.pane.paste(&escaped_path(path))?;
        let deadline = Instant::now() + IMAGE_LOAD;
        while Instant::now() < deadline {
            if !self.images_shown().is_subset(&shown) {
                self.conversations
                    .record_pasted_image(self.uid.get(), path.to_owned());
                break;
            }
            std::thread::sleep(TAG_POLL);
        }
        Ok(())
    }

    /// The numbers of the image tags on the pane's screen, one wrapped at its space included.
    fn images_shown(&self) -> HashSet<u32> {
        let lines = {
            let term = self.pane.grid().lock();
            tail_text(&term, term.screen_lines())
        };
        let words: Vec<&str> = lines
            .iter()
            .flat_map(|line| line.split_whitespace())
            .collect();
        image_numbers(&words.join(" ")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::entry::Image;
    use portable_pty::CommandBuilder;

    /// Claude Code as it takes an image: the keys pressed before its tag shows are
    /// dropped (into `early`), those after land in `rest`.
    const LOADING_AN_IMAGE: &str = r#"
        stty raw -echo
        printf '\033[?2004hready'
        dd bs=1 count="$PASTE" of=/dev/null 2>/dev/null
        sleep 0.3
        stty min 0 time 0
        dd bs=1024 count=1 of=early 2>/dev/null
        stty min 1 time 0
        printf '[Image #1]'
        exec cat > rest
    "#;

    fn eventually(mut holds: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if holds() {
                return true;
            }
            std::thread::sleep(TAG_POLL);
        }
        false
    }

    #[test]
    fn the_rest_of_a_message_waits_for_its_image_to_load() {
        let dir = tempfile::tempdir().unwrap();
        let read = |file| std::fs::read_to_string(dir.path().join(file)).unwrap_or_default();
        let mut claude = CommandBuilder::new("/bin/sh");
        claude.args(["-c", LOADING_AN_IMAGE]);
        claude.cwd(dir.path());
        claude.env("PASTE", "\x1b[200~/tmp/shot.png\x1b[201~".len().to_string());
        let pane = Pane::from_command(claude, 24, 80, || {}).unwrap();
        assert!(eventually(|| {
            tail_text(&pane.grid().lock(), 1).concat().contains("ready")
        }));
        let conversations = Conversations::new(None, "/Users/me".into());

        ChatTypist::spawn().send(
            &pane,
            &conversations,
            Message {
                text: "[Image #1] what is it?".to_owned(),
                images: vec!["/tmp/shot.png".into()],
            },
        );

        assert!(eventually(|| read("rest").ends_with('\r')));
        assert_eq!(read("early"), "");
        assert_eq!(read("rest"), "\x1b[200~ what is it?\x1b[201~\r");
        conversations.deliver(
            pane.uid().get(),
            &serde_json::json!({
                "hook_event_name": "UserPromptSubmit",
                "session_id": "session",
                "cwd": "/tmp",
                "prompt": "[Image #1] what is it?",
            }),
        );
        let images = conversations.read(pane.uid().get(), |conversation| {
            conversation.feed.entries()[0].images().to_vec()
        });
        assert_eq!(images, Some(vec![Image::File("/tmp/shot.png".into())]));
    }
}
