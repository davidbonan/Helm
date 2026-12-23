//! Start page of the browser (specs/browser.md §7, §9): the open pages as cards,
//! then every favorite under its folder's name.

use lucide_icons::Icon;

use crate::browser::favicons;
use crate::browser::import::{ImportError, ImportSource, ImportStatus};
use crate::browser::sections::Section;
use crate::browser::url;
use crate::ui::browser_address::ink_text_input;
use crate::ui::browser_badge::{paint_badge, Badge, Line};
use crate::ui::browser_colors::BarColors;
use crate::ui::browser_panel::{BrowserChrome, BrowserIntent, TabStrip, TabSummary};
use crate::ui::browser_picture::{paint_from_top, paint_picture, Frame, Picture};
use crate::ui::with_alpha;

const PAD: f32 = 10.0;
const PAD_TOP: f32 = 12.0;
const GAP: f32 = 12.0;
/// From this width on, the lead card stands beside the others.
pub(super) const WIDE_FROM: f32 = 760.0;
/// From this width on, two more columns fit beside the lead card.
const MOSAIC_FROM: f32 = 460.0;
const LEAD_HEIGHT: f32 = 120.0;
const CARD_HEIGHT: f32 = 92.0;
const WIDE_CARD_HEIGHT: f32 = 150.0;
/// The lead card's share of the width, beside two columns of others.
const LEAD_SHARE: f32 = 0.44;
const WIDE_LEAD_SHARE: f32 = 2.05 / 4.05;
const CARD_RADIUS: u8 = 13;
const CARD_HOVER_SCALE: f32 = 0.02;
const HOVER_TIME: f32 = 0.18;
const LABEL_HEIGHT: f32 = 28.0;
const LABEL_INSET: f32 = 8.0;
const LABEL_FILL: egui::Color32 = egui::Color32::from_rgba_premultiplied(16, 18, 26, 240);
const RUNNING_DOT: egui::Color32 = egui::Color32::from_rgb(76, 211, 138);
const BADGE_SIZE: f32 = 20.0;
const NAME_SIZE: f32 = 13.0;
const GROUP_FILL_ALPHA: u8 = 24;
const GROUP_PAD: f32 = 6.0;
const GROUP_HEADING_HEIGHT: f32 = 30.0;
const GROUP_MIN_WIDTH: f32 = 240.0;
const ROW_HEIGHT: f32 = 32.0;
const ROW_RADIUS: u8 = 8;
const ROW_BADGE_SIZE: f32 = 22.0;
const SERVER_ROW_HEIGHT: f32 = 46.0;
const PREVIEW_SIZE: egui::Vec2 = egui::vec2(200.0, 125.0);
const PREVIEW_RADIUS: u8 = 6;
const HINT_SIZE: f32 = 13.0;
const BANNER_RADIUS: u8 = 12;
const SCROLL_BAR_WIDTH: f32 = 6.0;
const DISMISS_SIZE: f32 = 24.0;
const DEV_SERVER: &str = "Dev server";

/// What the start page keeps per tab, besides the library (browser.md §7).
#[derive(Debug, Default)]
pub struct FavoritesView {
    pub renaming: Option<Renaming>,
}

/// A favorite whose title is edited in place.
#[derive(Debug)]
pub struct Renaming {
    pub url: String,
    pub text: String,
    started: bool,
}

/// One page: a favorite, a history page or the Dev server.
struct Tile<'a> {
    title: &'a str,
    url: &'a str,
    kind: TileKind,
}

#[derive(Clone, Copy, PartialEq)]
enum TileKind {
    Server,
    Favorite,
    Visit,
}

impl<'a> Tile<'a> {
    /// Its title, else its host.
    fn name(&self) -> &'a str {
        if self.title.trim().is_empty() {
            url::display_parts(self.url).0
        } else {
            self.title
        }
    }
}

/// A section with pages in it, all of them on the page.
struct Group<'a> {
    name: String,
    /// The browser it was imported from.
    source: Option<ImportSource>,
    tiles: Vec<Tile<'a>>,
}

