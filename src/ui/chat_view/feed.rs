//! The conversation's entries, newest at the bottom (conversation.md §9, §14): the
//! user's bubbles, Claude's markdown, its actions, questions, plans and dividers.

use std::collections::HashMap;
use std::ops::Range;

use super::activity::{activity_line, Sign};
use super::empty::empty_chat;
use super::links::ChatLinks;
use super::surface::{Pill, PillLook, INSET};
use super::tool_rows::{tool_group, Folds};
use super::user_message::{shell_message, user_message};
use super::{column, ChatFeed, ChatState};
use crate::conversation::background::BackgroundWork;
use crate::conversation::entry::{Entry, Question, ToolStatus};
use crate::conversation::wait::WaitKind;
use crate::terminal::links::LinkAction;
use crate::theme::{medium_family, Palette};
use crate::ui::markdown::{
    chat_markdown, md_images_arriving, ChatText, MdStyle, READING_TEXT_SIZE,
};
use crate::ui::tones::Tones;

/// Between the blocks of a turn.
const BLOCK_GAP: f32 = 16.0;
/// Over the message that opens a turn.
const TURN_GAP: f32 = 40.0;
/// Between the pieces of a block: a run's rows.
const ITEM_GAP: f32 = 1.0;
const FEED_PAD: f32 = 24.0;
/// *Jump to latest* shows once the feed is scrolled this far above the bottom.
const JUMP_AFTER: f32 = 160.0;
const SMALL: f32 = 12.5;
const LINE: f32 = 13.5;
const COMPACTING: &str = "Compacting conversation";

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
/// What was clicked in the feed this frame.
#[derive(Default)]
pub(super) struct FeedClicks {
    pub link: Option<LinkAction>,
    /// An option of a question the agent asked: the next message.
    pub choice: Option<String>,
}

pub(super) fn feed(ui: &mut egui::Ui, palette: &Palette, state: &mut ChatState) -> FeedClicks {
    let ChatState {
        feed,
        place,
        background,
        unfolded,
        details,
        heights,
        jump,
        ..
    } = state;
    let Some(feed) = feed.as_ref() else {
        return FeedClicks::default();
    };
    if feed.entries.is_empty() && !works_visibly(feed) {
        empty_chat(ui, palette, (feed.agent, place));
        return FeedClicks::default();
    }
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
            text_column(ui, |ui| {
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
    FeedClicks {
        link: clicked.into_iter().last(),
        choice: ui.data_mut(|d| d.remove_temp(choice_id())),
    }
}

fn choice_id() -> egui::Id {
    egui::Id::new("chat_choice")
}

/// The surface's column, its text lined up with the surface's own.
fn text_column(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) {
    column(ui, |ui| {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(INSET as i8, 0))
            .show(ui, body);
    });
}

/// What the feed keeps between frames.
struct Kept<'a> {
    folds: Folds<'a>,
    heights: &'a mut BlockHeights,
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
    ui.add_space(FEED_PAD);
    heights.forget_unless_measured_at(ui.available_width());
    let shown = blocks(&feed.entries)
        .into_iter()
        .filter(|block| !in_sheet(feed, block));
    for (n, block) in shown.enumerate() {
        if n > 0 {
            ui.add_space(gap_over(&feed.entries[block.entries().start]));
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
    let waiting = background.waiting_label();
    let at_work = Sign::Agent(feed.agent);
    let activity = match (works_visibly(feed), feed.compacting) {
        (true, true) => Some((COMPACTING.to_owned(), at_work)),
        (true, false) => Some((format!("{} is working", feed.agent.name()), at_work)),
        (false, _) => waiting.map(|waiting| (waiting, Sign::StillDot)),
    };
    if let Some((text, sign)) = activity {
        ui.add_space(BLOCK_GAP);
        activity_line(ui, palette, &text, sign);
    }
    ui.add_space(FEED_PAD);
}

/// The agent works on the turn and waits on nothing.
fn works_visibly(feed: &ChatFeed) -> bool {
    feed.working && feed.wait.is_none() && !feed.terminal_dialog
}

/// The space over a block: a turn opens on what the user said.
fn gap_over(entry: &Entry) -> f32 {
    match entry {
        Entry::User { .. } | Entry::Shell(_) => TURN_GAP,
        _ => BLOCK_GAP,
    }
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
        Entry::User { text, images } => user_message(ui, palette, links, (text, images)),
        Entry::Shell(command) => shell_message(ui, palette, command),
        Entry::Assistant(text) => links.message(ui, palette, text),
        Entry::Questions { questions, status } => {
            for question in questions {
                answered_question(ui, palette, links, (question, *status));
            }
        }
        Entry::Plan {
            markdown: plan,
            status,
        } => {
            plan_head(ui, palette, *status);
            links.message(ui, palette, plan);
        }
        Entry::Compacted => divider(ui, palette, "Conversation compacted"),
        Entry::EarlierInTerminal => divider(ui, palette, "Earlier messages are in the terminal"),
        Entry::CommandFailed(said) => divider(ui, palette, said),
        Entry::Choices(options) => choices(ui, palette, options),
        Entry::Tool(_) | Entry::Background(_) | Entry::MonitorEvent(_) => {}
    }
}

/// Each option as a pill: the one clicked is the next message.
fn choices(ui: &mut egui::Ui, palette: &Palette, options: &[String]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for option in options {
            if Pill::new(option, PillLook::Neutral).show(ui, palette) {
                ui.data_mut(|d| d.insert_temp(choice_id(), option.clone()));
            }
        }
    });
}

