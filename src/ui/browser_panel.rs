//! Browser sidebar content (specs/browser.md §3, §4, §8): the tab row on the
//! worktree's color, then the start page, or the page's card — toolbar, find bar,
//! page area (where the native view is placed, over the page's last snapshot).

use std::collections::HashMap;
use std::path::PathBuf;

use lucide_icons::Icon;

use crate::browser::dialog::DialogAnswer;
use crate::browser::fold::ToolbarFold;
use crate::browser::import::{ImportSource, ImportStatus};
use crate::browser::library::Library;
use crate::browser::page_view::{PageView, Viewport, ZoomChange};
use crate::browser::{favicons, page_shots, url, Navigation, PageState};
use crate::tab_drop::TabDrop;
use crate::theme::{Palette, WorktreeHue};
use crate::ui::browser_address::{
    address_field, address_id, ink_text_input, search_field, suggestions_card, AddressBar,
    AddressView, FIELD_HEIGHT, SEARCH_HEIGHT,
};
use crate::ui::browser_colors::{paint_corner_masks, BarColors};
use crate::ui::browser_downloads::{download_shelf, shelf_height, shelved, Shelf};
use crate::ui::browser_picture::{paint_from_top, Frame};
use crate::ui::browser_split::{
    fits, paint_card, right_drop_zone, split_halves, Halves, PartnerOutput, SplitArea,
    SplitPartner, CARD_RADIUS as HALF_RADIUS,
};
use crate::ui::browser_start_page::{start_page, FavoritesView, TabCards, WIDE_FROM};
use crate::ui::browser_tabs::{tab_row, TabRow, NEW_TAB_LABEL, TAB_ROW_HEIGHT};
use crate::ui::picker::{Choice, Segments};

/// The worktree's color showing around the page's card.
const FRAME_PAD: f32 = 6.0;
const CARD_RADIUS: u8 = 12;
const TOOLBAR_HEIGHT: f32 = 42.0;
const TOOLBAR_PAD_X: f32 = 6.0;
const FOLDED_TOOLBAR_HEIGHT: f32 = 24.0;
const FOLDED_TEXT_SIZE: f32 = 11.5;
const FOLD_ANIMATION: f32 = 0.18;
/// A page zooming out of its card on the start page, or back into it.
const ZOOM_ANIMATION: f32 = 0.26;
pub(super) const BUTTON_SIZE: f32 = 32.0;
const BUTTON_GAP: f32 = 2.0;
const BUTTON_RADIUS: u8 = 9;
const ICON_SIZE: f32 = 16.0;
const GROUP_GAP: f32 = 8.0;
const START_PAGE_PAD: f32 = 10.0;
const TEXT_SIZE: f32 = 13.0;
const MORE_MENU_WIDTH: f32 = 260.0;
const VIEWPORT_SEGMENT: egui::Vec2 = egui::vec2(60.0, 26.0);
const FIND_ROW_HEIGHT: f32 = 38.0;
const FIND_FIELD_WIDTH: f32 = 240.0;
const FIND_HINT: &str = "Find in page";
/// The start page's search stops there and stands centered.
const SEARCH_MAX_WIDTH: f32 = 520.0;
/// Over the start page, behind the suggestions.
const VEIL_ALPHA: u8 = 184;
pub const FULL_WINDOW_LABEL: &str = "Full window";
const PICTURE_IN_PICTURE_LABEL: &str = "Picture in Picture";
pub const SPLIT_WITH_CURRENT_LABEL: &str = "Split with Current Tab";
pub const UNSPLIT_LABEL: &str = "Unsplit";
pub const CLOSE_TAB_LABEL: &str = "Close Tab";

/// What one tab keeps between frames, besides its page.
#[derive(Default)]
pub struct BrowserTabState {
    pub browsing: super::browser_history::BrowsingMenu,
    pub address: AddressBar,
    /// The start page covers the page (browser.md §7).
    pub start_page: bool,
    pub fold: ToolbarFold,
    pub favorites: FavoritesView,
    pub page_view: PageView,
    /// Open under the toolbar (browser.md §4 *Find bar*).
    pub find: Option<FindBar>,
    /// The page's last snapshot, drawn under the native view: what shows while
    /// egui draws over the page (browser.md §4).
    pub backdrop: Option<egui::TextureHandle>,
    /// The text typed in the page's prompt while it waits (browser.md §12).
    pub dialog_field: Option<String>,
    /// The downloads whose shelf row was closed (browser.md §13).
    pub dismissed_downloads: Vec<u64>,
}

impl BrowserTabState {
    /// Opens the find bar over the page, its field focused.
    pub fn open_find(&mut self) {
        self.start_page = false;
        self.find
            .get_or_insert_with(FindBar::default)
            .focus_requested = true;
    }
}

#[derive(Debug, Default)]
pub struct FindBar {
    pub text: String,
    pub focus_requested: bool,
    /// The engine found nothing for `text`.
    pub no_match: bool,
}