/// This project, Starred, the imported folders in tree order, then the pages
/// visited most; the empty ones left out.
fn groups<'a>(chrome: &BrowserChrome<'a>) -> Vec<Group<'a>> {
    let library = chrome.library;
    let tiles = |section: &Section| -> Vec<Tile<'a>> {
        let entries = library.section(section, chrome.project).into_iter();
        entries
            .map(|entry| Tile {
                title: entry.title,
                url: entry.url,
                kind: if entry.favorite {
                    TileKind::Favorite
                } else {
                    TileKind::Visit
                },
            })
            .collect()
    };
    let own = |section: Section, name: &str| Group {
        name: name.to_owned(),
        source: None,
        tiles: tiles(&section),
    };
    let folders = library.imported_groups().into_iter().flat_map(|imported| {
        let source = imported.source;
        imported.rows.into_iter().map(move |row| Group {
            tiles: tiles(&row.section),
            name: row.name.unwrap_or_else(|| "Unsorted".to_owned()),
            source,
        })
    });
    [
        own(Section::Project, "This project"),
        own(Section::Starred, "Starred"),
    ]
    .into_iter()
    .chain(folders)
    .chain([own(Section::Frequent, "Frequently visited")])
    .filter(|group| !group.tiles.is_empty())
    .collect()
}

/// The start page fills `ui`'s rect; what the user asked of it. `strip`: the
/// panel's tabs, their cards shown; none in a split half or the floating panel.
pub(crate) fn start_page(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: &mut FavoritesView,
    strip: Option<&TabStrip>,
) -> Vec<BrowserIntent> {
    let mut intents = Vec::new();
    ink_scroll_bar(ui, BarColors::frame(&chrome.hue).secondary);
    egui::ScrollArea::vertical()
        .id_salt(ui.id().with("start_page"))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let margin = egui::Margin {
                left: PAD as i8,
                right: PAD as i8,
                top: PAD_TOP as i8,
                bottom: PAD as i8,
            };
            egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                intents.extend(import_banner(ui, chrome));
                let mut cards = cards(chrome, strip);
                if cards.first().is_some_and(|card| card.is_unseen(chrome)) {
                    let server = cards.remove(0);
                    intents.extend(server_row(ui, chrome, view, &server.tile));
                    ui.add_space(GAP);
                }
                if !cards.is_empty() {
                    intents.extend(card_grid(ui, chrome, view, &cards));
                    ui.add_space(GAP);
                }
                intents.extend(group_grid(ui, chrome, view));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    import_links(ui, chrome, &mut intents);
                });
            });
        });
    intents
}

fn ink_scroll_bar(ui: &mut egui::Ui, handle: egui::Color32) {
    let scroll = &mut ui.spacing_mut().scroll;
    scroll.fade.strength = 0.0;
    scroll.bar_width = SCROLL_BAR_WIDTH;
    scroll.foreground_color = false;
    scroll.active_background_opacity = 0.0;
    scroll.interact_background_opacity = 0.0;
    let widgets = &mut ui.visuals_mut().widgets;
    for state in [
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
    ] {
        state.bg_fill = handle;
    }
}

/// A page open in the browser, or the Dev server to open.
struct Card<'a> {
    tile: Tile<'a>,
    tab: Option<OpenTab<'a>>,
}

impl Card<'_> {
    /// The Dev server before its first visit: no picture to show.
    fn is_unseen(&self, chrome: &BrowserChrome<'_>) -> bool {
        self.tab.is_none() && chrome.page_shot(self.tile.url).is_none()
    }
}

#[derive(Clone, Copy)]
struct OpenTab<'a> {
    index: usize,
    summary: &'a TabSummary,
}

