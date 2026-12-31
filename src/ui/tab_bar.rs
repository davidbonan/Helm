use crate::agent_watch::{aggregate, AgentBadge};
use crate::keybindings::{Action, Keymap};
use crate::tab_drop::TabDrop;
use crate::terminal::layout::PaneId;
use crate::theme::{medium_family, Palette, SHORTCUT_BADGE_SIZE};
use crate::ui::host_switch::marked;
use crate::ui::repo_sidebar::{agent_label, paint_agent_dot};
use crate::ui::terminal_view::{paint_drop_target, DragPane};
use crate::ui::MAX_SHORTCUT;
use crate::workspace::PaneDestination;

pub struct TabItem {
    pub title: String,
    /// Most urgent state among the agents of its panes.
    pub badge: AgentBadge,
    pub panes: usize,
    /// One that runs a session of its panes (hosts.md §2).
    pub host: Option<String>,
}

pub struct TabStrip<'a> {
    pub tabs: &'a [TabItem],
    pub active: usize,
    /// Left free at the right edge of the bar.
    pub reserved_right: f32,
}

/// Signals emitted by the tab bar within a frame, consumed by `HelmApp`.
#[derive(Default)]
pub struct TabBarAction {
    pub select: Option<usize>,
    pub close: Option<usize>,
    pub new: bool,
    pub rename: Option<(usize, String)>,
    /// Drag-and-drop reorder of the active repo's tabs; `Workspace::reorder_tab`
    /// arbitrates.
    pub reorder: Option<TabDrop>,
    /// A pane of the active tab dropped on another tab or on `+` (terminal.md §5);
    /// `Workspace::move_pane_to_tab` arbitrates.
    pub pane_to: Option<(PaneId, PaneDestination)>,
}

/// Drag payload carried while a tab chip is dragged: its index in the tab bar.
#[derive(Clone, Copy)]
struct DragTab(usize);

/// In-progress edit of a tab name (double-click or "Rename" context menu).
/// Held by `HelmApp` across frames; commits on Enter or focus loss, abandons on
/// Escape. Trimming and reverting to the default title are arbitrated by
/// `Workspace::rename_tab`.
pub struct TabRename {
    index: usize,
    buffer: String,
    started: bool,
}

impl TabRename {
    pub fn new(index: usize, current: &str) -> Self {
        Self {
            index,
            buffer: current.to_owned(),
            started: false,
        }
    }
}

pub(crate) const BAR_HEIGHT: f32 = crate::ui::git_panel::HEADER_BAND_H + 1.0;
const BAR_PAD_X: f32 = 7.0;
const CHIP_INSET_Y: f32 = 6.0;
const CHIP_RADIUS: u8 = 7;
const CHIP_PAD_LEFT: f32 = 10.0;
const CHIP_PAD_RIGHT: f32 = 4.0;
const CHIP_GAP: f32 = 3.0;
/// Narrowest a crowded bar squeezes a tab, before moving the last ones to the menu.
const CHIP_MIN_W: f32 = 120.0;
const CHIP_MAX_W: f32 = 240.0;
const RENAME_MIN_W: f32 = 140.0;
const LABEL_SIZE: f32 = 13.0;
const PART_GAP: f32 = 6.0;
const DOT_W: f32 = 11.0;
const PANES_ICON: f32 = 12.0;
const PANES_SIZE: f32 = 11.0;
/// Close cross or `⌘N` badge: constant, so holding Cmd never moves the chips.
const TRAIL_W: f32 = 20.0;
const CLOSE_SIZE: f32 = 18.0;
const CLOSE_RADIUS: u8 = 5;
const CLOSE_GLYPH: f32 = 12.0;
const CLOSE_HOVER_ALPHA: u8 = 24;
const PLUS_HIT: f32 = 28.0;
const PLUS_SIZE: f32 = 16.0;
const MENU_BUTTON_W: f32 = 56.0;
const MENU_W: f32 = 260.0;
const MENU_ROW_H: f32 = 30.0;

