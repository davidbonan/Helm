//! Start page of the browser (specs/browser.md §7, §9): the open pages as cards,
//! the favorites as piles of their pages, one pile opened at a time.

use lucide_icons::Icon;

use crate::browser::favicons;
use crate::browser::import::{ImportError, ImportSource, ImportStatus};
use crate::browser::sections::{Entry, Section};
use crate::browser::url;
use crate::ui::browser_address::ink_text_input;
use crate::ui::browser_badge::{paint_badge, Badge, Line};
use crate::ui::browser_colors::BarColors;
use crate::ui::browser_panel::{
    toolbar_button, BrowserChrome, BrowserIntent, TabStrip, TabSummary, ToolButton,
};
use crate::ui::browser_picture::{paint_picture, Frame, Picture};

const PAD: f32 = 10.0;
const PAD_TOP: f32 = 12.0;
const GAP: f32 = 12.0;
/// From this width on, the lead card stands beside the others.
pub(super) const WIDE_FROM: f32 = 760.0;
const LEAD_HEIGHT: f32 = 204.0;
const CARD_HEIGHT: f32 = 118.0;
const WIDE_CARD_HEIGHT: f32 = 150.0;
/// The lead card's share of the width, beside two columns of others.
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
const PILE_MIN_WIDTH: f32 = 130.0;
const PILE_HEIGHT: f32 = 126.0;
const PILE_PAGE_SIZE: egui::Vec2 = egui::vec2(104.0, 70.0);
const PILE_PAGE_RADIUS: u8 = 9;
const PILES_PER_ROW: std::ops::RangeInclusive<usize> = 2..=8;
const TILE_MIN_WIDTH: f32 = 150.0;
const TILE_PICTURE_HEIGHT: f32 = 108.0;
const TILE_CAPTION_HEIGHT: f32 = 27.0;
const TILE_ROW_GAP: f32 = 16.0;
const TITLE_SIZE: f32 = 19.0;
const HINT_SIZE: f32 = 13.0;
const BANNER_RADIUS: u8 = 12;
const SCROLL_BAR_WIDTH: f32 = 6.0;
const DISMISS_SIZE: f32 = 24.0;
const DEV_SERVER: &str = "Dev server";
pub const CLOSE_PILE_LABEL: &str = "Back to all pages";

/// What the start page keeps per tab, besides the library (browser.md §7).
#[derive(Debug, Default)]
pub struct FavoritesView {
    /// The pile opened.
    pub opened: Option<Section>,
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
    fn of(entry: &Entry<'a>) -> Self {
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

    /// Its title, else its host.
    fn name(&self) -> &'a str {
        if self.title.trim().is_empty() {
            url::display_parts(self.url).0
        } else {
            self.title
        }
    }
}

/// A section with pages in it, as the wall names it.
struct Pile {
    section: Section,
    name: String,
    /// The browser it was imported from.
    source: Option<ImportSource>,
    count: usize,
}

/// This project, Starred, the imported folders in tree order, then the pages
/// visited most; the empty ones left out.
fn piles(chrome: &BrowserChrome<'_>) -> Vec<Pile> {
    let own = |section: Section, name: &str| Pile {
        count: chrome.library.section(&section, chrome.project).len(),
        section,
        name: name.to_owned(),
        source: None,
    };
    let folders = chrome
        .library
        .imported_groups()
        .into_iter()
        .flat_map(|group| {
            group.rows.into_iter().map(move |row| Pile {
                section: row.section,
                name: row.name.unwrap_or_else(|| "Unsorted".to_owned()),
                source: group.source,
                count: row.count,
            })
        });
    [
        own(Section::Project, "This project"),
        own(Section::Starred, "Starred"),
    ]
    .into_iter()
    .chain(folders)
    .chain([own(Section::Frequent, "Frequently visited")])
    .filter(|pile| pile.count > 0)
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
                let piles = piles(chrome);
                let opened = view
                    .opened
                    .as_ref()
                    .and_then(|section| piles.iter().find(|pile| pile.section == *section));
                match opened {
                    Some(pile) => opened_pile(ui, chrome, view, pile, &mut intents),
                    None => wall(ui, chrome, view, &Wall { strip, piles }, &mut intents),
                }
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

struct Wall<'a> {
    strip: Option<&'a TabStrip>,
    piles: Vec<Pile>,
}