/// One tab as the tab row shows it (browser.md §4 *Tabs*).
#[derive(Clone)]
pub struct TabSummary {
    pub title: String,
    pub url: String,
    pub loading: bool,
    /// Its page's last picture.
    pub snapshot: Option<egui::TextureHandle>,
}

impl TabSummary {
    pub(super) fn label(&self) -> &str {
        if !self.title.is_empty() {
            return &self.title;
        }
        match url::address_label(&self.url) {
            "" => NEW_TAB_LABEL,
            host => host,
        }
    }
}

/// The browser's tabs, in order; the shown one is the address pill's.
pub struct TabStrip {
    pub can_reopen: bool,
    pub tabs: Vec<TabSummary>,
    pub active: usize,
    /// The split's two tabs (browser.md §16).
    pub pair: Option<(usize, usize)>,
}

/// What the browser panel draws: the shown tab's page and state, and its tabs.
pub struct BrowserPanelView<'a> {
    pub page: &'a PageState,
    pub tab: &'a mut BrowserTabState,
    pub strip: &'a TabStrip,
    /// The shown tab's split partner (browser.md §16).
    pub partner: Option<SplitPartner<'a>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BrowserIntent {
    ForgetVisit(String),
    ClearHistory,
    RefreshSites,
    ClearSite(String),
    /// What the URL field held on `Enter`.
    Load(String),
    /// An exact URL: a tile or a suggestion.
    Open(String),
    /// A tile `Cmd`-clicked: a tab after the shown one, in the background.
    OpenInNewTab(String),
    Navigate(Navigation),
    LoadServer,
    /// The tab row's All pages: shows the start page, or the page again.
    ToggleStartPage,
    ToggleFavorite {
        url: String,
        title: String,
    },
    RemoveFavorite(String),
    /// The next match of `text`, the previous when `backwards`.
    Find {
        text: String,
        backwards: bool,
    },
    /// The find bar closed: the page takes the keyboard back.
    FocusPage,
    RenameFavorite {
        url: String,
        title: String,
    },
    /// Hides the import's outcome.
    DismissImport,
    Import(ImportSource),
    OpenDiskAccessSettings,
    Inspect,
    OpenInChrome,
    NewTab,
    SelectTab(usize),
    CloseTab(usize),
    CloseOthers(usize),
    DuplicateTab(usize),
    ReopenTab,
    MoveTab(TabDrop),
    /// Out of the sidebar, onto the floating panel (browser.md §11).
    Float,
    /// What the page's dialog gets back (browser.md §12).
    AnswerDialog(DialogAnswer),
    /// The failure page's Run server: the worktree's Run strip (browser.md §14).
    RunServer,
    RevealDownload(PathBuf),
    CancelDownload(u64),
    ResumeDownload(u64),
    /// Off the floating panel, back into the sidebar.
    Dock,
    /// Over the whole window, or back (browser.md §15).
    ToggleFullWindow,
    /// Tab `index` joins the shown one, on its right (browser.md §16).
    SplitWith(usize),
    Unsplit,
    /// The split's divider dragged: the left half's new share.
    ResizeSplit(f32),
    /// A press in the partner's half: it becomes the shown tab.
    ShowPartner,
}

#[derive(Debug)]
pub struct BrowserPanelOutput {
    pub intents: Vec<BrowserIntent>,
    /// Where the page view goes, in egui points; `None` while the start page
    /// stands in its place.
    pub page_rect: Option<egui::Rect>,
    pub page_corners: PageCorners,
    /// The suggestions fall over the page: it shows frozen beneath them.
    pub page_overlaid: bool,
    /// The page waits on its dialog, drawn over it (browser.md §12).
    pub page_blocked: bool,
    /// A press in the toolbar off its fields (the page's own clicks are the
    /// engine's).
    pub clicked: bool,
    /// The URL or find field holds the keyboard.
    pub field_focused: bool,
    /// The partner's half, when the split shows.
    pub partner: Option<PartnerOutput>,
}

/// How the page view's corners round: the bottom ones with the card it ends, all
/// of them on a split half's (browser.md §16).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PageCorners {
    pub radius: f32,
    pub rounds_top: bool,
}

/// What the browser panel reads from the app this frame.
pub struct BrowserChrome<'a> {
    pub sites: Option<std::rc::Rc<Vec<String>>>,
    pub palette: &'a Palette,
    /// The worktree's server URL (browser.md §5), if known.
    pub server: Option<&'a str>,
    /// The worktree's Run strip runs its server.
    pub server_running: bool,
    /// The browser covers the whole window (browser.md §15).
    pub full_window: bool,
    /// The project (group root) local favorites belong to (browser.md §7).
    pub project: &'a str,
    pub library: &'a Library,
    pub import: &'a ImportStatus,
    /// The site icons in, by site (browser.md §10).
    pub icons: &'a HashMap<String, egui::TextureHandle>,
    /// The pictures kept of the favorites' pages, by `page_shots::key_of` and by
    /// site (browser.md §7).
    pub shots: &'a HashMap<String, egui::TextureHandle>,
    pub worktree: &'a std::path::Path,
    pub hue: WorktreeHue,
}

