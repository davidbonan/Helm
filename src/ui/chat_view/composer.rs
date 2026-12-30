//! The message to Claude (conversation.md §9, §14): a growing field between its
//! buttons, the slash commands and the `@` files as a list over it, shell mode, Claude Code's
//! suggested prompt, the conversation's prompts on `↑` / `↓`, Stop while Claude works.

use std::borrow::Cow;
use std::path::PathBuf;

use lucide_icons::Icon;

use super::attachments::attached_images;
use super::completions::{self, Completions, ListKey, Pick, ShownList};
use super::surface::{raised_surface, round_button, Pill, PillLook, Round, Stage, INSET, ROUND};
use super::ChatFeed;
use crate::conversation::draft::Draft;
use crate::conversation::entry::Entry;
use crate::conversation::message::Message;
use crate::conversation::shell::is_shell_mode;
use crate::files::search::runner::Ranked;
use crate::theme::Palette;
use crate::ui::markdown::READING_TEXT_SIZE;
use crate::ui::pane_drop::dropped_paths_on;
use crate::ui::tones::Tones;

/// The field grows with its draft up to this many rows, then scrolls.
const MAX_FIELD_ROWS: f32 = 10.0;
const LINE_HEIGHT: f32 = 23.0;
/// One row of it is as tall as the round buttons and what they leave around them.
const FIELD_MARGIN: egui::Margin = egui::Margin {
    left: 0,
    right: 0,
    top: 11,
    bottom: 10,
};
/// The round buttons' distance from the surface's edges.
const ROW_INSET: f32 = 7.0;
const BUTTON_GAP: f32 = 6.0;
/// The field keeps the keyboard on `Tab`, the arrows and `Esc` (Stop), which egui
/// otherwise takes to move or drop the focus.
const FIELD_KEYS: egui::EventFilter = egui::EventFilter {
    tab: true,
    horizontal_arrows: true,
    vertical_arrows: true,
    escape: true,
};
/// Claude Code's double-press window: a second `Ctrl+C` within it exits.
const EXIT_WINDOW: f64 = 0.8;

/// What the composer keeps between frames.
#[derive(Default)]
pub(super) struct ComposerState {
    pub draft: Draft,
    /// Text was added to the draft outside the field: the caret goes after it next frame.
    caret_to_end: bool,
    /// Until when a second `Ctrl+C` exits Claude Code, in input time.
    exit_armed_until: Option<f64>,
    /// `Ctrl+C` ended the turn the feed still shows running: the next one is at rest.
    turn_interrupted: bool,
    recall: Recall,
    /// The caret stood on the field's first row last frame: `↑` there recalls.
    caret_on_first_row: bool,
    pick: Pick,
    /// The session folder's files as the app last ranked them against an `@word`.
    pub files: Option<Ranked>,
}

impl ComposerState {
    /// Files after the draft, the caret after them.
    pub fn attach(&mut self, paths: &[PathBuf]) {
        self.draft.attach(paths);
        self.caret_to_end = true;
    }

    /// Files dropped on the chat land in the draft, an image as its tag as on the terminal.
    pub fn take_drops(&mut self, ui: &egui::Ui, focused: bool) {
        let paths = dropped_paths_on(ui, ui.max_rect(), focused);
        if !paths.is_empty() {
            self.attach(&paths);
        }
    }

    /// Queued messages back ahead of the draft, the caret at its end.
    pub fn put_back(&mut self, messages: &[Entry]) {
        self.draft.put_back(messages);
        self.caret_to_end = true;
    }
}

/// Where `↑` / `↓` stand among the conversation's prompts.
#[derive(Default)]
struct Recall {
    /// Prompts back from the last one, which is 1; 0 is the draft itself.
    back: usize,
    /// The draft `↑` left, given back by `↓` past the last prompt.
    stashed: String,
}

#[derive(Default)]
pub(super) struct ComposerOutput {
    pub send: Option<Message>,
    pub stop: bool,
    /// Presses of `Ctrl+C`: a slow frame holds both of an exit.
    pub interrupts: usize,
    pub attach: bool,
    /// `↑` in the empty field while Claude Code holds queued messages: edit them.
    pub edit_queued: bool,
    /// The field holds the keyboard.
    pub typing: bool,
    /// An `@word` is typed: its query, past the `@`.
    pub mention_query: Option<String>,
}