/// Tab bar heading the central area (design-system §4, terminal.md §4): one chip per
/// tab, then `+`; tabs short of room shrink, then leave for a menu. Actions are
/// reported in `out` and executed by the caller.
pub fn tab_bar(
    ui: &mut egui::Ui,
    palette: &Palette,
    strip: &TabStrip<'_>,
    rename: &mut Option<TabRename>,
    keymap: &Keymap,
    out: &mut TabBarAction,
) {
    let TabStrip { tabs, active, .. } = *strip;
    // Tab close/reindex: an edit state pointing past the list is abandoned.
    if rename.as_ref().is_some_and(|r| r.index >= tabs.len()) {
        *rename = None;
    }
    // Tab selection is ⌘1..9 (lone Cmd): the badge hides as soon as Ctrl joins,
    // since ⌃⌘1..9 then selects a repo (keybindings §1).
    let cmd_held = ui.input(|i| {
        let m = i.modifiers;
        m.command && !m.shift && !m.alt && !m.ctrl
    });
    let size = egui::vec2(ui.available_width(), BAR_HEIGHT);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.painter().hline(
            ui.max_rect().x_range(),
            ui.max_rect().bottom() - 0.5,
            egui::Stroke::new(1.0_f32, palette.border_subtle),
        );
        ui.spacing_mut().item_spacing = egui::vec2(CHIP_GAP, 0.0);
        ui.add_space(BAR_PAD_X);
        let shortcut = keymap
            .shortcut_for(Action::NewTab)
            .map(|shortcut| badge_galley(ui, palette, shortcut.display()));
        let shortcut_w = shortcut.as_ref().map_or(0.0, |badge| badge.size().x);
        let trailing = PLUS_HIT + shortcut_w + 2.0 * CHIP_GAP + BAR_PAD_X + strip.reserved_right;
        let natural: Vec<f32> = tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let width = natural_width(ui, palette, tab);
                let is_renamed = rename.as_ref().is_some_and(|r| r.index == index);
                if is_renamed {
                    width.max(RENAME_MIN_W)
                } else {
                    width
                }
            })
            .collect();
        let widths = chip_widths(&natural, active, ui.available_width() - trailing);

        // The drop side (before/after the hovered chip) follows the live pointer;
        // `dnd_*_payload` only fire on the chip under it, so this is `Some` then.
        let pointer = ui.input(|i| i.pointer.interact_pos());
        // Chips in render order — feeds the drop insertion line, drawn after the
        // loop once every rect is known.
        let mut placed: Vec<(usize, egui::Rect)> = Vec::new();
        let mut hovering: Option<TabDrop> = None;
        let mut released: Option<TabDrop> = None;
        for (index, tab) in tabs.iter().enumerate() {
            let Some(width) = widths[index] else {
                continue;
            };
            let chip = Chip {
                index,
                tab,
                width,
                is_active: index == active,
                shows_shortcut: cmd_held && index < MAX_SHORTCUT,
            };
            // Stable id per chip, whatever the badges and the menu add around it.
            let response = ui
                .push_id(index, |ui| tab_chip(ui, palette, &chip, rename, out))
                .inner;
            let after = pointer.is_some_and(|p| p.x > response.rect.center().x);
            let drop = |drag: std::sync::Arc<DragTab>| TabDrop {
                from: drag.0,
                anchor: index,
                after,
            };
            // Before the tab checks: a release check takes egui's payload whatever
            // its type, so theirs would swallow a dragged pane.
            if index != active {
                accept_pane(ui, palette, &response, PaneDestination::Tab(index), out);
            }
            if let Some(drag) = response.dnd_hover_payload::<DragTab>() {
                hovering = Some(drop(drag));
            }
            if let Some(drag) = response.dnd_release_payload::<DragTab>() {
                released = Some(drop(drag));
            }
            placed.push((index, response.rect));
        }
        let hidden: Vec<usize> = (0..tabs.len()).filter(|&i| widths[i].is_none()).collect();
        if !hidden.is_empty() {
            hidden_tabs_menu(ui, palette, tabs, &hidden, out);
        }
        let plus = plus_button(ui, palette, out);
        accept_pane(ui, palette, &plus, PaneDestination::NewTab, out);
        if let Some(badge) = shortcut.filter(|_| cmd_held) {
            ui.label(badge);
        }
        if let Some(drop) = released {
            out.reorder = drop.slot(tabs.len()).map(|_| drop);
        } else if let Some(slot) = hovering.and_then(|drop| drop.slot(tabs.len())) {
            draw_tab_drop_line(ui, palette, &placed, slot);
        }
    });
}

