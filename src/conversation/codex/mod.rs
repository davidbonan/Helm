//! Codex as a chat (specs/conversation-agents.md §4): the pane its TUI reports
//! itself in, and helm as a second client of the user's app-server daemon.

pub mod app_server;
pub mod client;
mod commands;
pub mod discovery;
pub mod events;
pub mod launch;
pub mod report;
pub mod rollout;
mod settings;
mod shown;
mod transcripts;

/// The secret a Codex TUI signs its OSC 7577 reports with: one per pane, which
/// Codex keeps from its own children.
pub const RESUME_TOKEN_ENV: &str = "OSC7577_TOKEN";
