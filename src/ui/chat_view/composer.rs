//! The message to Claude (conversation.md §9, §14): a growing field, the slash
//! commands as a list over it, Claude Code's suggested prompt, the conversation's prompts
//! on `↑` / `↓`, Stop while Claude works, files by paperclip or drop.

use std::ops::Range;

use lucide_icons::Icon;

use super::{column, ChatFeed};
use crate::conversation::commands::{
    complete_slash_word, matching_commands, slash_word_at, SlashCommand,
};
use crate::conversation::entry::Entry;
use crate::theme::{Palette, RADIUS_CARD, RADIUS_MENU_ITEM};
use crate::ui::markdown::CHAT_TEXT_SIZE;
use crate::ui::paint_icon;
use crate::ui::pane_drop::dropped_on;

const ICON_BUTTON: f32 = 28.0;
/// The field grows with its draft up to this many rows, then scrolls.
const MAX_FIELD_ROWS: f32 = 10.0;
const FIELD_MARGIN: egui::Margin = egui::Margin::symmetric(4, 2);
const SMALL: f32 = 12.0;
/// Claude Code's double-press window: a second `Ctrl+C` within it exits.
const EXIT_WINDOW: f64 = 0.8;
const SLASH_ROW_H: f32 = 30.0;
const SLASH_ROW_INSET: f32 = 10.0;
const SLASH_LIST_MAX_H: f32 = 8.0 * SLASH_ROW_H;
/// Past this share of the chat's height, the slash list scrolls.
const SLASH_LIST_MAX_SHARE: f32 = 0.45;

/// What the composer keeps between frames.
#[derive(Default)]
pub(super) struct ComposerState {
    pub draft: String,
    /// Until when a second `Ctrl+C` exits Claude Code, in input time.
    exit_armed_until: Option<f64>,
    recall: Recall,
    /// The caret stood on the field's first row last frame: `↑` there recalls.
    caret_on_first_row: bool,
    slash: SlashPick,
}

