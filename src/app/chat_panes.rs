//! Each pane's chat on the Mac (conversation.md §14): the view it shows, and the
//! copy of its conversation the chat draws, refreshed when the store moves on.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::agent_watch::claude_status::SessionStatus;
use crate::agent_watch::watcher::{PaneReading, Readings};
use crate::app::git_session::repainter;
use crate::conversation::agent::NoChat;
use crate::conversation::command::{Aim, ChatCommand, PaneInput};
use crate::conversation::commands::slash_commands;
use crate::conversation::entry::Entry;
use crate::conversation::message::Message;
use crate::conversation::resume::past_sessions;
use crate::conversation::store::{Conversation, Conversations};
use crate::conversation::typist::ChatTypist;
use crate::files::search::runner::SearchRunner;
use crate::files::search::SearchQuery;
use crate::terminal::pane::{Pane, PaneUid};
use crate::ui::chat_view::{ChatAnswer, ChatFeed, ChatState};
use crate::ui::host_switch::{HostChoice, HostSwitch};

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
    /// Sent while the session moves: typed once it is up (hosts.md §9.1).
    held: Vec<Message>,
}

/// The chats `render_pane` draws in place of terminals: the app's, for one frame.
pub(crate) struct PaneChats<'a> {
    pub panes: &'a mut ChatPanes,
    pub conversations: &'a Conversations,
    pub open_in_chat: bool,
    /// What the agent watcher reads of each pane.
    pub readings: &'a Readings,
    /// Each pane's project and branch, as its chat tells them.
    pub places: HashMap<PaneUid, String>,
    /// The panes whose session can move to a host, or did (hosts.md §2).
    pub switches: HashMap<PaneUid, HostSwitch>,
    /// What was chosen in the menu of a pane.
    pub host_choice: Option<(PaneUid, HostChoice)>,
}