/// Width of each chip in `room`, `None` for a tab left to the menu. The active tab
/// keeps its whole title and is never left out.
fn chip_widths(natural: &[f32], active: usize, room: f32) -> Vec<Option<f32>> {
    let active_w = natural
        .get(active)
        .map_or(0.0, |width| width.min(room.max(CHIP_MIN_W)));
    let others: Vec<(usize, f32)> = natural
        .iter()
        .copied()
        .enumerate()
        .filter(|(index, _)| *index != active)
        .collect();
    let shared = room - active_w - CHIP_GAP;
    let cap_in = |tabs: &[(usize, f32)], room: f32| {
        let widths = tabs.iter().map(|(_, width)| *width).collect();
        shared_cap(widths, room - CHIP_GAP * tabs.len() as f32)
    };
    let (shown, cap) = match cap_in(&others, shared) {
        cap if cap >= CHIP_MIN_W => (others.as_slice(), cap),
        _ => {
            let shared = shared - MENU_BUTTON_W - CHIP_GAP;
            let shown = &others[..count_at_min_width(&others, shared)];
            (shown, cap_in(shown, shared))
        }
    };
    let mut widths = vec![None; natural.len()];
    if let Some(width) = widths.get_mut(active) {
        *width = Some(active_w);
    }
    for (index, width) in shown {
        widths[*index] = Some(width.min(cap));
    }
    widths
}

/// How many of the first `tabs` fit in `room` once squeezed.
fn count_at_min_width(tabs: &[(usize, f32)], room: f32) -> usize {
    let mut left = room;
    tabs.iter()
        .take_while(|(_, width)| {
            left -= width.min(CHIP_MIN_W) + CHIP_GAP;
            left >= 0.0
        })
        .count()
}

/// Widest `tabs` may be for all of them to fit in `room`: the short ones leave what
/// they don't use to the others.
pub(super) fn shared_cap(mut widths: Vec<f32>, room: f32) -> f32 {
    widths.sort_by(f32::total_cmp);
    let mut left = room;
    for (index, width) in widths.iter().enumerate() {
        let share = left / (widths.len() - index) as f32;
        if *width > share {
            return share;
        }
        left -= width;
    }
    f32::INFINITY
}

/// Vertical insertion indicator drawn during a tab drag: an accent line in the gap
/// before the chip at `insert_at`, or after the last chip when the tab lands at the end.
fn draw_tab_drop_line(
    ui: &egui::Ui,
    palette: &Palette,
    placed: &[(usize, egui::Rect)],
    insert_at: usize,
) {
    let Some((_, first)) = placed.first() else {
        return;
    };
    let x = placed
        .iter()
        .find(|(index, _)| *index == insert_at)
        .map(|(_, rect)| rect.left() - CHIP_GAP / 2.0)
        .or_else(|| placed.last().map(|(_, rect)| rect.right() + CHIP_GAP / 2.0))
        .unwrap_or(first.left());
    ui.painter().vline(
        x,
        chip_rect(*first).y_range(),
        egui::Stroke::new(2.0_f32, palette.accent),
    );
}

struct Chip<'a> {
    index: usize,
    tab: &'a TabItem,
    width: f32,
    is_active: bool,
    shows_shortcut: bool,
}

/// The painted chip, inside the full height of the bar its tab answers to.
fn chip_rect(hit: egui::Rect) -> egui::Rect {
    hit.with_max_y(hit.bottom() - 1.0)
        .shrink2(egui::vec2(0.0, CHIP_INSET_Y))
}

fn lead_width(tab: &TabItem) -> f32 {
    if tab.badge == AgentBadge::None {
        0.0
    } else {
        DOT_W + PART_GAP
    }
}

fn panes_galley(ui: &egui::Ui, tab: &TabItem) -> Option<std::sync::Arc<egui::Galley>> {
    let font = egui::FontId::proportional(PANES_SIZE);
    (tab.panes > 1).then(|| {
        ui.painter()
            .layout_no_wrap(tab.panes.to_string(), font, egui::Color32::PLACEHOLDER)
    })
}

fn title_job(
    tab: &TabItem,
    palette: &Palette,
    font: egui::FontId,
    ink: egui::Color32,
) -> egui::text::LayoutJob {
    let format = egui::text::TextFormat::simple(font, ink);
    marked(palette, tab.host.as_deref(), (&tab.title, format))
}

fn panes_width(count: Option<&std::sync::Arc<egui::Galley>>) -> f32 {
    count.map_or(0.0, |count| PART_GAP + PANES_ICON + 3.0 + count.size().x)
}

