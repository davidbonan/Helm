//! The browser's tab row (browser.md §4 *Tabs*): Home, the tabs, New tab;
//! the shown one opens into the card under the row.

use lucide_icons::Icon;

use crate::browser::url;
use crate::tab_drop::TabDrop;
use crate::ui::browser_badge::{paint_badge, Badge, Line};
use crate::ui::browser_colors::{paint_corner, BarColors};
use crate::ui::browser_panel::{
    toolbar_button, BrowserChrome, BrowserIntent, TabStrip, TabSummary, ToolButton, BUTTON_SIZE,
    CLOSE_TAB_LABEL, SPLIT_WITH_CURRENT_LABEL, UNSPLIT_LABEL,
};
use crate::ui::spinner::Spinner;
use crate::ui::tab_bar::shared_cap;
use crate::ui::with_alpha;

pub(super) const TAB_ROW_HEIGHT: f32 = 42.0;
const TAB_GAP: f32 = 3.0;
const TAB_TOP: f32 = 3.0;
/// An unshown tab stops this far above the page's card.
const TAB_FOOT: f32 = 3.0;
const TAB_RADIUS: u8 = 10;
const SHOWN_RADIUS: u8 = 11;
/// The shown tab's foot opening into the card, on both sides.
const FLARE: f32 = 10.0;
const TAB_MAX_WIDTH: f32 = 170.0;
/// Under this shared width, the unshown tabs keep their badge alone.
const TAB_TITLED_MIN_WIDTH: f32 = 80.0;
const TAB_BADGE_WIDTH: f32 = 34.0;
const TAB_PAD: f32 = 9.0;
/// Holds the `×` a hover shows, the title whole beside it.
const TAB_PAD_RIGHT: f32 = 28.0;
const BADGE_SIZE: f32 = 20.0;
const BADGE_GAP: f32 = 7.0;
const TITLE_SIZE: f32 = 13.0;
const CLOSE_SIZE: f32 = 20.0;
const HOME_WIDTH: f32 = 42.0;
const HOME_ICON_SIZE: f32 = 16.0;
pub const HOME_LABEL: &str = "Home";
pub(super) const NEW_TAB_LABEL: &str = "New tab";

/// What the tab row draws with.
pub(super) struct TabRow<'a> {
    pub(super) strip: &'a TabStrip,
    pub(super) chrome: &'a BrowserChrome<'a>,
    pub(super) frame: &'a BarColors,
    /// The card the shown tab opens into.
    pub(super) card: &'a BarColors,
    /// The start page stands for no tab, or covers the shown one's page: Home opens
    /// into the card.
    pub(super) on_home: bool,
}

impl TabRow<'_> {
    fn colors_of(&self, tab: &Tab<'_>) -> &BarColors {
        if tab.shown {
            self.card
        } else {
            self.frame
        }
    }
}

/// Drag payload of a tab being moved: its index in the row.
pub(super) struct DraggedTab(pub(super) usize);

pub(super) fn tab_row(
    ui: &mut egui::Ui,
    row: &TabRow<'_>,
    area: egui::Rect,
) -> Option<BrowserIntent> {
    let mut row_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("tab_row")
            .max_rect(area)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    row_ui.spacing_mut().item_spacing = egui::vec2(TAB_GAP, 0.0);
    let toggled = home_tab(&mut row_ui, row).clicked();
    let room = row_ui.available_width() - BUTTON_SIZE - TAB_GAP;
    let picked = if row.strip.is_blank() {
        row_ui.add_space(FLARE);
        None
    } else {
        scrolled_tabs(&mut row_ui, row, room)
    };
    let new_tab = ToolButton::new(Icon::Plus, NEW_TAB_LABEL, true);
    let added = toolbar_button(&mut row_ui, row.frame, &new_tab).clicked();
    if toggled {
        return Some(BrowserIntent::ToggleStartPage);
    }
    picked.or_else(|| added.then_some(BrowserIntent::NewTab))
}

