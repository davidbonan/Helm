//! The conversation's entries, newest at the bottom (conversation.md §9, §14):
//! user bubbles, Claude's markdown, grouped tool rows, cards and dividers.

use lucide_icons::Icon;

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::links::{file_link, thumbnails, ChatLinks};
use super::{column, ChatFeed, ChatState, PAD};
use crate::conversation::background::{
    actions_label, BackgroundWork, BACKGROUND_TAG, MONITOR_EVENT, TASK_END,
};
use crate::conversation::entry::{
    shown_tool_name, Entry, Question, Subject, TaskEnd, ToolCall, ToolStatus,
};
use crate::conversation::shell::shown_line;
use crate::conversation::wait::WaitKind;
use crate::terminal::links::LinkAction;
use crate::theme::{Palette, RADIUS_CARD, RADIUS_PILL};
use crate::ui::markdown::{
    chat_markdown, md_images_arriving, md_link_clicked_id, CHAT_TEXT_SIZE, MD_LETTER_SPACING,
};
use crate::ui::spinner::Spinner;
use crate::ui::{paint_icon, with_alpha};

const ENTRY_GAP: f32 = 12.0;
/// Between the pieces of a block: a group's rows, a message's paragraphs.
const ITEM_GAP: f32 = 2.0;
/// The rows a folded tool group shows: the last ones.
const SHOWN_TOOLS: usize = 3;
const BUBBLE_SHARE: f32 = 0.84;
/// Inline code sets wider than the measure's proportional face.
const BUBBLE_SLACK: f32 = 16.0;
/// A bubble's bottom inset: markdown ends on a paragraph's own gap, a label does not.
const MARKDOWN_BOTTOM: i8 = 1;
const LABEL_BOTTOM: i8 = 8;
/// *Jump to latest* shows once the feed is scrolled this far above the bottom.
const JUMP_AFTER: f32 = 160.0;
const SMALL: f32 = 12.0;
const ROW: f32 = 13.0;
const WORKING: &str = "Claude is working…";
const COMPACTING: &str = "Compacting conversation…";
const WAITING_DOT: f32 = 7.0;

/// One block of the feed: an entry, or a run of consecutive tool calls.
enum Block {
    Entry(usize),
    Tools { first: usize, end: usize },
}

impl Block {
    fn entries(&self) -> Range<usize> {
        match *self {
            Block::Entry(index) => index..index + 1,
            Block::Tools { first, end } => first..end,
        }
    }
}

/// The height each block took when last drawn, by its first entry: one scrolled
/// out of view keeps its place without being laid out again.
#[derive(Default)]
pub(super) struct BlockHeights {
    /// The column width the heights were measured at.
    width: f32,
    drawn: HashMap<usize, DrawnBlock>,
}

struct DrawnBlock {
    end: usize,
    height: f32,
}

impl BlockHeights {
    pub(super) fn forget_all(&mut self) {
        self.drawn.clear();
    }

    /// Forgets the blocks whose entries differ between `old` and `new`.
    pub(super) fn forget_changed(&mut self, old: &[Entry], new: &[Entry]) {
        self.drawn.retain(|first, block| {
            let entries = *first..block.end;
            old.get(entries.clone())
                .is_some_and(|held| new.get(entries) == Some(held))
        });
    }

    fn forget_unless_measured_at(&mut self, width: f32) {
        if self.width != width {
            self.width = width;
            self.forget_all();
        }
    }

    /// Draws the block of `entries`, or keeps its place when it lies out of view.
    fn show(&mut self, ui: &mut egui::Ui, entries: Range<usize>, draw: impl FnOnce(&mut egui::Ui)) {
        let width = self.width;
        let held = self
            .drawn
            .get(&entries.start)
            .filter(|block| block.end == entries.end)
            .map(|block| egui::vec2(width, block.height));
        if let Some(size) = held {
            if !ui.is_rect_visible(egui::Rect::from_min_size(ui.cursor().min, size)) {
                ui.allocate_space(size);
                return;
            }
        }
        let block = ui.scope(|ui| {
            ui.set_max_width(width);
            draw(ui);
        });
        let height = block.response.rect.height();
        self.drawn.insert(
            entries.start,
            DrawnBlock {
                end: entries.end,
                height,
            },
        );
    }
}

