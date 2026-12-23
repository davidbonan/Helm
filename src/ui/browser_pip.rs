//! The browser floating over the window (specs/browser.md §11): the shown tab's
//! page on a rimmed panel, a bar above it.

use lucide_icons::Icon;

use crate::browser::pip::{Grip, PipFrame, Side};
use crate::browser::PageState;
use crate::ui::browser_address::paint_host;
use crate::ui::browser_colors::BarColors;
use crate::ui::browser_panel::{
    child_at, page_content, page_fill, pressed_in, reload_button, shows_live_page, toolbar_button,
    BrowserChrome, BrowserIntent, BrowserPanelOutput, BrowserTabState, PageArea, PageCorners,
    ToolButton,
};

const PIP_BAR_HEIGHT: f32 = 26.0;
const RIM: f32 = 4.0;
const RADIUS: u8 = 10;
/// How far past the rim its resize grips reach, sideways and below.
const GRIP_OUTSET: f32 = 4.0;
const CORNER_GRIP: f32 = 14.0;
/// Keeps the Dock button clear of the top-right corner grip.
const BAR_PAD_X: f32 = 14.0;
const BAR_BUTTONS_WIDTH: f32 = 2.0 * PIP_BAR_HEIGHT;

/// Where the panel floats, and where it may go: the window under the title
/// bar, less the bar's room.
#[derive(Clone, Copy)]
pub(crate) struct PipPlacement {
    pub frame: PipFrame,
    pub bounds: PipFrame,
}

impl PipPlacement {
    /// `frame`, else a first panel in the corner of `terminals`; within the
    /// window under the title bar, room kept above for the bar.
    pub(crate) fn in_window(
        ctx: &egui::Context,
        frame: Option<PipFrame>,
        terminals: egui::Rect,
    ) -> Self {
        let window = ctx.content_rect();
        let top = window.top() + f32::from(super::TITLEBAR_HEIGHT) + PIP_BAR_HEIGHT;
        let bounds = frame_of(egui::Rect::from_x_y_ranges(
            window.x_range(),
            top..=window.bottom(),
        ));
        let corner = if terminals.is_positive() {
            frame_of(terminals)
        } else {
            bounds
        };
        Self {
            frame: frame.unwrap_or_else(|| PipFrame::in_corner_of(corner)),
            bounds,
        }
    }
}

fn frame_of(rect: egui::Rect) -> PipFrame {
    PipFrame {
        x: rect.left(),
        y: rect.top(),
        width: rect.width(),
        height: rect.height(),
    }
}

/// What the floating panel draws: the shown tab, where it floats.
pub(crate) struct BrowserPipView<'a> {
    pub page: &'a PageState,
    pub tab: &'a mut BrowserTabState,
    pub placement: PipPlacement,
}

pub(crate) struct BrowserPipOutput {
    pub panel: BrowserPanelOutput,
    /// Where the panel now floats, moved or resized.
    pub frame: PipFrame,
}

pub(crate) fn browser_pip(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: BrowserPipView<'_>,
) -> BrowserPipOutput {
    let BrowserPipView {
        page,
        tab,
        placement: PipPlacement { frame, bounds },
    } = view;
    let ctx = ui.ctx().clone();
    let id = egui::Id::new("browser_pip");
    let mut frame = frame.fitted(bounds);
    let panel = panel_rect(frame);
    let shows_page = shows_live_page(page, tab);
    let colors = BarColors::frame(&chrome.hue);
    let bar = egui::Rect::from_min_max(
        panel.min - egui::vec2(0.0, PIP_BAR_HEIGHT),
        egui::pos2(panel.right(), panel.top()),
    );
    let card = panel.union(bar);
    let mut intents = Vec::new();
    let mut page_rect = None;
    let mut page_blocked = false;
    let mut field_focused = false;
    let mut moved = egui::Vec2::ZERO;
    let mut grabbed = None;
    egui::Area::new(id)
        .order(egui::Order::Middle)
        .fixed_pos(card.min - egui::Vec2::splat(GRIP_OUTSET))
        .constrain(false)
        .show(&ctx, |ui| {
            ui.set_min_size(card.expand(GRIP_OUTSET).size());
            paint_shadow(ui, card);
            let radius = egui::CornerRadius {
                nw: 0,
                ne: 0,
                sw: RADIUS,
                se: RADIUS,
            };
            ui.painter().rect_filled(panel, radius, colors.fill);
            let area = PageArea {
                split: None,
                fill: page_fill(page, tab, chrome.palette),
                page,
                tab: &mut *tab,
                with_shelf: false,
            };
            let content = page_content(&mut child_at(ui, panel.shrink(RIM)), chrome, area);
            intents.extend(content.intents);
            page_rect = content.page_rect;
            page_blocked = content.blocked;
            field_focused = content.field_focused;
            let pip_bar = PipBar {
                rect: bar,
                drag_id: id.with("bar_drag"),
                page,
                shows_page,
            };
            let output = bar_row(ui, &colors, &pip_bar);
            intents.extend(output.intent);
            moved = output.moved;
            grabbed = resize_grips(ui, id, card);
        });
    if let Some((grip, delta)) = grabbed {
        frame = frame.resized(grip, delta, bounds);
    }
    frame = frame.moved(moved.x, moved.y).fitted(bounds);
    let clicked = pressed_in(ui, card.expand(GRIP_OUTSET));
    BrowserPipOutput {
        panel: BrowserPanelOutput {
            partner: None,
            intents,
            page_rect,
            page_corners: PageCorners::default(),
            page_overlaid: false,
            page_blocked,
            clicked,
            field_focused,
        },
        frame,
    }
}

