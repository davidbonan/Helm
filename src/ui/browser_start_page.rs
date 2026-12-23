//! Start page of the browser (specs/browser.md §7, §9): the room of its search,
//! the sites visited most, then every favorite under its folder's name.

use lucide_icons::Icon;

use crate::browser::favicons::site_of;
use crate::browser::import::{ImportError, ImportSource, ImportStatus};
use crate::browser::sections::{Entry, Section};
use crate::browser::url;
use crate::theme::blend;
use crate::ui::browser_address::{ink_text_input, SEARCH_HEIGHT};
use crate::ui::browser_badge::{paint_badge, Badge, Line};
use crate::ui::browser_colors::BarColors;
use crate::ui::browser_panel::{BrowserChrome, BrowserIntent, TabStrip};
use crate::ui::browser_picture::{paint_from_top, Frame};

/// From this width on, the page breathes: wider margins, the search centered.
const WIDE_FROM: f32 = 760.0;
const NARROW_UNDER: f32 = 440.0;
const SEARCH_MAX_WIDTH: f32 = 680.0;
const GAP: f32 = 16.0;
const HOVER_TIME: f32 = 0.16;
const RUNNING_DOT: egui::Color32 = egui::Color32::from_rgb(53, 200, 120);
const NAME_SIZE: f32 = 13.0;
const SITE_WIDTH: f32 = 80.0;
const SITE_HEIGHT: f32 = 73.0;
const SITE_ICON_SIZE: f32 = 48.0;
const SITE_NAME_SIZE: f32 = 12.0;
/// Between two sites at least, and at most once they no longer fill the row.
const SITE_GAP_MIN: f32 = 5.0;
const SITE_STEP_MAX: f32 = 112.0;
const SITES_MAX: usize = 8;
const SITE_LIFT: f32 = 2.0;
const SERVER_LIFT: f32 = 0.13;
const GROUP_PAD: f32 = 8.0;
const GROUP_HEADING_HEIGHT: f32 = 26.0;
const GROUP_MIN_WIDTH: f32 = 210.0;
const GROUP_MAX_WIDTH: f32 = 300.0;
const GROUP_GAP: f32 = 22.0;
const ROW_HEIGHT: f32 = 30.0;
const ROW_RADIUS: u8 = 8;
const ROW_BADGE_SIZE: f32 = 18.0;
const PREVIEW_SIZE: egui::Vec2 = egui::vec2(200.0, 125.0);
const PREVIEW_RADIUS: u8 = 6;
const BANNER_RADIUS: u8 = 12;
const SCROLL_BAR_WIDTH: f32 = 6.0;
const DISMISS_SIZE: f32 = 24.0;
const IMPORT_HEIGHT: f32 = 44.0;
const DEV_SERVER: &str = "Dev server";
const EMPTY_HINT: &str =
    "Star a page to keep it here, or bring your favorites, history and cookies over.";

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

impl<'a> From<Entry<'a>> for Tile<'a> {
    fn from(entry: Entry<'a>) -> Self {
        Self {
            title: entry.title,
            url: entry.url,
            kind: if entry.favorite {
                TileKind::Favorite
            } else {
                TileKind::Visit
            },
        }
    }
}

/// This project, Starred, then the imported folders in tree order; the empty ones
/// left out.
fn groups<'a>(chrome: &BrowserChrome<'a>) -> Vec<Group<'a>> {
    let library = chrome.library;
    let tiles = |section: &Section| -> Vec<Tile<'a>> {
        let entries = library.section(section, chrome.project);
        entries.into_iter().map(Tile::from).collect()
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
    .filter(|group| !group.tiles.is_empty())
    .collect()
}

/// The Dev server, then the sites visited most, its own not twice.
fn sites<'a>(chrome: &BrowserChrome<'a>, count: usize) -> Vec<Tile<'a>> {
    let server = chrome.server.map(|url| Tile {
        title: DEV_SERVER,
        url,
        kind: TileKind::Server,
    });
    let server_site = chrome.server.and_then(site_of);
    let visited = chrome
        .library
        .frequent_sites()
        .filter(|entry| server_site.is_none() || site_of(entry.url) != server_site)
        .map(Tile::from);
    server.into_iter().chain(visited).take(count).collect()
}

/// What the start page is drawn from.
pub(crate) struct StartPage<'a> {
    pub(crate) chrome: &'a BrowserChrome<'a>,
    /// The panel's tabs, the page filling its card; none in a split half, whose
    /// toolbar holds the address.
    pub(crate) strip: Option<&'a TabStrip>,
    /// The search takes the keyboard: back to the top, where it stands.
    pub(crate) to_top: bool,
}

pub(crate) struct StartPageOutput {
    pub(crate) intents: Vec<BrowserIntent>,
    /// The room kept for the search, when the page holds it.
    pub(crate) search: Option<egui::Rect>,
}