impl BrowserChrome<'_> {
    pub(crate) fn site_icon(&self, page_url: &str) -> Option<egui::TextureId> {
        let site = favicons::site_of(page_url)?;
        self.icons.get(site).map(egui::TextureHandle::id)
    }

    /// The page's own picture, else the last one of its site.
    pub(super) fn page_shot(&self, page_url: &str) -> Option<&egui::TextureHandle> {
        let own = page_shots::key_of(page_url).and_then(|key| self.shots.get(&key));
        own.or_else(|| self.shots.get(favicons::site_of(page_url)?))
    }
}

/// What the shown tab draws in: the panel under its tab row, and how far its page
/// has zoomed into its card on the start page (0 the page, 1 the card).
#[derive(Clone, Copy)]
struct Stage {
    body: egui::Rect,
    zoom: f32,
}

pub fn browser_panel(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: BrowserPanelView<'_>,
) -> BrowserPanelOutput {
    let panel = ui.available_rect_before_wrap();
    let frame = BarColors::frame(&chrome.hue);
    let toolbar = BarColors::toolbar(&chrome.hue);
    ui.painter().rect_filled(panel, 0.0, frame.fill);
    let inner = panel.shrink(FRAME_PAD);
    let (row_area, body) = inner.split_top_bottom_at_y(inner.top() + TAB_ROW_HEIGHT);
    let splits = view
        .partner
        .as_ref()
        .is_some_and(|partner| fits(body, partner.share));
    let on_start_page = shows_start_page(view.page, view.tab) && !splits;
    let zoom = ui.ctx().animate_bool_with_time_and_easing(
        egui::Id::new(("browser_page_zoom", chrome.worktree)),
        on_start_page,
        ZOOM_ANIMATION,
        egui::emath::easing::cubic_out,
    );
    let stage = Stage { body, zoom };
    let row = TabRow {
        strip: view.strip,
        chrome,
        frame: &frame,
        card: (!on_start_page).then_some(&toolbar),
    };
    let mut output = if on_start_page {
        let (tabs, more) = row_area.split_left_right_at_x(row_area.right() - BUTTON_SIZE);
        let mut intents: Vec<BrowserIntent> = tab_row(ui, &row, tabs).into_iter().collect();
        let menu = MoreMenu {
            chrome,
            colors: &frame,
            page: view.page,
        };
        let more = egui::Rect::from_center_size(more.center(), egui::Vec2::splat(BUTTON_SIZE));
        intents.extend(more_menu(&mut child_at(ui, more), &menu, view.tab));
        let mut output = start_page_body(ui, chrome, view, stage);
        output.intents.splice(0..0, intents);
        output
    } else {
        let intent = tab_row(ui, &row, row_area);
        let mut output = page_card(ui, chrome, view, stage);
        output.intents.splice(0..0, intent);
        output
    };
    output.clicked |= pressed_in(ui, row_area);
    ui.advance_cursor_after_rect(panel);
    output
}

/// The start page under its search, on the worktree's color.
fn start_page_body(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: BrowserPanelView<'_>,
    stage: Stage,
) -> BrowserPanelOutput {
    let BrowserPanelView {
        page, tab, strip, ..
    } = view;
    let body = stage.body;
    let width = body.width() - 2.0 * START_PAGE_PAD;
    let search_width = if width < WIDE_FROM {
        width
    } else {
        SEARCH_MAX_WIDTH
    };
    let search = egui::Rect::from_min_size(
        egui::pos2(
            body.center().x - search_width / 2.0,
            body.top() + START_PAGE_PAD,
        ),
        egui::vec2(search_width, SEARCH_HEIGHT),
    );
    let typing =
        ui.memory(|memory| memory.has_focus(address_id(ui))) && !tab.address.text.trim().is_empty();
    let mut tiles_ui = child_at(ui, body.with_min_y(search.bottom() + 2.0));
    tiles_ui.shrink_clip_rect(body.with_min_y(search.bottom() + 2.0));
    let mut intents = start_page(&mut tiles_ui, chrome, &mut tab.favorites, Some(strip));
    if typing {
        let veil = crate::ui::with_alpha(chrome.hue.frame, VEIL_ALPHA);
        ui.painter().rect_filled(body, 0.0, veil);
    }
    let view = AddressView {
        chrome,
        page,
        rect: search,
    };
    let address = search_field(ui, &view, &mut tab.address);
    intents.extend(address.intent);
    if stage.zoom < 1.0 {
        let place = body.with_min_y(body.top() + TOOLBAR_HEIGHT);
        paint_zooming_page(
            ui,
            chrome,
            (strip.active, tab.backdrop.as_ref()),
            (place, stage.zoom),
        );
    }
    BrowserPanelOutput {
        intents,
        page_rect: None,
        page_corners: PageCorners::default(),
        page_overlaid: false,
        page_blocked: false,
        clicked: false,
        field_focused: address.has_focus,
        partner: None,
    }
}