impl PaneChats<'_> {
    /// Why the pane's agent offers no chat; `None` without an agent.
    pub fn no_chat(&self, uid: PaneUid) -> Option<NoChat> {
        let said = self.conversations.no_chat_said(uid.get());
        self.readings
            .no_chat(uid, said, std::time::SystemTime::now())
    }

    /// The pane's chat when it has a conversation of the agent it runs, its copy
    /// brought up to date.
    pub fn chat_of(&mut self, uid: PaneUid) -> Option<&mut ChatPane> {
        let shown = self
            .conversations
            .read(uid.get(), |conversation| conversation.agent)?;
        if self.readings.agent_replaced(uid, shown) {
            return None;
        }
        let reading = self.readings.panes.get(&uid);
        let dialog = self.readings.dialogs.contains(&uid);
        let pane = self.panes.panes.entry(uid).or_default();
        let (new_session, ended, agent, capabilities, told) =
            self.conversations.read(uid.get(), |conversation| {
                (
                    pane.copy(conversation, reading, dialog),
                    conversation.ended,
                    conversation.agent,
                    conversation.capabilities,
                    conversation.told_status.clone(),
                )
            })?;
        let running = reading.is_some_and(|reading| reading.agent == Some(agent.program()));
        if new_session && capabilities.slash_commands {
            if let Some(feed) = pane.chat.feed.as_mut() {
                feed.commands = slash_commands(&feed.cwd, &feed.config);
            }
        }
        pane.follow_run(ended, self.open_in_chat);
        let read = self
            .readings
            .statuses
            .get(&uid)
            .filter(|_| capabilities.model_picker)
            .cloned();
        let told = told.filter(|_| running);
        let limits = self.conversations.usage_limits(uid.get());
        pane.chat.status = SessionStatus::shown(read, told.as_ref(), limits);
        pane.chat.agent_running = running;
        pane.chat.place = self.places.get(&uid).cloned().unwrap_or_default();
        pane.chat.switch = self.switches.get(&uid).cloned();
        pane.chat.started = reading.and_then(|reading| reading.agent_started);
        Some(pane)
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
    reconnecting: bool,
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

    /// Types what a command given outside the pane's chat left for its terminal.
    pub fn type_input(&mut self, pane: &Pane, conversations: &Conversations, input: PaneInput) {
        let chat = self.panes.entry(pane.uid()).or_default();
        chat.type_input(pane, conversations, input);
    }

    /// Another terminal is under the same name.
    pub fn forget_terminal(&mut self, uid: PaneUid) {
        if let Some(chat) = self.panes.get_mut(&uid) {
            chat.typist = None;
        }
    }

    /// The session of `pane` is up where it goes: what the user sent meanwhile is typed.
    pub fn type_held(&mut self, pane: &Pane, conversations: &Conversations) {
        let Some(chat) = self.panes.get_mut(&pane.uid()) else {
            return;
        };
        for message in std::mem::take(&mut chat.held) {
            let command = ChatCommand::Send(message);
            if let Ok(input) = conversations.command(pane.uid().get(), Aim::Terminal, command) {
                chat.type_input(pane, conversations, input);
            }
        }
    }

    /// Ends the turn of `pane`'s session, to go on with it by `message` once it is up where
    /// it goes.
    pub fn interrupt(&mut self, pane: &Pane, conversations: &Conversations, message: &str) {
        let uid = pane.uid();
        if let Ok(input) = conversations.command(uid.get(), Aim::Terminal, ChatCommand::Stop) {
            self.type_input(pane, conversations, input);
        }
        let message = Message::from(message.to_owned());
        let chat = self.panes.entry(uid).or_default();
        chat.hold(ChatCommand::Send(message));
    }

    /// What was held for a session that did not come up goes back to the draft.
    pub fn give_back_held(&mut self, uid: PaneUid) {
        if let Some(chat) = self.panes.get_mut(&uid) {
            chat.release_held();
            for message in std::mem::take(&mut chat.held) {
                chat.chat.give_back(message);
            }
        }
    }

    pub fn shows_chat(&self, uid: PaneUid) -> bool {
        self.panes.get(&uid).is_some_and(ChatPane::shows_chat)
    }

    pub fn show_terminal(&mut self, uid: PaneUid) {
        self.panes.entry(uid).or_default().shows_chat = false;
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

    /// The chat's `command` to the session it shows; a message is typed off the UI
    /// thread, or back in the draft once the pane shows another session.
    pub fn command(&mut self, pane: &Pane, conversations: &Conversations, command: ChatCommand) {
        let Some(shown) = self.chat.feed.as_ref().map(|feed| feed.session_id.clone()) else {
            return;
        };
        let uid = pane.uid().get();
        let Ok(input) = conversations.command(uid, Aim::Session(&shown), command.clone()) else {
            if let ChatCommand::Send(message) = command {
                self.chat.give_back(message);
            }
            return;
        };
        self.type_input(pane, conversations, input);
    }

    /// The chat's `command` while its session changes machine: a message waits among the
    /// queued ones, where it can be taken back; the rest would go to the one that ends.
    pub fn hold(&mut self, command: ChatCommand) {
        match command {
            ChatCommand::Send(message) => {
                if let Some(feed) = &mut self.chat.feed {
                    feed.queued.push(message.clone().into());
                }
                self.held.push(message);
            }
            ChatCommand::WithdrawQueued => {
                self.release_held();
                self.held.clear();
            }
            ChatCommand::Stop | ChatCommand::Interrupt => {}
        }
    }

    /// The held messages leave the queued ones the chat shows.
    fn release_held(&mut self) {
        if let Some(feed) = &mut self.chat.feed {
            let queued = feed.queued.len().saturating_sub(self.held.len());
            feed.queued.truncate(queued);
        }
    }

    fn type_input(&mut self, pane: &Pane, conversations: &Conversations, input: PaneInput) {
        let uid = pane.uid().get();
        let typist = self.typist.get_or_insert_with(|| {
            let recorded = conversations.clone();
            ChatTypist::spawn(pane.handle(), move |path| {
                recorded.record_pasted_image(uid, path.to_owned())
            })
        });
        let _ = typist.type_input(input);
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

    /// Copies `conversation` when it moved on, working until the turn ends, by a hook
    /// or as `reading` tells, answered in the terminal while the agent watcher sees a
    /// `dialog` no hook reports; `true` for a new session, whose slash commands are
    /// read once the store is released.
    fn copy(
        &mut self,
        conversation: &Conversation,
        reading: Option<&PaneReading>,
        dialog: bool,
    ) -> bool {
        let working = is_working(conversation, reading);
        let stamp = Stamp {
            session_id: conversation.session_id.clone(),
            revision: conversation.feed.revision(),
            request: conversation.wait().map(|wait| wait.request),
            terminal_dialog: conversation.asks_in_terminal(dialog),
            working,
            compacting: working && conversation.feed.is_compacting(),
            suggestion: conversation.suggestion.clone(),
            reconnecting: conversation.reconnecting,
        };
        let held = self.chat.feed.as_ref().map(|feed| Stamp {
            session_id: feed.session_id.clone(),
            revision: feed.revision,
            request: feed.wait.as_ref().map(|(wait, _)| wait.request),
            terminal_dialog: feed.terminal_dialog,
            working: feed.working,
            compacting: feed.compacting,
            suggestion: feed.suggestion.clone(),
            reconnecting: feed.reconnecting,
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
        let held = self.held.iter().cloned().map(Entry::from);
        self.chat.replace_feed(ChatFeed {
            agent: conversation.agent,
            capabilities: conversation.capabilities,
            session_id: stamp.session_id,
            revision: stamp.revision,
            entries: feed.entries().to_vec(),
            working: stamp.working,
            compacting: stamp.compacting,
            wait: conversation.asked(),
            terminal_dialog: stamp.terminal_dialog,
            commands,
            cwd: conversation.cwd.clone(),
            config: conversation.config_dir(&home_dir()),
            suggestion: stamp.suggestion,
            reconnecting: stamp.reconnecting,
            queued: feed.queued().iter().cloned().chain(held).collect(),
        });
        self.chat.background = feed.background_work();
        new_session
    }
}

/// In a turn, until a hook or `reading` tells its end.
pub(super) fn is_working(conversation: &Conversation, reading: Option<&PaneReading>) -> bool {
    conversation.feed.working_since().is_some_and(|since| {
        conversation.capabilities.reports_turn_end
            || !reading.is_some_and(|reading| reading.ends_turn(since))
    })
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}