struct Margins {
    side: f32,
    top: f32,
    /// Above the folders.
    folders: f32,
}

impl Margins {
    fn of(width: f32) -> Self {
        if width >= WIDE_FROM {
            return Self {
                side: 48.0,
                top: 64.0,
                folders: 56.0,
            };
        }
        Self {
            side: if width < NARROW_UNDER { 12.0 } else { 24.0 },
            top: 36.0,
            folders: 36.0,
        }
    }
}

/// The start page fills `ui`'s rect; what the user asked of it.
pub(crate) fn start_page(
    ui: &mut egui::Ui,
    page: &StartPage<'_>,
    view: &mut FavoritesView,
) -> StartPageOutput {
    let chrome = page.chrome;
    let mut output = StartPageOutput {
        intents: Vec::new(),
        search: None,
    };
    ink_scroll_bar(ui, BarColors::start_page(&chrome.hue).disabled);
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(ui.id().with("start_page"))
        .auto_shrink([false, false]);
    if page.to_top {
        scroll = scroll.vertical_scroll_offset(0.0);
    }
    scroll.show(ui, |ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let margins = Margins::of(ui.available_width());
        let inner = ui.available_width() - 2.0 * margins.side;
        let column = inner.min(SEARCH_MAX_WIDTH);
        ui.add_space(margins.top);
        if page.strip.is_some() {
            output.search = Some(centered(ui, egui::vec2(column, SEARCH_HEIGHT)));
            ui.add_space(32.0);
        }
        if let Some(line) = import_status_line(chrome.import) {
            let banner = in_column(ui, column, |ui| import_banner(ui, chrome, line));
            output.intents.extend(banner);
        }
        output.intents.extend(site_row(ui, page, view, column));
        let groups = groups(chrome);
        ui.add_space(margins.folders);
        if groups.is_empty() {
            output.intents.extend(import_offer(ui, chrome));
        } else {
            let folders = group_grid(ui, page, view, (&groups, inner));
            output.intents.extend(folders);
        }
        ui.add_space(margins.side.max(GAP));
    });
    output
}

/// A `size` rect centered on the page, its height taken from the flow.
fn centered(ui: &mut egui::Ui, size: egui::Vec2) -> egui::Rect {
    let line = egui::vec2(ui.available_width(), size.y);
    let (line, _) = ui.allocate_exact_size(line, egui::Sense::hover());
    egui::Rect::from_center_size(line.center(), size)
}