/// What was clicked in the feed: the links its entries name.
pub(super) fn feed(ui: &mut egui::Ui, palette: &Palette, state: &mut ChatState) -> Vec<LinkAction> {
    let ChatState {
        feed,
        background,
        unfolded,
        details,
        heights,
        jump,
        ..
    } = state;
    let Some(feed) = feed.as_ref() else {
        return Vec::new();
    };
    let links = ChatLinks::new(&feed.cwd);
    let mut area = egui::ScrollArea::vertical()
        .id_salt("chat_feed")
        .stick_to_bottom(true)
        .auto_shrink([false, false]);
    if std::mem::take(jump) {
        area = area.vertical_scroll_offset(f32::MAX);
    }
    let mut shown = None;
    let clicked = links.clicked_in(ui, |ui| {
        shown = Some(area.show(ui, |ui| {
            column(ui, |ui| {
                entries(
                    ui,
                    palette,
                    (feed, background),
                    &links,
                    Kept {
                        folds: Folds { unfolded, details },
                        heights,
                    },
                )
            })
        }));
    });
    if let Some(output) = shown {
        let below = output.content_size.y - output.inner_rect.height() - output.state.offset.y;
        if below > JUMP_AFTER && jump_pill(ui, palette, output.inner_rect) {
            *jump = true;
        }
    }
    clicked
}

/// What the feed keeps between frames.
struct Kept<'a> {
    folds: Folds<'a>,
    heights: &'a mut BlockHeights,
}

/// What the user unfolded in the feed.
struct Folds<'a> {
    unfolded: &'a mut HashSet<usize>,
    details: &'a mut HashSet<usize>,
}

fn entries(
    ui: &mut egui::Ui,
    palette: &Palette,
    (feed, background): (&ChatFeed, &BackgroundWork),
    links: &ChatLinks<'_>,
    kept: Kept<'_>,
) {
    let Kept {
        folds: Folds { unfolded, details },
        heights,
    } = kept;
    ui.spacing_mut().item_spacing.y = ITEM_GAP;
    ui.add_space(PAD);
    let working = feed.working && feed.wait.is_none() && !feed.terminal_dialog;
    if feed.entries.is_empty() && !working {
        ui.vertical_centered(|ui| {
            ui.add_space(PAD * 4.0);
            ui.label(egui::RichText::new("No messages yet").color(palette.text_muted));
        });
        return;
    }
    heights.forget_unless_measured_at(ui.available_width());
    let shown = blocks(&feed.entries)
        .into_iter()
        .filter(|block| !in_sheet(feed, block));
    for (n, block) in shown.enumerate() {
        if n > 0 {
            ui.add_space(ENTRY_GAP);
        }
        heights.show(ui, block.entries(), |ui| match block {
            Block::Entry(index) => entry(ui, palette, links, &feed.entries[index]),
            Block::Tools { first, end } => tool_group(
                ui,
                palette,
                &feed.entries,
                first..end,
                Folds {
                    unfolded: &mut *unfolded,
                    details: &mut *details,
                },
            ),
        });
    }
    if md_images_arriving(ui.ctx()) {
        heights.forget_all();
    }
    if working {
        ui.add_space(ENTRY_GAP);
        working_row(
            ui,
            palette,
            if feed.compacting { COMPACTING } else { WORKING },
        );
    } else if let Some(waiting) = background.waiting_label() {
        ui.add_space(ENTRY_GAP);
        waiting_row(ui, palette, &waiting);
    }
    ui.add_space(PAD);
}