/// The Dev server first, then the tabs with a page, the server's own not twice.
fn cards<'a>(chrome: &BrowserChrome<'a>, strip: Option<&'a TabStrip>) -> Vec<Card<'a>> {
    let mut open: Vec<OpenTab<'_>> = strip
        .into_iter()
        .flat_map(|strip| strip.tabs.iter().enumerate())
        .filter(|(_, summary)| !summary.url.is_empty())
        .map(|(index, summary)| OpenTab { index, summary })
        .collect();
    let server = chrome.server.map(|server| {
        let site = favicons::site_of(server);
        let own = open
            .iter()
            .position(|tab| favicons::site_of(&tab.summary.url) == site);
        Card {
            tab: own.map(|at| open.remove(at)),
            tile: Tile {
                title: DEV_SERVER,
                url: server,
                kind: TileKind::Server,
            },
        }
    });
    let open = open.into_iter().map(|tab| Card {
        tile: Tile {
            title: tab.summary.label(),
            url: &tab.summary.url,
            kind: TileKind::Visit,
        },
        tab: Some(tab),
    });
    server.into_iter().chain(open).collect()
}

/// Where each card sits from the grid's top-left corner: a lead one, up to four
/// filling the room beside it, the rest in rows under them.
fn card_rects(width: f32, count: usize) -> Vec<egui::Rect> {
    let mut rects = if width < MOSAIC_FROM {
        let lead = egui::vec2(width, LEAD_HEIGHT);
        vec![egui::Rect::from_min_size(egui::Pos2::ZERO, lead)]
    } else {
        lead_block(width, count)
    };
    let columns = match width {
        _ if width < MOSAIC_FROM => 2,
        _ if width < WIDE_FROM => 3,
        _ => 4,
    };
    let height = card_height(width);
    let column = (width - (columns - 1) as f32 * GAP) / columns as f32;
    let top = rects[0].bottom() + GAP;
    let rest = (0..count.saturating_sub(rects.len())).map(|at| {
        let left = (at % columns) as f32 * (column + GAP);
        let top = top + (at / columns) as f32 * (height + GAP);
        egui::Rect::from_min_size(egui::pos2(left, top), egui::vec2(column, height))
    });
    rects.extend(rest);
    rects.truncate(count);
    rects
}

fn card_height(width: f32) -> f32 {
    if width < WIDE_FROM {
        CARD_HEIGHT
    } else {
        WIDE_CARD_HEIGHT
    }
}

/// The lead card over two rows, and those beside it, with no hole left.
fn lead_block(width: f32, count: usize) -> Vec<egui::Rect> {
    let height = card_height(width);
    let block = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 2.0 * height + GAP));
    if count <= 1 {
        return vec![block];
    }
    let share = if width < WIDE_FROM {
        LEAD_SHARE
    } else {
        WIDE_LEAD_SHARE
    };
    let (lead, beside) = halves(block, share * (width - 2.0 * GAP), Axis::Across);
    let (top, bottom) = halves(beside, height, Axis::Down);
    let split = |row: egui::Rect| {
        let (left, right) = halves(row, (row.width() - GAP) / 2.0, Axis::Across);
        [left, right]
    };
    let others = match count - 1 {
        1 => vec![beside],
        2 => vec![top, bottom],
        3 => [split(top).as_slice(), &[bottom]].concat(),
        _ => [split(top), split(bottom)].concat(),
    };
    std::iter::once(lead).chain(others).collect()
}

#[derive(Clone, Copy)]
enum Axis {
    Across,
    Down,
}

/// `rect` cut in two around a gap, the first part `first` long.
fn halves(rect: egui::Rect, first: f32, axis: Axis) -> (egui::Rect, egui::Rect) {
    match axis {
        Axis::Across => {
            let cut = rect.left() + first;
            (rect.with_max_x(cut), rect.with_min_x(cut + GAP))
        }
        Axis::Down => {
            let cut = rect.top() + first;
            (rect.with_max_y(cut), rect.with_min_y(cut + GAP))
        }
    }
}

