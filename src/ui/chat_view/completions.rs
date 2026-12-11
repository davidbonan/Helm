//! The list over the composer while a `/command` or an `@file` is typed
//! (conversation.md §14): its rows, the keys that move, take and close them.

use std::ops::Range;

use super::composer::pressed_bare;
use crate::conversation::commands::{matching_commands, SlashCommand};
use crate::conversation::draft::{complete_word, sigil_word_at, SigilWord};
use crate::conversation::shell::is_shell_mode;
use crate::files::search::runner::Ranked;
use crate::files::search::SearchHit;
use crate::fuzzy::fuzzy_match;
use crate::theme::{Palette, RADIUS_CARD, RADIUS_MENU_ITEM};

const COMMAND: char = '/';
const MENTION: char = '@';
const ROW_H: f32 = 30.0;
const ROW_INSET: f32 = 10.0;
const LABEL_SIZE: f32 = 13.0;
const DETAIL_SIZE: f32 = 12.0;
const LIST_MAX_H: f32 = 8.0 * ROW_H;
/// Past this share of the chat's height, the list scrolls.
const LIST_MAX_SHARE: f32 = 0.45;

/// The word under the caret a list completes.
pub(super) enum Typed<'a> {
    Command(SigilWord<'a>),
    Mention(SigilWord<'a>),
}

impl Typed<'_> {
    /// The `@word` after its `@`, which the session folder's files are ranked against.
    pub fn mention_query(&self) -> Option<&str> {
        match self {
            Typed::Mention(word) => Some(word.query),
            Typed::Command(_) => None,
        }
    }
}

/// The `/command` or `@file` the caret (a byte offset) stands in; none in shell
/// mode, where Claude Code runs the draft as typed.
pub(super) fn typed_at(draft: &str, caret: usize) -> Option<Typed<'_>> {
    if is_shell_mode(draft) {
        return None;
    }
    sigil_word_at(draft, caret, COMMAND)
        .map(Typed::Command)
        .or_else(|| sigil_word_at(draft, caret, MENTION).map(Typed::Mention))
}

/// Where the list stands for the word being typed.
#[derive(Default)]
pub(super) struct Pick {
    /// The word, sigil included, it was last shown for.
    word: String,
    /// The row `Tab` / `Enter` take.
    pub highlighted: usize,
    /// `↑` / `↓` moved the highlight: the list scrolls it into view.
    moved: bool,
    /// `Esc` closed the list for this word.
    closed: bool,
}

impl Pick {
    /// The highlight starts over with each new word, the list open again, and
    /// stays on a row.
    pub fn follow(&mut self, completions: &Completions) {
        if self.word != completions.word {
            self.word.clone_from(&completions.word);
            self.highlighted = 0;
            self.closed = false;
        }
        self.highlighted = self.highlighted.min(completions.rows.len() - 1);
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

/// What a key did to the list.
pub(super) enum ListKey {
    /// `Tab` or `Enter`: the highlighted row replaces the word.
    Complete,
    /// `Esc`: the list closes until the word changes.
    Close,
}

/// The rows the word under the caret completes to.
pub(super) struct Completions {
    range: Range<usize>,
    /// The word as typed, sigil included.
    word: String,
    rows: Vec<Row>,
}

struct Row {
    /// What the row shows first and is named by.
    label: String,
    /// Muted after the label: a command's description, a file's folder.
    detail: String,
    /// What replaces the word.
    completion: String,
}

impl Completions {
    /// `None` when nothing matches: no list shows.
    pub fn of(typed: &Typed, commands: &[SlashCommand], files: Option<&Ranked>) -> Option<Self> {
        let (word, sigil, rows): (_, _, Vec<Row>) = match typed {
            Typed::Command(word) => (
                word,
                COMMAND,
                matching_commands(commands, word.query)
                    .into_iter()
                    .map(command_row)
                    .collect(),
            ),
            Typed::Mention(word) => (
                word,
                MENTION,
                files.map_or_else(Vec::new, |ranked| file_rows(ranked, word.query)),
            ),
        };
        (!rows.is_empty()).then(|| Self {
            range: word.range.clone(),
            word: format!("{sigil}{}", word.query),
            rows,
        })
    }

    /// `Enter` completes rather than sends: the word does not yet read as the row.
    fn enter_completes(&self, pick: &Pick) -> bool {
        self.rows[pick.highlighted].completion != self.word
    }

    /// The draft's word completed with row `index`; the caret's char index after it.
    pub fn complete(&self, index: usize, draft: &mut String) -> usize {
        let offset = complete_word(draft, self.range.clone(), &self.rows[index].completion);
        draft[..offset].chars().count()
    }
}

fn command_row(command: &SlashCommand) -> Row {
    let completion = format!("{COMMAND}{}", command.name);
    Row {
        label: completion.clone(),
        detail: command
            .description
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned(),
        completion,
    }
}

/// The files ranked against `query`. While its ranking is on the way, the last
/// word's files that `query` still names: the list holds still as letters are
/// typed, and never offers a file the word does not name.
fn file_rows(ranked: &Ranked, query: &str) -> Vec<Row> {
    if query.is_empty() {
        return Vec::new();
    }
    let fresh = ranked.query.text == query;
    ranked
        .hits
        .iter()
        .filter(|hit| fresh || fuzzy_match(query, &[&hit.path]).is_some())
        .map(file_row)
        .collect()
}

fn file_row(hit: &SearchHit) -> Row {
    Row {
        label: hit.name().to_owned(),
        detail: hit.folder().to_owned(),
        completion: format!("{MENTION}{}", hit.path),
    }
}

/// `↑` / `↓` move the highlight; `Tab` or `Enter` take it, `Esc` closes the list.
pub(super) fn list_keys(
    ui: &egui::Ui,
    completions: &Completions,
    pick: &mut Pick,
) -> Option<ListKey> {
    let last = completions.rows.len() - 1;
    if pressed_bare(ui, egui::Key::ArrowDown) {
        pick.highlighted = (pick.highlighted + 1).min(last);
        pick.moved = true;
    }
    if pressed_bare(ui, egui::Key::ArrowUp) {
        pick.highlighted = pick.highlighted.saturating_sub(1);
        pick.moved = true;
    }
    if pressed_bare(ui, egui::Key::Escape) {
        pick.closed = true;
        return Some(ListKey::Close);
    }
    let taken = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab))
        || (completions.enter_completes(pick) && pressed_bare(ui, egui::Key::Enter));
    taken.then_some(ListKey::Complete)
}