fn draft_id(ui: &egui::Ui) -> egui::Id {
    ui.id().with("chat_draft")
}

/// The field takes the keyboard when the pane has the focus and nothing else holds it.
pub(super) fn composer(
    ui: &mut egui::Ui,
    palette: &Palette,
    feed: &ChatFeed,
    state: &mut ComposerState,
    stage: &Stage,
) -> ComposerOutput {
    let mut output = ComposerOutput::default();
    let id = draft_id(ui);
    if std::mem::take(&mut state.caret_to_end) {
        put_caret(ui.ctx(), id, state.draft.text.chars().count());
    }
    if !stage.focused && ui.memory(|memory| memory.has_focus(id)) {
        // The newly focused pane only claims the keyboard once no widget holds it.
        ui.memory_mut(|memory| memory.surrender_focus(id));
        ui.ctx().request_repaint();
    }
    let has_focus = ui.memory(|memory| memory.has_focus(id));
    let typed = completions::typed_at(&state.draft.text, caret(ui.ctx(), id, &state.draft.text));
    output.mention_query = typed
        .as_ref()
        .and_then(|typed| typed.mention_query())
        .map(str::to_owned);
    let mut menu =
        typed.and_then(|typed| Completions::of(&typed, &feed.commands, state.files.as_ref()));
    if let Some(menu) = &menu {
        state.pick.follow(menu);
    }
    if state.pick.is_closed() {
        menu = None;
    }
    if let Some(taken) = menu.as_ref().filter(|_| has_focus) {
        match completions::list_keys(ui, taken, &mut state.pick) {
            Some(ListKey::Complete) => {
                let caret = taken.complete(state.pick.highlighted, &mut state.draft.text);
                put_caret(ui.ctx(), id, caret);
                menu = None;
            }
            Some(ListKey::Close) => menu = None,
            None => {}
        }
    }
    // `consume_key` ignores Shift: `Shift+Enter` must reach the field as a line break.
    let enter = has_focus
        && ui.input_mut(|i| {
            !i.modifiers.shift && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
        });
    let escape = has_focus
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if has_focus {
        output.interrupts =
            ui.input_mut(|i| i.count_and_consume_key(egui::Modifiers::CTRL, egui::Key::C));
        take_suggestion(ui, feed, state, id);
        output.edit_queued = !feed.queued.is_empty()
            && state.draft.text.is_empty()
            && pressed_bare(ui, egui::Key::ArrowUp);
        recall_prompt(ui, feed, state, id);
    }
    let now = ui.input(|i| i.time);
    state.turn_interrupted &= feed.working;
    for _ in 0..output.interrupts {
        arm_exit(state, feed, now);
    }
    if let Some(menu) = &menu {
        let shown = ShownList {
            completions: menu,
            pick: &mut state.pick,
            max_h: completions::max_height(stage.chat_height),
        };
        if let Some(index) = completions::list(ui, palette, shown) {
            let caret = menu.complete(index, &mut state.draft.text);
            put_caret(ui.ctx(), id, caret);
            ui.memory_mut(|memory| memory.request_focus(id));
        }
    }
    if has_focus {
        // `Tab` only completes: it neither indents nor leaves the field.
        ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
    }
    raised_surface(ui, palette, |ui| {
        attached_images(ui, palette, &mut state.draft);
        let pressed = message_row(ui, palette, feed, state, id);
        if stage.focused && ui.memory(|memory| memory.focused().is_none()) {
            ui.memory_mut(|memory| memory.request_focus(id));
        }
        output.attach = pressed.attach;
        output.stop = pressed.stop;
        if pressed.send {
            output.send = state.draft.take();
        }
    });
    if enter {
        output.send = state.draft.take();
    }
    state.turn_interrupted &= output.send.is_none();
    output.stop |= escape && feed.working;
    output.typing = ui.memory(|memory| memory.has_focus(id));
    output
}

