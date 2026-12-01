//! A Claude Code pane read as a conversation (specs/conversation.md): its
//! transcript turned into entries, followed as Claude appends to it; its screen
//! read for the menu Claude waits on, offered as buttons when both agree.

pub mod commands;
pub mod prompt;
pub mod render;
pub mod screen;
pub mod tail;
pub mod tier;
pub mod transcript;