/// Home, ahead of the tabs: shown, the card's own left edge while it is shown.
fn home_tab(ui: &mut egui::Ui, row: &TabRow<'_>) -> egui::Response {
    let size = egui::vec2(HOME_WIDTH, TAB_ROW_HEIGHT);
    let (slot, response, hovered) = crate::ui::clickable(ui, size, true);
    if row.on_home {
        paint_folder_tab(ui, slot, row.card.fill, &[Foot::Right]);
    } else if hovered {
        let radius = egui::CornerRadius::same(TAB_RADIUS);
        ui.painter()
            .rect_filled(chip_rect(slot), radius, row.frame.hover);
    }
    let center = chip_rect(slot).center();
    crate::ui::paint_icon(
        ui.painter(),
        center,
        HOME_ICON_SIZE,
        Icon::Home,
        row.frame.ink,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, row.on_home, HOME_LABEL)
    });
    response.on_hover_text(HOME_LABEL)
}

/// The tabs in `room`, scrolled sideways once they no longer fit, the shown one
/// kept in view.
fn scrolled_tabs(ui: &mut egui::Ui, row: &TabRow<'_>, room: f32) -> Option<BrowserIntent> {
    let strip = row.strip;
    let pair = TabPair::of(strip);
    let shows = |index: usize| index == strip.active || pair.shows(index);
    let widths = tab_widths(ui, strip, &shows, room);
    let total = widths.iter().sum::<f32>() + TAB_GAP * (widths.len() as f32 - 1.0);
    let shown_id = ui.id().with("shown_tab");
    let newly_shown = ui.data_mut(|data| {
        let last = data.get_temp::<usize>(shown_id);
        data.insert_temp(shown_id, strip.active);
        last != Some(strip.active)
    });
    ui.spacing_mut().scroll.fade.strength = 0.0;
    egui::ScrollArea::horizontal()
        .id_salt("tabs")
        .max_width(room)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            if total <= room {
                let flares = ui.clip_rect().expand2(egui::vec2(FLARE, 0.0));
                ui.set_clip_rect(flares);
            }
            let (tabs, _) =
                ui.allocate_exact_size(egui::vec2(total, TAB_ROW_HEIGHT), egui::Sense::hover());
            let rects = tab_rects(tabs.min, &widths);
            paint_tab_pair(ui, row, &pair, &rects);
            let mut intent = None;
            for (index, summary) in strip.tabs.iter().enumerate() {
                let slot = rects[index];
                if index == strip.active && newly_shown {
                    ui.scroll_to_rect(slot, None);
                }
                let tab = Tab {
                    index,
                    summary,
                    slot,
                    shown: shows(index) && !row.on_home,
                    active: index == strip.active,
                    paired: pair.holds(index),
                    folded_in: pair.adjacent && shows(index) && pair.holds(index),
                };
                intent = intent.or_else(|| tab_chip(ui, row, &tab));
            }
            intent
        })
        .inner
}

/// Each tab as wide as its title; short of room, the unshown ones share what the
/// shown leave, down to their badge alone.
fn tab_widths(
    ui: &egui::Ui,
    strip: &TabStrip,
    shows: &dyn Fn(usize) -> bool,
    room: f32,
) -> Vec<f32> {
    let natural: Vec<f32> = strip
        .tabs
        .iter()
        .map(|summary| {
            let title = title_line(ui, summary.label(), egui::Color32::WHITE).galley(ui.painter());
            (TAB_PAD + BADGE_SIZE + BADGE_GAP + title.size().x + TAB_PAD_RIGHT)
                .ceil()
                .min(TAB_MAX_WIDTH)
        })
        .collect();
    let (shown, others): (Vec<_>, Vec<_>) =
        (natural.iter().copied().enumerate()).partition(|(index, _)| shows(*index));
    let taken: f32 = shown.iter().map(|(_, width)| width).sum();
    let gaps = TAB_GAP * (natural.len() as f32 - 1.0);
    let others = others.into_iter().map(|(_, width)| width).collect();
    let cap = shared_cap(others, room - taken - gaps);
    let squeezed = |width: f32| {
        if cap >= TAB_TITLED_MIN_WIDTH {
            width.min(cap.floor())
        } else {
            TAB_BADGE_WIDTH
        }
    };
    natural
        .into_iter()
        .enumerate()
        .map(
            |(index, width)| {
                if shows(index) {
                    width
                } else {
                    squeezed(width)
                }
            },
        )
        .collect()
}

