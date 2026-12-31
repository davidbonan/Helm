//! An agent typed into a real helm pane (its env, its OSC sniffer), and what
//! helm's conversation store holds of it.

use std::path::Path;
use std::time::Duration;

use crate::canary::wait_until;
use helm::agent_watch::claude_status::SessionStatus;
use helm::conversation::entry::Entry;
use helm::conversation::store::Conversations;
use helm::terminal::emu::line_text;
use helm::terminal::pane::{Pane, TypedCommand};
use helm::terminal::sizing::GridSize;

/// Long enough for one turn of the agent.
pub const TURN: Duration = Duration::from_secs(180);
const KEYSTROKE: Duration = Duration::from_millis(15);
const SIZE: GridSize = GridSize {
    rows: 50,
    cols: 160,
};

/// A helm pane whose login shell had `line` typed into it.
pub fn agent_pane(repo: &Path, line: &str) -> Pane {
    let command = TypedCommand {
        cwd: repo,
        line,
        prompt: None,
    };
    Pane::typing(&command, SIZE, || {}).expect("a pane")
}

/// The pane's screen, one line per row.
pub fn screen(pane: &Pane) -> String {
    let term = pane.grid().lock();
    (0..i32::from(SIZE.rows))
        .map(|line| line_text(&term, line))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Once the TUI's screen stays the same for a few seconds: a TUI still starting
/// drops the Enter of what is typed meanwhile.
pub fn settled(pane: &Pane) -> bool {
    let mut last = screen(pane);
    let mut still = 0;
    wait_until(TURN, || {
        std::thread::sleep(Duration::from_secs(1));
        let now = screen(pane);
        still = if now == last { still + 1 } else { 0 };
        last = now;
        still >= 3
    })
}

/// `text` typed into the TUI key by key, then Enter: keys arriving together read
/// as a paste, which opens no slash command and turns Enter into a newline.
pub fn prompt(pane: &Pane, text: &str) {
    let mut key = [0; 4];
    for char in text.chars() {
        pane.input(char.encode_utf8(&mut key).as_bytes()).unwrap();
        std::thread::sleep(KEYSTROKE);
    }
    std::thread::sleep(Duration::from_secs(1));
    pane.input(b"\r").unwrap();
}

/// The pane's chat, if it has one.
pub fn entries(conversations: &Conversations, pane: &Pane) -> Vec<Entry> {
    conversations
        .read(pane.uid().get(), |conversation| {
            conversation.feed.entries().to_vec()
        })
        .unwrap_or_default()
}

/// The pane's chat session, if it has one.
pub fn session(conversations: &Conversations, pane: &Pane) -> Option<String> {
    conversations.read(pane.uid().get(), |conversation| {
        conversation.session_id.clone()
    })
}

/// The model and effort the pane's chat shows.
pub fn model_shown(conversations: &Conversations, pane: &Pane) -> Option<(String, String)> {
    let status = conversations.read(pane.uid().get(), |conversation| {
        conversation.told_status.clone()
    })?;
    let SessionStatus { model, effort, .. } = status?;
    Some((model?, effort.unwrap_or_default()))
}

/// The tokens the pane's chat shows as used, and those its model can hold.
pub fn context_shown(conversations: &Conversations, pane: &Pane) -> Option<(u64, u64)> {
    let status = conversations.read(pane.uid().get(), |conversation| {
        conversation.told_status.clone()
    })??;
    status.context.zip(status.compact_window)
}

/// The user's messages in the pane's chat.
pub fn user_messages(conversations: &Conversations, pane: &Pane) -> Vec<String> {
    let entries = entries(conversations, pane);
    let prompts = entries.iter().filter_map(Entry::prompt);
    prompts.map(|prompt| prompt.into_owned()).collect()
}

/// Whether the agent's last text in the pane's chat names `word`, in any case.
pub fn last_says(conversations: &Conversations, pane: &Pane, word: &str) -> bool {
    entries(conversations, pane)
        .into_iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::Assistant(text) => Some(mentions(&text, word)),
            _ => None,
        })
        .unwrap_or(false)
}

/// Whether `text` names `word`, in any case.
pub fn mentions(text: &str, word: &str) -> bool {
    text.to_lowercase().contains(&word.to_lowercase())
}