fn card_grid(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: &mut FavoritesView,
    cards: &[Card<'_>],
) -> Option<BrowserIntent> {
    let rects = card_rects(ui.available_width(), cards.len());
    let height = rects.iter().map(|rect| rect.bottom()).fold(0.0, f32::max);
    let (grid, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    );
    let mut intent = None;
    for (at, (card, rect)) in cards.iter().zip(rects).enumerate() {
        let rect = rect.translate(grid.min.to_vec2());
        intent = intent.or_else(|| card_widget(ui, chrome, view, (at, card, rect)));
    }
    intent
}

fn card_widget(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: &mut FavoritesView,
    (at, card, rect): (usize, &Card<'_>, egui::Rect),
) -> Option<BrowserIntent> {
    let tile = &card.tile;
    let response = ui
        .interact(rect, ui.id().with(("card", at)), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tile.url);
    let label = format!("Open {}", tile.name());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    let hover = hover_progress(ui, &response);
    let grown = egui::Rect::from_center_size(
        rect.center(),
        rect.size() * (1.0 + CARD_HOVER_SCALE * hover),
    );
    let picture = Picture {
        frame: Frame {
            rect: grown,
            radius: CARD_RADIUS,
        },
        url: card.tab.map_or(tile.url, |tab| &tab.summary.url),
        name: tile.name(),
        snapshot: card.tab.and_then(|tab| tab.summary.snapshot.as_ref()),
    };
    paint_picture(ui, chrome, &picture);
    paint_card_label(ui, chrome, tile, grown);
    if tile.kind == TileKind::Server {
        let menu = tile_menu(&response, view, tile);
        if menu.is_some() {
            return menu;
        }
    }
    let opened = match card.tab {
        Some(tab) => BrowserIntent::SelectTab(tab.index),
        None => BrowserIntent::LoadServer,
    };
    response.clicked().then_some(opened)
}

fn hover_progress(ui: &egui::Ui, response: &egui::Response) -> f32 {
    ui.ctx().animate_bool_with_time_and_easing(
        response.id.with("hover"),
        response.hovered(),
        HOVER_TIME,
        egui::emath::easing::cubic_out,
    )
}

/// The page's badge and name on a dark pill, bottom-left; a green dot while the
/// Dev server runs.
fn paint_card_label(ui: &egui::Ui, chrome: &BrowserChrome<'_>, tile: &Tile<'_>, card: egui::Rect) {
    let running = tile.kind == TileKind::Server && chrome.server_running;
    let dot_room = if running { 15.0 } else { 0.0 };
    let fixed = 5.0 + BADGE_SIZE + 7.0 + dot_room + 10.0;
    let name = Line {
        width: card.width() - 2.0 * LABEL_INSET - fixed,
        ..name_line(ui, tile.name())
    }
    .galley(ui.painter());
    let size = egui::vec2(fixed + name.size().x, LABEL_HEIGHT);
    let corner = card.left_bottom() + egui::vec2(LABEL_INSET, -LABEL_INSET - LABEL_HEIGHT);
    let pill = egui::Rect::from_min_size(corner, size);
    ui.painter()
        .rect_filled(pill, egui::CornerRadius::same(9), LABEL_FILL);
    let middle = pill.center().y;
    let badge_at = egui::pos2(pill.left() + 5.0 + BADGE_SIZE / 2.0, middle);
    let rect = egui::Rect::from_center_size(badge_at, egui::Vec2::splat(BADGE_SIZE));
    paint_tile_badge(ui, chrome, tile, rect);
    let text_at = egui::pos2(
        badge_at.x + BADGE_SIZE / 2.0 + 7.0,
        middle - name.size().y / 2.0,
    );
    let text_right = text_at.x + name.size().x;
    ui.painter().galley(text_at, name, egui::Color32::WHITE);
    if running {
        ui.painter()
            .circle_filled(egui::pos2(text_right + 11.0, middle), 4.0, RUNNING_DOT);
    }
}

fn name_line<'a>(ui: &egui::Ui, text: &'a str) -> Line<'a> {
    Line {
        text,
        font: egui::FontId::new(NAME_SIZE, crate::theme::medium_family(ui.ctx())),
        color: egui::Color32::WHITE,
        width: f32::INFINITY,
    }
}

