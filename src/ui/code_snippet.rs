//! A chat's code block (design-system.md §4, *Chat*): sunk under the feed, its fence
//! named over it, colored off the UI thread, copied in a click.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use lucide_icons::Icon;

use crate::lru::LruOrder;
use crate::syntax::{self, HighlightJob, HighlightedSpan};
use crate::theme::Palette;
use crate::ui::markdown::QuietBlocks;
use crate::ui::paint_icon;
use crate::ui::syntax_highlight::repaint_on_landing;

const RADIUS: f32 = 12.0;
const LINE_SPACING: f32 = 1.65;
const CAPTION: f32 = 12.5;
const COPY: f32 = 26.0;
const COPY_ICON: f32 = 14.0;
const COPIED_FOR: f64 = 1.2;
/// How long the frame that shows a block first waits for its colors.
const SETTLE: Duration = Duration::from_millis(4);
/// The blocks whose colors are kept.
const KEPT: usize = 64;

/// A block of code, with the info string its fence opens on.
pub(crate) struct Snippet<'a> {
    pub code: &'a str,
    pub fence: &'a str,
    pub size: f32,
}

pub(crate) fn sunk_code(
    ui: &mut egui::Ui,
    palette: &Palette,
    tones: QuietBlocks,
    snippet: &Snippet<'_>,
) {
    let block = egui::Frame::new()
        .fill(tones.sunk)
        .corner_radius(RADIUS)
        .inner_margin(egui::Margin {
            left: 16,
            right: 16,
            top: 12,
            bottom: 13,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let language = snippet.fence.trim();
            if !language.is_empty() {
                let caption = egui::RichText::new(language)
                    .size(CAPTION)
                    .color(tones.muted);
                ui.add(egui::Label::new(caption).truncate());
                ui.add_space(6.0);
            }
            ui.add(egui::Label::new(colored(ui, palette, snippet)).wrap());
        })
        .response;
    copy_button(ui, tones.muted, &block, snippet.code);
}

fn colored(ui: &egui::Ui, palette: &Palette, snippet: &Snippet<'_>) -> egui::text::LayoutJob {
    let format = |color| egui::TextFormat {
        line_height: Some((snippet.size * LINE_SPACING).round()),
        ..egui::TextFormat::simple(egui::FontId::monospace(snippet.size), color)
    };
    let plain = palette.text_secondary;
    let mut job = egui::text::LayoutJob::default();
    let mut append_lines = |line_of: &dyn Fn(usize) -> Option<Vec<HighlightedSpan>>| {
        for (index, line) in snippet.code.lines().enumerate() {
            if index > 0 {
                job.append("\n", 0.0, format(plain));
            }
            match line_of(index) {
                Some(spans) => {
                    for span in spans {
                        job.append(&span.text, 0.0, format(span.color));
                    }
                }
                None => job.append(line, 0.0, format(plain)),
            }
        }
    };
    if in_view(ui, snippet) {
        with_highlight(ui.ctx(), palette.syntax, snippet, append_lines);
    } else {
        append_lines(&|_| None);
    }
    job
}

/// A block laid out only to be measured keeps its plain colors: they take the same room.
fn in_view(ui: &egui::Ui, snippet: &Snippet<'_>) -> bool {
    let rows = snippet.code.lines().count().max(1) as f32;
    let size = egui::vec2(ui.available_width(), rows * snippet.size * LINE_SPACING);
    ui.is_rect_visible(egui::Rect::from_min_size(ui.cursor().min, size))
}

type LineColors<'a> = &'a dyn Fn(usize) -> Option<Vec<HighlightedSpan>>;

/// The blocks colored so far, by their text, language and theme.
struct Highlights {
    jobs: HashMap<u64, Option<HighlightJob>>,
    recent: LruOrder<u64>,
}

impl Default for Highlights {
    fn default() -> Self {
        Self {
            jobs: HashMap::new(),
            recent: LruOrder::new(KEPT),
        }
    }
}

fn with_highlight(
    ctx: &egui::Context,
    theme: &'static str,
    snippet: &Snippet<'_>,
    read: impl FnOnce(LineColors<'_>),
) {
    let highlights = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Arc<Mutex<Highlights>>>(highlights_id())
            .clone()
    });
    let mut highlights = highlights.lock().unwrap_or_else(PoisonError::into_inner);
    let mut hasher = DefaultHasher::new();
    (snippet.code, snippet.fence, theme).hash(&mut hasher);
    let key = hasher.finish();
    if let Some(dropped) = highlights.recent.touch(key) {
        highlights.jobs.remove(&dropped);
    }
    let job = highlights.jobs.entry(key).or_insert_with(|| {
        let path = syntax::fence_path(snippet.fence);
        let texts = vec![snippet.code.to_owned()];
        let mut job = HighlightJob::spawn(&path, theme, texts, repaint_on_landing(ctx))?;
        job.settle(SETTLE);
        Some(job)
    });
    if let Some(job) = job {
        job.poll();
    }
    read(&|index| Some(job.as_ref()?.line(index)?.to_vec()));
}

fn highlights_id() -> egui::Id {
    egui::Id::new("chat_code_highlights")
}

/// At the block's top right while it is hovered; a check once clicked.
fn copy_button(ui: &mut egui::Ui, color: egui::Color32, block: &egui::Response, code: &str) {
    let corner = egui::pos2(block.rect.right() - COPY - 6.0, block.rect.top() + 6.0);
    let rect = egui::Rect::from_min_size(corner, egui::Vec2::splat(COPY));
    let response = ui
        .interact(rect, block.id.with("copy"), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Copy code"));
    let now = ui.input(|i| i.time);
    if response.clicked() {
        ui.ctx().copy_text(code.to_owned());
        ui.data_mut(|d| d.insert_temp(copied_id(), (code.to_owned(), now)));
    }
    if !ui.rect_contains_pointer(block.rect) {
        return;
    }
    let copied = ui
        .data(|d| d.get_temp::<(String, f64)>(copied_id()))
        .is_some_and(|(text, at)| text == code && now - at < COPIED_FOR);
    if copied {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(COPIED_FOR));
    }
    let icon = if copied { Icon::Check } else { Icon::Copy };
    paint_icon(ui.painter(), rect.center(), COPY_ICON, icon, color);
}

fn copied_id() -> egui::Id {
    egui::Id::new("chat_code_copied")
}
