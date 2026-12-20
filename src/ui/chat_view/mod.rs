//! A pane's Claude Code conversation drawn on the Mac (conversation.md §14): the
//! feed, what Claude waits on, the composer. The app copies [`ChatFeed`] from the
//! conversation store; this module draws it and reports what the user did.

mod background_strip;
mod completions;
mod composer;
mod feed;
mod links;
mod queued_tray;
mod sessions;
mod sheet;
mod status_bar;

use std::collections::HashSet;
use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::agent_watch::claude_status::ClaudeStatus;
use crate::conversation::background::BackgroundWork;
use crate::conversation::commands::{answers_in_terminal, SlashCommand};
use crate::conversation::entry::{Entry, ToolCall};
use crate::conversation::message::Message;
use crate::conversation::resume::{asks_for_the_picker, PastSession};
use crate::conversation::wait::{Button, Wait};
use crate::files::search::runner::Ranked;
use crate::terminal::links::LinkAction;
use crate::theme::Palette;
use crate::ui::picker::{Choice, Segments};
use crate::ui::terminal_view::{GRIP_RESERVE, GRIP_TOP};

/// One session's conversation, as the app last copied it from the store.
pub struct ChatFeed {
    pub session_id: String,
    pub revision: u64,
    pub entries: Vec<Entry>,
    pub working: bool,
    /// Claude Code summarizes the conversation: the working row says so.
    pub compacting: bool,
    /// What Claude waits on, with the call it is about when known.
    pub wait: Option<(Wait, Option<ToolCall>)>,
    /// Claude Code shows a dialog only the terminal answers.
    pub terminal_dialog: bool,
    pub commands: Vec<SlashCommand>,
    pub cwd: PathBuf,
    /// The Claude config dir the session runs with: its commands, its transcripts.
    pub config: PathBuf,
    /// The prompt Claude Code suggests for the next turn, `Tab` to take.
    pub suggestion: Option<String>,
    /// Messages typed while Claude works, until Claude Code takes them.
    pub queued: Vec<Entry>,
}

/// What one pane's chat keeps between frames.
#[derive(Default)]
pub struct ChatState {
    pub feed: Option<ChatFeed>,
    /// What the session's status line shows, as the agent watcher last read it.
    pub status: Option<ClaudeStatus>,
    /// Claude Code is in the pane's foreground: the composer types into it.
    pub claude_running: bool,
    /// What still runs in the session's background, copied with the feed.
    pub background: BackgroundWork,
    /// The background strip shows its list.
    strip_unfolded: bool,
    /// Tool groups unfolded past their last rows, by the index of their first entry.
    unfolded: HashSet<usize>,
    /// Tool rows showing their detail line, by entry index.
    details: HashSet<usize>,
    heights: feed::BlockHeights,
    /// *Jump to latest* was clicked: the next frame scrolls to the bottom.
    jump: bool,
    sheet: sheet::SheetState,
    composer: composer::ComposerState,
    /// `/resume`'s picker while it shows.
    sessions: Option<sessions::SessionPicker>,
}

impl ChatState {
    /// What was unfolded and measured belonged to the previous session.
    pub fn replace_feed(&mut self, feed: ChatFeed) {
        let held = self
            .feed
            .as_ref()
            .filter(|held| held.session_id == feed.session_id);
        match held {
            Some(held) => self.heights.forget_changed(&held.entries, &feed.entries),
            None => {
                self.unfolded.clear();
                self.details.clear();
                self.sessions = None;
                self.heights.forget_all();
            }
        }
        self.feed = Some(feed);
    }

    /// Files picked for the message, after the draft.
    pub fn attach(&mut self, paths: &[PathBuf]) {
        self.composer.attach(paths);
    }

    /// The session folder's files as last ranked against an `@word`; the list shows
    /// them only while that word is the one typed.
    pub fn show_files(&mut self, ranked: Option<Ranked>) {
        self.composer.files = ranked;
    }

    /// The sessions `/resume` picks from, over the composer.
    pub fn show_sessions(&mut self, sessions: Vec<PastSession>) {
        self.sessions = Some(sessions::SessionPicker::new(sessions));
    }

    /// The store refused the last answer: the sheet says why.
    pub fn refuse(&mut self, reason: &'static str) {
        self.sheet.refuse(reason);
    }
}

/// The user's answer to what Claude waits on, for `Conversations::answer`.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatAnswer {
    pub request: u64,
    pub button: Button,
    pub answers: Option<Map<String, Value>>,
    pub message: Option<String>,
}

/// The feed, the sheet and the composer share one column, centred on a wide pane.
const MEASURE: f32 = 760.0;
const PAD: f32 = 16.0;

fn column<R>(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let width = ui.available_width();
    let inner = (width - 2.0 * PAD).clamp(0.0, MEASURE);
    let side = (width - inner) / 2.0;
    ui.horizontal_top(|ui| {
        ui.add_space(side);
        ui.vertical(|ui| {
            ui.set_width(inner);
            body(ui)
        })
        .inner
    })
    .inner
}

