//! What the chat asks of a pane's session, from the Mac or the phone
//! (specs/plan/agent-chat-native.md §4). `Conversations::command` carries out its
//! part through the session's connection and returns what the pane's terminal
//! must receive.

use crate::conversation::message::Message;

#[derive(Debug, Clone, PartialEq)]
pub enum ChatCommand {
    Send(Message),
    /// Ends the agent's turn.
    Stop,
    /// `Ctrl+C` in the pane.
    Interrupt,
    /// Takes the queued messages back out of the agent's queue; the turn runs on.
    WithdrawQueued,
}

/// Where a command was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aim<'a> {
    /// A chat showing this session: refused once the pane shows another.
    Session(&'a str),
    /// The terminal's mirror: whatever runs in the pane takes it.
    Terminal,
}

/// The pane shows another session than the one the command was given in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionChanged;

/// What a command leaves for the pane's terminal.
#[derive(Debug, Clone, PartialEq)]
pub enum PaneInput {
    Nothing,
    Keys(Vec<u8>),
    /// Pasted, then `Enter`.
    Message(Message),
}