/// The page's last picture between `place` and its card on the start page;
/// `false` when there is nothing to move.
fn paint_zooming_page(
    ui: &egui::Ui,
    chrome: &BrowserChrome<'_>,
    (tab, picture): (usize, Option<&egui::TextureHandle>),
    (place, zoom): (egui::Rect, f32),
) -> bool {
    let card = TabCards::card_of(ui.ctx(), chrome, tab);
    let (Some(picture), Some(card)) = (picture, card) else {
        return false;
    };
    let frame = Frame {
        rect: crate::ui::browser_full_window::lerp_rect(place, card, zoom),
        radius: CARD_RADIUS,
        angle: 0.0,
    };
    paint_from_top(ui, &frame, picture);
    true
}

/// The page's card: toolbar, find bar, page area.
fn page_card(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: BrowserPanelView<'_>,
    stage: Stage,
) -> BrowserPanelOutput {
    let BrowserPanelView {
        page,
        tab,
        strip,
        partner,
    } = view;
    let card = stage.body;
    let colors = BarColors::toolbar(&chrome.hue);
    paint_card(ui, card, f32::from(CARD_RADIUS), colors.fill);
    let live = shows_live_page(page, tab);
    let folded_bar = card.with_max_y(card.top() + FOLDED_TOOLBAR_HEIGHT);
    let folded = live && toolbar_folded(ui, page, tab, folded_bar);
    let fold =
        ui.ctx()
            .animate_bool_with_time(ui.id().with("toolbar_fold"), folded, FOLD_ANIMATION);
    let find_height = if live && tab.find.is_some() {
        FIND_ROW_HEIGHT
    } else {
        0.0
    };
    let bar_height = egui::lerp((TOOLBAR_HEIGHT + find_height)..=FOLDED_TOOLBAR_HEIGHT, fold);
    let (bar, area) = card.split_top_bottom_at_y(card.top() + bar_height);
    let page_area = PageArea {
        fill: page_fill(page, tab, chrome.palette),
        page,
        tab: &mut *tab,
        with_shelf: true,
        split: partner.map(|partner| SplitArea {
            partner,
            backing: colors.fill,
        }),
    };
    let mut content = page_content(&mut child_at(ui, area), chrome, page_area);
    let zooms = stage.zoom > 0.0 && content.page_rect.is_some() && {
        ui.painter().rect_filled(area, 0.0, chrome.hue.frame);
        paint_zooming_page(
            ui,
            chrome,
            (strip.active, tab.backdrop.as_ref()),
            (area, stage.zoom),
        )
    };
    let round = f32::from(CARD_RADIUS);
    let foot = egui::epaint::CornerRadiusF32 {
        nw: 0.0,
        ne: 0.0,
        sw: round,
        se: round,
    };
    paint_corner_masks(ui.painter(), card, foot, chrome.hue.frame);
    let mut output = BrowserPanelOutput {
        page_corners: content.corners(),
        intents: std::mem::take(&mut content.intents),
        page_rect: content.page_rect,
        page_overlaid: zooms,
        page_blocked: content.blocked,
        clicked: false,
        field_focused: content.field_focused,
        partner: content.partner,
    };
    if folded {
        if folded_toolbar(ui, &colors, bar, &page.url) {
            tab.fold.unfold();
            tab.address.focus_requested = true;
        }
        return output;
    }
    let drop = right_drop_zone(ui, chrome, content.page_area, strip.active);
    output.intents.extend(drop);
    let find_area = bar.with_min_y((bar.top() + TOOLBAR_HEIGHT).min(bar.bottom()));
    if find_height > 0.0 && find_area.height() > 0.0 {
        let found = find_bar(ui, &colors, &mut tab.find, find_area);
        output.field_focused |= found.has_focus;
        output.clicked = pressed_in(ui, find_area) && !found.pressed;
        output.intents.extend(found.intent);
    }
    let row = bar.with_max_y(bar.bottom().min(bar.top() + TOOLBAR_HEIGHT));
    toolbar(ui, chrome, (page, tab), (row, area), &mut output);
    output
}