/// The open pages' cards, the piles, then the imports.
fn wall(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: &mut FavoritesView,
    wall: &Wall<'_>,
    intents: &mut Vec<BrowserIntent>,
) {
    let cards = cards(chrome, wall.strip);
    if !cards.is_empty() {
        intents.extend(card_grid(ui, chrome, view, &cards));
        ui.add_space(20.0);
    }
    if wall.piles.is_empty() {
        let colors = BarColors::frame(&chrome.hue);
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("Star a page to find it here, or import your favorites.")
                .size(HINT_SIZE)
                .color(colors.secondary),
        );
    }
    let width = ui.available_width();
    let per_row =
        ((width / PILE_MIN_WIDTH) as usize).clamp(*PILES_PER_ROW.start(), *PILES_PER_ROW.end());
    let size = egui::vec2(width / per_row as f32, PILE_HEIGHT);
    for row in wall.piles.chunks(per_row) {
        ui.horizontal(|ui| {
            for pile in row {
                if pile_widget(ui, chrome, pile, size).clicked() {
                    view.opened = Some(pile.section.clone());
                }
            }
        });
    }
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        import_links(ui, chrome, intents);
    });
}

/// A page open in the browser, or the Dev server to open.
struct Card<'a> {
    tile: Tile<'a>,
    tab: Option<OpenTab<'a>>,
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

/// Where each card sits from the grid's top-left corner: a lead one, then two
/// columns under it, or beside it in a wide panel.
fn card_rects(width: f32, count: usize) -> Vec<egui::Rect> {
    let cell = |left: f32, top: f32, width: f32, height: f32| {
        egui::Rect::from_min_size(egui::pos2(left, top), egui::vec2(width, height))
    };
    if width < WIDE_FROM {
        let column = (width - GAP) / 2.0;
        let lead = cell(0.0, 0.0, width, LEAD_HEIGHT);
        let others = (0..count.saturating_sub(1)).map(|at| {
            let top = LEAD_HEIGHT + GAP + (at / 2) as f32 * (CARD_HEIGHT + GAP);
            cell((at % 2) as f32 * (column + GAP), top, column, CARD_HEIGHT)
        });
        return std::iter::once(lead).chain(others).take(count).collect();
    }
    let step = WIDE_CARD_HEIGHT + GAP;
    let lead_width = (width - 2.0 * GAP) * WIDE_LEAD_SHARE;
    let beside = (width - lead_width - 2.0 * GAP) / 2.0;
    let quarter = (width - 3.0 * GAP) / 4.0;
    let lead = cell(0.0, 0.0, lead_width, 2.0 * WIDE_CARD_HEIGHT + GAP);
    let others = (0..count.saturating_sub(1)).map(|at| match at {
        0..4 => {
            let left = lead_width + GAP + (at % 2) as f32 * (beside + GAP);
            cell(left, (at / 2) as f32 * step, beside, WIDE_CARD_HEIGHT)
        }
        _ => {
            let (row, column) = ((at - 4) / 4 + 2, (at - 4) % 4);
            let left = column as f32 * (quarter + GAP);
            cell(left, row as f32 * step, quarter, WIDE_CARD_HEIGHT)
        }
    });
    std::iter::once(lead).chain(others).take(count).collect()
}

/// Where the open tabs' cards were last drawn, by tab: a page zooms out of its
/// card and back into it.
#[derive(Clone, Default)]
pub(super) struct TabCards(Vec<(usize, egui::Rect)>);

impl TabCards {
    fn id(chrome: &BrowserChrome<'_>) -> egui::Id {
        egui::Id::new(("browser_tab_cards", chrome.worktree))
    }

