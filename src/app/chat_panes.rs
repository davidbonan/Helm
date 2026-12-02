//! Each pane's chat on the Mac (conversation.md §14): the view it shows, and the
//! copy of its conversation the chat draws, refreshed when the store moves on.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::agent_watch::watcher::Readings;
use crate::agent_watch::AgentBadge;
use crate::conversation::commands::slash_commands;
use crate::conversation::store::{Conversation, Conversations};
use crate::terminal::file_drop::drop_text;
use crate::terminal::pane::{Pane, PaneUid};
use crate::ui::chat_view::{ChatAnswer, ChatFeed, ChatOutput, ChatState};

/// Claude Code stops its turn on `Esc`.
const STOP: &[u8] = b"\x1b";
/// Claude Code moves to its next permission mode on `Shift+Tab`.
const NEXT_MODE: &[u8] = b"\x1b[Z";
const CTRL_C: &[u8] = b"\x03";
/// The agent watcher's name for Claude Code.
const CLAUDE: &str = "claude";

#[derive(Default)]
pub(crate) struct ChatPanes {
    panes: HashMap<PaneUid, ChatPane>,
}

#[derive(Default)]
pub(crate) struct ChatPane {
    shows_chat: bool,
    /// Its session was met: *Open Claude in Chat* applied once per Claude run.
    met: bool,
    /// Its Claude Code exited: the pane went back to its terminal, once.
    ended: bool,
    pub chat: ChatState,
}

/// The chats `render_pane` draws in place of terminals: the app's, for one frame.
pub(crate) struct PaneChats<'a> {
    pub panes: &'a mut ChatPanes,
    pub conversations: &'a Conversations,
    pub open_in_chat: bool,
    /// What the agent watcher reads of each pane.
    pub readings: &'a Readings,
}

impl PaneChats<'_> {
    /// The pane's chat when it has a conversation, its copy brought up to date.
    pub fn chat_of(&mut self, uid: PaneUid) -> Option<&mut ChatPane> {
        let quiet = self.is_quiet(uid);
        let claude_running = self.is_claude_running(uid);
        let pane = self.panes.panes.entry(uid).or_default();
        let (new_session, ended) = self.conversations.read(uid.get(), |conversation| {
            (pane.copy(conversation, quiet), conversation.ended)
        })?;
        if let Some(config) = new_session {
            if let Some(feed) = pane.chat.feed.as_mut() {
                feed.commands = slash_commands(&feed.cwd, &config);
            }
        }
        pane.follow_run(ended, self.open_in_chat);
        pane.chat.status = self.readings.statuses.get(&uid).cloned();
        pane.chat.claude_running = claude_running;
        Some(pane)
    }

    fn is_claude_running(&self, uid: PaneUid) -> bool {
        self.readings
            .panes
            .get(&uid)
            .is_some_and(|reading| reading.agent == Some(CLAUDE))
    }

    /// An interrupt sends no hook: a pane gone quiet ends the turn too.
    fn is_quiet(&self, uid: PaneUid) -> bool {
        self.readings
            .panes
            .get(&uid)
            .is_some_and(|reading| reading.badge != AgentBadge::Working)
    }
}

/// What tells a copy of the conversation apart from the store's.
#[derive(PartialEq)]
struct Stamp {
    session_id: String,
    revision: u64,
    request: Option<u64>,
    terminal_dialog: bool,
    working: bool,
}

impl ChatPanes {
    /// The pane has a conversation to show.
    pub fn has_chat(uid: PaneUid, conversations: &Conversations) -> bool {
        conversations.read(uid.get(), |_| ()).is_some()
    }

    /// Chat ⇄ Terminal on a pane that has a conversation.
    pub fn toggle(&mut self, uid: PaneUid, conversations: &Conversations) {
        if !Self::has_chat(uid, conversations) {
            return;
        }
        self.panes.entry(uid).or_default().toggle();
    }

    /// Drops the chats of the panes that are gone.
    pub fn retain(&mut self, live: &HashSet<PaneUid>) {
        self.panes.retain(|uid, _| live.contains(uid));
    }
}