fn paint_tile_badge(ui: &egui::Ui, chrome: &BrowserChrome<'_>, tile: &Tile<'_>, rect: egui::Rect) {
    let icon = chrome.site_icon(tile.url);
    if tile.kind == TileKind::Server && icon.is_none() {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(6), chrome.hue.swatch);
        let glyph = 0.6 * rect.width();
        let white = egui::Color32::WHITE;
        crate::ui::paint_icon(ui.painter(), rect.center(), glyph, Icon::Server, white);
        return;
    }
    let badge = Badge {
        center: rect.center(),
        size: rect.width(),
        site: url::display_parts(tile.url).0,
        name: tile.name(),
        icon,
    };
    paint_badge(ui.painter(), chrome.palette, &badge);
}

/// The Dev server on one line: its name, its address, a green dot while it runs.
fn server_row(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: &mut FavoritesView,
    tile: &Tile<'_>,
) -> Option<BrowserIntent> {
    let size = egui::vec2(ui.available_width(), SERVER_ROW_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let label = format!("Open {}", tile.name());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    let colors = BarColors::frame(&chrome.hue);
    let fill = if response.hovered() {
        colors.hover
    } else {
        with_alpha(egui::Color32::WHITE, GROUP_FILL_ALPHA)
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(CARD_RADIUS), fill);
    let middle = rect.center().y;
    let badge_at = egui::pos2(rect.left() + 12.0 + ROW_BADGE_SIZE / 2.0, middle);
    let badge = egui::Rect::from_center_size(badge_at, egui::Vec2::splat(ROW_BADGE_SIZE));
    paint_tile_badge(ui, chrome, tile, badge);
    let name_at = egui::pos2(badge.right() + 10.0, middle);
    let name_end = name_line(ui, tile.name()).paint(ui.painter(), name_at);
    let address = Line {
        text: url::display_parts(tile.url).0,
        font: egui::FontId::proportional(NAME_SIZE),
        color: colors.muted,
        width: rect.right() - name_end - 40.0,
    };
    address.paint(ui.painter(), egui::pos2(name_end + 8.0, middle));
    if chrome.server_running {
        let dot = egui::pos2(rect.right() - 18.0, middle);
        ui.painter().circle_filled(dot, 4.0, RUNNING_DOT);
    }
    let menu = tile_menu(&response, view, tile);
    menu.or_else(|| response.clicked().then_some(BrowserIntent::LoadServer))
}

/// A group's place: its column, and how far down it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    column: usize,
    top: f32,
}

/// Each group in turn goes under the shortest column.
fn stack(heights: &[f32], columns: usize) -> Vec<Place> {
    let mut bottoms = vec![0.0_f32; columns];
    heights
        .iter()
        .map(|height| {
            let shortest = (0..columns).min_by(|a, b| bottoms[*a].total_cmp(&bottoms[*b]));
            let column = shortest.unwrap_or(0);
            let top = bottoms[column];
            bottoms[column] = top + height + GAP;
            Place { column, top }
        })
        .collect()
}

/// Every group open on the page, in columns.
fn group_grid(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: &mut FavoritesView,
) -> Option<BrowserIntent> {
    let groups = groups(chrome);
    if groups.is_empty() {
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("Star a page to find it here, or import your favorites.")
                .size(HINT_SIZE)
                .color(BarColors::frame(&chrome.hue).secondary),
        );
        ui.add_space(GAP);
        return None;
    }
    let width = ui.available_width() + GAP;
    let columns = ((width / (GROUP_MIN_WIDTH + GAP)) as usize).clamp(1, groups.len());
    let step = width / columns as f32;
    let heights: Vec<f32> = groups
        .iter()
        .map(|group| GROUP_HEADING_HEIGHT + group.tiles.len() as f32 * ROW_HEIGHT + GROUP_PAD)
        .collect();
    let places = stack(&heights, columns);
    let bottoms = places.iter().zip(&heights);
    let height = bottoms
        .map(|(place, height)| place.top + height)
        .fold(0.0, f32::max);
    let (grid, _) = ui.allocate_exact_size(egui::vec2(width - GAP, height), egui::Sense::hover());
    let mut intent = None;
    for ((group, place), height) in groups.iter().zip(places).zip(heights) {
        let corner = grid.min + egui::vec2(place.column as f32 * step, place.top);
        let panel = egui::Rect::from_min_size(corner, egui::vec2(step - GAP, height));
        intent = intent.or(group_panel(ui, chrome, view, (group, panel)));
    }
    ui.add_space(GAP);
    intent
}