    pub(super) fn card_of(
        ctx: &egui::Context,
        chrome: &BrowserChrome<'_>,
        tab: usize,
    ) -> Option<egui::Rect> {
        let cards: Self = ctx.data(|data| data.get_temp(Self::id(chrome)))?;
        cards
            .0
            .into_iter()
            .find_map(|(index, rect)| (index == tab).then_some(rect))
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
    let mut placed = TabCards::default();
    let mut intent = None;
    for (at, (card, rect)) in cards.iter().zip(rects).enumerate() {
        let rect = rect.translate(grid.min.to_vec2());
        if let Some(tab) = card.tab {
            placed.0.push((tab.index, rect));
        }
        intent = intent.or_else(|| card_widget(ui, chrome, view, (at, card, rect)));
    }
    ui.data_mut(|data| data.insert_temp(TabCards::id(chrome), placed));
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
            angle: 0.0,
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
    if tile.kind == TileKind::Server && chrome.site_icon(tile.url).is_none() {
        let rect = egui::Rect::from_center_size(badge_at, egui::Vec2::splat(BADGE_SIZE));
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(6), chrome.hue.swatch);
        crate::ui::paint_icon(
            ui.painter(),
            badge_at,
            12.0,
            Icon::Server,
            egui::Color32::WHITE,
        );
    } else {
        paint_tile_badge(ui, chrome, tile, badge_at);
    }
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

fn paint_tile_badge(
    ui: &egui::Ui,
    chrome: &BrowserChrome<'_>,
    tile: &Tile<'_>,
    center: egui::Pos2,
) {
    let badge = Badge {
        center,
        size: BADGE_SIZE,
        site: url::display_parts(tile.url).0,
        name: tile.name(),
        icon: chrome.site_icon(tile.url),
    };
    paint_badge(ui.painter(), chrome.palette, &badge);
}

/// How a page of a pile lies, at rest and fanned out under the pointer.
struct Lay {
    angle: [f32; 2],
    offset: [egui::Vec2; 2],
}

/// The two pages behind, then the one on top.
const PILE_LAYS: [Lay; 3] = [
    Lay {
        angle: [-0.14, -0.244],
        offset: [egui::vec2(-6.0, 3.0), egui::vec2(-20.0, 6.0)],
    },
    Lay {
        angle: [0.105, 0.227],
        offset: [egui::vec2(6.0, 1.0), egui::vec2(20.0, 5.0)],
    },
    Lay {
        angle: [0.0, 0.0],
        offset: [egui::Vec2::ZERO, egui::vec2(0.0, -7.0)],
    },
];

/// A section as a pile of its first pages, its name and count under it.
fn pile_widget(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    pile: &Pile,
    size: egui::Vec2,
) -> egui::Response {
    let (cell, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &pile.name));
    let entries = chrome.library.section(&pile.section, chrome.project);
    let hover = hover_progress(ui, &response);
    let page_center = egui::pos2(cell.center().x, cell.top() + 12.0 + PILE_PAGE_SIZE.y / 2.0);
    let on_top = PILE_LAYS.len() - 1;
    let behind = (0..on_top).zip(entries.iter().skip(1));
    for (lay, entry) in behind.chain(std::iter::once(on_top).zip(entries.first())) {
        let Lay { angle, offset } = &PILE_LAYS[lay];
        let picture = Picture {
            frame: Frame {
                rect: egui::Rect::from_center_size(
                    page_center + offset[0] + (offset[1] - offset[0]) * hover,
                    PILE_PAGE_SIZE,
                ),
                radius: PILE_PAGE_RADIUS,
                angle: egui::lerp(angle[0]..=angle[1], hover),
            },
            url: entry.url,
            name: Tile::of(entry).name(),
            snapshot: None,
        };
        paint_picture(ui, chrome, &picture);
    }
    let count = Line {
        text: &pile.count.to_string(),
        font: egui::FontId::proportional(NAME_SIZE),
        color: BarColors::frame(&chrome.hue).secondary,
        width: f32::INFINITY,
    };
    let count = count.galley(ui.painter());
    let name = Line {
        width: cell.width() - 12.0 - count.size().x,
        ..name_line(ui, &pile.name)
    }
    .galley(ui.painter());
    let middle = cell.bottom() - 17.0;
    let left = cell.center().x - (name.size().x + 4.0 + count.size().x) / 2.0;
    let count_left = left + name.size().x + 4.0;
    for (galley, x) in [(name, left), (count, count_left)] {
        let at = egui::pos2(x, middle - galley.size().y / 2.0);
        ui.painter().galley(at, galley, egui::Color32::WHITE);
    }
    response
}