/// Measured in the active tab's weight, so selecting a tab moves none of the others.
fn natural_width(ui: &egui::Ui, palette: &Palette, tab: &TabItem) -> f32 {
    let font = egui::FontId::new(LABEL_SIZE, medium_family(ui.ctx()));
    let title = title_job(tab, palette, font, egui::Color32::PLACEHOLDER);
    let title = ui.painter().layout_job(title);
    let count = panes_galley(ui, tab);
    let content = lead_width(tab) + title.size().x + panes_width(count.as_ref());
    let width = CHIP_PAD_LEFT + content + PART_GAP + TRAIL_W + CHIP_PAD_RIGHT;
    width.ceil().min(CHIP_MAX_W)
}

pub(super) fn active_fill(palette: &Palette) -> egui::Color32 {
    if palette.dark {
        palette.bg_surface_hover
    } else {
        palette.field_fill()
    }
}

fn tab_chip(
    ui: &mut egui::Ui,
    palette: &Palette,
    chip: &Chip<'_>,
    rename: &mut Option<TabRename>,
    out: &mut TabBarAction,
) -> egui::Response {
    let &Chip { index, tab, .. } = chip;
    let (hit, response) = ui.allocate_exact_size(
        egui::vec2(chip.width, BAR_HEIGHT),
        egui::Sense::click_and_drag(),
    );
    let mut response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.dnd_set_drag_payload(DragTab(index));
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    let rect = chip_rect(hit);
    let is_hovered = ui.rect_contains_pointer(hit);
    let is_renamed = rename.as_ref().is_some_and(|r| r.index == index);
    paint_chip(ui, palette, chip, rect, is_hovered, is_renamed);
    if is_renamed {
        rename_edit(ui, rect, index, rename, out);
        return response;
    }

    let shows_close = !chip.shows_shortcut && (chip.is_active || is_hovered);
    let is_elided = paint_label(ui, palette, chip, rect, shows_close || chip.shows_shortcut);
    let trail = egui::Rect::from_center_size(
        egui::pos2(
            rect.right() - CHIP_PAD_RIGHT - TRAIL_W / 2.0,
            rect.center().y,
        ),
        egui::Vec2::splat(CLOSE_SIZE),
    );
    let close_clicked = if chip.shows_shortcut {
        paint_shortcut(ui, palette, index, trail);
        false
    } else {
        close_button(ui, palette, chip, trail, shows_close)
    };

    if close_clicked {
        out.close = Some(index);
    } else if response.double_clicked() {
        *rename = Some(TabRename::new(index, &tab.title));
    } else if response.clicked() {
        out.select = Some(index);
    }
    response.widget_info(|| {
        let label = tab_label(tab);
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, chip.is_active, label)
    });
    egui::Popup::context_menu(&response)
        .style(crate::theme::menu_style)
        .show(|ui| {
            if ui.button("Rename").clicked() {
                *rename = Some(TabRename::new(index, &tab.title));
                ui.close();
            }
        });
    if is_elided {
        response = response.on_hover_text(&tab.title);
    }
    response
}

fn tab_label(tab: &TabItem) -> String {
    let title = if tab.panes > 1 {
        format!("{} · {} panes", tab.title, tab.panes)
    } else {
        tab.title.clone()
    };
    let label = agent_label(title, tab.badge);
    match &tab.host {
        Some(host) => format!("{label} · on {host}"),
        None => label,
    }
}