pub(crate) fn panel_rect(frame: PipFrame) -> egui::Rect {
    egui::Rect::from_min_size(
        egui::pos2(frame.x, frame.y),
        egui::vec2(frame.width, frame.height),
    )
}

/// Under the panel and the bar: one card.
fn paint_shadow(ui: &egui::Ui, card: egui::Rect) {
    let shadow = egui::Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: crate::ui::with_alpha(egui::Color32::BLACK, 70),
    };
    ui.painter()
        .add(shadow.as_shape(card, egui::CornerRadius::same(RADIUS)));
}

struct PipBar<'a> {
    rect: egui::Rect,
    drag_id: egui::Id,
    page: &'a PageState,
    shows_page: bool,
}

struct BarOutput {
    intent: Option<BrowserIntent>,
    /// How far the bar was dragged this frame.
    moved: egui::Vec2,
}

/// The bar above the panel: the page's host, reload, Dock.
fn bar_row(ui: &mut egui::Ui, colors: &BarColors, bar: &PipBar<'_>) -> BarOutput {
    let rect = bar.rect;
    let drag = ui
        .interact(rect, bar.drag_id, egui::Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::Grab);
    let radius = egui::CornerRadius {
        nw: RADIUS,
        ne: RADIUS,
        sw: 0,
        se: 0,
    };
    ui.painter().rect_filled(rect, radius, colors.fill);
    let buttons_right = rect.right() - BAR_PAD_X;
    let buttons = rect
        .with_max_x(buttons_right)
        .with_min_x(buttons_right - BAR_BUTTONS_WIDTH);
    if bar.shows_page {
        paint_host(ui, colors, rect.with_max_x(buttons.left()), bar.page);
    }
    let mut buttons_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(buttons)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    buttons_ui.spacing_mut().item_spacing.x = 0.0;
    let mut dock = ToolButton::new(Icon::PanelRightOpen, "Dock", true);
    dock.size = PIP_BAR_HEIGHT;
    let reload = (bar.page.loading, PIP_BAR_HEIGHT);
    let mut intent = toolbar_button(&mut buttons_ui, colors, &dock)
        .clicked()
        .then_some(BrowserIntent::Dock);
    if bar.shows_page {
        if let Some(navigation) = reload_button(&mut buttons_ui, colors, reload) {
            intent = Some(BrowserIntent::Navigate(navigation));
        }
    }
    if drag.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    BarOutput {
        intent,
        moved: drag.drag_delta(),
    }
}

/// Each grip, its name, its cursor.
const GRIPS: [(&str, Grip, egui::CursorIcon); 8] = [
    (
        "left",
        grip(Some(Side::Start), None),
        egui::CursorIcon::ResizeHorizontal,
    ),
    (
        "right",
        grip(Some(Side::End), None),
        egui::CursorIcon::ResizeHorizontal,
    ),
    (
        "top",
        grip(None, Some(Side::Start)),
        egui::CursorIcon::ResizeVertical,
    ),
    (
        "bottom",
        grip(None, Some(Side::End)),
        egui::CursorIcon::ResizeVertical,
    ),
    (
        "top_left",
        grip(Some(Side::Start), Some(Side::Start)),
        egui::CursorIcon::ResizeNorthWest,
    ),
    (
        "top_right",
        grip(Some(Side::End), Some(Side::Start)),
        egui::CursorIcon::ResizeNorthEast,
    ),
    (
        "bottom_left",
        grip(Some(Side::Start), Some(Side::End)),
        egui::CursorIcon::ResizeSouthWest,
    ),
    (
        "bottom_right",
        grip(Some(Side::End), Some(Side::End)),
        egui::CursorIcon::ResizeSouthEast,
    ),
];

const fn grip(horizontal: Option<Side>, vertical: Option<Side>) -> Grip {
    Grip {
        horizontal,
        vertical,
    }
}

fn grip_id(id: egui::Id, name: &str) -> egui::Id {
    id.with("grip").with(name)
}

/// Where a grip catches the pointer on the card (bar and panel): across its
/// edge, reaching past it. Corners reach further along both edges they join.
fn grip_rect(card: egui::Rect, grip: Grip) -> egui::Rect {
    let depth = if grip.horizontal.is_some() && grip.vertical.is_some() {
        CORNER_GRIP
    } else {
        RIM
    };
    let x = match grip.horizontal {
        Some(Side::Start) => (card.left() - GRIP_OUTSET)..=(card.left() + depth),
        Some(Side::End) => (card.right() - depth)..=(card.right() + GRIP_OUTSET),
        None => (card.left() + CORNER_GRIP)..=(card.right() - CORNER_GRIP),
    };
    let y = match grip.vertical {
        Some(Side::Start) => (card.top() - GRIP_OUTSET)..=(card.top() + depth),
        Some(Side::End) => (card.bottom() - depth)..=(card.bottom() + GRIP_OUTSET),
        None => (card.top() + CORNER_GRIP)..=(card.bottom() - CORNER_GRIP),
    };
    egui::Rect::from_x_y_ranges(x, y)
}

/// The grip dragged this frame, and by how much.
fn resize_grips(ui: &egui::Ui, id: egui::Id, card: egui::Rect) -> Option<(Grip, (f32, f32))> {
    let mut grabbed = None;
    for (name, grip, cursor) in GRIPS {
        let response = ui
            .interact(
                grip_rect(card, grip),
                grip_id(id, name),
                egui::Sense::drag(),
            )
            .on_hover_cursor(cursor);
        if response.dragged() {
            let delta = response.drag_delta();
            grabbed = Some((grip, (delta.x, delta.y)));
        }
    }
    grabbed
}