impl ChatPane {
    pub fn shows_chat(&self) -> bool {
        self.shows_chat
    }

    pub fn toggle(&mut self) {
        self.met = true;
        self.shows_chat = !self.shows_chat;
    }

    /// A Claude run met opens on its chat when `open_in_chat`; its exit brings the
    /// terminal back, and the next run in the pane is met anew.
    fn follow_run(&mut self, ended: bool, open_in_chat: bool) {
        if !self.met {
            self.met = true;
            self.shows_chat = open_in_chat;
        }
        match (ended, self.ended) {
            (true, false) => self.shows_chat = false,
            (false, true) => self.met = false,
            _ => {}
        }
        self.ended = ended;
    }

    /// The chat's message, Stop and next mode typed into the pane, as the phone
    /// types them.
    pub fn type_into(pane: &Pane, output: &ChatOutput) {
        if output.stop {
            let _ = pane.input(STOP);
        }
        if output.interrupt {
            let _ = pane.input(CTRL_C);
        }
        if output.next_mode {
            let _ = pane.input(NEXT_MODE);
        }
        if let Some(text) = &output.send {
            let _ = pane.paste(text).and_then(|()| pane.input(b"\r"));
        }
    }

    /// The paperclip: files picked in the session's folder, their paths after the draft.
    pub fn pick_attachments(&mut self) {
        let mut dialog = rfd::FileDialog::new();
        if let Some(feed) = &self.chat.feed {
            dialog = dialog.set_directory(&feed.cwd);
        }
        if let Some(paths) = dialog.pick_files() {
            self.chat
                .attach(&drop_text(paths.iter().map(PathBuf::as_path)));
        }
    }

    /// Passes the chat's answer to the waiting hook; a refusal shows on the sheet.
    pub fn answer(&mut self, uid: PaneUid, conversations: &Conversations, answer: ChatAnswer) {
        let answered = conversations.answer(
            uid.get(),
            answer.request,
            answer.button,
            answer.answers.as_ref(),
            answer.message.as_deref(),
        );
        if let Err(refused) = answered {
            self.chat.refuse(refused.reason());
        }
    }

    /// Copies `conversation` when it moved on, working until the turn ends or the
    /// pane goes `quiet`; the config dir of a new session, whose slash commands are
    /// read once the store is released.
    fn copy(&mut self, conversation: &Conversation, quiet: bool) -> Option<PathBuf> {
        let stamp = Stamp {
            session_id: conversation.session_id.clone(),
            revision: conversation.feed.revision(),
            request: conversation.wait().map(|wait| wait.request),
            terminal_dialog: conversation.terminal_dialog,
            working: conversation.feed.is_working() && !quiet,
        };
        let held = self.chat.feed.as_ref().map(|feed| Stamp {
            session_id: feed.session_id.clone(),
            revision: feed.revision,
            request: feed.wait.as_ref().map(|(wait, _)| wait.request),
            terminal_dialog: feed.terminal_dialog,
            working: feed.working,
        });
        if held.as_ref() == Some(&stamp) {
            return None;
        }
        let new_session = held.is_none_or(|held| held.session_id != stamp.session_id);
        let commands = match &self.chat.feed {
            Some(feed) if !new_session => feed.commands.clone(),
            _ => Vec::new(),
        };
        let feed = &conversation.feed;
        let wait = conversation.wait().map(|wait| {
            let call = wait
                .tool_use_id
                .as_ref()
                .and_then(|id| feed.call(id))
                .cloned();
            (wait.clone(), call)
        });
        self.chat.replace_feed(ChatFeed {
            session_id: stamp.session_id,
            revision: stamp.revision,
            entries: feed.entries().to_vec(),
            working: stamp.working,
            wait,
            terminal_dialog: stamp.terminal_dialog,
            commands,
            cwd: conversation.cwd.clone(),
        });
        new_session.then(|| {
            conversation.config.clone().unwrap_or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_default()
                    .join(".claude")
            })
        })
    }
}
