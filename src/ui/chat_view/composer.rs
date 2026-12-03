//! The message to Claude (conversation.md §9, §14): a growing field, the slash
//! commands as chips, Claude Code's suggested prompt, the conversation's prompts
//! on `↑` / `↓`, Stop while Claude works, files by paperclip or drop.

use lucide_icons::Icon;

use super::{column, ChatFeed};
use crate::conversation::commands::typed_commands;
use crate::conversation::entry::Entry;
use crate::theme::{Palette, RADIUS_CARD, RADIUS_PILL};
use crate::ui::paint_icon;
use crate::ui::pane_drop::dropped_on;

const ICON_BUTTON: f32 = 28.0;
/// The field grows with its draft up to this height, then scrolls.
const MAX_FIELD_H: f32 = 180.0;
const SMALL: f32 = 12.0;
/// Claude Code's double-press window: a second `Ctrl+C` within it exits.
const EXIT_WINDOW: f64 = 0.8;

/// What the composer keeps between frames.
#[derive(Default)]
pub(super) struct ComposerState {
    pub draft: String,
    /// Until when a second `Ctrl+C` exits Claude Code, in input time.
    exit_armed_until: Option<f64>,
    recall: Recall,
    /// The caret stood on the field's first row last frame: `↑` there recalls.
    caret_on_first_row: bool,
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
                chips(ui, palette, feed, state, id);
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
                        ui.horizontal(|ui| {
                            output.attach =
                                icon_button(ui, palette, Icon::Paperclip, "Attach files");
                            let trailing =
                                if feed.working { 2.0 } else { 1.0 } * (ICON_BUTTON + 6.0);
                            egui::ScrollArea::vertical()
                                .id_salt("chat_draft_scroll")
                                .max_height(MAX_FIELD_H)
                                .min_scrolled_height(ICON_BUTTON)
                                .max_width(ui.available_width() - trailing)
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    let field = egui::TextEdit::multiline(&mut state.draft)
                                        .id(id)
                                        .lock_focus(true)
                                        .hint_text(
                                            feed.suggestion.as_deref().unwrap_or("Message Claude…"),
                                        )
                                        .frame(egui::Frame::NONE)
                                        .desired_rows(1)
                                        .desired_width(f32::INFINITY)
                                        .min_size(egui::vec2(0.0, ICON_BUTTON))
                                        .show(ui);
                                    state.caret_on_first_row =
                                        field.cursor_range.is_none_or(|range| {
                                            field.galley.layout_from_cursor(range.primary).row == 0
                                        });
                                });
                            if focused && ui.memory(|memory| memory.focused().is_none()) {
                                ui.memory_mut(|memory| memory.request_focus(id));
                            }
                            if feed.working && icon_button(ui, palette, Icon::Square, "Stop (Esc)")
                            {
                                output.stop = true;
                            }
                            if icon_button(ui, palette, Icon::ArrowUp, "Send (Enter)") {
                                output.send = take_draft(&mut state.draft);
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
    put_caret_at_end(ui.ctx(), field, &state.draft);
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
    put_caret_at_end(ui.ctx(), field, &state.draft);
}

/// `consume_key` alone ignores Shift and Alt, which move or extend the caret.
fn pressed_bare(ui: &egui::Ui, key: egui::Key) -> bool {
    ui.input_mut(|i| i.modifiers.is_none() && i.consume_key(egui::Modifiers::NONE, key))
}

fn put_caret_at_end(ctx: &egui::Context, field: egui::Id, draft: &str) {
    let mut field_state = egui::TextEdit::load_state(ctx, field).unwrap_or_default();
    let caret = egui::text::CCursor::new(draft.chars().count());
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

/// The commands a `/word` draft names, one row of chips; a click or `Tab` fills
/// the first.
fn chips(
    ui: &mut egui::Ui,
    palette: &Palette,
    feed: &ChatFeed,
    state: &mut ComposerState,
    draft: egui::Id,
) {
    let matches = typed_commands(&feed.commands, &state.draft);
    let Some(first) = matches.first() else {
        return;
    };
    if !first.description.is_empty() {
        ui.label(
            egui::RichText::new(&first.description)
                .size(SMALL)
                .color(palette.text_muted),
        );
    }
    let mut chosen = ui
        .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab))
        .then(|| first.name.clone());
    egui::ScrollArea::horizontal()
        .id_salt("chat_chips")
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (index, command) in matches.iter().enumerate() {
                    let stroke = if index == 0 {
                        palette.accent
                    } else {
                        palette.border_subtle
                    };
                    let chip = ui.add(
                        egui::Button::new(
                            egui::RichText::new(format!("/{}", command.name))
                                .size(13.0)
                                .color(palette.text_primary),
                        )
                        .fill(palette.bg_surface)
                        .stroke(egui::Stroke::new(1.0_f32, stroke))
                        .corner_radius(RADIUS_PILL),
                    );
                    if chip.clicked() {
                        chosen = Some(command.name.clone());
                    }
                }
            });
        });
    ui.add_space(6.0);
    if let Some(name) = chosen {
        state.draft = format!("/{name} ");
        ui.memory_mut(|memory| memory.request_focus(draft));
    }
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
