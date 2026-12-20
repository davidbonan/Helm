//! The message to Claude (conversation.md §9, §14): a growing field, the slash
//! commands and the `@` files as a list over it, shell mode, Claude Code's suggested
//! prompt, the conversation's prompts on `↑` / `↓`, Stop while Claude works, files by
//! paperclip or drop.

use std::borrow::Cow;
use std::path::PathBuf;

use lucide_icons::Icon;

use super::completions::{self, Completions, ListKey, Pick, ShownList};
use super::{column, ChatFeed};
use crate::conversation::draft::Draft;
use crate::conversation::entry::Entry;
use crate::conversation::message::Message;
use crate::conversation::shell::is_shell_mode;
use crate::files::search::runner::Ranked;
use crate::theme::{Palette, RADIUS_CARD};
use crate::ui::markdown::CHAT_TEXT_SIZE;
use crate::ui::paint_icon;
use crate::ui::pane_drop::dropped_paths_on;

const ICON_BUTTON: f32 = 28.0;
/// The field grows with its draft up to this many rows, then scrolls.
const MAX_FIELD_ROWS: f32 = 10.0;
const FIELD_MARGIN_X: i8 = 4;
const SMALL: f32 = 12.0;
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
const SHELL_HINT: &str = "Shell mode: Enter runs the command";

/// What the composer keeps between frames.
#[derive(Default)]
pub(super) struct ComposerState {
    pub draft: Draft,
    /// Text was added to the draft outside the field: the caret goes after it next frame.
    caret_to_end: bool,
    /// Until when a second `Ctrl+C` exits Claude Code, in input time.
    exit_armed_until: Option<f64>,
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
    pub interrupt: bool,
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

/// `focused`: the pane has the focus — the field takes the keyboard when nothing
/// else holds it.
pub(super) fn composer(
    ui: &mut egui::Ui,
    palette: &Palette,
    feed: &ChatFeed,
    state: &mut ComposerState,
    focused: bool,
) -> ComposerOutput {
    let mut output = ComposerOutput::default();
    take_drops(ui, state, focused);
    let id = draft_id(ui);
    if std::mem::take(&mut state.caret_to_end) {
        put_caret(ui.ctx(), id, state.draft.text.chars().count());
    }
    if !focused && ui.memory(|memory| memory.has_focus(id)) {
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
    let list_max_h = completions::max_height(ui.available_height());
    // `consume_key` ignores Shift: `Shift+Enter` must reach the field as a line break.
    let enter = has_focus
        && ui.input_mut(|i| {
            !i.modifiers.shift && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
        });
    let escape =
        has_focus && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    output.interrupt =
        has_focus && ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::C));
    if has_focus {
        take_suggestion(ui, feed, state, id);
        output.edit_queued = !feed.queued.is_empty()
            && state.draft.text.is_empty()
            && pressed_bare(ui, egui::Key::ArrowUp);
        recall_prompt(ui, feed, state, id);
    }
    let now = ui.input(|i| i.time);
    if output.interrupt {
        arm_exit(&mut state.exit_armed_until, feed.working, now);
    }
    egui::Panel::bottom(ui.id().with("chat_composer"))
        .frame(egui::Frame::NONE)
        .resizable(false)
        .show_separator_line(false)
        .show_inside(ui, |ui| {
            column(ui, |ui| {
                ui.add_space(4.0);
                exit_hint(ui, palette, state.exit_armed_until, now);
                shell_hint(ui, palette, &state.draft.text);
                if let Some(menu) = &menu {
                    let shown = ShownList {
                        completions: menu,
                        pick: &mut state.pick,
                        max_h: list_max_h,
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
                egui::Frame::new()
                    .fill(palette.bg_surface)
                    .stroke(egui::Stroke::new(1.0_f32, palette.border_input))
                    .corner_radius(RADIUS_CARD)
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        let slot = ICON_BUTTON + 6.0;
                        let trailing = if feed.working { 2.0 } else { 1.0 } * slot;
                        let row = ui.available_rect_before_wrap();
                        let field_rect = egui::Rect::from_min_max(
                            row.min + egui::vec2(slot, 0.0),
                            egui::pos2(row.max.x - trailing, row.max.y),
                        );
                        let field_h = draft_field(ui, field_rect, feed, state, id);
                        let row = egui::Rect::from_min_size(
                            row.min,
                            egui::vec2(row.width(), field_h.max(ICON_BUTTON)),
                        );
                        if focused && ui.memory(|memory| memory.focused().is_none()) {
                            ui.memory_mut(|memory| memory.request_focus(id));
                        }
                        let bottom_row = |direction: fn(egui::Align) -> egui::Layout| {
                            egui::UiBuilder::new()
                                .max_rect(row)
                                .layout(direction(egui::Align::Max))
                        };
                        ui.scope_builder(bottom_row(egui::Layout::left_to_right), |ui| {
                            output.attach =
                                icon_button(ui, palette, Icon::Paperclip, "Attach files");
                        });
                        ui.scope_builder(bottom_row(egui::Layout::right_to_left), |ui| {
                            if icon_button(ui, palette, Icon::ArrowUp, "Send (Enter)") {
                                output.send = state.draft.take();
                            }
                            if feed.working && icon_button(ui, palette, Icon::Square, "Stop (Esc)")
                            {
                                output.stop = true;
                            }
                        });
                    });
            });
        });
    if enter {
        output.send = state.draft.take();
    }
    output.stop |= escape && feed.working;
    output.typing = ui.memory(|memory| memory.has_focus(id));
    output
}