/// The draft: grows with its rows up to the cap, then scrolls; in the code face for a
/// shell command.
fn draft_field(
    ui: &mut egui::Ui,
    palette: &Palette,
    feed: &ChatFeed,
    state: &mut ComposerState,
    id: egui::Id,
) {
    let font = if is_shell_mode(&state.draft.text) {
        egui::FontId::monospace(READING_TEXT_SIZE - 1.0)
    } else {
        egui::FontId::proportional(READING_TEXT_SIZE)
    };
    let hint = match &feed.suggestion {
        Some(suggestion) => suggestion.clone(),
        None if feed.working => "Add to the queue".to_owned(),
        None => format!("Message {}", feed.agent.name()),
    };
    let hint = egui::RichText::new(hint)
        .size(READING_TEXT_SIZE)
        .line_height(Some(LINE_HEIGHT));
    let mut lay_out = |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap_width: f32| {
        let format = egui::TextFormat {
            line_height: Some(LINE_HEIGHT),
            ..egui::TextFormat::simple(font.clone(), palette.text_primary)
        };
        let mut job = egui::text::LayoutJob::single_section(text.as_str().to_owned(), format);
        job.wrap.max_width = wrap_width;
        ui.painter().layout_job(job)
    };
    egui::ScrollArea::vertical()
        .id_salt("chat_draft_scroll")
        .max_height(MAX_FIELD_ROWS * LINE_HEIGHT + FIELD_MARGIN.sum().y)
        .min_scrolled_height(MAX_FIELD_ROWS * LINE_HEIGHT + FIELD_MARGIN.sum().y)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            let field = egui::TextEdit::multiline(&mut state.draft.text)
                .id(id)
                .hint_text(hint)
                .font(egui::FontId::proportional(READING_TEXT_SIZE))
                .layouter(&mut lay_out)
                .frame(egui::Frame::NONE.inner_margin(FIELD_MARGIN))
                .desired_rows(1)
                .desired_width(f32::INFINITY)
                .show(ui);
            ui.memory_mut(|memory| memory.set_focus_lock_filter(id, FIELD_KEYS));
            state.caret_on_first_row = field
                .cursor_range
                .is_none_or(|range| field.galley.layout_from_cursor(range.primary).row == 0);
        });
}

/// The buttons around the field clicked this frame.
#[derive(Default)]
struct Pressed {
    attach: bool,
    send: bool,
    stop: bool,
}

/// The field between its buttons, which stay on its last row as it grows.
fn message_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    feed: &ChatFeed,
    state: &mut ComposerState,
    id: egui::Id,
) -> Pressed {
    let blank = state.draft.text.trim().is_empty();
    let sends = !(feed.working && blank);
    let row = ui.available_rect_before_wrap();
    let beside = ROW_INSET + ROUND + BUTTON_GAP;
    let second = if sends && feed.working {
        ROUND + BUTTON_GAP
    } else {
        0.0
    };
    let field = egui::Rect::from_x_y_ranges(
        row.left() + beside..=row.right() - beside - second,
        row.y_range(),
    );
    let mut field = ui.new_child(egui::UiBuilder::new().max_rect(field));
    draft_field(&mut field, palette, feed, state, id);
    let row = row.with_max_y(field.min_rect().bottom());
    ui.advance_cursor_after_rect(row);

    let last_row = row
        .with_min_y(row.bottom() - ROUND - 2.0 * ROW_INSET)
        .shrink(ROW_INSET);
    let mut buttons = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(last_row)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let mut pressed = Pressed::default();
    let attach = (Icon::Plus, "Attach files");
    pressed.attach = round_button(&mut buttons, palette, attach, Round::Bare).clicked();
    buttons.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = BUTTON_GAP;
        if sends {
            let look = if blank { Round::Idle } else { Round::Send };
            pressed.send =
                round_button(ui, palette, (Icon::ArrowUp, "Send (Enter)"), look).clicked();
        }
        if feed.working {
            let stop = (Icon::Square, "Stop (Esc)");
            pressed.stop = round_button(ui, palette, stop, Round::Stop).clicked();
        }
    });
    pressed
}

/// What the next key does, when it is not what it usually does.
pub(super) fn hint(
    ui: &egui::Ui,
    palette: &Palette,
    state: &ComposerState,
) -> Option<(&'static str, egui::Color32)> {
    let now = ui.input(|i| i.time);
    let exit_left = state.exit_armed_until.map(|until| until - now);
    if let Some(left) = exit_left.filter(|left| *left > 0.0) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(left));
        return Some(("Press Ctrl+C again to exit", Tones::of(palette).muted));
    }
    is_shell_mode(&state.draft.text).then_some(("Runs in your shell", palette.git_modified))
}