/// The question muted, over its answer; its options while it has none.
fn answered_question(
    ui: &mut egui::Ui,
    palette: &Palette,
    links: &ChatLinks<'_>,
    (question, status): (&Question, ToolStatus),
) {
    let tones = Tones::of(palette);
    let style = MdStyle {
        text_size: LINE,
        text: tones.muted,
        ..tones.prose(palette)
    };
    let text = ChatText {
        text: &question.text,
        linkify: None,
        link_menu: &|link, url| links.context_menu(link, url),
        resolve_image: &str::to_owned,
        style: &style,
    };
    chat_markdown(ui, palette, text);
    ui.add_space(2.0);
    let answer = question
        .answer
        .as_deref()
        .filter(|answer| !answer.is_empty());
    if let Some(answer) = answer {
        ui.label(
            egui::RichText::new(answer)
                .size(READING_TEXT_SIZE)
                .color(palette.text_primary),
        );
    } else {
        let outcome = egui::RichText::new(status.questions_footer())
            .size(LINE)
            .color(outcome_color(palette, status));
        if status == ToolStatus::Pending {
            let options = question.options.join(", ");
            ui.label(egui::RichText::new(options).size(LINE).color(tones.body));
        }
        ui.label(outcome);
    }
    ui.add_space(6.0);
}

/// *Plan*, and what became of it.
fn plan_head(ui: &mut egui::Ui, palette: &Palette, status: ToolStatus) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(
            egui::RichText::new("Plan")
                .family(medium_family(ui.ctx()))
                .size(READING_TEXT_SIZE)
                .color(palette.text_primary),
        );
        ui.label(
            egui::RichText::new(status.plan_footer())
                .size(LINE)
                .color(outcome_color(palette, status)),
        );
    });
    ui.add_space(8.0);
}

fn outcome_color(palette: &Palette, status: ToolStatus) -> egui::Color32 {
    match status {
        ToolStatus::Pending => palette.git_modified,
        _ => Tones::of(palette).muted,
    }
}

/// `text` between two hairlines.
fn divider(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    let tones = Tones::of(palette);
    ui.vertical_centered(|ui| {
        let column = ui.max_rect().x_range();
        let label = ui.label(egui::RichText::new(text).size(SMALL).color(tones.muted));
        let stroke = egui::Stroke::new(1.0_f32, tones.hairline);
        let (text, y) = (label.rect.x_range().expand(14.0), label.rect.center().y);
        ui.painter().hline(column.min..=text.min, y, stroke);
        ui.painter().hline(text.max..=column.max, y, stroke);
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
    let tones = Tones::of(palette);
    let ink = if response.hovered() {
        palette.text_primary
    } else {
        tones.body
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        14.0,
        tones.lift,
        egui::Stroke::new(1.0_f32, tones.hairline),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "Jump to latest",
        egui::FontId::proportional(SMALL),
        ink,
    );
    response.clicked()
}