/// Back, forward, the address, reload and More in `row`; the suggestions fall
/// over `area`.
fn toolbar(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    (page, tab): (&PageState, &mut BrowserTabState),
    (row, area): (egui::Rect, egui::Rect),
    output: &mut BrowserPanelOutput,
) {
    let colors = BarColors::toolbar(&chrome.hue);
    let inner = row.shrink2(egui::vec2(TOOLBAR_PAD_X, 0.0));
    let buttons_width = 2.0 * BUTTON_SIZE + BUTTON_GAP;
    let (history, rest) = inner.split_left_right_at_x(inner.left() + buttons_width);
    let (field, actions) = rest.split_left_right_at_x(rest.right() - buttons_width);
    let mut history_ui = button_group(ui, history);
    output
        .intents
        .extend(history_buttons(&mut history_ui, &colors, page));
    let view = AddressView {
        chrome,
        page,
        rect: egui::Rect::from_center_size(
            field.center(),
            egui::vec2(
                field.width() - 2.0 * BUTTON_GAP,
                FIELD_HEIGHT.min(row.height()),
            ),
        ),
    };
    let mut address = address_field(ui, &colors, &view, &mut tab.address);
    output.intents.extend(address.intent.take());
    let mut actions_ui = button_group(ui, actions);
    let reload = reload_button(&mut actions_ui, &colors, (page.loading, BUTTON_SIZE));
    output.intents.extend(reload.map(BrowserIntent::Navigate));
    let menu = MoreMenu {
        chrome,
        colors: &colors,
        page,
    };
    output
        .intents
        .extend(more_menu(&mut actions_ui, &menu, tab));
    if address.is_suggesting() {
        let picked = suggestions_card(ui, &view, &tab.address, &address, area);
        output.intents.extend(picked);
        output.page_overlaid = true;
    }
    output.clicked |= pressed_in(ui, row) && !address.pressed;
    output.field_focused |= address.has_focus;
}

fn button_group(ui: &mut egui::Ui, rect: egui::Rect) -> egui::Ui {
    let mut group = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    group.spacing_mut().item_spacing = egui::vec2(BUTTON_GAP, 0.0);
    group
}

/// The tab shows its page: not the start page, nor the failure page.
pub(super) fn shows_live_page(page: &PageState, tab: &BrowserTabState) -> bool {
    !shows_start_page(page, tab) && page.failure.is_none()
}

fn shows_start_page(page: &PageState, tab: &BrowserTabState) -> bool {
    tab.start_page || page.url.is_empty()
}

/// Behind the page while it paints nothing: its own color, else the surface.
pub(super) fn page_fill(
    page: &PageState,
    tab: &BrowserTabState,
    palette: &Palette,
) -> egui::Color32 {
    match page.tint.filter(|_| shows_live_page(page, tab)) {
        Some([red, green, blue]) => egui::Color32::from_rgb(red, green, blue),
        None => palette.bg_surface,
    }
}

pub(super) fn child_at(ui: &mut egui::Ui, rect: egui::Rect) -> egui::Ui {
    ui.new_child(egui::UiBuilder::new().max_rect(rect))
}

/// The page area: the tab's page and state, and the fill behind the page.
pub(super) struct PageArea<'a> {
    pub(super) page: &'a PageState,
    pub(super) tab: &'a mut BrowserTabState,
    pub(super) fill: egui::Color32,
    /// The sidebar's downloads shelf at its foot (browser.md §13).
    pub(super) with_shelf: bool,
    /// The shown tab's split partner beside it (browser.md §16).
    pub(super) split: Option<SplitArea<'a>>,
}

/// What fills the page area this frame.
pub(super) struct PageContent {
    pub(super) intents: Vec<BrowserIntent>,
    /// What the page itself got, the shelf left out.
    pub(super) page_area: egui::Rect,
    pub(super) shelf_shown: bool,
    /// Where the page view goes; `None` while egui draws a page of its own.
    pub(super) page_rect: Option<egui::Rect>,
    /// The page's dialog lies over it.
    pub(super) blocked: bool,
    pub(super) field_focused: bool,
    /// The partner's half, when the split shows.
    pub(super) partner: Option<PartnerOutput>,
}

impl PageContent {
    /// The halves of a split are cards; alone, the page ends the panel's card
    /// unless something stands around it.
    fn corners(&self) -> PageCorners {
        if self.partner.is_some() {
            return PageCorners {
                radius: HALF_RADIUS,
                rounds_top: true,
            };
        }
        let ends_card = !self.shelf_shown && self.page_rect == Some(self.page_area);
        PageCorners {
            radius: if ends_card {
                f32::from(CARD_RADIUS)
            } else {
                0.0
            },
            rounds_top: false,
        }
    }
}

/// Fills `ui`'s rect: the start page, the failure page (browser.md §14), or the
/// page's place on its last snapshot, under the dialog it waits on (§12); then
/// the downloads shelf.
pub(super) fn page_content(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    area: PageArea<'_>,
) -> PageContent {
    let PageArea {
        page,
        tab,
        fill,
        with_shelf,
        split,
    } = area;
    let mut shelf = Vec::new();
    if with_shelf {
        shelf = shelved(&page.downloads, &tab.dismissed_downloads);
    }
    let whole = ui.max_rect();
    let (area, shelf_area) =
        whole.split_top_bottom_at_y(whole.bottom() - shelf_height(shelf.len()));
    let shown = PageArea {
        page,
        tab: &mut *tab,
        fill,
        with_shelf: false,
        split: None,
    };
    let mut content = match split {
        Some(split) if fits(area, split.partner.share) => {
            split_halves(&mut child_at(ui, area), chrome, Halves { shown, split })
        }
        _ => page_view_content(&mut child_at(ui, area), chrome, shown),
    };
    if !shelf.is_empty() {
        let shelf = Shelf {
            rows: &shelf,
            dismissed: &mut tab.dismissed_downloads,
        };
        let palette = chrome.palette;
        content.intents.extend(download_shelf(
            &mut child_at(ui, shelf_area),
            palette,
            shelf,
        ));
        content.shelf_shown = true;
    }
    content
}