fn paint_chip(
    ui: &egui::Ui,
    palette: &Palette,
    chip: &Chip<'_>,
    rect: egui::Rect,
    is_hovered: bool,
    is_renamed: bool,
) {
    let (fill, border) = if is_renamed {
        (active_fill(palette), palette.accent)
    } else if chip.is_active {
        (active_fill(palette), palette.border_input)
    } else if is_hovered {
        (palette.bg_surface, egui::Color32::TRANSPARENT)
    } else {
        return;
    };
    ui.painter().rect(
        rect,
        egui::CornerRadius::same(CHIP_RADIUS),
        fill,
        egui::Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
}

/// Agent state, title and pane count; `true` when the title is cut.
fn paint_label(
    ui: &mut egui::Ui,
    palette: &Palette,
    chip: &Chip<'_>,
    rect: egui::Rect,
    has_trail: bool,
) -> bool {
    let tab = chip.tab;
    let left = rect.left() + CHIP_PAD_LEFT;
    let center_y = rect.center().y;
    if tab.badge != AgentBadge::None {
        let center = egui::pos2(left + DOT_W / 2.0, center_y);
        paint_agent_dot(ui, palette, center, tab.badge);
    }
    let (family, ink) = if chip.is_active {
        (medium_family(ui.ctx()), palette.text_primary)
    } else {
        (egui::FontFamily::Proportional, palette.text_secondary)
    };
    let trail = if has_trail { TRAIL_W } else { 0.0 };
    let count = panes_galley(ui, tab);
    let title_left = left + lead_width(tab);
    let right = rect.right() - CHIP_PAD_RIGHT - trail - PART_GAP - panes_width(count.as_ref());
    let mut job = title_job(tab, palette, egui::FontId::new(LABEL_SIZE, family), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width((right - title_left).max(0.0));
    let title = ui.painter().layout_job(job);
    let title_right = title_left + title.size().x;
    let is_elided = title.elided;
    let top = center_y - title.size().y / 2.0;
    ui.painter().galley(egui::pos2(title_left, top), title, ink);
    if let Some(count) = count {
        let icon = egui::pos2(title_right + PART_GAP + PANES_ICON / 2.0, center_y);
        let ink = palette.text_muted;
        crate::ui::paint_icon(
            ui.painter(),
            icon,
            PANES_ICON,
            lucide_icons::Icon::Columns,
            ink,
        );
        let top = center_y - count.size().y / 2.0;
        let left = icon.x + PANES_ICON / 2.0 + 3.0;
        ui.painter().galley(egui::pos2(left, top), count, ink);
    }
    is_elided
}

fn badge_galley(ui: &egui::Ui, palette: &Palette, text: String) -> std::sync::Arc<egui::Galley> {
    let font = egui::FontId::proportional(SHORTCUT_BADGE_SIZE);
    ui.painter().layout_no_wrap(text, font, palette.text_muted)
}

fn paint_shortcut(ui: &mut egui::Ui, palette: &Palette, index: usize, trail: egui::Rect) {
    let badge = badge_galley(ui, palette, format!("⌘{}", index + 1));
    ui.put(trail, egui::Label::new(badge));
}

fn close_button(
    ui: &egui::Ui,
    palette: &Palette,
    chip: &Chip<'_>,
    rect: egui::Rect,
    is_shown: bool,
) -> bool {
    let id = ui.id().with(("tab_close", chip.index));
    let close = ui
        .interact(rect, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if is_shown {
        paint_close(ui.painter(), rect, palette, close.hovered());
    }
    let label = format!("Close {}", chip.tab.title);
    close.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label.clone()));
    close.clicked()
}

/// The tabs left out of a crowded bar, behind their number and the most urgent state
/// among their agents.
fn hidden_tabs_menu(
    ui: &mut egui::Ui,
    palette: &Palette,
    tabs: &[TabItem],
    hidden: &[usize],
    out: &mut TabBarAction,
) {
    let size = egui::vec2(MENU_BUTTON_W, BAR_HEIGHT);
    let (hit, response, is_hovered) = crate::ui::clickable(ui, size, true);
    let rect = chip_rect(hit);
    let (fill, ink) = if is_hovered {
        (palette.bg_surface_hover, palette.text_primary)
    } else {
        (palette.bg_surface, palette.text_secondary)
    };
    ui.painter().rect_filled(rect, CHIP_RADIUS, fill);
    let badge = aggregate(hidden.iter().map(|&index| tabs[index].badge));
    let dot = egui::pos2(rect.left() + 7.0 + DOT_W / 2.0, rect.center().y);
    paint_agent_dot(ui, palette, dot, badge);
    ui.painter().text(
        egui::pos2(rect.left() + 27.0, rect.center().y),
        egui::Align2::CENTER_CENTER,
        hidden.len(),
        egui::FontId::proportional(LABEL_SIZE),
        ink,
    );
    crate::ui::paint_icon(
        ui.painter(),
        egui::pos2(rect.right() - 13.0, rect.center().y),
        CLOSE_GLYPH,
        lucide_icons::Icon::ChevronDown,
        ink,
    );
    let label = agent_label(format!("{} more tabs", hidden.len()), badge);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label.clone()));
    egui::Popup::menu(&response)
        .style(crate::theme::menu_style)
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for &index in hidden {
                if hidden_tab_row(ui, palette, index, &tabs[index]) {
                    out.select = Some(index);
                    ui.close();
                }
            }
        });
}