/// Under the last entry once the turn is over with background tasks alive.
fn waiting_row(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ROW, ROW), egui::Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), WAITING_DOT / 2.0, palette.accent);
        ui.label(
            egui::RichText::new(text)
                .size(ROW)
                .color(palette.text_muted),
        );
    });
}

/// Under the last entry while Claude works on the turn, not waiting on the user.
fn working_row(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ROW, ROW), egui::Sense::hover());
        Spinner::new()
            .size(ROW)
            .color(palette.accent_ai)
            .paint_at(ui, rect);
        ui.label(
            egui::RichText::new(text)
                .size(ROW)
                .color(palette.text_muted),
        );
    });
}

/// The questions or plan the sheet shows are not repeated above it.
fn in_sheet(feed: &ChatFeed, block: &Block) -> bool {
    let Block::Entry(index) = *block else {
        return false;
    };
    let Some((wait, _)) = &feed.wait else {
        return false;
    };
    let entry = &feed.entries[index];
    if entry.status() != Some(ToolStatus::Pending) {
        return false;
    }
    match wait.kind() {
        WaitKind::Questions => matches!(entry, Entry::Questions { .. }),
        WaitKind::Plan => matches!(entry, Entry::Plan { .. }),
        WaitKind::Permission => false,
    }
}

/// Consecutive tool rows of the feed grouped into one block.
fn blocks(entries: &[Entry]) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut index = 0;
    while index < entries.len() {
        if !is_row(&entries[index]) {
            blocks.push(Block::Entry(index));
            index += 1;
            continue;
        }
        let first = index;
        while index < entries.len() && is_row(&entries[index]) {
            index += 1;
        }
        blocks.push(Block::Tools { first, end: index });
    }
    blocks
}

/// A tool call, or a background task's end or event drawn like one.
fn is_row(entry: &Entry) -> bool {
    matches!(
        entry,
        Entry::Tool(_) | Entry::Background(_) | Entry::MonitorEvent(_)
    )
}

fn entry(ui: &mut egui::Ui, palette: &Palette, links: &ChatLinks<'_>, entry: &Entry) {
    match entry {
        Entry::User { text, images } => {
            ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                thumbnails(ui, palette, images);
            });
            user_bubble(ui, palette, links, text);
        }
        Entry::Shell(command) => shell_bubble(ui, palette, command),
        Entry::Assistant(text) => links.message(ui, palette, text),
        Entry::Questions { questions, status } => questions_card(ui, palette, questions, *status),
        Entry::Plan {
            markdown: plan,
            status,
        } => plan_card(ui, palette, links, plan, *status),
        Entry::Compacted => divider(ui, palette, "Conversation compacted"),
        Entry::EarlierInTerminal => divider(ui, palette, "Earlier messages are in the terminal"),
        Entry::Tool(_) | Entry::Background(_) | Entry::MonitorEvent(_) => {}
    }
}

fn user_bubble(ui: &mut egui::Ui, palette: &Palette, links: &ChatLinks<'_>, text: &str) {
    if text.is_empty() {
        return;
    }
    let width = bubble_width(ui, text).min(ui.available_width() * BUBBLE_SHARE);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
        bubble_frame(palette, MARKDOWN_BOTTOM).show(ui, |ui| {
            ui.set_width(width);
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                links.message(ui, palette, text);
            });
        });
    });
}

/// A shell-mode command, as the user's message: `! command` in the code face, its
/// lines kept.
fn shell_bubble(ui: &mut egui::Ui, palette: &Palette, command: &str) {
    let text = shown_line(command);
    let font = egui::FontId::monospace(CHAT_TEXT_SIZE);
    let natural = text
        .lines()
        .map(|line| {
            ui.ctx().fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(line.to_owned(), font.clone(), egui::Color32::PLACEHOLDER)
                    .size()
                    .x
            })
        })
        .fold(0.0, f32::max)
        .ceil();
    let width = natural.min(ui.available_width() * BUBBLE_SHARE);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
        bubble_frame(palette, LABEL_BOTTOM).show(ui, |ui| {
            ui.set_width(width);
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(text)
                            .font(font)
                            .color(palette.text_primary),
                    )
                    .wrap(),
                );
            });
        });
    });
}

