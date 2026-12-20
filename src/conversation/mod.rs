//! A Claude Code pane read as a conversation (specs/conversation.md): the hooks of
//! its session turned into entries, and what Claude waits on answered from the
//! phone through the `PermissionRequest` hook.

pub mod background;
pub mod commands;
pub mod draft;
pub mod edit_size;
pub mod entry;
pub mod event;
pub mod feed;
pub mod journal;
pub mod message;
pub mod queued;
pub mod render;
pub mod resume;
pub mod shell;
pub mod store;
pub mod transcript;
pub mod wait;