/// The group's name, then its pages, one a row.
fn group_panel(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: &mut FavoritesView,
    (group, panel): (&Group<'_>, egui::Rect),
) -> Option<BrowserIntent> {
    ui.painter().rect_filled(
        panel,
        egui::CornerRadius::same(CARD_RADIUS),
        with_alpha(egui::Color32::WHITE, GROUP_FILL_ALPHA),
    );
    let heading = panel.with_max_y(panel.top() + GROUP_HEADING_HEIGHT);
    paint_heading(ui, group, heading.shrink2(egui::vec2(12.0, 0.0)));
    let mut row = heading.shrink2(egui::vec2(GROUP_PAD, 0.0));
    row.max.y = row.min.y + ROW_HEIGHT;
    let mut intent = None;
    for (at, tile) in group.tiles.iter().enumerate() {
        let down = GROUP_HEADING_HEIGHT + at as f32 * ROW_HEIGHT;
        let row = row.translate(egui::vec2(0.0, down));
        intent = intent.or(page_row(ui, chrome, view, (tile, row)));
    }
    intent
}

fn paint_heading(ui: &mut egui::Ui, group: &Group<'_>, rect: egui::Rect) {
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    let response = ui.interact(rect, id, egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &group.name));
    if let Some(source) = group.source {
        response.on_hover_text(format!("From {}", source.name()));
    }
    let name = Line {
        width: rect.width(),
        ..name_line(ui, &group.name)
    };
    name.paint(ui.painter(), rect.left_center() + egui::vec2(0.0, 2.0));
}