/// The user's side of the feed: its corner towards them squared.
fn bubble_frame(palette: &Palette, bottom: i8) -> egui::Frame {
    egui::Frame::new()
        .fill(palette.bg_surface)
        .stroke(egui::Stroke::new(1.0_f32, palette.border_subtle))
        .corner_radius(egui::CornerRadius {
            nw: 14,
            ne: 14,
            sw: 14,
            se: 4,
        })
        .inner_margin(egui::Margin {
            left: 13,
            right: 13,
            top: 8,
            bottom,
        })
}

/// The width the message's longest line takes unwrapped, as the markdown sets it.
fn bubble_width(ui: &egui::Ui, text: &str) -> f32 {
    let font = egui::FontId::proportional(CHAT_TEXT_SIZE);
    text.lines()
        .map(|line| {
            let galley = ui.ctx().fonts_mut(|fonts| {
                fonts.layout_no_wrap(line.to_owned(), font.clone(), egui::Color32::PLACEHOLDER)
            });
            galley.size().x + line.chars().count() as f32 * MD_LETTER_SPACING
        })
        .fold(0.0, f32::max)
        .ceil()
        + BUBBLE_SLACK
}

/// The last rows of a run of calls, the earlier ones behind *N more actions ›*.
fn tool_group(
    ui: &mut egui::Ui,
    palette: &Palette,
    entries: &[Entry],
    range: Range<usize>,
    folds: Folds<'_>,
) {
    let Folds { unfolded, details } = folds;
    let hidden = if unfolded.contains(&range.start) {
        0
    } else {
        range.len().saturating_sub(SHOWN_TOOLS)
    };
    if hidden > 0 {
        let label = format!(
            "{hidden} more action{} ›",
            if hidden == 1 { "" } else { "s" }
        );
        let more = ui.add(
            egui::Label::new(
                egui::RichText::new(label)
                    .size(ROW)
                    .color(palette.text_muted),
            )
            .sense(egui::Sense::click()),
        );
        if more
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            unfolded.insert(range.start);
        }
    }
    let shown = range.start + hidden..range.end;
    for (index, entry) in shown.clone().zip(&entries[shown]) {
        match entry {
            Entry::Tool(call) => tool_row(ui, palette, call, index, details),
            Entry::Background(end) => task_end_row(ui, palette, end),
            Entry::MonitorEvent(event) => monitor_event_row(ui, palette, event),
            _ => {}
        }
    }
}

fn task_end_row(ui: &mut egui::Ui, palette: &Palette, end: &TaskEnd) {
    let (status, tag_color) = if end.completed() {
        (ToolStatus::Done, palette.text_muted)
    } else {
        (ToolStatus::Error, palette.git_deleted)
    };
    let (glyph, color) = mark(palette, status);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ROW, ROW + 4.0), egui::Sense::hover());
        paint_icon(ui.painter(), rect.center(), ROW, glyph, color);
        row_name(ui, palette, TASK_END);
        row_tag(ui, &end.status, tag_color);
        if let Some(subject) = &end.subject {
            subject_label(ui, palette, subject);
        }
    });
}

fn monitor_event_row(ui: &mut egui::Ui, palette: &Palette, event: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ROW, ROW + 4.0), egui::Sense::hover());
        paint_icon(
            ui.painter(),
            rect.center(),
            ROW,
            Icon::Eye,
            palette.text_muted,
        );
        row_name(ui, palette, MONITOR_EVENT);
        subject_label(ui, palette, &Subject::Prose(event.to_owned()));
    });
}

fn row_name(ui: &mut egui::Ui, palette: &Palette, name: &str) {
    let medium = crate::theme::medium_family(ui.ctx());
    ui.label(
        egui::RichText::new(name)
            .family(medium)
            .size(ROW)
            .color(palette.text_primary),
    );
}