fn title_line<'a>(ui: &egui::Ui, text: &'a str, color: egui::Color32) -> Line<'a> {
    Line {
        text,
        font: egui::FontId::new(TITLE_SIZE, crate::theme::medium_family(ui.ctx())),
        color,
        width: f32::INFINITY,
    }
}

struct Tab<'a> {
    index: usize,
    summary: &'a TabSummary,
    /// The row's full height.
    slot: egui::Rect,
    /// Its page shows: the shown tab, or its split partner.
    shown: bool,
    /// The toolbar's: the shown tab.
    active: bool,
    /// One of the split's two.
    paired: bool,
    /// Drawn inside the pair's one folder tab.
    folded_in: bool,
}

/// The split's two tabs in the row (browser.md §16).
struct TabPair {
    tabs: Option<(usize, usize)>,
    /// The shown tab is one of them: both show.
    shown: bool,
    /// Next to each other in the row.
    adjacent: bool,
}

impl TabPair {
    fn of(strip: &TabStrip) -> Self {
        let tabs = strip
            .pair
            .map(|(first, second)| (first.min(second), first.max(second)));
        Self {
            tabs,
            shown: tabs
                .is_some_and(|(first, second)| strip.active == first || strip.active == second),
            adjacent: tabs.is_some_and(|(first, second)| second == first + 1),
        }
    }

    fn holds(&self, index: usize) -> bool {
        self.tabs
            .is_some_and(|(first, second)| index == first || index == second)
    }

    fn shows(&self, index: usize) -> bool {
        self.shown && self.holds(index)
    }
}

/// Each tab's slot, laid left to right from `origin`.
fn tab_rects(origin: egui::Pos2, widths: &[f32]) -> Vec<egui::Rect> {
    let mut left = origin.x;
    widths
        .iter()
        .map(|&width| {
            let slot = egui::Rect::from_min_size(
                egui::pos2(left, origin.y),
                egui::vec2(width, TAB_ROW_HEIGHT),
            );
            left = slot.right() + TAB_GAP;
            slot
        })
        .collect()
}

/// The part of a tab's slot its hover lights, clear of the card.
fn chip_rect(slot: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(
        slot.min + egui::vec2(0.0, TAB_TOP),
        slot.max - egui::vec2(0.0, TAB_FOOT),
    )
}

/// Shown and side by side, the pair makes one folder tab of two compartments, a
/// hairline between them; unshown, a faint capsule groups them.
fn paint_tab_pair(ui: &egui::Ui, row: &TabRow<'_>, pair: &TabPair, rects: &[egui::Rect]) {
    let Some((first, second)) = pair.tabs.filter(|_| pair.adjacent) else {
        return;
    };
    let (Some(first), Some(second)) = (rects.get(first), rects.get(second)) else {
        return;
    };
    let union = first.union(*second);
    if !pair.shown || row.on_home {
        ui.painter().rect_filled(
            chip_rect(union),
            egui::CornerRadius::same(TAB_RADIUS),
            with_alpha(row.frame.ink, 20),
        );
        return;
    }
    paint_folder_tab(ui, union, row.card.fill, &Foot::BOTH);
    let middle = chip_rect(union).center().y;
    ui.painter().vline(
        first.right() + TAB_GAP / 2.0,
        (middle - 7.0)..=(middle + 7.0),
        egui::Stroke::new(1.0_f32, row.card.disabled),
    );
}