fn in_column<R>(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let side = (ui.available_width() - width) / 2.0;
    ui.horizontal_top(|ui| {
        ui.add_space(side);
        ui.vertical(|ui| {
            ui.set_width(width);
            add(ui)
        })
        .inner
    })
    .inner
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

/// The Dev server and the sites visited most, on one line, as many as fit.
fn site_row(
    ui: &mut egui::Ui,
    page: &StartPage<'_>,
    view: &mut FavoritesView,
    width: f32,
) -> Option<BrowserIntent> {
    let fitting = ((width + SITE_GAP_MIN) / (SITE_WIDTH + SITE_GAP_MIN)) as usize;
    let sites = sites(page.chrome, fitting.min(SITES_MAX));
    let steps = sites.len().checked_sub(1)? as f32;
    let step = ((width - SITE_WIDTH) / steps.max(1.0)).min(SITE_STEP_MAX);
    let row = centered(ui, egui::vec2(SITE_WIDTH + steps * step, SITE_HEIGHT));
    let mut intent = None;
    for (at, tile) in sites.iter().enumerate() {
        let corner = row.min + egui::vec2(at as f32 * step, 0.0);
        let rect = egui::Rect::from_min_size(corner, egui::vec2(SITE_WIDTH, SITE_HEIGHT));
        intent = intent.or(site_button(ui, page, view, (tile, rect)));
    }
    intent
}

/// One site: its icon, lifted on hover, over its name.
fn site_button(
    ui: &mut egui::Ui,
    page: &StartPage<'_>,
    view: &mut FavoritesView,
    (tile, rect): (&Tile<'_>, egui::Rect),
) -> Option<BrowserIntent> {
    let chrome = page.chrome;
    let response = tile_response(ui, chrome, tile, rect);
    let colors = BarColors::start_page(&chrome.hue);
    let lift = SITE_LIFT * hover_progress(ui, &response);
    let icon = egui::Rect::from_center_size(
        rect.center_top() + egui::vec2(0.0, SITE_ICON_SIZE / 2.0 - lift),
        egui::Vec2::splat(SITE_ICON_SIZE),
    );
    paint_tile_badge(ui, chrome, tile, icon);
    if tile.kind == TileKind::Server && chrome.server_running {
        let dot = icon.right_bottom() - egui::vec2(3.0, 3.0);
        ui.painter().circle_filled(dot, 8.0, colors.fill);
        ui.painter().circle_filled(dot, 5.0, RUNNING_DOT);
    }
    let ink = if response.hovered() {
        colors.ink
    } else {
        colors.secondary
    };
    let name = Line {
        text: tile.name(),
        font: egui::FontId::proportional(SITE_NAME_SIZE),
        color: ink,
        width: SITE_WIDTH,
    }
    .galley(ui.painter());
    let left = rect.center().x - name.size().x / 2.0;
    let top = rect.bottom() - 8.0 - name.size().y / 2.0;
    ui.painter().galley(egui::pos2(left, top), name, ink);
    let menu = tile_menu(&response, view, tile);
    menu.or_else(|| opened(ui, &response, page, tile))
}

/// The area a page answers in: its name to assistive tech, its preview on hover.
fn tile_response(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    tile: &Tile<'_>,
    rect: egui::Rect,
) -> egui::Response {
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    let response = ui
        .interact(rect, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_ui(|ui| preview(ui, chrome, tile));
    let name = tile.name();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    response
}

/// A click opens the page, `Cmd`-click or a middle click in a new tab; the Dev
/// server's own tab is shown when it has one.
fn opened(
    ui: &egui::Ui,
    response: &egui::Response,
    page: &StartPage<'_>,
    tile: &Tile<'_>,
) -> Option<BrowserIntent> {
    let in_new_tab =
        response.middle_clicked() || (response.clicked() && ui.input(|i| i.modifiers.command));
    if in_new_tab {
        return Some(BrowserIntent::OpenInNewTab(tile.url.to_owned()));
    }
    if !response.clicked() {
        return None;
    }
    if tile.kind != TileKind::Server {
        return Some(BrowserIntent::Open(tile.url.to_owned()));
    }
    let site = site_of(tile.url);
    let own_tab = page.strip.and_then(|strip| {
        let mut tabs = strip.tabs.iter();
        tabs.position(|tab| site_of(&tab.url).is_some_and(|open| Some(open) == site))
    });
    Some(own_tab.map_or(BrowserIntent::LoadServer, BrowserIntent::SelectTab))
}

fn hover_progress(ui: &egui::Ui, response: &egui::Response) -> f32 {
    ui.ctx().animate_bool_with_time_and_easing(
        response.id.with("hover"),
        response.hovered(),
        HOVER_TIME,
        egui::emath::easing::cubic_out,
    )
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
        let radius = egui::CornerRadius::same((0.27 * rect.width()).round() as u8);
        let server_fill = blend(chrome.hue.frame, egui::Color32::WHITE, SERVER_LIFT);
        ui.painter().rect_filled(rect, radius, server_fill);
        let glyph = 0.5 * rect.width();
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
            bottoms[column] = top + height + GROUP_GAP;
            Place { column, top }
        })
        .collect()
}

/// The folders open on the page, in columns centered in `width`.
fn group_grid(
    ui: &mut egui::Ui,
    page: &StartPage<'_>,
    view: &mut FavoritesView,
    (groups, width): (&[Group<'_>], f32),
) -> Option<BrowserIntent> {
    let fitting = ((width + GAP) / (GROUP_MIN_WIDTH + GAP)) as usize;
    let columns = fitting.clamp(1, groups.len());
    let step = ((width + GAP) / columns as f32).min(GROUP_MAX_WIDTH + GAP);
    let heights: Vec<f32> = groups
        .iter()
        .map(|group| GROUP_HEADING_HEIGHT + group.tiles.len() as f32 * ROW_HEIGHT)
        .collect();
    let places = stack(&heights, columns);
    let height = places
        .iter()
        .zip(&heights)
        .map(|(place, height)| place.top + height)
        .fold(0.0, f32::max);
    let grid = centered(ui, egui::vec2(columns as f32 * step - GAP, height));
    let mut intent = None;
    for ((group, place), height) in groups.iter().zip(places).zip(heights) {
        let corner = grid.min + egui::vec2(place.column as f32 * step, place.top);
        let area = egui::Rect::from_min_size(corner, egui::vec2(step - GAP, height));
        intent = intent.or(folder(ui, page, view, (group, area)));
    }
    intent
}

/// The group's name, then its pages, one a row.
fn folder(
    ui: &mut egui::Ui,
    page: &StartPage<'_>,
    view: &mut FavoritesView,
    (group, area): (&Group<'_>, egui::Rect),
) -> Option<BrowserIntent> {
    let heading = area.with_max_y(area.top() + GROUP_HEADING_HEIGHT);
    paint_heading(ui, group, heading.shrink2(egui::vec2(GROUP_PAD, 0.0)));
    let first = area.with_max_y(area.top() + ROW_HEIGHT);
    let mut intent = None;
    for (at, tile) in group.tiles.iter().enumerate() {
        let down = GROUP_HEADING_HEIGHT + at as f32 * ROW_HEIGHT;
        let row = first.translate(egui::vec2(0.0, down));
        intent = intent.or(page_row(ui, page, view, (tile, row)));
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

/// One page, its icon and name; its title edited in place while renamed.
fn page_row(
    ui: &mut egui::Ui,
    page: &StartPage<'_>,
    view: &mut FavoritesView,
    (tile, row): (&Tile<'_>, egui::Rect),
) -> Option<BrowserIntent> {
    let chrome = page.chrome;
    let response = tile_response(ui, chrome, tile, row);
    if !ui.is_rect_visible(row) {
        return None;
    }
    let colors = BarColors::start_page(&chrome.hue);
    let mut ink = colors.secondary;
    if response.hovered() {
        ink = colors.ink;
        ui.painter()
            .rect_filled(row, egui::CornerRadius::same(ROW_RADIUS), colors.hover);
    }
    let badge_at = row.left_center() + egui::vec2(GROUP_PAD + ROW_BADGE_SIZE / 2.0, 0.0);
    let badge = egui::Rect::from_center_size(badge_at, egui::Vec2::splat(ROW_BADGE_SIZE));
    paint_tile_badge(ui, chrome, tile, badge);
    let text_left = badge.right() + 10.0;
    let renamed = view
        .renaming
        .as_ref()
        .is_some_and(|renaming| renaming.url == tile.url);
    if renamed {
        let field = row
            .with_min_x(text_left - 6.0)
            .shrink2(egui::vec2(0.0, 3.0));
        return rename_field(ui, &BarColors::toolbar(&chrome.hue), view, field);
    }
    let title = Line {
        text: tile.name(),
        font: egui::FontId::proportional(NAME_SIZE),
        color: ink,
        width: row.right() - GROUP_PAD - text_left,
    };
    title.paint(ui.painter(), egui::pos2(text_left, row.center().y));
    let menu = tile_menu(&response, view, tile);
    menu.or_else(|| opened(ui, &response, page, tile))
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

/// The import under way or its outcome; `×` once it is over.
fn import_banner(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    line: String,
) -> Option<BrowserIntent> {
    let status = chrome.import;
    let colors = BarColors::start_page(&chrome.hue);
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
    ui.add_space(24.0);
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

/// Without any favorite: how to get some.
fn import_offer(ui: &mut egui::Ui, chrome: &BrowserChrome<'_>) -> Option<BrowserIntent> {
    let colors = BarColors::start_page(&chrome.hue);
    let running = matches!(chrome.import, ImportStatus::Running(_));
    let mut picked = None;
    in_column(ui, ui.available_width().min(380.0), |ui| {
        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
            let hint = egui::RichText::new(EMPTY_HINT)
                .size(14.0)
                .color(colors.secondary);
            ui.add(egui::Label::new(hint).halign(egui::Align::Center).wrap());
        });
        ui.add_space(18.0);
        let half = (ui.available_width() - 10.0) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for source in ImportSource::ALL {
                let button = ImportButton {
                    source,
                    width: half,
                    enabled: !running,
                };
                if button.show(ui, chrome).clicked() {
                    picked = Some(BrowserIntent::Import(source));
                }
            }
        });
    });
    picked
}

struct ImportButton {
    source: ImportSource,
    width: f32,
    enabled: bool,
}

impl ImportButton {
    fn show(&self, ui: &mut egui::Ui, chrome: &BrowserChrome<'_>) -> egui::Response {
        let colors = BarColors::start_page(&chrome.hue);
        let size = egui::vec2(self.width, IMPORT_HEIGHT);
        let (rect, response, hovered) = crate::ui::clickable(ui, size, self.enabled);
        let fill = if hovered {
            blend(colors.field, egui::Color32::WHITE, 0.12)
        } else {
            colors.field
        };
        let ink = if self.enabled {
            colors.ink
        } else {
            colors.disabled
        };
        let radius = egui::CornerRadius::same((IMPORT_HEIGHT / 2.0) as u8);
        ui.painter().rect_filled(rect, radius, fill);
        let label = import_label(self.source);
        let font = egui::FontId::new(NAME_SIZE, crate::theme::medium_family(ui.ctx()));
        let center = egui::Align2::CENTER_CENTER;
        ui.painter().text(rect.center(), center, &label, font, ink);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, self.enabled, &label)
        });
        response
    }
}

pub(super) fn import_label(source: ImportSource) -> String {
    format!("Import from {}", source.name())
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
        let expected = [(0, 0.0), (1, 0.0), (0, 122.0), (0, 194.0)];
        assert_eq!(places, expected.map(|(column, top)| Place { column, top }));
    }
}