fn hidden_tab_row(ui: &mut egui::Ui, palette: &Palette, index: usize, tab: &TabItem) -> bool {
    let (rect, response, is_hovered) =
        crate::ui::clickable(ui, egui::vec2(MENU_W, MENU_ROW_H), true);
    if is_hovered {
        ui.painter()
            .rect_filled(rect, CHIP_RADIUS, palette.bg_surface_hover);
    }
    let left = rect.left() + CHIP_PAD_LEFT;
    let center_y = rect.center().y;
    let dot = egui::pos2(left + DOT_W / 2.0, center_y);
    paint_agent_dot(ui, palette, dot, tab.badge);
    let title_left = left + DOT_W + PART_GAP;
    let mut right = rect.right() - CHIP_PAD_LEFT;
    if index < MAX_SHORTCUT {
        let badge = badge_galley(ui, palette, format!("⌘{}", index + 1));
        right -= badge.size().x;
        let top = center_y - badge.size().y / 2.0;
        ui.painter()
            .galley(egui::pos2(right, top), badge, palette.text_muted);
        right -= PART_GAP;
    }
    let font = egui::FontId::proportional(LABEL_SIZE);
    let mut job = title_job(tab, palette, font, palette.text_primary);
    job.wrap = egui::text::TextWrapping::truncate_at_width(right - title_left);
    let title = ui.painter().layout_job(job);
    let top = center_y - title.size().y / 2.0;
    ui.painter()
        .galley(egui::pos2(title_left, top), title, palette.text_primary);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tab_label(tab)));
    response.clicked()
}

/// In-place name editor inside the chip: focus + select-all on open, Enter or focus
/// loss commits (reported in `out.rename`), Escape abandons.
fn rename_edit(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    index: usize,
    rename: &mut Option<TabRename>,
    out: &mut TabBarAction,
) {
    let state = rename.as_mut().expect("checked by caller");
    let mut edit_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(CHIP_PAD_LEFT, 1.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let output = egui::TextEdit::singleline(&mut state.buffer)
        .font(egui::FontId::proportional(LABEL_SIZE))
        .desired_width(f32::INFINITY)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .show(&mut edit_ui);

    if !state.started {
        state.started = true;
        output.response.request_focus();
        let mut edit_state = output.state;
        edit_state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(state.buffer.chars().count()),
            )));
        edit_state.store(ui.ctx(), output.response.id);
        return;
    }

    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        *rename = None;
    } else if output.response.lost_focus() {
        out.rename = Some((index, state.buffer.clone()));
        *rename = None;
    }
}

/// Makes `target` (a tab chip, the `+`) a drop zone for a pane dragged by its grip:
/// highlighted while hovered, reported in `out.pane_to` on release.
fn accept_pane(
    ui: &egui::Ui,
    palette: &Palette,
    target: &egui::Response,
    dest: PaneDestination,
    out: &mut TabBarAction,
) {
    if !egui::DragAndDrop::has_payload_of_type::<DragPane>(ui.ctx()) {
        return;
    }
    if let Some(drag) = target.dnd_release_payload::<DragPane>() {
        out.pane_to = Some((drag.0, dest));
    } else if target.dnd_hover_payload::<DragPane>().is_some() {
        paint_drop_target(ui.painter(), chip_rect(target.rect), palette);
    }
}

fn plus_button(ui: &mut egui::Ui, palette: &Palette, out: &mut TabBarAction) -> egui::Response {
    let (rect, response, hovered) =
        crate::ui::clickable(ui, egui::vec2(PLUS_HIT, BAR_HEIGHT), true);
    if response.clicked() {
        out.new = true;
    }
    if hovered {
        ui.painter().rect_filled(
            chip_rect(rect),
            egui::CornerRadius::same(CHIP_RADIUS),
            palette.bg_surface,
        );
    }
    let color = if hovered {
        palette.text_primary
    } else {
        palette.text_muted
    };
    crate::ui::paint_icon(
        ui.painter(),
        rect.center(),
        PLUS_SIZE,
        lucide_icons::Icon::Plus,
        color,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "New tab"));
    response
}

fn paint_close(painter: &egui::Painter, rect: egui::Rect, palette: &Palette, hovered: bool) {
    let color = if hovered {
        let fill = crate::ui::with_alpha(palette.text_primary, CLOSE_HOVER_ALPHA);
        painter.rect_filled(rect, CLOSE_RADIUS, fill);
        palette.text_primary
    } else {
        palette.text_muted
    };
    crate::ui::paint_icon(
        painter,
        rect.center(),
        CLOSE_GLYPH,
        lucide_icons::Icon::X,
        color,
    );
}