/// Where the slash list stands for the `/word` being typed.
#[derive(Default)]
struct SlashPick {
    /// The word it was last shown for.
    query: String,
    /// The row `Tab` / `Enter` take, among the matches.
    highlighted: usize,
    /// `↑` / `↓` moved the highlight: the list scrolls it into view.
    moved: bool,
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
    pub send: Option<String>,
    pub stop: bool,
    pub interrupt: bool,
    pub attach: bool,
    /// The field holds the keyboard.
    pub typing: bool,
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
    take_drops(ui, &mut state.draft, focused);
    let id = draft_id(ui);
    if !focused && ui.memory(|memory| memory.has_focus(id)) {
        // The newly focused pane only claims the keyboard once no widget holds it.
        ui.memory_mut(|memory| memory.surrender_focus(id));
        ui.ctx().request_repaint();
    }
    let has_focus = ui.memory(|memory| memory.has_focus(id));
    let mut menu = slash_menu(ui.ctx(), feed, state, id);
    if let Some(taken) = menu.as_ref().filter(|_| has_focus) {
        if slash_keys(ui, taken, &mut state.slash) {
            let caret = taken.complete(state.slash.highlighted, &mut state.draft);
            put_caret(ui.ctx(), id, caret);
            menu = None;
        }
    }
    let slash_list_max_h = (ui.available_height() * SLASH_LIST_MAX_SHARE).min(SLASH_LIST_MAX_H);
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
                if let Some(menu) = &menu {
                    if let Some(index) =
                        slash_list(ui, palette, menu, &mut state.slash, slash_list_max_h)
                    {
                        let caret = menu.complete(index, &mut state.draft);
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
                                output.send = take_draft(&mut state.draft);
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
        output.send = take_draft(&mut state.draft);
    }
    output.stop |= escape && feed.working;
    output.typing = ui.memory(|memory| memory.has_focus(id));
    output
}

/// The draft, in `rect` from its top: grows with its rows up to the cap, then scrolls.
/// Returns the height it takes.
fn draft_field(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    feed: &ChatFeed,
    state: &mut ComposerState,
    id: egui::Id,
) -> f32 {
    let font = egui::FontId::proportional(CHAT_TEXT_SIZE);
    let row_h = ui.ctx().fonts_mut(|fonts| fonts.row_height(&font));
    let max_h = MAX_FIELD_ROWS * row_h + FIELD_MARGIN.sum().y;
    let builder = egui::UiBuilder::new()
        .max_rect(rect.with_max_y(rect.top() + max_h))
        .layout(egui::Layout::top_down(egui::Align::Min));
    ui.scope_builder(builder, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("chat_draft_scroll")
            .max_height(max_h)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                let field = egui::TextEdit::multiline(&mut state.draft)
                    .id(id)
                    .lock_focus(true)
                    .hint_text(feed.suggestion.as_deref().unwrap_or("Message Claude…"))
                    .font(font)
                    .margin(FIELD_MARGIN)
                    .frame(egui::Frame::NONE)
                    .desired_rows(1)
                    .desired_width(f32::INFINITY)
                    .min_size(egui::vec2(0.0, ICON_BUTTON))
                    .show(ui);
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

/// `Tab` in the empty field takes Claude Code's suggestion as the draft, the
/// caret after it, as `Tab` does in its terminal.
fn take_suggestion(ui: &egui::Ui, feed: &ChatFeed, state: &mut ComposerState, field: egui::Id) {
    let Some(suggestion) = feed.suggestion.as_ref().filter(|_| state.draft.is_empty()) else {
        return;
    };
    if !ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)) {
        return;
    }
    state.draft = suggestion.clone();
    put_caret(ui.ctx(), field, state.draft.chars().count());
}

/// `↑` / `↓` walk the conversation's prompts as Claude Code's terminal does: `↑`
/// from the draft's first row recalls the last one, `↓` past it gives the draft
/// back. A recalled prompt once edited is a draft again.
fn recall_prompt(ui: &egui::Ui, feed: &ChatFeed, state: &mut ComposerState, field: egui::Id) {
    let prompts: Vec<&str> = feed.entries.iter().filter_map(Entry::prompt).collect();
    let prompt_back = |back: usize| {
        let index = prompts.len().checked_sub(back)?;
        prompts.get(index).copied()
    };
    let recall = &mut state.recall;
    if prompt_back(recall.back) != Some(state.draft.as_str()) {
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
        recall.stashed = std::mem::take(&mut state.draft);
    }
    state.draft = match prompt_back(back) {
        Some(prompt) => prompt.to_owned(),
        None => std::mem::take(&mut recall.stashed),
    };
    recall.back = back;
    put_caret(ui.ctx(), field, state.draft.chars().count());
}

/// `consume_key` alone ignores Shift and Alt, which move or extend the caret.
fn pressed_bare(ui: &egui::Ui, key: egui::Key) -> bool {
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

/// The draft as sent, emptied; nothing for a blank draft.
fn take_draft(draft: &mut String) -> Option<String> {
    let text = draft.trim().to_owned();
    draft.clear();
    (!text.is_empty()).then_some(text)
}

/// Files dropped on the chat land in the draft as a drop on the terminal types them.
fn take_drops(ui: &egui::Ui, draft: &mut String, focused: bool) {
    if let Some(text) = dropped_on(ui, ui.max_rect(), focused) {
        append(draft, &text);
    }
}

/// `text` after the draft, a space between.
pub(super) fn append(draft: &mut String, text: &str) {
    if !draft.is_empty() && !draft.ends_with(char::is_whitespace) {
        draft.push(' ');
    }
    draft.push_str(text);
}

/// The commands the `/word` under the caret names, and that word's place.
struct SlashMenu<'a> {
    word: Range<usize>,
    /// The word is already a whole command name: `Enter` sends rather than completes.
    typed_in_full: bool,
    matches: Vec<&'a SlashCommand>,
}

/// The list while a `/word` is typed anywhere in the draft; its highlight starts
/// over with each new word.
fn slash_menu<'a>(
    ctx: &egui::Context,
    feed: &'a ChatFeed,
    state: &mut ComposerState,
    field: egui::Id,
) -> Option<SlashMenu<'a>> {
    let word = slash_word_at(&state.draft, caret(ctx, field, &state.draft))?;
    let matches = matching_commands(&feed.commands, word.query);
    let pick = &mut state.slash;
    if pick.query != word.query {
        pick.query = word.query.to_owned();
        pick.highlighted = 0;
    }
    pick.highlighted = pick.highlighted.min(matches.len().checked_sub(1)?);
    Some(SlashMenu {
        typed_in_full: matches[pick.highlighted].name == word.query,
        word: word.range,
        matches,
    })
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