/// One tab of the row: a click shows its page, a drag moves it; its `×` (on hover)
/// or a middle click closes it.
fn tab_chip(ui: &mut egui::Ui, row: &TabRow<'_>, tab: &Tab<'_>) -> Option<BrowserIntent> {
    let chip = chip_rect(tab.slot);
    let label = tab.summary.label();
    let titled = chip.width() > TAB_BADGE_WIDTH;
    let response = ui
        .interact(
            tab.slot,
            ui.id().with(("tab", tab.index)),
            egui::Sense::click_and_drag(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label);
    response.dnd_set_drag_payload(DraggedTab(tab.index));
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    let hovered = ui.rect_contains_pointer(tab.slot);
    let colors = row.colors_of(tab);
    paint_chip(ui, row, tab, hovered);
    response.widget_info(|| {
        let selected = tab.active && !row.on_home;
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, label)
    });
    let menu = tab_menu(&response, tab, row.strip);
    let badge_x = if titled {
        chip.left() + TAB_PAD + BADGE_SIZE / 2.0
    } else {
        chip.center().x
    };
    paint_tab_badge(ui, row, tab, egui::pos2(badge_x, chip.center().y));
    if let Some(drop) = tab_drop(ui, row, tab, &response) {
        return Some(BrowserIntent::MoveTab(drop));
    }
    if titled {
        let crossed = hovered || tab.active;
        let cross_room = if hovered { CLOSE_SIZE } else { 0.0 };
        let text_left = badge_x + BADGE_SIZE / 2.0 + BADGE_GAP;
        let title = Line {
            width: chip.right() - TAB_PAD + 2.0 - cross_room - text_left,
            ..title_line(ui, label, colors.ink)
        };
        title.paint(ui.painter(), egui::pos2(text_left, chip.center().y));
        let cross = TabCross {
            tab: tab.index,
            center: egui::pos2(chip.right() - 6.0 - CLOSE_SIZE / 2.0, chip.center().y),
            label: &format!("Close {label}"),
            lit: hovered,
        };
        if crossed && close_button(ui, colors, &cross) {
            return Some(BrowserIntent::CloseTab(tab.index));
        }
    }
    if response.middle_clicked() {
        return Some(BrowserIntent::CloseTab(tab.index));
    }
    if menu.is_some() {
        return menu;
    }
    (response.clicked() && (!tab.active || row.on_home))
        .then_some(BrowserIntent::SelectTab(tab.index))
}

fn paint_chip(ui: &egui::Ui, row: &TabRow<'_>, tab: &Tab<'_>, hovered: bool) {
    if tab.shown {
        if !tab.folded_in {
            paint_folder_tab(ui, tab.slot, row.card.fill, &Foot::BOTH);
        }
        return;
    }
    if hovered {
        ui.painter().rect_filled(
            chip_rect(tab.slot),
            egui::CornerRadius::same(TAB_RADIUS),
            row.frame.hover,
        );
    }
}

fn paint_tab_badge(ui: &mut egui::Ui, row: &TabRow<'_>, tab: &Tab<'_>, center: egui::Pos2) {
    let summary = tab.summary;
    if summary.loading {
        let size = BADGE_SIZE - 4.0;
        Spinner::new()
            .size(size)
            .color(row.colors_of(tab).muted)
            .paint_at(
                ui,
                egui::Rect::from_center_size(center, egui::Vec2::splat(size)),
            );
        return;
    }
    let badge = Badge {
        center,
        size: BADGE_SIZE,
        site: url::display_parts(&summary.url).0,
        name: summary.label(),
        icon: row.chrome.site_icon(&summary.url),
    };
    paint_badge(ui.painter(), row.chrome.palette, &badge);
}

