//! Codex as a chat (specs/conversation-agents.md §4): the pane its TUI reports
//! itself in, and helm as a second client of the user's app-server daemon.

#[cfg(target_os = "macos")]
pub mod app_server;
#[cfg(target_os = "macos")]
pub mod client;
#[cfg(target_os = "macos")]
mod commands;
#[cfg(target_os = "macos")]
pub mod discovery;
#[cfg(target_os = "macos")]
pub mod events;
pub mod launch;
pub mod report;
#[cfg(target_os = "macos")]
pub mod rollout;
#[cfg(target_os = "macos")]
mod settings;
#[cfg(target_os = "macos")]
mod shown;
#[cfg(target_os = "macos")]
mod transcripts;

/// The secret a Codex TUI signs its OSC 7577 reports with: one per pane, which
/// Codex keeps from its own children.
pub const RESUME_TOKEN_ENV: &str = "OSC7577_TOKEN";