pub(super) fn page_view_content(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: PageArea<'_>,
) -> PageContent {
    let PageArea {
        page,
        tab,
        fill: page_fill,
        ..
    } = view;
    let area = ui.max_rect();
    let mut content = PageContent {
        intents: Vec::new(),
        page_area: area,
        shelf_shown: false,
        page_rect: None,
        blocked: false,
        field_focused: false,
        partner: None,
    };
    if shows_start_page(page, tab) {
        ui.painter().rect_filled(area, 0.0, chrome.hue.frame);
        content.intents = start_page(ui, chrome, &mut tab.favorites, None);
        return content;
    }
    ui.painter().rect_filled(area, 0.0, page_fill);
    if let Some(failure) = &page.failure {
        content.intents = crate::ui::browser_failure_page::failure_page(ui, chrome, failure);
        return content;
    }
    let viewport = viewport_rect(area, tab.page_view.viewport);
    if viewport != area {
        ui.painter()
            .rect_filled(area, 0.0, chrome.palette.bg_sidebar);
        ui.painter().rect_filled(viewport, 0.0, page_fill);
    }
    paint_backdrop(ui, tab.backdrop.as_ref(), viewport);
    content.page_rect = Some(viewport);
    let Some(dialog) = &page.dialog else {
        return content;
    };
    let card = crate::ui::browser_dialog::DialogCard {
        dialog,
        field: &mut tab.dialog_field,
        area,
    };
    let outcome = crate::ui::browser_dialog::page_dialog(ui, chrome.palette, card);
    content
        .intents
        .extend(outcome.answer.map(BrowserIntent::AnswerDialog));
    content.blocked = true;
    content.field_focused = outcome.field_focused;
    content
}

/// Where the page goes in `area` (browser.md §4 *Viewport*): all of it, or the
/// viewport's width centered.
fn viewport_rect(area: egui::Rect, viewport: Viewport) -> egui::Rect {
    match viewport.width() {
        Some(width) if width < area.width() => {
            egui::Rect::from_center_size(area.center(), egui::vec2(width, area.height()))
        }
        _ => area,
    }
}

fn paint_backdrop(ui: &egui::Ui, backdrop: Option<&egui::TextureHandle>, area: egui::Rect) {
    let Some(texture) = backdrop else {
        return;
    };
    let rect =
        egui::Rect::from_min_size(area.min, texture.size_vec2() / ui.ctx().pixels_per_point());
    let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    ui.painter()
        .with_clip_rect(area)
        .image(texture.id(), rect, whole, egui::Color32::WHITE);
}

pub(super) fn pressed_in(ui: &egui::Ui, rect: egui::Rect) -> bool {
    ui.input(|i| {
        i.pointer.primary_pressed() && i.pointer.interact_pos().is_some_and(|at| rect.contains(at))
    })
}

/// Whether the toolbar folds this frame (browser.md §4): the page scrolled down,
/// unless the URL field is in use or the pointer moves over `bar`. The pointer
/// must move: over the page view egui keeps its last position, stale.
fn toolbar_folded(
    ui: &egui::Ui,
    page: &PageState,
    state: &mut BrowserTabState,
    bar: egui::Rect,
) -> bool {
    let folded = state.fold.follow(&page.url, page.scroll_y);
    let editing = state.address.focus_requested
        || state.find.is_some()
        || ui.ctx().memory(|m| m.has_focus(address_id(ui)));
    let reached = ui.input(|i| {
        i.pointer.is_moving() && i.pointer.hover_pos().is_some_and(|at| bar.contains(at))
    });
    if folded && (editing || reached) {
        state.fold.unfold();
        return false;
    }
    folded
}

/// The folded toolbar: the page's host, small and centered. `true` when clicked.
fn folded_toolbar(ui: &mut egui::Ui, colors: &BarColors, bar: egui::Rect, page_url: &str) -> bool {
    let host = url::address_label(page_url);
    let response = ui
        .interact(bar, ui.id().with("folded_toolbar"), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut job = egui::text::LayoutJob::simple_singleline(
        host.to_owned(),
        egui::FontId::proportional(FOLDED_TEXT_SIZE),
        colors.ink,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(bar.width() - 2.0 * TOOLBAR_PAD_X);
    let galley = ui.painter().layout_job(job);
    let at = bar.center() - galley.size() / 2.0;
    ui.painter().galley(at, galley, colors.ink);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, host));
    response.clicked()
}

