//! Each pane's chat on the Mac (conversation.md §14): the view it shows, and the
//! copy of its conversation the chat draws, refreshed when the store moves on.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::agent_watch::watcher::Readings;
use crate::agent_watch::AgentBadge;
use crate::app::chat_typist::ChatTypist;
use crate::app::git_session::repainter;
use crate::conversation::commands::slash_commands;
use crate::conversation::message::Message;
use crate::conversation::queued::withdraw_keys;
use crate::conversation::resume::past_sessions;
use crate::conversation::shell::shell_command;
use crate::conversation::store::{Conversation, Conversations};
use crate::files::search::runner::SearchRunner;
use crate::files::search::SearchQuery;
use crate::terminal::pane::{Pane, PaneUid};
use crate::ui::chat_view::{ChatAnswer, ChatFeed, ChatOutput, ChatState};

/// Claude Code stops its turn on `Esc`.
const STOP: &[u8] = b"\x1b";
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
    /// The session folder's files, read while an `@word` is typed.
    file_search: Option<SearchRunner>,
    /// Spawned at the first message sent.
    typist: Option<ChatTypist>,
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
        let dialog = self.readings.dialogs.contains(&uid);
        let pane = self.panes.panes.entry(uid).or_default();
        let (new_session, ended, started) = self.conversations.read(uid.get(), |conversation| {
            (
                pane.copy(conversation, quiet, dialog),
                conversation.ended,
                conversation.started.clone(),
            )
        })?;
        if new_session {
            if let Some(feed) = pane.chat.feed.as_mut() {
                feed.commands = slash_commands(&feed.cwd, &feed.config);
            }
        }
        pane.follow_run(ended, self.open_in_chat);
        let read = self.readings.statuses.get(&uid).cloned();
        pane.chat.status = match started.filter(|_| claude_running) {
            Some(started) => Some(read.unwrap_or_default().or_started(&started)),
            None => read,
        };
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
    compacting: bool,
    suggestion: Option<String>,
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

    /// The chat's Stop and `Ctrl+C` typed into the pane.
    pub fn interrupt(pane: &Pane, output: &ChatOutput) {
        if output.stop {
            let _ = pane.input(STOP);
        }
        if output.interrupt {
            let _ = pane.input(CTRL_C);
        }
    }

    /// The chat's message typed into the pane; a shell-mode command joins its feed
    /// from here: no hook reports it.
    pub fn send(&mut self, pane: &Pane, conversations: &Conversations, message: Message) {
        if let Some(command) = shell_command(&message.text) {
            conversations.record_shell_command(pane.uid().get(), command);
        }
        self.typist
            .get_or_insert_with(ChatTypist::spawn)
            .send(pane, conversations, message);
    }

    /// An `@word` typed: the session folder's files ranked against `query`. The
    /// folder is read at the first `@` and forgotten with the last, so the next reads it afresh.
    pub fn search_files(&mut self, query: Option<&str>, ctx: &egui::Context) {
        let (Some(query), Some(feed)) = (query, &self.chat.feed) else {
            self.file_search = None;
            self.chat.show_files(None);
            return;
        };
        let query = SearchQuery {
            text: query.to_owned(),
            hide_ignored: true,
        };
        let search = self
            .file_search
            .get_or_insert_with(|| SearchRunner::spawn(&feed.cwd, repainter(ctx)));
        search.send(&query);
        self.chat.show_files(search.latest().cloned());
    }

    /// The pane's queued messages taken back out of Claude Code's queue; the turn runs on.
    pub fn withdraw_queued(pane: &Pane, conversations: &Conversations) {
        let withdrawn = conversations.withdraw_queued(pane.uid().get());
        if !withdrawn.is_empty() {
            let _ = pane.input(&withdraw_keys(&withdrawn));
        }
    }

    /// The paperclip: files picked in the session's folder, after the draft.
    pub fn pick_attachments(&mut self) {
        let mut dialog = rfd::FileDialog::new();
        if let Some(feed) = &self.chat.feed {
            dialog = dialog.set_directory(&feed.cwd);
        }
        if let Some(paths) = dialog.pick_files() {
            self.chat.attach(&paths);
        }
    }

    /// `/resume` alone: the session's other sessions, to pick from in the chat.
    pub fn list_sessions(&mut self) {
        let Some(feed) = &self.chat.feed else {
            return;
        };
        let sessions = past_sessions(&feed.config, &feed.cwd, &feed.session_id);
        self.chat.show_sessions(sessions);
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
    /// pane goes `quiet`, answered in the terminal while the agent watcher sees a
    /// `dialog` no hook reports; `true` for a new session, whose slash commands are
    /// read once the store is released.
    fn copy(&mut self, conversation: &Conversation, quiet: bool, dialog: bool) -> bool {
        let stamp = Stamp {
            session_id: conversation.session_id.clone(),
            revision: conversation.feed.revision(),
            request: conversation.wait().map(|wait| wait.request),
            terminal_dialog: conversation.terminal_dialog || dialog,
            working: conversation.feed.is_working() && !quiet,
            compacting: conversation.feed.is_compacting() && !quiet,
            suggestion: conversation.suggestion.clone(),
        };
        let held = self.chat.feed.as_ref().map(|feed| Stamp {
            session_id: feed.session_id.clone(),
            revision: feed.revision,
            request: feed.wait.as_ref().map(|(wait, _)| wait.request),
            terminal_dialog: feed.terminal_dialog,
            working: feed.working,
            compacting: feed.compacting,
            suggestion: feed.suggestion.clone(),
        });
        if held.as_ref() == Some(&stamp) {
            return false;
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
            compacting: stamp.compacting,
            wait,
            terminal_dialog: stamp.terminal_dialog,
            commands,
            cwd: conversation.cwd.clone(),
            config: conversation.config_dir(&home_dir()),
            suggestion: stamp.suggestion,
            queued: feed.queued().to_vec(),
        });
        self.chat.background = feed.background_work();
        new_session
    }
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}