/// The pile's name and count under a way back, then its pages.
fn opened_pile(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: &mut FavoritesView,
    pile: &Pile,
    intents: &mut Vec<BrowserIntent>,
) {
    let colors = BarColors::frame(&chrome.hue);
    let mut closed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let back = ToolButton::new(Icon::ArrowLeft, CLOSE_PILE_LABEL, true);
        closed = toolbar_button(ui, &colors, &back).clicked();
        let medium = crate::theme::medium_family(ui.ctx());
        ui.label(
            egui::RichText::new(&pile.name)
                .font(egui::FontId::new(TITLE_SIZE, medium))
                .color(colors.ink),
        );
        ui.label(
            egui::RichText::new(pile.count.to_string())
                .size(TITLE_SIZE)
                .color(colors.secondary),
        );
        if let Some(source) = pile.source {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!("From {}", source.name()))
                        .size(12.0)
                        .color(colors.muted),
                );
            });
        }
    });
    ui.add_space(10.0);
    let entries = chrome.library.section(&pile.section, chrome.project);
    let tiles: Vec<Tile<'_>> = entries.iter().map(Tile::of).collect();
    let width = ui.available_width();
    let columns = ((width + GAP) / (TILE_MIN_WIDTH + GAP)).floor().max(1.0);
    let tile_width = ((width - (columns - 1.0) * GAP) / columns).floor();
    for row in tiles.chunks(columns as usize) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for tile in row {
                intents.extend(tile_widget(ui, chrome, view, (tile, tile_width)));
            }
        });
        ui.add_space(TILE_ROW_GAP);
    }
    if closed {
        view.opened = None;
        view.renaming = None;
    }
}

/// One page of the opened pile: a click opens it, `Cmd`-click or a middle click in
/// a new tab; its right-click menu; its title edited in place while renamed.
fn tile_widget(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: &mut FavoritesView,
    (tile, width): (&Tile<'_>, f32),
) -> Option<BrowserIntent> {
    let size = egui::vec2(width, TILE_PICTURE_HEIGHT + TILE_CAPTION_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tile.url);
    let name = tile.name();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    let hover = hover_progress(ui, &response);
    let place = rect.with_max_y(rect.top() + TILE_PICTURE_HEIGHT);
    let picture = Picture {
        frame: Frame {
            rect: egui::Rect::from_center_size(
                place.center(),
                place.size() * (1.0 + CARD_HOVER_SCALE * hover),
            ),
            radius: CARD_RADIUS,
            angle: 0.0,
        },
        url: tile.url,
        name,
        snapshot: None,
    };
    paint_picture(ui, chrome, &picture);
    let middle = rect.bottom() - BADGE_SIZE / 2.0;
    paint_tile_badge(
        ui,
        chrome,
        tile,
        egui::pos2(rect.left() + BADGE_SIZE / 2.0, middle),
    );
    let text_left = rect.left() + BADGE_SIZE + 7.0;
    let renamed = view
        .renaming
        .as_ref()
        .is_some_and(|renaming| renaming.url == tile.url);
    if renamed {
        let field = egui::Rect::from_x_y_ranges(
            text_left..=rect.right(),
            (middle - 11.0)..=(middle + 11.0),
        );
        return rename_field(ui, &BarColors::toolbar(&chrome.hue), view, field);
    }
    let title = Line {
        width: rect.right() - text_left,
        ..name_line(ui, name)
    };
    title.paint(ui.painter(), egui::pos2(text_left, middle));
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