fn row_tag(ui: &mut egui::Ui, tag: &str, color: egui::Color32) {
    ui.label(egui::RichText::new(tag).size(SMALL).italics().color(color));
}

/// Status mark, tool name, subject, and the tag of a call that never ran; a click
/// shows its detail line.
fn tool_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    call: &ToolCall,
    index: usize,
    details: &mut HashSet<usize>,
) {
    let running = call.runs_in_background();
    let subagent = call.subagent.as_ref();
    let count = subagent
        .filter(|subagent| subagent.calls > 0)
        .map(|subagent| format!("· {}", actions_label(subagent.calls)));
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ROW, ROW + 4.0), egui::Sense::hover());
        if running {
            Spinner::new()
                .size(ROW)
                .color(palette.accent)
                .paint_at(ui, rect);
        } else {
            let (glyph, color) = mark(palette, call.status);
            paint_icon(ui.painter(), rect.center(), ROW, glyph, color);
        }
        row_name(ui, palette, &shown_tool_name(&call.name));
        if let Some(tag) = call.status.tag() {
            row_tag(ui, tag, palette.text_muted);
        }
        if call.background.is_some() {
            let color = if running {
                palette.accent
            } else {
                palette.text_muted
            };
            row_tag(ui, BACKGROUND_TAG, color);
        }
        let count = count.map(|count| {
            egui::RichText::new(count)
                .size(SMALL)
                .color(palette.text_muted)
        });
        if let Some(subject) = &call.subject {
            let reserved = count.as_ref().map_or(0.0, |count| {
                egui::WidgetText::from(count.clone())
                    .into_galley(ui, None, f32::INFINITY, egui::TextStyle::Body)
                    .size()
                    .x
                    + ui.spacing().item_spacing.x
            });
            ui.scope(|ui| {
                ui.set_max_width((ui.available_width() - reserved).max(0.0));
                subject_label(ui, palette, subject);
            });
        }
        if let Some(count) = count {
            ui.label(count);
        }
    });
    if let Some(latest) = subagent.and_then(|subagent| subagent.latest.as_ref()) {
        ui.horizontal(|ui| {
            ui.add_space(ROW + 6.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(latest)
                        .monospace()
                        .size(SMALL)
                        .color(palette.text_muted),
                )
                .truncate(),
            );
        });
    }
    if let Some(image) = &call.image {
        thumbnails(ui, palette, std::slice::from_ref(image));
    }
    let Some(detail) = &call.detail else {
        return;
    };
    let toggle = ui
        .interact(
            row.response.rect,
            ui.id().with(("tool_row", index)),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if toggle.clicked() && !details.remove(&index) {
        details.insert(index);
    }
    if details.contains(&index) {
        egui::Frame::new()
            .fill(palette.bg_surface)
            .corner_radius(RADIUS_PILL)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    egui::RichText::new(detail)
                        .monospace()
                        .size(SMALL)
                        .color(palette.text_secondary),
                );
            });
    }
}