/// A tab's right-click menu: split it with the shown tab, unsplit, close.
fn tab_menu(response: &egui::Response, tab: &Tab<'_>, strip: &TabStrip) -> Option<BrowserIntent> {
    let mut picked = None;
    egui::Popup::context_menu(response)
        .style(crate::theme::menu_style)
        .show(|ui| {
            if !tab.active && ui.button(SPLIT_WITH_CURRENT_LABEL).clicked() {
                picked = Some(BrowserIntent::SplitWith(tab.index));
            }
            if tab.paired && ui.button(UNSPLIT_LABEL).clicked() {
                picked = Some(BrowserIntent::Unsplit);
            }
            if ui.button("Duplicate Tab").clicked() {
                picked = Some(BrowserIntent::DuplicateTab(tab.index));
            }
            if ui
                .add_enabled(
                    strip.can_reopen,
                    egui::Button::new("Reopen Closed Tab").shortcut_text("⇧⌘T"),
                )
                .clicked()
            {
                picked = Some(BrowserIntent::ReopenTab);
            }
            ui.separator();
            if ui
                .add_enabled(strip.tabs.len() > 1, egui::Button::new("Close Other Tabs"))
                .clicked()
            {
                picked = Some(BrowserIntent::CloseOthers(tab.index));
            }
            if ui.button(CLOSE_TAB_LABEL).clicked() {
                picked = Some(BrowserIntent::CloseTab(tab.index));
            }
            if picked.is_some() {
                ui.close();
            }
        });
    picked
}

/// A tab dragged over this one: a line marks where it would land, on the side of
/// the pointer; released, it is dropped there.
fn tab_drop(
    ui: &egui::Ui,
    row: &TabRow<'_>,
    tab: &Tab<'_>,
    response: &egui::Response,
) -> Option<TabDrop> {
    let dragged = response.dnd_hover_payload::<DraggedTab>()?;
    let after = ui
        .input(|i| i.pointer.interact_pos())
        .is_some_and(|pointer| pointer.x > tab.slot.center().x);
    let drop = TabDrop {
        from: dragged.0,
        anchor: tab.index,
        after,
    };
    drop.slot(row.strip.tabs.len())?;
    if response.dnd_release_payload::<DraggedTab>().is_some() {
        return Some(drop);
    }
    let x = if after {
        tab.slot.right() + TAB_GAP / 2.0
    } else {
        tab.slot.left() - TAB_GAP / 2.0
    };
    ui.painter().vline(
        x,
        chip_rect(tab.slot).y_range(),
        egui::Stroke::new(2.0_f32, row.frame.ink),
    );
    None
}

/// A side of the shown tab's foot flaring into the card.
#[derive(Clone, Copy)]
enum Foot {
    Left,
    Right,
}

impl Foot {
    const BOTH: [Self; 2] = [Self::Left, Self::Right];
}

/// The shown tab: its top corners rounded, its `feet` flaring into the card.
fn paint_folder_tab(ui: &egui::Ui, slot: egui::Rect, fill: egui::Color32, feet: &[Foot]) {
    let rect = slot.with_min_y(slot.top() + TAB_TOP);
    let top = egui::CornerRadius {
        nw: SHOWN_RADIUS,
        ne: SHOWN_RADIUS,
        sw: 0,
        se: 0,
    };
    ui.painter().rect_filled(rect, top, fill);
    for foot in feet {
        let (foot, outward) = match foot {
            Foot::Left => (rect.left_bottom(), -FLARE),
            Foot::Right => (rect.right_bottom(), FLARE),
        };
        paint_corner(ui.painter(), foot, foot + egui::vec2(outward, -FLARE), fill);
    }
}

struct TabCross<'a> {
    /// Its tab's index in the row.
    tab: usize,
    center: egui::Pos2,
    label: &'a str,
    /// Drawn: the pointer is on the tab.
    lit: bool,
}

/// A `×` closing a tab; `true` when clicked.
fn close_button(ui: &mut egui::Ui, colors: &BarColors, cross: &TabCross<'_>) -> bool {
    let rect = egui::Rect::from_center_size(cross.center, egui::Vec2::splat(CLOSE_SIZE));
    let response = ui
        .interact(
            rect,
            ui.id().with(("close_tab", cross.tab)),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Close tab");
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(6), colors.hover);
    }
    if cross.lit {
        crate::ui::paint_icon(ui.painter(), cross.center, 12.0, Icon::X, colors.ink);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, cross.label));
    response.clicked()
}
