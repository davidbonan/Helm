//! An agent's pane read as a conversation (specs/conversation.md,
//! specs/conversation-agents.md): what its session reports turned into entries, and
//! what it waits on answered from the chat through the agent's own channel.

pub mod agent;
pub mod background;
pub mod capabilities;
pub mod codex;
pub mod command;
pub mod commands;
pub mod draft;
pub mod edit_size;
pub mod entry;
pub mod event;
pub mod feed;
pub mod journal;
pub mod link;
pub mod message;
pub mod opencode;
pub mod queued;
pub mod render;
#[cfg(target_os = "macos")]
pub mod resume;
pub mod shell;
pub mod store;
pub mod transcript;
pub mod typist;
pub mod wait;