/// What the user did in the chat this frame.
#[derive(Debug, Default)]
pub struct ChatOutput {
    /// A click anywhere in the chat: the pane takes the focus.
    pub clicked: bool,
    pub answer: Option<ChatAnswer>,
    /// *Answer in terminal*, or a command only the TUI shows: the pane shows its
    /// terminal.
    pub to_terminal: bool,
    /// A message to type into the pane, then `Enter`.
    pub send: Option<Message>,
    /// Stop Claude's turn: `Esc` into the pane.
    pub stop: bool,
    /// `Ctrl+C` into the pane: interrupts Claude's turn, twice at rest exits it.
    pub interrupt: bool,
    /// Take the queued messages back out of Claude Code's queue.
    pub withdraw_queued: bool,
    /// The paperclip: pick files for the message.
    pub attach: bool,
    /// `/resume` alone: list the folder's sessions for the chat's picker.
    pub list_sessions: bool,
    /// A link clicked in the feed or the plan, opened as a Cmd+click on the terminal would.
    pub open: Option<LinkAction>,
    /// The composer holds the keyboard: the pane counts as focused, as a terminal.
    pub typing: bool,
    /// An `@word` is typed: the session folder's files to rank against its query.
    pub mention_query: Option<String>,
}

/// `focused`: the pane has the focus, its composer takes the keyboard; otherwise it dims.
pub fn chat_view(
    ui: &mut egui::Ui,
    palette: &Palette,
    state: &mut ChatState,
    focused: bool,
) -> ChatOutput {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, palette.bg_canvas);
    let mut output = ChatOutput {
        clicked: ui.input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(rect),
        ..ChatOutput::default()
    };
    let unread = ClaudeStatus::default();
    let status = state.feed.as_ref().and(
        state
            .status
            .as_ref()
            .or(state.claude_running.then_some(&unread)),
    );
    let bar = status_bar::status_bar(ui, palette, status);
    if let Some(feed) = &state.feed {
        if state.claude_running {
            let composer = composer::composer(ui, palette, feed, &mut state.composer, focused);
            output.send = composer.send.or(bar.command.map(Message::from));
            output.stop = composer.stop;
            output.interrupt = composer.interrupt;
            output.attach = composer.attach;
            output.typing = composer.typing;
            output.mention_query = composer.mention_query;
            let tray = queued_tray::queued_tray(ui, palette, &feed.queued);
            let edit = composer.edit_queued || tray == Some(queued_tray::QueuedAction::Edit);
            if edit {
                state.composer.put_back(&feed.queued);
            }
            output.withdraw_queued = edit || tray == Some(queued_tray::QueuedAction::Cancel);
            if output
                .send
                .as_ref()
                .is_some_and(|message| asks_for_the_picker(&message.text))
            {
                output.send = None;
                output.list_sessions = true;
            }
            if let Some(picker) = state.sessions.as_mut() {
                let picked = sessions::session_picker(ui, palette, picker);
                if picked.close || picked.resume.is_some() {
                    state.sessions = None;
                }
                output.send = output.send.or(picked.resume.map(Message::from));
                output.typing |= picked.typing;
            }
        } else {
            composer::not_running(ui, palette);
        }
        background_strip::background_strip(
            ui,
            palette,
            &state.background,
            &mut state.strip_unfolded,
        );
        let sheet = sheet::sheet(ui, palette, feed, &mut state.sheet);
        output.answer = sheet.answer;
        output.open = sheet.open;
        output.to_terminal |= sheet.to_terminal
            || output
                .send
                .as_ref()
                .is_some_and(|message| answers_in_terminal(&message.text));
    }
    output.open = feed::feed(ui, palette, state).pop().or(output.open);
    if focused {
        crate::ui::markdown::md_image_viewer(ui, palette, rect);
    } else {
        crate::ui::terminal_view::dim_unfocused_pane(ui.painter(), rect, palette.bg_canvas);
    }
    output.to_terminal |= view_switch(ui, palette, rect, PaneView::Chat);
    output
}

const VIEW_SEGMENT: egui::Vec2 = egui::vec2(30.0, 26.0);
const VIEWS: [(&str, lucide_icons::Icon); 2] = [
    ("Chat", lucide_icons::Icon::MessageSquare),
    ("Terminal", lucide_icons::Icon::SquareTerminal),
];

/// The view a pane with a chat shows, in `VIEWS`' order.
#[derive(Clone, Copy)]
enum PaneView {
    Chat,
    Terminal,
}

/// The switch over a terminal that has a chat; `true` when Chat is clicked.
pub fn terminal_view_switch(ui: &mut egui::Ui, palette: &Palette, pane: egui::Rect) -> bool {
    view_switch(ui, palette, pane, PaneView::Terminal)
}

/// Chat ⇄ Terminal at the pane's top right, beside its drag grip, while the pane
/// is hovered — the same spot over either view. `true` when the other view is clicked.
fn view_switch(ui: &mut egui::Ui, palette: &Palette, pane: egui::Rect, shown: PaneView) -> bool {
    if !ui.rect_contains_pointer(pane) {
        return false;
    }
    let size = egui::vec2(VIEW_SEGMENT.x * VIEWS.len() as f32, VIEW_SEGMENT.y);
    let corner = egui::pos2(pane.right() - GRIP_RESERVE, pane.top() + GRIP_TOP);
    let rect = egui::Rect::from_min_size(corner - egui::vec2(size.x, 0.0), size);
    let mut overlay = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .id_salt("pane_view_switch"),
    );
    let choices = VIEWS.map(|(label, icon)| Choice::new(label).icon(icon));
    Segments::new(&choices, shown as usize)
        .segment_size(VIEW_SEGMENT)
        .quiet()
        .icons_only()
        .show(&mut overlay, palette)
        .is_some()
}