/// The draft, in `rect` from its top: grows with its rows up to the cap, then scrolls.
/// One row stands as high as the buttons beside it, centred on them. Returns the
/// height it takes.
fn draft_field(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    feed: &ChatFeed,
    state: &mut ComposerState,
    id: egui::Id,
) -> f32 {
    let font = egui::FontId::proportional(CHAT_TEXT_SIZE);
    let row_h = ui.ctx().fonts_mut(|fonts| fonts.row_height(&font));
    let margin_y = ((ICON_BUTTON - row_h) / 2.0).max(0.0).round() as i8;
    let margin = egui::Margin::symmetric(FIELD_MARGIN_X, margin_y);
    let max_h = MAX_FIELD_ROWS * row_h + margin.sum().y;
    let builder = egui::UiBuilder::new()
        .max_rect(rect.with_max_y(rect.top() + max_h))
        .layout(egui::Layout::top_down(egui::Align::Min));
    ui.scope_builder(builder, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("chat_draft_scroll")
            .max_height(max_h)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                let field = egui::TextEdit::multiline(&mut state.draft.text)
                    .id(id)
                    .hint_text(feed.suggestion.as_deref().unwrap_or("Message Claude…"))
                    .font(font)
                    .frame(egui::Frame::NONE.inner_margin(margin))
                    .desired_rows(1)
                    .desired_width(f32::INFINITY)
                    .show(ui);
                ui.memory_mut(|memory| memory.set_focus_lock_filter(id, FIELD_KEYS));
                state.caret_on_first_row = field
                    .cursor_range
                    .is_none_or(|range| field.galley.layout_from_cursor(range.primary).row == 0);
            });
    })
    .response
    .rect
    .height()
}

/// In place of the composer while Claude Code is not in the pane's foreground:
/// a message would reach the shell.
pub(super) fn not_running(ui: &mut egui::Ui, palette: &Palette) {
    egui::Panel::bottom(ui.id().with("chat_not_running"))
        .frame(egui::Frame::NONE)
        .resizable(false)
        .show_separator_line(false)
        .show_inside(ui, |ui| {
            column(ui, |ui| {
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new("Claude Code is not running in this pane")
                        .size(SMALL)
                        .color(palette.text_muted),
                );
            });
        });
}

/// `Ctrl+C` at rest arms Claude Code's exit; the second press within the window
/// exits it. While Claude works, `Ctrl+C` only interrupts the turn.
fn arm_exit(armed_until: &mut Option<f64>, working: bool, now: f64) {
    let armed = armed_until.is_some_and(|until| now < until);
    *armed_until = (!working && !armed).then_some(now + EXIT_WINDOW);
}

/// The TUI's *Press Ctrl-C again to exit*, which the chat hides, while armed.
fn exit_hint(ui: &mut egui::Ui, palette: &Palette, armed_until: Option<f64>, now: f64) {
    let Some(left) = armed_until
        .map(|until| until - now)
        .filter(|left| *left > 0.0)
    else {
        return;
    };
    ui.label(
        egui::RichText::new("Press Ctrl+C again to exit")
            .size(SMALL)
            .color(palette.text_muted),
    );
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f64(left));
}

/// The TUI's shell-mode line while the draft opens on `!`.
fn shell_hint(ui: &mut egui::Ui, palette: &Palette, draft: &str) {
    if !is_shell_mode(draft) {
        return;
    }
    ui.label(
        egui::RichText::new(SHELL_HINT)
            .size(SMALL)
            .color(palette.text_muted),
    );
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

/// Files dropped on the chat land in the draft, an image as its tag as on the terminal.
fn take_drops(ui: &egui::Ui, state: &mut ComposerState, focused: bool) {
    let paths = dropped_paths_on(ui, ui.max_rect(), focused);
    if !paths.is_empty() {
        state.attach(&paths);
    }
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

pub(super) fn icon_button(ui: &mut egui::Ui, palette: &Palette, icon: Icon, tip: &str) -> bool {
    let (rect, response, hovered) =
        crate::ui::clickable(ui, egui::vec2(ICON_BUTTON, ICON_BUTTON), true);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
    let response = response.on_hover_text(tip);
    if hovered {
        ui.painter()
            .rect_filled(rect, ICON_BUTTON / 2.0, palette.bg_surface_hover);
    }
    let color = if hovered {
        palette.text_primary
    } else {
        palette.text_secondary
    };
    paint_icon(ui.painter(), rect.center(), 16.0, icon, color);
    response.clicked()
}