/// How tall the list may grow in a chat `chat_height` high.
pub(super) fn max_height(chat_height: f32) -> f32 {
    (chat_height * LIST_MAX_SHARE).min(LIST_MAX_H)
}

/// The list as drawn this frame.
pub(super) struct ShownList<'a> {
    pub completions: &'a Completions,
    pub pick: &'a mut Pick,
    /// Past this height, the list scrolls.
    pub max_h: f32,
}

/// A row as drawn this frame.
struct ShownRow<'a> {
    row: &'a Row,
    highlighted: bool,
}

/// One row per completion, the highlighted one filled; the row clicked, if any.
pub(super) fn list(ui: &mut egui::Ui, palette: &Palette, shown: ShownList) -> Option<usize> {
    let ShownList {
        completions,
        pick,
        max_h,
    } = shown;
    let height = (completions.rows.len() as f32 * ROW_H).min(max_h);
    let mut clicked = None;
    egui::Frame::new()
        .fill(palette.bg_surface)
        .stroke(egui::Stroke::new(1.0_f32, palette.border_subtle))
        .corner_radius(RADIUS_CARD)
        .inner_margin(egui::Margin::same(4))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("chat_completion_list")
                .min_scrolled_height(height)
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (index, row) in completions.rows.iter().enumerate() {
                        let highlighted = index == pick.highlighted;
                        let response = row_ui(ui, palette, ShownRow { row, highlighted });
                        if highlighted && pick.moved {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            clicked = Some(index);
                        }
                    }
                });
        });
    pick.moved = false;
    ui.add_space(6.0);
    clicked
}

/// The label, then the detail muted and cut to the row.
fn row_ui(ui: &mut egui::Ui, palette: &Palette, shown: ShownRow) -> egui::Response {
    let ShownRow { row, highlighted } = shown;
    let size = egui::vec2(ui.available_width(), ROW_H);
    let (rect, response, hovered) = crate::ui::clickable(ui, size, true);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &row.label));
    if hovered || highlighted {
        ui.painter()
            .rect_filled(rect, RADIUS_MENU_ITEM, palette.bg_surface_hover);
    }
    let text = rect.shrink2(egui::vec2(ROW_INSET, 0.0));
    let label = ui.painter().layout_no_wrap(
        row.label.clone(),
        egui::FontId::proportional(LABEL_SIZE),
        palette.text_primary,
    );
    let label_width = label.size().x;
    ui.painter().galley(
        egui::pos2(text.left(), text.center().y - label.size().y / 2.0),
        label,
        palette.text_primary,
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(text.with_min_x(text.left() + label_width + 12.0))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&row.detail)
                        .size(DETAIL_SIZE)
                        .color(palette.text_muted),
                )
                .selectable(false)
                .truncate(),
            );
        },
    );
    response
}