/// What a call works on; a file it names opens on a click.
fn subject_label(ui: &mut egui::Ui, palette: &Palette, subject: &Subject) {
    let (text, file) = match subject {
        Subject::Prose(text) | Subject::Code(text) => (text.as_str(), None),
        Subject::File { path, shown } => (shown.as_str(), Some(path)),
    };
    let color = if file.is_some() {
        palette.accent
    } else {
        palette.text_secondary
    };
    let rich = egui::RichText::new(text).size(ROW).color(color);
    let rich = if matches!(subject, Subject::Code(_)) {
        rich.monospace()
    } else {
        rich
    };
    let Some(path) = file else {
        ui.add(egui::Label::new(rich).truncate());
        return;
    };
    let label = ui
        .add(
            egui::Label::new(rich)
                .truncate()
                .sense(egui::Sense::click()),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if label.clicked() {
        ui.data_mut(|d| {
            d.get_temp_mut_or_default::<Vec<String>>(md_link_clicked_id())
                .push(file_link(path));
        });
    }
}

fn mark(palette: &Palette, status: ToolStatus) -> (Icon, egui::Color32) {
    match status {
        ToolStatus::Pending => (Icon::Circle, palette.text_muted),
        ToolStatus::Done => (Icon::Check, palette.git_added),
        ToolStatus::Error => (Icon::X, palette.git_deleted),
        ToolStatus::Declined | ToolStatus::Interrupted | ToolStatus::NotRun => {
            (Icon::Ban, palette.text_muted)
        }
    }
}

fn card(ui: &mut egui::Ui, palette: &Palette, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(palette.bg_surface)
        .stroke(egui::Stroke::new(1.0_f32, palette.border_subtle))
        .corner_radius(RADIUS_CARD)
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
}

fn chip(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    ui.label(
        egui::RichText::new(text.to_uppercase())
            .size(11.0)
            .strong()
            .color(palette.text_muted),
    );
}

fn footer(ui: &mut egui::Ui, palette: &Palette, status: ToolStatus, text: &str) {
    let color = match status {
        ToolStatus::Pending => palette.git_modified,
        ToolStatus::Done => palette.git_added,
        _ => palette.text_muted,
    };
    ui.add_space(6.0);
    ui.label(egui::RichText::new(text).size(SMALL).strong().color(color));
}

/// Each question with its options as pills, the chosen ones marked.
fn questions_card(
    ui: &mut egui::Ui,
    palette: &Palette,
    questions: &[Question],
    status: ToolStatus,
) {
    card(ui, palette, |ui| {
        for question in questions {
            chip(ui, palette, &question.header);
            chat_markdown(ui, palette, &question.text);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for option in &question.options {
                    pill(ui, palette, option, question.is_chosen(option));
                }
                if let Some(answer) = question.free_answer() {
                    pill(ui, palette, answer, true);
                }
            });
            ui.add_space(8.0);
        }
        footer(ui, palette, status, status.questions_footer());
    });
}

fn pill(ui: &mut egui::Ui, palette: &Palette, text: &str, chosen: bool) {
    let (fill, color) = if chosen {
        (palette.accent_subtle, palette.text_primary)
    } else {
        (egui::Color32::TRANSPARENT, palette.text_muted)
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0_f32, palette.border_subtle))
        .corner_radius(RADIUS_PILL)
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(ROW).color(color));
        });
}

fn plan_card(
    ui: &mut egui::Ui,
    palette: &Palette,
    links: &ChatLinks<'_>,
    plan: &str,
    status: ToolStatus,
) {
    card(ui, palette, |ui| {
        chip(ui, palette, "Plan");
        ui.add_space(4.0);
        links.message(ui, palette, plan);
        footer(ui, palette, status, status.plan_footer());
    });
}

fn divider(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    ui.vertical_centered(|ui| {
        ui.label(
            egui::RichText::new(text)
                .size(SMALL)
                .color(palette.text_muted),
        );
    });
}

/// A pill over the bottom of the feed; `true` when clicked.
fn jump_pill(ui: &mut egui::Ui, palette: &Palette, feed: egui::Rect) -> bool {
    let size = egui::vec2(132.0, 28.0);
    let rect =
        egui::Rect::from_center_size(egui::pos2(feed.center().x, feed.bottom() - size.y), size);
    let response = ui
        .interact(rect, ui.id().with("chat_jump"), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Jump to latest")
    });
    let fill = if response.hovered() {
        palette.bg_surface_hover
    } else {
        palette.bg_surface
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        14.0,
        fill,
        egui::Stroke::new(1.0_f32, palette.border_subtle),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "Jump to latest",
        egui::FontId::proportional(ROW),
        with_alpha(palette.text_primary, 230),
    );
    response.clicked()
}