/// One page, its icon and name: a click opens it, `Cmd`-click or a middle click
/// in a new tab; its right-click menu; its title edited in place while renamed.
fn page_row(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: &mut FavoritesView,
    (tile, row): (&Tile<'_>, egui::Rect),
) -> Option<BrowserIntent> {
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    let response = ui
        .interact(row, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_ui(|ui| preview(ui, chrome, tile));
    let name = tile.name();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    if !ui.is_rect_visible(row) {
        return None;
    }
    if response.hovered() {
        let hover = BarColors::frame(&chrome.hue).hover;
        ui.painter()
            .rect_filled(row, egui::CornerRadius::same(ROW_RADIUS), hover);
    }
    let badge_at = row.left_center() + egui::vec2(6.0 + ROW_BADGE_SIZE / 2.0, 0.0);
    let badge = egui::Rect::from_center_size(badge_at, egui::Vec2::splat(ROW_BADGE_SIZE));
    paint_tile_badge(ui, chrome, tile, badge);
    let text_left = badge.right() + 9.0;
    let renamed = view
        .renaming
        .as_ref()
        .is_some_and(|renaming| renaming.url == tile.url);
    if renamed {
        let field = row
            .with_min_x(text_left - 6.0)
            .shrink2(egui::vec2(0.0, 4.0));
        return rename_field(ui, &BarColors::toolbar(&chrome.hue), view, field);
    }
    let title = Line {
        font: egui::FontId::proportional(NAME_SIZE),
        width: row.right() - 6.0 - text_left,
        ..name_line(ui, name)
    };
    title.paint(ui.painter(), egui::pos2(text_left, row.center().y));
    let menu = tile_menu(&response, view, tile);
    if menu.is_some() {
        return menu;
    }
    let new_tab =
        response.middle_clicked() || (response.clicked() && ui.input(|i| i.modifiers.command));
    if new_tab {
        return Some(BrowserIntent::OpenInNewTab(tile.url.to_owned()));
    }
    response
        .clicked()
        .then(|| BrowserIntent::Open(tile.url.to_owned()))
}

/// The page's picture when one was taken, then its whole name and address.
fn preview(ui: &mut egui::Ui, chrome: &BrowserChrome<'_>, tile: &Tile<'_>) {
    ui.set_max_width(PREVIEW_SIZE.x);
    if let Some(texture) = chrome.page_shot(tile.url) {
        let (rect, _) = ui.allocate_exact_size(PREVIEW_SIZE, egui::Sense::hover());
        let frame = Frame {
            rect,
            radius: PREVIEW_RADIUS,
        };
        paint_from_top(ui, &frame, texture);
    }
    ui.label(egui::RichText::new(tile.name()).strong());
    ui.add(egui::Label::new(egui::RichText::new(tile.url).weak()).truncate());
}

/// Open, Open in New Tab, Copy URL, and for a favorite Rename… and Remove.
fn tile_menu(
    response: &egui::Response,
    view: &mut FavoritesView,
    tile: &Tile<'_>,
) -> Option<BrowserIntent> {
    let mut intent = None;
    egui::Popup::context_menu(response)
        .style(crate::theme::menu_style)
        .show(|ui| {
            if ui.button("Open").clicked() {
                intent = Some(match tile.kind {
                    TileKind::Server => BrowserIntent::LoadServer,
                    TileKind::Favorite | TileKind::Visit => {
                        BrowserIntent::Open(tile.url.to_owned())
                    }
                });
                ui.close();
            }
            if ui.button("Open in New Tab").clicked() {
                intent = Some(BrowserIntent::OpenInNewTab(tile.url.to_owned()));
                ui.close();
            }
            if ui.button("Copy URL").clicked() {
                ui.ctx().copy_text(tile.url.to_owned());
                ui.close();
            }
            if tile.kind != TileKind::Favorite {
                return;
            }
            ui.separator();
            if ui.button("Rename…").clicked() {
                view.renaming = Some(Renaming {
                    url: tile.url.to_owned(),
                    text: tile.name().to_owned(),
                    started: false,
                });
                ui.close();
            }
            if ui.button("Remove from Favorites").clicked() {
                intent = Some(BrowserIntent::RemoveFavorite(tile.url.to_owned()));
                ui.close();
            }
        });
    intent
}

/// The renamed title: focused with its text selected; `Enter` keeps it, `Esc`
/// or clicking away drops it.
fn rename_field(
    ui: &mut egui::Ui,
    colors: &BarColors,
    view: &mut FavoritesView,
    field: egui::Rect,
) -> Option<BrowserIntent> {
    let renaming = view.renaming.as_mut()?;
    let mut field_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(field)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    ink_text_input(&mut field_ui, colors);
    ui.painter()
        .rect_filled(field, egui::CornerRadius::same(6), colors.field);
    let output = egui::TextEdit::singleline(&mut renaming.text)
        .id(ui.id().with("rename_favorite"))
        .font(egui::FontId::proportional(NAME_SIZE))
        .text_color(colors.ink)
        .frame(egui::Frame::NONE)
        .desired_width(f32::INFINITY)
        .margin(egui::Margin::symmetric(6, 3))
        .show(&mut field_ui);
    if !std::mem::replace(&mut renaming.started, true) {
        output.response.request_focus();
        let mut state = output.state;
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(renaming.text.chars().count()),
            )));
        state.store(ui.ctx(), output.response.id);
        return None;
    }
    if !output.response.lost_focus() {
        return None;
    }
    let kept = ui.input(|i| i.key_pressed(egui::Key::Enter));
    let renaming = view.renaming.take()?;
    kept.then_some(BrowserIntent::RenameFavorite {
        url: renaming.url,
        title: renaming.text,
    })
}