/// Back · forward, dimmed while they lead nowhere.
fn history_buttons(
    ui: &mut egui::Ui,
    colors: &BarColors,
    page: &PageState,
) -> Option<BrowserIntent> {
    let mut intent = None;
    for (icon, label, enabled, navigation) in [
        (Icon::ArrowLeft, "Back", page.can_go_back, Navigation::Back),
        (
            Icon::ArrowRight,
            "Forward",
            page.can_go_forward,
            Navigation::Forward,
        ),
    ] {
        let button = ToolButton::new(icon, label, enabled);
        if toolbar_button(ui, colors, &button).clicked() {
            intent = Some(BrowserIntent::Navigate(navigation));
        }
    }
    intent
}

pub(super) struct ToolButton<'a> {
    icon: Icon,
    label: &'a str,
    enabled: bool,
    /// Pressed look: what it shows is on screen.
    pub(super) active: bool,
    pub(super) size: f32,
}

impl<'a> ToolButton<'a> {
    pub(super) fn new(icon: Icon, label: &'a str, enabled: bool) -> Self {
        Self {
            icon,
            label,
            enabled,
            active: false,
            size: BUTTON_SIZE,
        }
    }
}

struct MoreMenu<'a> {
    chrome: &'a BrowserChrome<'a>,
    colors: &'a BarColors,
    page: &'a PageState,
}

/// The toolbar's `⋯` (browser.md §4 *More*): find, zoom and viewport change the
/// tab's state in place; the rest come back as intents.
fn more_menu(
    ui: &mut egui::Ui,
    more: &MoreMenu<'_>,
    tab: &mut BrowserTabState,
) -> Option<BrowserIntent> {
    let button = ToolButton::new(Icon::Ellipsis, "More", true);
    let response = toolbar_button(ui, more.colors, &button);
    if response.clicked() {
        tab.browsing = Default::default();
    }
    let has_page = !more.page.url.is_empty();
    let mut intent = None;
    egui::Popup::menu(&response)
        .style(crate::theme::menu_style)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(MORE_MENU_WIDTH);
            if tab.browsing.is_open() {
                intent = tab.browsing.show(ui, more.chrome);
                return;
            }
            let float = egui::Button::new(PICTURE_IN_PICTURE_LABEL);
            if ui.add_enabled(has_page, float).clicked() {
                intent = Some(BrowserIntent::Float);
                ui.close();
            }
            let full_window = if more.chrome.full_window {
                crate::ui::browser_full_window::EXIT_LABEL
            } else {
                FULL_WINDOW_LABEL
            };
            if ui.button(full_window).clicked() {
                intent = Some(BrowserIntent::ToggleFullWindow);
                ui.close();
            }
            ui.separator();
            ui.add_enabled_ui(has_page, |ui| {
                let find = egui::Button::new("Find in Page").shortcut_text("⌘F");
                if ui.add(find).clicked() {
                    tab.open_find();
                    ui.close();
                }
                zoom_row(ui, &mut tab.page_view);
                viewport_row(ui, more.chrome.palette, &mut tab.page_view.viewport);
                ui.separator();
                for (label, action) in [
                    ("Web Inspector", BrowserIntent::Inspect),
                    ("Open in Chrome", BrowserIntent::OpenInChrome),
                ] {
                    if ui.button(label).clicked() {
                        intent = Some(action);
                        ui.close();
                    }
                }
                if ui.button("Copy URL").clicked() {
                    ui.ctx().copy_text(more.page.url.clone());
                    ui.close();
                }
            });
            ui.separator();
            if ui.button("History").clicked() {
                tab.browsing.history();
            }
            if ui.button("Website Data").clicked() {
                tab.browsing.sites();
                intent = Some(BrowserIntent::RefreshSites);
            }
        });
    intent
}

/// `−` · percent · `+`; a click on the percent resets it.
fn zoom_row(ui: &mut egui::Ui, view: &mut PageView) {
    ui.horizontal(|ui| {
        ui.add_space(ui.spacing().button_padding.x);
        ui.label("Zoom");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let changes = [
                (ui.button("+").on_hover_text("Zoom In"), ZoomChange::In),
                (
                    ui.button(format!("{:.0} %", view.zoom * 100.0))
                        .on_hover_text("Actual Size"),
                    ZoomChange::Reset,
                ),
                (ui.button("−").on_hover_text("Zoom Out"), ZoomChange::Out),
            ];
            for (response, change) in changes {
                if response.clicked() {
                    view.zoom = view.zoomed(change);
                }
            }
        });
    });
}

fn viewport_row(ui: &mut egui::Ui, palette: &Palette, viewport: &mut Viewport) {
    ui.horizontal(|ui| {
        ui.add_space(ui.spacing().button_padding.x);
        ui.label("Viewport");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let choices = Viewport::ALL.map(|choice| Choice::new(choice.name()));
            let selected = Viewport::ALL
                .iter()
                .position(|v| v == viewport)
                .unwrap_or(0);
            let segments = Segments::new(&choices, selected).segment_size(VIEWPORT_SEGMENT);
            if let Some(index) = segments.show(ui, palette) {
                *viewport = Viewport::ALL[index];
            }
        });
    });
}

struct FindOutput {
    has_focus: bool,
    pressed: bool,
    intent: Option<BrowserIntent>,
}