/// In place of the composer when a message would not reach the agent: `said`
/// tells why. `true` when its terminal is asked for.
pub(super) fn notice(ui: &mut egui::Ui, palette: &Palette, said: &str) -> bool {
    raised_surface(ui, palette, |ui| {
        ui.add_space(10.0);
        let open = ui.horizontal(|ui| {
            ui.add_space(INSET);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(10.0);
                let open = Pill::new("Open terminal", PillLook::Neutral).show(ui, palette);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let text = egui::RichText::new(said)
                        .size(READING_TEXT_SIZE)
                        .color(Tones::of(palette).muted);
                    ui.add(egui::Label::new(text).truncate());
                });
                open
            })
            .inner
        });
        ui.add_space(10.0);
        open.inner
    })
}

/// `Ctrl+C` at rest arms Claude Code's exit; the second press within the window
/// exits it. While Claude works, `Ctrl+C` only interrupts the turn, and the queue
/// runs at once as the next one.
fn arm_exit(state: &mut ComposerState, feed: &ChatFeed, now: f64) {
    if feed.working && !state.turn_interrupted {
        state.turn_interrupted = feed.queued.is_empty();
        state.exit_armed_until = None;
        return;
    }
    let armed = state.exit_armed_until.is_some_and(|until| now < until);
    state.exit_armed_until = (!armed).then_some(now + EXIT_WINDOW);
}

/// `Tab` in the empty field takes Claude Code's suggestion as the draft, the
/// caret after it, as `Tab` does in its terminal.
fn take_suggestion(ui: &egui::Ui, feed: &ChatFeed, state: &mut ComposerState, field: egui::Id) {
    let Some(suggestion) = feed
        .suggestion
        .as_ref()
        .filter(|_| state.draft.text.is_empty())
    else {
        return;
    };
    if !ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)) {
        return;
    }
    state.draft.text = suggestion.clone();
    put_caret(ui.ctx(), field, state.draft.text.chars().count());
}

/// `↑` / `↓` walk the conversation's prompts as Claude Code's terminal does: `↑`
/// from the draft's first row recalls the last one, `↓` past it gives the draft
/// back. A recalled prompt once edited is a draft again.
fn recall_prompt(ui: &egui::Ui, feed: &ChatFeed, state: &mut ComposerState, field: egui::Id) {
    let prompts: Vec<Cow<str>> = feed.entries.iter().filter_map(Entry::prompt).collect();
    let prompt_back = |back: usize| {
        let index = prompts.len().checked_sub(back)?;
        prompts.get(index).map(AsRef::as_ref)
    };
    let recall = &mut state.recall;
    if prompt_back(recall.back) != Some(state.draft.text.as_str()) {
        recall.back = 0;
    }
    let browsing = recall.back > 0;
    let back = if (browsing || state.caret_on_first_row)
        && recall.back < prompts.len()
        && pressed_bare(ui, egui::Key::ArrowUp)
    {
        recall.back + 1
    } else if browsing && pressed_bare(ui, egui::Key::ArrowDown) {
        recall.back - 1
    } else {
        return;
    };
    if !browsing {
        recall.stashed = std::mem::take(&mut state.draft.text);
    }
    state.draft.text = match prompt_back(back) {
        Some(prompt) => prompt.to_owned(),
        None => std::mem::take(&mut recall.stashed),
    };
    recall.back = back;
    put_caret(ui.ctx(), field, state.draft.text.chars().count());
}

/// `consume_key` alone ignores Shift and Alt, which move or extend the caret.
pub(super) fn pressed_bare(ui: &egui::Ui, key: egui::Key) -> bool {
    ui.input_mut(|i| i.modifiers.is_none() && i.consume_key(egui::Modifiers::NONE, key))
}

fn put_caret(ctx: &egui::Context, field: egui::Id, char_index: usize) {
    let mut field_state = egui::TextEdit::load_state(ctx, field).unwrap_or_default();
    let caret = egui::text::CCursor::new(char_index);
    field_state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(caret)));
    field_state.store(ctx, field);
}

/// The caret's byte offset in the draft, its end while the field never had one.
fn caret(ctx: &egui::Context, field: egui::Id, draft: &str) -> usize {
    let index = egui::TextEdit::load_state(ctx, field)
        .and_then(|field_state| field_state.cursor.char_range())
        .map(|range| range.primary.index);
    index
        .and_then(|index| draft.char_indices().nth(index))
        .map_or(draft.len(), |(offset, _)| offset)
}