/// The import under way or its outcome atop the page; `×` once it is over.
fn import_banner(ui: &mut egui::Ui, chrome: &BrowserChrome<'_>) -> Option<BrowserIntent> {
    let status = chrome.import;
    let line = import_status_line(status)?;
    let colors = BarColors::frame(&chrome.hue);
    let mut intent = None;
    let margin = egui::Margin {
        left: 14,
        right: 8,
        top: 8,
        bottom: 8,
    };
    egui::Frame::NONE
        .fill(colors.field)
        .corner_radius(egui::CornerRadius::same(BANNER_RADIUS))
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let icon = match status {
                    ImportStatus::Failed(..) => Icon::AlertCircle,
                    ImportStatus::Running(_) => Icon::Download,
                    _ => Icon::Check,
                };
                ui.label(
                    egui::RichText::new(icon.unicode().to_string())
                        .size(14.0)
                        .color(colors.ink),
                );
                let ended = !matches!(status, ImportStatus::Running(_));
                let room = ui.available_width() - if ended { DISMISS_SIZE + 8.0 } else { 0.0 };
                ui.allocate_ui_with_layout(
                    egui::vec2(room.max(0.0), DISMISS_SIZE),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let line = egui::RichText::new(line).size(13.0).color(colors.ink);
                        ui.add(egui::Label::new(line).wrap());
                    },
                );
                if ended && dismiss_button(ui, &colors).clicked() {
                    intent = Some(BrowserIntent::DismissImport);
                }
            });
            if matches!(
                status,
                ImportStatus::Failed(_, ImportError::NeedsFullDiskAccess)
            ) {
                ui.add_space(6.0);
                if ui.button("Open Privacy Settings").clicked() {
                    intent = Some(BrowserIntent::OpenDiskAccessSettings);
                }
            }
        });
    ui.add_space(14.0);
    intent
}

fn dismiss_button(ui: &mut egui::Ui, colors: &BarColors) -> egui::Response {
    let (rect, response, hovered) =
        crate::ui::clickable(ui, egui::vec2(DISMISS_SIZE, DISMISS_SIZE), true);
    if hovered {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(6), colors.hover);
    }
    crate::ui::paint_icon(ui.painter(), rect.center(), 13.0, Icon::X, colors.secondary);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Dismiss"));
    response
}

fn import_links(ui: &mut egui::Ui, chrome: &BrowserChrome<'_>, intents: &mut Vec<BrowserIntent>) {
    let colors = BarColors::frame(&chrome.hue);
    let running = matches!(chrome.import, ImportStatus::Running(_));
    for source in ImportSource::ALL {
        let text = egui::RichText::new(format!("Import from {}", source.name()))
            .size(12.0)
            .color(colors.secondary);
        let link = ui
            .add_enabled(!running, egui::Button::new(text).frame(false))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if link.clicked() {
            intents.push(BrowserIntent::Import(source));
        }
    }
}

fn import_status_line(status: &ImportStatus) -> Option<String> {
    Some(match status {
        ImportStatus::Idle => return None,
        ImportStatus::Running(source) => format!("Importing from {}…", source.name()),
        ImportStatus::Done(report) => {
            let mut line = format!(
                "Imported from {}: {} favorites, {} pages of history, {} cookies.",
                report.source.name(),
                report.favorites,
                report.history,
                report.cookies
            );
            if let Some(reason) = &report.cookies_skipped {
                line.push_str(&format!(" Cookies skipped: {reason}."));
            }
            line
        }
        ImportStatus::Failed(source, ImportError::NotFound) => {
            format!("No {} data found.", source.name())
        }
        ImportStatus::Failed(source, ImportError::NeedsFullDiskAccess) => format!(
            "{}'s data needs Full Disk Access for helm (System Settings › Privacy & Security).",
            source.name()
        ),
        ImportStatus::Failed(source, ImportError::Failed(reason)) => {
            format!("{} import failed: {reason}", source.name())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_goes_under_the_shortest_column() {
        let places = stack(&[100.0, 300.0, 50.0, 40.0], 2);
        let expected = [(0, 0.0), (1, 0.0), (0, 112.0), (0, 174.0)];
        assert_eq!(places, expected.map(|(column, top)| Place { column, top }));
    }

    #[test]
    fn the_cards_beside_the_lead_one_leave_no_hole() {
        for width in [528.0, 1088.0] {
            for count in 1..=5 {
                let rects = card_rects(width, count);
                let covered: f32 = rects.iter().map(|rect| rect.expand(GAP / 2.0).area()).sum();
                let block = (width + GAP) * (rects[0].height() + GAP);
                assert_eq!(rects.len(), count);
                assert!((covered - block).abs() < 1.0, "{count} cards at {width}");
            }
        }
    }
}