/// The find bar (browser.md §4): typing finds, `Enter` the next match,
/// `Shift+Enter` the previous; `Esc` or `×` closes it.
fn find_bar(
    ui: &mut egui::Ui,
    colors: &BarColors,
    slot: &mut Option<FindBar>,
    area: egui::Rect,
) -> FindOutput {
    let Some(find) = slot.as_mut() else {
        return FindOutput {
            has_focus: false,
            pressed: false,
            intent: None,
        };
    };
    let inner = area.shrink2(egui::vec2(TOOLBAR_PAD_X, 0.0));
    let mut bar_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    bar_ui.shrink_clip_rect(area);
    bar_ui.spacing_mut().item_spacing = egui::vec2(BUTTON_GAP, 0.0);
    ink_text_input(&mut bar_ui, colors);
    bar_ui.visuals_mut().text_edit_bg_color = Some(colors.field);
    let id = bar_ui.id().with("browser_find");
    let output = egui::TextEdit::singleline(&mut find.text)
        .id(id)
        .hint_text(FIND_HINT)
        .margin(egui::Margin::symmetric(8, 4))
        .font(egui::FontId::proportional(TEXT_SIZE))
        .text_color(colors.ink)
        .desired_width(
            (inner.width()
                - 3.0 * (BUTTON_SIZE + BUTTON_GAP)
                - 36.0
                - if find.no_match { 86.0 } else { 0.0 })
            .clamp(48.0, FIND_FIELD_WIDTH),
        )
        .show(&mut bar_ui);
    let field = output.response;
    if std::mem::take(&mut find.focus_requested) {
        field.request_focus();
    }
    let (enter, escape, shift) = bar_ui.input(|i| {
        (
            i.key_pressed(egui::Key::Enter),
            i.key_pressed(egui::Key::Escape),
            i.modifiers.shift,
        )
    });
    let mut intent = None;
    if field.changed() {
        find.no_match = false;
        intent = (!find.text.is_empty()).then(|| BrowserIntent::Find {
            text: find.text.clone(),
            backwards: false,
        });
    }
    if field.lost_focus() && enter {
        find.focus_requested = true;
        intent = Some(BrowserIntent::Find {
            text: find.text.clone(),
            backwards: shift,
        });
    }
    bar_ui.add_space(GROUP_GAP);
    let has_text = !find.text.is_empty();
    for (icon, label, backwards) in [
        (Icon::ChevronUp, "Previous match", true),
        (Icon::ChevronDown, "Next match", false),
    ] {
        let button = ToolButton::new(icon, label, has_text);
        if toolbar_button(&mut bar_ui, colors, &button).clicked() {
            intent = Some(BrowserIntent::Find {
                text: find.text.clone(),
                backwards,
            });
        }
    }
    if find.no_match && has_text {
        bar_ui.add_space(GROUP_GAP);
        bar_ui.label(
            egui::RichText::new("No matches")
                .size(TEXT_SIZE)
                .color(colors.muted),
        );
    }
    let closed = bar_ui
        .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let close = ToolButton::new(Icon::X, "Close find bar", true);
            toolbar_button(ui, colors, &close).clicked()
        })
        .inner;
    let has_focus = field.has_focus();
    let pressed = field.is_pointer_button_down_on();
    if closed || (field.lost_focus() && escape) {
        *slot = None;
        return FindOutput {
            has_focus: false,
            pressed,
            intent: Some(BrowserIntent::FocusPage),
        };
    }
    FindOutput {
        has_focus,
        pressed,
        intent,
    }
}

/// Reload, stop while loading; `Shift` bypasses the cache.
pub(super) fn reload_button(
    ui: &mut egui::Ui,
    colors: &BarColors,
    (loading, size): (bool, f32),
) -> Option<Navigation> {
    let mut button = if loading {
        ToolButton::new(Icon::X, "Stop", true)
    } else {
        ToolButton::new(Icon::RotateCw, "Reload (⇧ ignores the cache)", true)
    };
    button.size = size;
    if !toolbar_button(ui, colors, &button).clicked() {
        return None;
    }
    Some(match (loading, ui.input(|i| i.modifiers.shift)) {
        (true, _) => Navigation::Stop,
        (false, true) => Navigation::ReloadFromOrigin,
        (false, false) => Navigation::Reload,
    })
}

pub(super) fn toolbar_button(
    ui: &mut egui::Ui,
    colors: &BarColors,
    button: &ToolButton<'_>,
) -> egui::Response {
    let size = egui::Vec2::splat(button.size);
    let (rect, response, hovered) = crate::ui::clickable(ui, size, button.enabled);
    if button.active || hovered {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(BUTTON_RADIUS), colors.hover);
    }
    let tint = if button.enabled {
        colors.ink
    } else {
        colors.disabled
    };
    crate::ui::paint_icon(ui.painter(), rect.center(), ICON_SIZE, button.icon, tint);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            button.enabled,
            button.active,
            button.label,
        )
    });
    response.on_hover_text(button.label)
}