/// `↑` / `↓` move the highlight, `Tab` or `Enter` take it; whether one was taken.
fn slash_keys(ui: &egui::Ui, menu: &SlashMenu, pick: &mut SlashPick) -> bool {
    let last = menu.matches.len() - 1;
    if pressed_bare(ui, egui::Key::ArrowDown) {
        pick.highlighted = (pick.highlighted + 1).min(last);
        pick.moved = true;
    }
    if pressed_bare(ui, egui::Key::ArrowUp) {
        pick.highlighted = pick.highlighted.saturating_sub(1);
        pick.moved = true;
    }
    ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab))
        || (!menu.typed_in_full && pressed_bare(ui, egui::Key::Enter))
}

impl SlashMenu<'_> {
    /// The draft's `/word` completed with the match at `index`; the caret's char
    /// index after it.
    fn complete(&self, index: usize, draft: &mut String) -> usize {
        let offset = complete_slash_word(draft, self.word.clone(), &self.matches[index].name);
        draft[..offset].chars().count()
    }
}

/// One row per command, the highlighted one filled; the row clicked, if any.
fn slash_list(
    ui: &mut egui::Ui,
    palette: &Palette,
    menu: &SlashMenu,
    pick: &mut SlashPick,
    max_h: f32,
) -> Option<usize> {
    let height = (menu.matches.len() as f32 * SLASH_ROW_H).min(max_h);
    let mut clicked = None;
    egui::Frame::new()
        .fill(palette.bg_surface)
        .stroke(egui::Stroke::new(1.0_f32, palette.border_subtle))
        .corner_radius(RADIUS_CARD)
        .inner_margin(egui::Margin::same(4))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("chat_slash_list")
                .min_scrolled_height(height)
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (index, command) in menu.matches.iter().enumerate() {
                        let highlighted = index == pick.highlighted;
                        let row = slash_row(ui, palette, command, highlighted);
                        if highlighted && pick.moved {
                            row.scroll_to_me(None);
                        }
                        if row.clicked() {
                            clicked = Some(index);
                        }
                    }
                });
        });
    pick.moved = false;
    ui.add_space(6.0);
    clicked
}

/// `/name`, then the first line of its description, cut to the row.
fn slash_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    command: &SlashCommand,
    highlighted: bool,
) -> egui::Response {
    let size = egui::vec2(ui.available_width(), SLASH_ROW_H);
    let (rect, response, hovered) = crate::ui::clickable(ui, size, true);
    let name = format!("/{}", command.name);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
    if hovered || highlighted {
        ui.painter()
            .rect_filled(rect, RADIUS_MENU_ITEM, palette.bg_surface_hover);
    }
    let text = rect.shrink2(egui::vec2(SLASH_ROW_INSET, 0.0));
    let name =
        ui.painter()
            .layout_no_wrap(name, egui::FontId::proportional(13.0), palette.text_primary);
    let name_width = name.size().x;
    ui.painter().galley(
        egui::pos2(text.left(), text.center().y - name.size().y / 2.0),
        name,
        palette.text_primary,
    );
    let description = command.description.lines().next().unwrap_or_default();
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(text.with_min_x(text.left() + name_width + 12.0))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(description)
                        .size(SMALL)
                        .color(palette.text_muted),
                )
                .selectable(false)
                .truncate(),
            );
        },
    );
    response
}

fn icon_button(ui: &mut egui::Ui, palette: &Palette, icon: Icon, tip: &str) -> bool {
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
