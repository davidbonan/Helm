//! The terminal transport of a pane's chat (conversation.md §14), shared by the Mac
//! and the phone: it types what a chat command left for the pane, off the caller's
//! thread, and loads a pasted image before it takes the next key.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alacritty_terminal::grid::Dimensions;
use crossbeam_channel::Sender;

use crate::conversation::command::PaneInput;
use crate::conversation::message::{image_numbers, Message, Paste};
use crate::terminal::emu::tail_text;
use crate::terminal::file_drop::escaped_path;
use crate::terminal::pane::PaneHandle;

/// How long an image may load: past it the message goes without waiting more.
const IMAGE_LOAD: Duration = Duration::from_secs(5);
const TAG_POLL: Duration = Duration::from_millis(20);

/// One thread per pane, so a message waits for the images of the one before it.
pub struct ChatTypist {
    pane: PaneHandle,
    messages: Sender<Message>,
}

struct Typing {
    pane: PaneHandle,
    /// An image the agent showed as its tag once loaded.
    loaded: Box<dyn Fn(&Path) + Send>,
}

impl ChatTypist {
    /// `loaded` hears of each pasted image the agent showed as its tag: no event
    /// carries its path.
    pub fn spawn(pane: PaneHandle, loaded: impl Fn(&Path) + Send + 'static) -> Self {
        let (messages, sent) = crossbeam_channel::unbounded::<Message>();
        let typing = Typing {
            pane: pane.clone(),
            loaded: Box::new(loaded),
        };
        std::thread::spawn(move || {
            for message in sent {
                // A pane that is gone takes no message.
                let _ = typing.run(&message);
            }
        });
        Self { pane, messages }
    }

    /// `pane` still has the terminal it types in: a session that changed machine left it.
    pub fn types_in(&self, pane: &PaneHandle) -> bool {
        Arc::ptr_eq(self.pane.grid(), pane.grid())
    }

    /// Keys at once; a message after the ones before it, then `Enter`.
    pub fn type_input(&self, input: PaneInput) -> anyhow::Result<()> {
        match input {
            PaneInput::Nothing => Ok(()),
            PaneInput::Keys(keys) => self.pane.feed(&keys),
            PaneInput::Message(message) => Ok(self.messages.send(message)?),
        }
    }
}

impl Typing {
    fn run(&self, message: &Message) -> anyhow::Result<()> {
        for paste in message.pastes() {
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
                (self.loaded)(path);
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
    use crate::conversation::store::Conversations;
    use crate::terminal::pane::Pane;
    use portable_pty::CommandBuilder;

    #[test]
    fn a_typist_knows_the_terminal_that_replaced_its_own() {
        let cat = || Pane::from_command(CommandBuilder::new("cat"), 24, 80, || {}).unwrap();
        let (pane, successor) = (cat(), cat());

        let typist = ChatTypist::spawn(pane.handle(), |_| {});

        assert!(typist.types_in(&pane.handle()));
        assert!(!typist.types_in(&successor.handle()));
    }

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
        let (recorded, uid) = (conversations.clone(), pane.uid().get());
        let typist = ChatTypist::spawn(pane.handle(), move |path| {
            recorded.record_pasted_image(uid, path.to_owned())
        });

        typist
            .type_input(PaneInput::Message(Message {
                text: "[Image #1] what is it?".to_owned(),
                images: vec!["/tmp/shot.png".into()],
            }))
            .unwrap();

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
