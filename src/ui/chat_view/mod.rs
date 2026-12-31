//! A pane's Claude Code conversation drawn on the Mac (conversation.md §14): the
//! feed over one raised surface — the composer, or what Claude waits on. The app copies [`ChatFeed`] from the
//! conversation store; this module draws it and reports what the user did.

mod activity;
mod attachments;
mod background_strip;
mod choice_row;
mod completions;
mod composer;
mod empty;
mod feed;
mod head;
mod links;
mod menu_row;
mod model_button;
mod queued_tray;
mod sessions;
mod sheet;
mod status_line;
mod surface;
mod tool_rows;
mod usage_button;
mod user_message;

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::SystemTime;

use serde_json::{Map, Value};

use crate::agent_watch::claude_status::SessionStatus;
use crate::conversation::agent::Agent;
use crate::conversation::background::BackgroundWork;
use crate::conversation::capabilities::Capabilities;
use crate::conversation::command::ChatCommand;
use crate::conversation::commands::{answers_in_terminal, SlashCommand};
use crate::conversation::entry::{Entry, ToolCall};
use crate::conversation::message::Message;
use crate::conversation::resume::{asks_for_the_picker, PastSession};
use crate::conversation::wait::{Button, Wait};
use crate::files::search::runner::Ranked;
use crate::terminal::links::LinkAction;
use crate::theme::Palette;
use crate::ui::host_switch::{HostChoice, HostSwitch};
use crate::ui::picker::{Choice, Segments};
use crate::ui::terminal_view::{GRIP_RESERVE, GRIP_TOP, PANE_CONTROL_HEIGHT};

use crate::ui::tones::Tones;
use queued_tray::QueuedAction;
use status_line::StatusLine;
use surface::{tucked_sheet, Stage, SHEET_SIDE};

/// One session's conversation, as the app last copied it from the store.
pub struct ChatFeed {
    pub agent: Agent,
    pub capabilities: Capabilities,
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
    /// The agent's connection dropped: the chat says so instead of its composer.
    pub reconnecting: bool,
    /// Messages typed while Claude works, until Claude Code takes them.
    pub queued: Vec<Entry>,
}

/// What one pane's chat keeps between frames.
#[derive(Default)]
pub struct ChatState {
    pub feed: Option<ChatFeed>,
    /// The pane's project and branch, under the agent's name.
    pub place: String,
    /// The machine its session runs on, once the user set a host.
    pub switch: Option<HostSwitch>,
    /// When its agent started.
    pub started: Option<SystemTime>,
    /// What the session's status line shows, as the agent watcher last read it.
    pub status: Option<SessionStatus>,
    /// The session's agent is in the pane's foreground: the composer types into it.
    pub agent_running: bool,
    /// What still runs in the session's background, copied with the feed.
    pub background: BackgroundWork,
    background_unfolded: background_strip::Unfolded,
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

    /// A message no session took: back in the draft.
    pub fn give_back(&mut self, message: Message) {
        self.composer.put_back(&[message.into()]);
    }

    /// The store refused the last answer: the sheet says why.
    pub fn refuse(&mut self, reason: String) {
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

/// The surface and what stands over it share one column, centred on a wide pane.
const MEASURE: f32 = 900.0;
const PAD: f32 = 12.0;

fn column<R>(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let width = ui.available_width();
    let inner = (width - 2.0 * PAD).clamp(0.0, MEASURE);
    inset(ui, (width - inner) / 2.0, body)
}

/// `body` this far in from both sides.
fn inset<R>(ui: &mut egui::Ui, side: f32, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let width = ui.available_width() - 2.0 * side;
    ui.horizontal_top(|ui| {
        ui.add_space(side);
        ui.vertical(|ui| {
            ui.set_width(width);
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
    /// Presses of `Ctrl+C` into the pane: one interrupts Claude's turn, two at rest
    /// exit it.
    pub interrupts: usize,
    /// What was chosen in the menu of the session's machine.
    pub host: Option<HostChoice>,
    /// Take the queued messages back out of Claude Code's queue.
    pub withdraw_queued: bool,
    /// `↑` in the empty field: the queued messages go back to the draft.
    edit_queued: bool,
    /// *Attach files*: pick files for the message.
    pub attach: bool,
    /// `/resume` alone: list the folder's sessions for the chat's picker.
    pub list_sessions: bool,
    /// A link clicked in the feed or the plan, opened as a Cmd+click on the terminal would.
    pub open: Option<LinkAction>,
    /// A link's menu asked to show this path in Finder.
    pub reveal: Option<PathBuf>,
    /// The composer holds the keyboard: the pane counts as focused, as a terminal.
    pub typing: bool,
    /// An `@word` is typed: the session folder's files to rank against its query.
    pub mention_query: Option<String>,
}

impl ChatOutput {
    /// The commands given this frame, in the order the pane takes them.
    pub fn commands(&mut self) -> Vec<ChatCommand> {
        let mut commands = Vec::new();
        if self.stop {
            commands.push(ChatCommand::Stop);
        }
        commands.extend(std::iter::repeat_n(ChatCommand::Interrupt, self.interrupts));
        if let Some(message) = self.send.take() {
            commands.push(ChatCommand::Send(message));
        }
        if self.withdraw_queued {
            commands.push(ChatCommand::WithdrawQueued);
        }
        commands
    }
}

/// `focused`: the pane has the focus, its composer takes the keyboard; otherwise it dims.
pub fn chat_view(
    ui: &mut egui::Ui,
    palette: &Palette,
    state: &mut ChatState,
    focused: bool,
) -> ChatOutput {
    let pane = ui.max_rect();
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, palette.bg_canvas);
    let mut output = ChatOutput {
        clicked: ui.input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(rect),
        ..ChatOutput::default()
    };
    if state.feed.is_some() {
        bottom(ui, palette, (state, &mut output), focused);
    }
    let clicks = feed::feed(ui, palette, state);
    output.open = clicks.link.or(output.open);
    output.reveal = links::take_revealed(ui);
    if state.agent_running {
        output.send = output.send.take().or(clicks.choice.map(Message::from));
    }
    if focused {
        crate::ui::markdown::md_image_viewer(ui, palette, rect);
    } else {
        crate::ui::terminal_view::dim_unfocused_pane(ui.painter(), rect, palette.bg_canvas);
    }
    output.to_terminal |= view_switch(ui, palette, pane, PaneView::Chat);
    output
}

/// Under the feed, upwards: the surface and its status line, the queued messages, the
/// background work on the sheet the surface covers the foot of, the sessions to resume.
fn bottom(
    ui: &mut egui::Ui,
    palette: &Palette,
    (state, output): (&mut ChatState, &mut ChatOutput),
    focused: bool,
) {
    let chat_height = ui.available_height();
    if state.agent_running {
        state.composer.take_drops(ui, focused);
    }
    let under_surface = ui.painter().add(egui::Shape::Noop);
    let surface_top = strip(ui, palette, "chat_surface", |ui| {
        ui.add_space(6.0);
        let top = ui.cursor().top();
        let stage = Stage {
            chat_height,
            focused,
        };
        surface(ui, palette, (state, output), &stage);
        ui.add_space(PAD);
        top
    });
    let Some(feed) = &state.feed else {
        return;
    };
    let has_sheet = !state.background.is_empty();
    if state.agent_running {
        let tray = if feed.queued.is_empty() {
            None
        } else {
            strip(ui, palette, "chat_queued", |ui| {
                if !has_sheet {
                    return queued_tray::queued_tray(ui, palette, &feed.queued);
                }
                inset(ui, SHEET_SIDE, |ui| {
                    background_strip::hairline(ui, palette);
                    queued_tray::queued_tray(ui, palette, &feed.queued)
                })
            })
        };
        let edit = output.edit_queued || tray == Some(QueuedAction::Edit);
        if edit {
            state.composer.put_back(&feed.queued);
        }
        output.withdraw_queued = edit || tray == Some(QueuedAction::Cancel);
    }
    if has_sheet {
        let background = background_strip::BackgroundStrip {
            work: &state.background,
            working: feed.working,
            chat_height,
        };
        let shown = strip(ui, palette, "chat_background", |ui| {
            inset(ui, SHEET_SIDE, |ui| {
                background.show(ui, palette, &mut state.background_unfolded);
                ui.min_rect()
            })
        });
        let sheet = tucked_sheet(palette, shown, surface_top);
        ui.painter().set(under_surface, sheet);
    }
    if state.agent_running {
        if let Some(picker) = state.sessions.as_mut() {
            let picked = sessions::session_picker(ui, palette, picker);
            if picked.close || picked.resume.is_some() {
                state.sessions = None;
            }
            output.send = output.send.take().or(picked.resume.map(Message::from));
            output.typing |= picked.typing;
        }
    }
}

/// The composer, or in its place what Claude waits on, or that Claude Code stopped.
fn surface(
    ui: &mut egui::Ui,
    palette: &Palette,
    (state, output): (&mut ChatState, &mut ChatOutput),
    stage: &Stage,
) {
    let Some(feed) = &state.feed else {
        return;
    };
    let unread = SessionStatus::default();
    let shown = StatusLine {
        agent: feed.agent,
        status: state.status.as_ref().unwrap_or(&unread),
        model_picker: feed.capabilities.model_picker,
        switch: state.switch.as_ref(),
    };
    if feed.wait.is_some() || feed.terminal_dialog {
        let sheet = sheet::sheet(ui, palette, feed, &mut state.sheet, stage);
        output.answer = sheet.answer;
        output.open = sheet.open;
        output.to_terminal = sheet.to_terminal;
        output.typing = sheet.typing;
        interrupt_keys(ui, output, stage);
        output.host = status_line::waiting_line(ui, palette, shown);
        return;
    }
    if !state.agent_running {
        output.to_terminal = composer::notice(ui, palette, &feed.agent.not_running());
        output.host = status_line::machine_line(ui, palette, shown.switch);
        return;
    }
    if feed.reconnecting {
        output.to_terminal = composer::notice(ui, palette, &feed.agent.reconnecting());
        output.host = status_line::machine_line(ui, palette, shown.switch);
        return;
    }
    let composer = composer::composer(ui, palette, feed, &mut state.composer, stage);
    let hint = composer::hint(ui, palette, &state.composer);
    let line = status_line::composer_line(ui, palette, shown, hint);
    output.host = line.host;
    output.send = composer.send.or_else(|| line.command.map(Message::from));
    output.stop = composer.stop;
    output.interrupts = composer.interrupts;
    output.attach = composer.attach;
    output.typing = composer.typing;
    output.mention_query = composer.mention_query;
    output.edit_queued = composer.edit_queued;
    let Some(sent) = &output.send else {
        return;
    };
    if asks_for_the_picker(feed.agent, &sent.text) {
        output.send = None;
        output.list_sessions = true;
        return;
    }
    output.to_terminal = answers_in_terminal(feed.agent, &sent.text);
}

/// `Esc` and `Ctrl+C` reach Claude while it waits, however long its quiet, unless a
/// field of the sheet, the image viewer or an open menu holds the keyboard.
fn interrupt_keys(ui: &egui::Ui, output: &mut ChatOutput, stage: &Stage) {
    if !stage.focused || ui.memory(|memory| memory.focused().is_some()) {
        return;
    }
    output.stop = !crate::ui::markdown::md_viewer_open(ui.ctx())
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    output.interrupts =
        ui.input_mut(|i| i.count_and_consume_key(egui::Modifiers::CTRL, egui::Key::C));
}

/// A part of the bottom, in its column, over those drawn before it.
fn strip<R>(
    ui: &mut egui::Ui,
    palette: &Palette,
    id: &str,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    egui::Panel::bottom(ui.id().with(id))
        .frame(egui::Frame::NONE)
        .resizable(false)
        .show_separator_line(false)
        .show_inside(ui, |ui| {
            // egui paints every field's hint in this color.
            ui.visuals_mut().weak_text_color = Some(Tones::of(palette).muted);
            column(ui, body)
        })
        .inner
}

const VIEW_SEGMENT: egui::Vec2 = egui::vec2(30.0, PANE_CONTROL_HEIGHT);
pub(crate) const VIEW_SWITCH_W: f32 = VIEW_SEGMENT.x * VIEWS.len() as f32;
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

/// The switch over a terminal whose agent offers no chat: Chat disabled, `reason`
/// as its tooltip.
pub fn no_chat_view_switch(ui: &mut egui::Ui, palette: &Palette, pane: egui::Rect, reason: &str) {
    let [(_, chat), (terminal, terminal_icon)] = VIEWS;
    let choices = [
        Choice::new(reason).icon(chat).disabled(),
        Choice::new(terminal).icon(terminal_icon),
    ];
    switch_over(ui, palette, pane, (&choices, PaneView::Terminal));
}

/// Chat ⇄ Terminal at the pane's top right, beside its drag grip, while the pane
/// is hovered — the same spot over either view. `true` when the other view is clicked.
fn view_switch(ui: &mut egui::Ui, palette: &Palette, pane: egui::Rect, shown: PaneView) -> bool {
    let choices = VIEWS.map(|(label, icon)| Choice::new(label).icon(icon));
    switch_over(ui, palette, pane, (&choices, shown))
}

fn switch_over(
    ui: &mut egui::Ui,
    palette: &Palette,
    pane: egui::Rect,
    (choices, shown): (&[Choice<'_>], PaneView),
) -> bool {
    if !ui.rect_contains_pointer(pane) {
        return false;
    }
    let size = egui::vec2(VIEW_SWITCH_W, VIEW_SEGMENT.y);
    let corner = egui::pos2(pane.right() - GRIP_RESERVE, pane.top() + GRIP_TOP);
    let rect = egui::Rect::from_min_size(corner - egui::vec2(size.x, 0.0), size);
    let mut overlay = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .id_salt("pane_view_switch"),
    );
    Segments::new(choices, shown as usize)
        .segment_size(VIEW_SEGMENT)
        .quiet()
        .icons_only()
        .show(&mut overlay, palette)
        .is_some()
}
