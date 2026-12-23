//! Browser sidebar content (specs/browser.md §3, §4, §8): toolbar, tab row,
//! address suggestions, page area (where the native view is placed, over the
//! page's last snapshot, else the start page).

use std::collections::HashMap;
use std::path::PathBuf;

use lucide_icons::Icon;

use crate::browser::dialog::DialogAnswer;
use crate::browser::favicons;
use crate::browser::fold::ToolbarFold;
use crate::browser::import::{ImportSource, ImportStatus};
use crate::browser::library::{Library, Suggestion};
use crate::browser::page_view::{PageView, Viewport, ZoomChange};
use crate::browser::{url, Navigation, PageState};
use crate::tab_drop::TabDrop;
use crate::theme::Palette;
use crate::ui::browser_downloads::{download_shelf, shelf_height, shelved, Shelf};
use crate::ui::browser_split::{
    fits, right_drop_zone, split_halves, Halves, PartnerOutput, SplitArea, SplitPartner,
    CARD_RADIUS,
};
use crate::ui::browser_start_page::{elided, paint_badge, Badge, FavoritesView};
use crate::ui::picker::{Choice, Segments};
use crate::ui::spinner::Spinner;
use crate::ui::with_alpha;

const BAR_HEIGHT: f32 = 40.0;
const FOLDED_BAR_HEIGHT: f32 = 26.0;
const FOLDED_TEXT_SIZE: f32 = 11.5;
const FOLD_ANIMATION: f32 = 0.18;
const BAR_PAD_X: f32 = 8.0;
const GROUP_GAP: f32 = 8.0;
const BUTTON_SIZE: f32 = 28.0;
const BUTTON_GAP: f32 = 2.0;
const ICON_SIZE: f32 = 15.0;
const PILL_HEIGHT: f32 = 28.0;
/// A capsule: half the pill's height.
const PILL_RADIUS: u8 = 14;
const PILL_MAX_WIDTH: f32 = 640.0;
const PILL_PAD_X: f32 = 10.0;
const PILL_ICON_SIZE: f32 = 13.0;
const PILL_ICON_GAP: f32 = 7.0;
const SCHEME_ICON_SIZE: f32 = 11.0;
const SCHEME_ICON_GAP: f32 = 5.0;
const STAR_SIZE: f32 = 22.0;
const MIN_PILL_WIDTH: f32 = 168.0;
const URL_TEXT_SIZE: f32 = 13.0;
const PROGRESS_GLOW_ALPHA: u8 = 90;
/// How fast the glow closes on WebKit's progress, per second.
const PROGRESS_EASE: f32 = 6.0;
/// Where the glow creeps while WebKit's progress stalls.
const PROGRESS_CREEP_CEILING: f32 = 0.9;
const PROGRESS_CREEP_RATE: f32 = 0.25;
const PROGRESS_FADE: f32 = 0.25;
/// Seconds the toolbar takes to follow a new page's tint.
const TINT_FADE: f32 = 0.2;
const ADDRESS_HINT: &str = "Search or enter address";
const SUGGESTION_HEIGHT: f32 = 32.0;
const SUGGESTION_RADIUS: u8 = 7;
/// Between the pill and the suggestions card.
const SUGGESTIONS_GAP: f32 = 6.0;
const SUGGESTIONS_PAD: f32 = 6.0;
/// Kept from the page area's edges.
const SUGGESTIONS_MARGIN: f32 = 8.0;
const SUGGESTIONS_MIN_WIDTH: f32 = 360.0;
const SUGGESTIONS_RADIUS: u8 = 12;
const TAB_ROW_HEIGHT: f32 = 34.0;
const TAB_HEIGHT: f32 = 30.0;
/// The shown tab's top corners, and the flares that open it into the page.
const TAB_RADIUS: u8 = 8;
const TAB_LIT_RADIUS: u8 = 7;
const TAB_GAP: f32 = 8.0;
const TAB_TITLED_MIN_WIDTH: f32 = 80.0;
const TAB_MAX_WIDTH: f32 = 200.0;
const TAB_SHOWN_WIDTH: f32 = 150.0;
const TAB_BADGE_WIDTH: f32 = 30.0;
const TAB_BADGE_SIZE: f32 = 16.0;
const TAB_TITLE_SIZE: f32 = 12.5;
const TAB_CLOSE_SIZE: f32 = 24.0;
const UNTITLED_TAB: &str = "New tab";
const MORE_MENU_WIDTH: f32 = 260.0;
const VIEWPORT_SEGMENT: egui::Vec2 = egui::vec2(60.0, 26.0);
const FIND_ROW_HEIGHT: f32 = 34.0;
const FIND_FIELD_WIDTH: f32 = 240.0;
const FIND_HINT: &str = "Find in page";
pub const FULL_WINDOW_LABEL: &str = "Full window";
const PICTURE_IN_PICTURE_LABEL: &str = "Picture in Picture";
pub const SPLIT_WITH_CURRENT_LABEL: &str = "Split with Current Tab";
pub const UNSPLIT_LABEL: &str = "Unsplit";
pub const CLOSE_TAB_LABEL: &str = "Close Tab";

/// The URL field of one tab.
#[derive(Debug, Default)]
pub struct AddressBar {
    pub text: String,
    /// Set to give the field focus, its text selected, on the next frame.
    pub focus_requested: bool,
    /// The suggestion `↑`/`↓` picked (browser.md §8).
    pub selected: Option<usize>,
}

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
}

impl TabSummary {
    fn label(&self) -> &str {
        if !self.title.is_empty() {
            return &self.title;
        }
        match url::address_label(&self.url) {
            "" => UNTITLED_TAB,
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
    /// The toolbar's Favorites: shows the start page, or the page again.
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
    /// Rounding of the page's bottom corners, those of the block it sits in.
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

/// How the page view's corners round: the bottom ones with the block it ends,
/// all of them on a split half's card (browser.md §16).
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
}

impl BrowserChrome<'_> {
    pub(crate) fn site_icon(&self, page_url: &str) -> Option<egui::TextureId> {
        let site = favicons::site_of(page_url)?;
        self.icons.get(site).map(egui::TextureHandle::id)
    }
}

/// The toolbar's colors: on a page, its tint and the ink that reads best on it;
/// else the palette's own (browser.md §4).
pub(super) struct BarColors {
    pub(super) fill: egui::Color32,
    pub(super) ink: egui::Color32,
    pub(super) secondary: egui::Color32,
    pub(super) muted: egui::Color32,
    disabled: egui::Color32,
    pub(super) button_hover: egui::Color32,
    pill: RaisedPill,
    accent: egui::Color32,
    accent_subtle: egui::Color32,
    /// A tinted bar runs into the page; the palette's keeps its hairline.
    pub(super) tinted: bool,
}

/// The address pill stands off the bar like Safari's capsule, by a wide soft
/// shadow alone: white on a light bar, a lighter shade on a dark one.
struct RaisedPill {
    fill: egui::Color32,
    hover: egui::Color32,
    shadow: egui::Color32,
}

impl RaisedPill {
    fn on(bar: egui::Color32, light_bar: bool) -> Self {
        if light_bar {
            return Self {
                fill: egui::Color32::WHITE,
                hover: egui::Color32::WHITE,
                shadow: with_alpha(egui::Color32::BLACK, 22),
            };
        }
        Self {
            fill: bar.lerp_to_gamma(egui::Color32::WHITE, 0.07),
            hover: bar.lerp_to_gamma(egui::Color32::WHITE, 0.11),
            shadow: with_alpha(egui::Color32::BLACK, 80),
        }
    }

    fn paint(&self, painter: &egui::Painter, rect: egui::Rect, radius: egui::CornerRadius) {
        let shadow = egui::Shadow {
            offset: [0, 1],
            blur: 10,
            spread: 0,
            color: self.shadow,
        };
        painter.add(shadow.as_shape(rect, radius));
        painter.rect_filled(rect, radius, self.fill);
    }
}

impl BarColors {
    pub(super) fn new(ui: &egui::Ui, palette: &Palette, tint: Option<[u8; 3]>) -> Self {
        let Some([red, green, blue]) = tint else {
            return Self::untinted(palette);
        };
        let fill = faded_tint(ui, egui::Color32::from_rgb(red, green, blue));
        let ink = readable_ink(fill);
        Self {
            fill,
            ink,
            secondary: with_alpha(ink, 210),
            muted: with_alpha(ink, 140),
            disabled: with_alpha(ink, 80),
            button_hover: fill.lerp_to_gamma(ink, 0.08),
            pill: RaisedPill::on(fill, ink == Palette::light().text_primary),
            accent: palette.accent,
            accent_subtle: palette.accent_subtle,
            tinted: true,
        }
    }

    fn untinted(palette: &Palette) -> Self {
        Self {
            fill: palette.bg_canvas,
            ink: palette.text_primary,
            secondary: palette.text_secondary,
            muted: palette.text_muted,
            disabled: palette.state_disabled,
            button_hover: palette.bg_surface_hover,
            pill: RaisedPill::on(palette.bg_canvas, !palette.dark),
            accent: palette.accent,
            accent_subtle: palette.accent_subtle,
            tinted: false,
        }
    }
}

/// `target`, reached over `TINT_FADE` from the tint the bar showed before.
fn faded_tint(ui: &egui::Ui, target: egui::Color32) -> egui::Color32 {
    let id = ui.id().with("bar_tint");
    let [red, green, blue, _] = target.to_array();
    let channel = |at: usize, value: u8| {
        ui.ctx()
            .animate_value_with_time(id.with(at), f32::from(value), TINT_FADE)
            .round() as u8
    };
    egui::Color32::from_rgb(channel(0, red), channel(1, green), channel(2, blue))
}

/// The light or the dark theme's primary text, whichever contrasts more on `fill`.
fn readable_ink(fill: egui::Color32) -> egui::Color32 {
    let dark_ink = Palette::light().text_primary;
    let light_ink = Palette::dark().text_primary;
    if contrast(fill, dark_ink) >= contrast(fill, light_ink) {
        dark_ink
    } else {
        light_ink
    }
}

/// WCAG contrast ratio.
fn contrast(a: egui::Color32, b: egui::Color32) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn relative_luminance(color: egui::Color32) -> f32 {
    let [red, green, blue, _] = color.to_srgba_unmultiplied();
    let linear = |channel: u8| {
        let channel = f32::from(channel) / 255.0;
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
}

/// How the address pill is drawn this frame.
struct Pill<'a> {
    colors: &'a BarColors,
    width: f32,
}

pub fn browser_panel(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    view: BrowserPanelView<'_>,
) -> BrowserPanelOutput {
    let BrowserPanelView {
        page,
        tab,
        strip,
        partner,
    } = view;
    let palette = chrome.palette;
    let panel = ui.available_rect_before_wrap();
    let shows_page = shows_live_page(page, tab);
    let folded = shows_page && toolbar_folded(ui, page, tab, panel);
    let fold =
        ui.ctx()
            .animate_bool_with_time(ui.id().with("toolbar_fold"), folded, FOLD_ANIMATION);
    let finding = shows_page && tab.find.is_some();
    let find_height = if finding { FIND_ROW_HEIGHT } else { 0.0 };
    let full_height = BAR_HEIGHT + TAB_ROW_HEIGHT + find_height;
    let bar_height = egui::lerp(full_height..=FOLDED_BAR_HEIGHT, fold);
    let (bar_rect, below_bar) = panel.split_top_bottom_at_y(panel.top() + bar_height);
    let colors = BarColors::new(ui, palette, page.tint.filter(|_| shows_page));
    ui.painter().rect_filled(bar_rect, 0.0, colors.fill);
    let page_fill = if colors.tinted {
        colors.fill
    } else {
        palette.bg_surface
    };
    if folded {
        if folded_toolbar(ui, &colors, bar_rect, &page.url) {
            tab.fold.unfold();
            tab.address.focus_requested = true;
        }
        let area = PageArea {
            page,
            tab,
            fill: page_fill,
            with_shelf: true,
            split: partner.map(|partner| SplitArea {
                partner,
                backing: colors.fill,
            }),
        };
        let content = page_content(&mut child_at(ui, below_bar), chrome, area);
        ui.advance_cursor_after_rect(panel);
        return BrowserPanelOutput {
            page_corners: content.corners(chrome.full_window),
            intents: content.intents,
            page_rect: content.page_rect,
            page_overlaid: false,
            page_blocked: content.blocked,
            clicked: false,
            field_focused: content.field_focused,
            partner: content.partner,
        };
    }
    let mut bar_ui_rect = bar_rect;
    bar_ui_rect.max.y = bar_ui_rect.max.y.min(bar_rect.top() + BAR_HEIGHT);
    bar_ui_rect.min.x += BAR_PAD_X;
    bar_ui_rect.max.x -= BAR_PAD_X;
    let mut bar_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar_ui_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    bar_ui.spacing_mut().item_spacing = egui::vec2(BUTTON_GAP, 0.0);
    let mut intents = Vec::new();
    history_buttons(&mut bar_ui, &colors, page, &mut intents);
    bar_ui.add_space(GROUP_GAP);
    let actions = page_actions(chrome, page, tab.start_page);
    // Keep room for the URL even with both history arrows visible.
    let available = bar_ui.available_width() - 2.0 * GROUP_GAP;
    let slots = ((available - MIN_PILL_WIDTH) / (BUTTON_SIZE + BUTTON_GAP)) as usize;
    let (visible, overflow) = actions.split_at(slots.saturating_sub(1).min(actions.len()));
    let trailing = visible.len() + 1;
    let actions_width = trailing as f32 * (BUTTON_SIZE + BUTTON_GAP) + 2.0 * GROUP_GAP;
    let slot = (bar_ui.available_width() - actions_width).max(MIN_PILL_WIDTH);
    let pill = Pill {
        colors: &colors,
        width: slot.clamp(MIN_PILL_WIDTH, PILL_MAX_WIDTH),
    };
    let centering = ((slot - pill.width) / 2.0).max(0.0);
    bar_ui.add_space(centering);
    let address = address_bar(&mut bar_ui, chrome, page, &mut tab.address, &pill);
    intents.extend(address.intent);
    bar_ui.add_space(centering + GROUP_GAP);
    bar_ui.add_space(GROUP_GAP);
    for action in visible {
        if toolbar_button(&mut bar_ui, &colors, &action.button).clicked() {
            intents.push(action.intent.clone());
        }
    }
    let more = MoreMenu {
        chrome,
        overflow,
        palette,
        colors: &colors,
        page,
    };
    intents.extend(more_menu(&mut bar_ui, &more, tab));
    let area = PageArea {
        page,
        tab: &mut *tab,
        fill: page_fill,
        with_shelf: true,
        split: partner.map(|partner| SplitArea {
            partner,
            backing: colors.fill,
        }),
    };
    let mut content = page_content(&mut child_at(ui, below_bar), chrome, area);
    intents.extend(std::mem::take(&mut content.intents));
    let page_area = content.page_area;
    intents.extend(right_drop_zone(ui, chrome, page_area, strip.active));
    let find_top = bar_rect.top() + BAR_HEIGHT;
    let find_area = bar_band(bar_rect, find_top, find_height);
    let mut find_focused = false;
    let mut find_pressed = false;
    if finding && find_area.height() > 0.0 {
        let found = find_bar(ui, &colors, &mut tab.find, find_area);
        find_focused = found.has_focus;
        find_pressed = found.pressed;
        intents.extend(found.intent);
    }
    let row_area = bar_band(bar_rect, find_top + find_height, TAB_ROW_HEIGHT);
    if row_area.height() > 0.0 {
        let row = TabRow {
            strip,
            chrome,
            colors: &colors,
            fills: TabFills::new(&colors, page_fill),
        };
        intents.extend(tab_row(ui, &row, row_area));
    }
    let suggesting = !address.suggestions.is_empty();
    if suggesting {
        let list = SuggestionList {
            suggestions: &address.suggestions,
            selected: tab.address.selected,
            pill: address.pill_rect,
            area: page_area,
        };
        intents.extend(suggestion_list(ui, &colors, &list));
    }
    ui.advance_cursor_after_rect(panel);
    BrowserPanelOutput {
        intents,
        page_rect: content.page_rect,
        page_corners: content.corners(chrome.full_window),
        page_overlaid: suggesting,
        page_blocked: content.blocked,
        clicked: pressed_in(ui, bar_rect) && !(address.pressed || find_pressed),
        field_focused: address.has_focus || find_focused || content.field_focused,
        partner: content.partner,
    }
}

/// The tab shows its page: not the start page, nor the failure page.
pub(super) fn shows_live_page(page: &PageState, tab: &BrowserTabState) -> bool {
    !(tab.start_page || page.url.is_empty()) && page.failure.is_none()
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
    /// The halves of a split are cards; alone, the page ends its island.
    fn corners(&self, full_window: bool) -> PageCorners {
        if self.partner.is_some() {
            return PageCorners {
                radius: CARD_RADIUS,
                rounds_top: true,
            };
        }
        let ends_the_island =
            !full_window && !self.shelf_shown && self.page_rect == Some(self.page_area);
        PageCorners {
            radius: if ends_the_island {
                crate::ui::island::INNER_RADIUS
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
    ui.painter().rect_filled(area, 0.0, page_fill);
    if tab.start_page || page.url.is_empty() {
        content.intents =
            crate::ui::browser_start_page::start_page(ui, chrome, &mut tab.favorites, area);
        return content;
    }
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

/// The band of the bar from `top`, `height` high, clipped to the bar while it
/// folds.
fn bar_band(bar: egui::Rect, top: f32, height: f32) -> egui::Rect {
    egui::Rect::from_x_y_ranges(bar.x_range(), top..=(top + height).min(bar.bottom()))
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
/// unless the URL field is in use or the pointer moves over the bar. The pointer
/// must move: over the page view egui keeps its last position, stale.
fn toolbar_folded(
    ui: &egui::Ui,
    page: &PageState,
    state: &mut BrowserTabState,
    panel: egui::Rect,
) -> bool {
    let folded = state.fold.follow(&page.url, page.scroll_y);
    let bar = egui::Rect::from_min_size(panel.min, egui::vec2(panel.width(), FOLDED_BAR_HEIGHT));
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
    job.wrap = egui::text::TextWrapping::truncate_at_width(bar.width() - 2.0 * BAR_PAD_X);
    let galley = ui.painter().layout_job(job);
    let at = bar.center() - galley.size() / 2.0;
    ui.painter().galley(at, galley, colors.ink);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, host));
    response.clicked()
}

/// Back · forward, each only while it leads somewhere.
fn history_buttons(
    ui: &mut egui::Ui,
    colors: &BarColors,
    page: &PageState,
    intents: &mut Vec<BrowserIntent>,
) {
    let history = [
        (Icon::ArrowLeft, "Back", page.can_go_back, Navigation::Back),
        (
            Icon::ArrowRight,
            "Forward",
            page.can_go_forward,
            Navigation::Forward,
        ),
    ];
    for (icon, label, enabled, navigation) in history {
        if !enabled {
            ui.add_space(BUTTON_SIZE + BUTTON_GAP);
            continue;
        }
        let button = ToolButton::new(icon, label, true);
        if toolbar_button(ui, colors, &button).clicked() {
            intents.push(BrowserIntent::Navigate(navigation));
        }
    }
}

struct ToolButton<'a> {
    icon: Icon,
    label: std::borrow::Cow<'a, str>,
    enabled: bool,
    /// Pressed look: what it shows is on screen.
    active: bool,
}

impl<'a> ToolButton<'a> {
    fn new(icon: Icon, label: impl Into<std::borrow::Cow<'a, str>>, enabled: bool) -> Self {
        Self {
            icon,
            label: label.into(),
            enabled,
            active: false,
        }
    }
}

struct PageAction {
    button: ToolButton<'static>,
    intent: BrowserIntent,
}

/// The toolbar's trailing actions: dev server, favorites, Picture in Picture,
/// full window.
fn page_actions(chrome: &BrowserChrome<'_>, page: &PageState, start_page: bool) -> [PageAction; 4] {
    let server_label = match chrome.server {
        Some(server) => {
            let (host, path) = url::display_parts(server);
            format!("Dev server · {host}{path}")
        }
        None => "Dev server".to_owned(),
    };
    let has_page = !page.url.is_empty();
    let action = |icon, label: String, enabled, intent| PageAction {
        button: ToolButton::new(icon, label, enabled),
        intent,
    };
    let mut favorites = action(
        Icon::Bookmark,
        "Favorites".to_owned(),
        has_page,
        BrowserIntent::ToggleStartPage,
    );
    favorites.button.active = has_page && start_page;
    let (full_icon, full_label) = if chrome.full_window {
        (Icon::Minimize2, crate::ui::browser_full_window::EXIT_LABEL)
    } else {
        (Icon::Maximize2, FULL_WINDOW_LABEL)
    };
    let mut full_window = action(
        full_icon,
        full_label.to_owned(),
        true,
        BrowserIntent::ToggleFullWindow,
    );
    full_window.button.active = chrome.full_window;
    [
        action(
            Icon::Server,
            server_label,
            chrome.server.is_some(),
            BrowserIntent::LoadServer,
        ),
        favorites,
        action(
            Icon::PictureInPicture2,
            PICTURE_IN_PICTURE_LABEL.to_owned(),
            has_page,
            BrowserIntent::Float,
        ),
        full_window,
    ]
}

/// `true` when clicked.
fn new_tab_button(ui: &mut egui::Ui, colors: &BarColors) -> bool {
    let new_tab = ToolButton::new(Icon::Plus, UNTITLED_TAB, true);
    toolbar_button(ui, colors, &new_tab).clicked()
}

struct MoreMenu<'a> {
    chrome: &'a BrowserChrome<'a>,
    overflow: &'a [PageAction],
    palette: &'a Palette,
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
            for action in more.overflow {
                let button =
                    egui::Button::new(action.button.label.as_ref()).selected(action.button.active);
                if ui.add_enabled(action.button.enabled, button).clicked() {
                    intent = Some(action.intent.clone());
                    ui.close();
                }
            }
            if !more.overflow.is_empty() {
                ui.separator();
            }
            ui.add_enabled_ui(has_page, |ui| {
                let find = egui::Button::new("Find in Page").shortcut_text("⌘F");
                if ui.add(find).clicked() {
                    tab.open_find();
                    ui.close();
                }
                zoom_row(ui, &mut tab.page_view);
                viewport_row(ui, more.palette, &mut tab.page_view.viewport);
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
    let inner = area.shrink2(egui::vec2(BAR_PAD_X, 0.0));
    let mut bar_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    bar_ui.shrink_clip_rect(area);
    bar_ui.spacing_mut().item_spacing = egui::vec2(BUTTON_GAP, 0.0);
    let id = bar_ui.id().with("browser_find");
    let output = egui::TextEdit::singleline(&mut find.text)
        .id(id)
        .hint_text(FIND_HINT)
        .margin(egui::Margin::symmetric(8, 4))
        .font(egui::FontId::proportional(URL_TEXT_SIZE))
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
                .size(TAB_TITLE_SIZE)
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

struct AddressOutput {
    has_focus: bool,
    pressed: bool,
    intent: Option<BrowserIntent>,
    /// The list to show under the pill (browser.md §8).
    suggestions: Vec<Suggestion>,
    pill_rect: egui::Rect,
}

/// The address pill and its suggestions: `↑`/`↓` pick one, `Enter` opens it, or
/// loads the typed text when none is picked.
fn address_bar(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    page: &PageState,
    bar: &mut AddressBar,
    pill: &Pill<'_>,
) -> AddressOutput {
    let id = address_id(ui);
    let editing = ui.ctx().memory(|m| m.has_focus(id));
    let listed = if editing {
        listed_suggestions(chrome, page, bar)
    } else {
        Vec::new()
    };
    if !listed.is_empty() {
        move_selection(ui, bar, listed.len());
    }
    let typed_before = bar.text.clone();
    let field = address_field(ui, chrome, page, bar, pill);
    let retyped = bar.text != typed_before;
    if retyped {
        bar.selected = None;
    }
    let intent = if let Some(typed) = field.entered {
        let picked = bar.selected.take().and_then(|at| listed.get(at));
        Some(match picked {
            Some(suggestion) => BrowserIntent::Open(suggestion.url.clone()),
            None => BrowserIntent::Load(typed),
        })
    } else if field.star_clicked {
        Some(BrowserIntent::ToggleFavorite {
            url: page.url.clone(),
            title: page.title.clone(),
        })
    } else {
        field.navigated.map(BrowserIntent::Navigate)
    };
    // A click on a suggestion takes the field's focus on release: the list stays
    // that frame so the click lands.
    let released = editing && ui.input(|i| i.pointer.any_released());
    let suggestions = match (field.has_focus || released, retyped) {
        (false, _) => {
            bar.selected = None;
            Vec::new()
        }
        (true, true) => listed_suggestions(chrome, page, bar),
        (true, false) => listed,
    };
    AddressOutput {
        has_focus: field.has_focus,
        pressed: field.pressed,
        intent,
        suggestions,
        pill_rect: field.rect,
    }
}

fn address_id(ui: &egui::Ui) -> egui::Id {
    ui.id().with("browser_address")
}

/// Nothing while the field still shows the page's own URL.
fn listed_suggestions(
    chrome: &BrowserChrome<'_>,
    page: &PageState,
    bar: &AddressBar,
) -> Vec<Suggestion> {
    if bar.text == page.url {
        return Vec::new();
    }
    chrome.library.suggestions(&bar.text, chrome.project)
}

fn move_selection(ui: &egui::Ui, bar: &mut AddressBar, count: usize) {
    let (down, up) = ui.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
        )
    });
    bar.selected = match (down, up, bar.selected) {
        (true, _, None) => Some(0),
        (true, _, Some(at)) => Some((at + 1).min(count - 1)),
        (_, true, Some(0)) => None,
        (_, true, Some(at)) => Some(at - 1),
        (_, _, selected) => selected.filter(|&at| at < count),
    };
}

struct FieldOutput {
    rect: egui::Rect,
    has_focus: bool,
    pressed: bool,
    /// What the field held on `Enter`.
    entered: Option<String>,
    star_clicked: bool,
    navigated: Option<Navigation>,
}

/// The address pill: the page's host centered at rest, ended by its favorite star
/// and reload; the full URL (selected) once clicked.
fn address_field(
    ui: &mut egui::Ui,
    chrome: &BrowserChrome<'_>,
    page: &PageState,
    bar: &mut AddressBar,
    pill: &Pill<'_>,
) -> FieldOutput {
    let colors = pill.colors;
    let id = address_id(ui);
    let editing = ui.ctx().memory(|m| m.has_focus(id));
    if !editing {
        bar.text.clone_from(&page.url);
    }
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(pill.width, PILL_HEIGHT), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::Text);
    if response.clicked() {
        bar.focus_requested = true;
    }
    let hovered = response.contains_pointer();
    paint_pill(ui, colors, rect, page, editing || hovered);
    if !(editing || bar.focus_requested || page.url.is_empty()) {
        paint_host(ui, colors, rect, page);
        response.widget_info(|| egui::WidgetInfo::text_edit(true, "", &page.url, ADDRESS_HINT));
        let reload_center = egui::pos2(
            rect.right() - PILL_PAD_X / 2.0 - STAR_SIZE / 2.0,
            rect.center().y,
        );
        let star = Star {
            center: reload_center - egui::vec2(STAR_SIZE, 0.0),
            favorite: chrome.library.is_favorite(&page.url, chrome.project),
            shown: hovered,
        };
        let star_clicked = favorite_star(ui, colors, &star);
        return FieldOutput {
            rect,
            has_focus: false,
            pressed: response.is_pointer_button_down_on(),
            entered: None,
            star_clicked,
            navigated: reload_button(ui, colors, reload_center, page.loading),
        };
    }
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(PILL_RADIUS),
        egui::Stroke::new(1.0_f32, colors.accent),
        egui::StrokeKind::Inside,
    );
    crate::ui::paint_icon(
        ui.painter(),
        egui::pos2(
            rect.left() + PILL_PAD_X + PILL_ICON_SIZE / 2.0,
            rect.center().y,
        ),
        PILL_ICON_SIZE,
        scheme_icon(page),
        colors.muted,
    );
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(
            rect.left() + PILL_PAD_X + PILL_ICON_SIZE + PILL_ICON_GAP,
            rect.top(),
        ),
        egui::pos2(rect.right() - PILL_PAD_X, rect.bottom()),
    );
    let mut edit_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let output = egui::TextEdit::singleline(&mut bar.text)
        .id(id)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .hint_text(ADDRESS_HINT)
        .font(egui::FontId::proportional(URL_TEXT_SIZE))
        .text_color(colors.ink)
        .desired_width(f32::INFINITY)
        .show(&mut edit_ui);
    if std::mem::take(&mut bar.focus_requested) {
        output.response.request_focus();
        let mut state = output.state;
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(bar.text.chars().count()),
            )));
        state.store(ui.ctx(), id);
    }
    let entered = output.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    FieldOutput {
        rect,
        has_focus: output.response.has_focus(),
        pressed: response.is_pointer_button_down_on()
            || output.response.is_pointer_button_down_on(),
        entered: entered.then(|| bar.text.clone()),
        star_clicked: false,
        navigated: None,
    }
}

/// The pill's reload, stop while loading; `Shift` bypasses the cache.
pub(super) fn reload_button(
    ui: &mut egui::Ui,
    colors: &BarColors,
    center: egui::Pos2,
    loading: bool,
) -> Option<Navigation> {
    let (icon, label) = if loading {
        (Icon::X, "Stop")
    } else {
        (Icon::RotateCw, "Reload (⇧ ignores the cache)")
    };
    if !pill_button(ui, colors, center, icon, label).clicked() {
        return None;
    }
    Some(match (loading, ui.input(|i| i.modifiers.shift)) {
        (true, _) => Navigation::Stop,
        (false, true) => Navigation::ReloadFromOrigin,
        (false, false) => Navigation::Reload,
    })
}

/// A bare icon, inked on hover, `label` its tooltip.
pub(super) fn pill_button(
    ui: &mut egui::Ui,
    colors: &BarColors,
    center: egui::Pos2,
    icon: Icon,
    label: &str,
) -> egui::Response {
    let rect = egui::Rect::from_center_size(center, egui::vec2(STAR_SIZE, STAR_SIZE));
    let response = ui
        .interact(rect, ui.id().with(label), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label);
    let tint = if response.hovered() {
        colors.ink
    } else {
        colors.muted
    };
    crate::ui::paint_icon(ui.painter(), center, PILL_ICON_SIZE, icon, tint);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    response
}

struct Star {
    center: egui::Pos2,
    favorite: bool,
    /// Under the pointer: a page that is not a favorite shows its star then.
    shown: bool,
}

/// The pill's star: accent when the page is a favorite. `true` when clicked.
fn favorite_star(ui: &mut egui::Ui, colors: &BarColors, star: &Star) -> bool {
    let rect = egui::Rect::from_center_size(star.center, egui::vec2(STAR_SIZE, STAR_SIZE));
    let label = if star.favorite {
        "Remove from favorites"
    } else {
        "Add to favorites"
    };
    let response = ui
        .interact(rect, ui.id().with("favorite_star"), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label);
    let tint = match (star.favorite, response.hovered(), star.shown) {
        (true, _, _) => Some(colors.accent),
        (false, true, _) => Some(colors.ink),
        (false, false, true) => Some(colors.muted),
        (false, false, false) => None,
    };
    if let Some(tint) = tint {
        crate::ui::paint_icon(ui.painter(), star.center, PILL_ICON_SIZE, Icon::Star, tint);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    response.clicked()
}

/// The pill's raised surface and the load progress, a glow filling it from the
/// left.
fn paint_pill(ui: &egui::Ui, colors: &BarColors, rect: egui::Rect, page: &PageState, lit: bool) {
    let pill = &colors.pill;
    let radius = egui::CornerRadius::same(PILL_RADIUS);
    let painter = ui.painter();
    pill.paint(painter, rect, radius);
    if lit {
        painter.rect_filled(rect, radius, pill.hover);
    }
    let Some(glow) = load_glow(ui, page) else {
        return;
    };
    let track = rect.shrink2(egui::vec2(f32::from(PILL_RADIUS), 0.0));
    let head = track.left() + track.width() * glow.progress;
    let span = egui::Rect::from_x_y_ranges(rect.left()..=head, rect.y_range());
    let clear = with_alpha(colors.accent, 0);
    let bright = with_alpha(
        colors.accent,
        (f32::from(PROGRESS_GLOW_ALPHA) * glow.opacity) as u8,
    );
    let mut mesh = egui::Mesh::default();
    for (corner, color) in [
        (span.left_top(), clear),
        (span.right_top(), bright),
        (span.right_bottom(), bright),
        (span.left_bottom(), clear),
    ] {
        mesh.colored_vertex(corner, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

struct LoadGlow {
    progress: f32,
    opacity: f32,
}

/// What the glow showed last frame, and whether the page was loading then.
#[derive(Clone, Copy)]
struct GlowMemory {
    progress: f32,
    loading: bool,
}

/// The glow drawn this frame: it eases toward WebKit's coarse progress steps,
/// creeps on while they stall, runs to full then fades once the load ends, and
/// restarts from empty on a new load. Keeps frames coming meanwhile.
fn load_glow(ui: &egui::Ui, page: &PageState) -> Option<LoadGlow> {
    let id = ui.id().with("load_glow");
    let target = if page.loading {
        page.progress.clamp(0.1, 1.0)
    } else {
        1.0
    };
    let before: Option<GlowMemory> = ui.data(|data| data.get_temp(id));
    let shown = match before {
        Some(before) if page.loading && !before.loading => 0.0,
        Some(before) => before.progress,
        None if page.loading => 0.0,
        None => return None,
    };
    let dt = ui.input(|input| input.stable_dt).min(0.1);
    let eased = shown + (target - shown).max(0.0) * (1.0 - (-PROGRESS_EASE * dt).exp());
    let crept = if page.loading && eased < PROGRESS_CREEP_CEILING {
        eased + (PROGRESS_CREEP_CEILING - eased) * PROGRESS_CREEP_RATE * dt
    } else {
        eased
    };
    let progress = crept.min(1.0);
    let showing = page.loading || progress < 0.995;
    let opacity = ui
        .ctx()
        .animate_bool_with_time(id.with("opacity"), showing, PROGRESS_FADE);
    if opacity <= 0.0 {
        ui.data_mut(|data| data.remove::<GlowMemory>(id));
        return None;
    }
    let memory = GlowMemory {
        progress,
        loading: page.loading,
    };
    ui.data_mut(|data| data.insert_temp(id, memory));
    ui.ctx().request_repaint();
    Some(LoadGlow { progress, opacity })
}

fn scheme_icon(page: &PageState) -> Icon {
    if page.failure.is_some() {
        Icon::AlertTriangle
    } else if page.url.starts_with("https://") && page.secure_content && !page.loading {
        Icon::Lock
    } else {
        Icon::Globe
    }
}

/// The pill at rest: the scheme icon and the page's host, centered between the
/// star's room on both sides.
pub(super) fn paint_host(ui: &egui::Ui, colors: &BarColors, rect: egui::Rect, page: &PageState) {
    let host = url::address_label(&page.url);
    let leading = rect.left() + PILL_PAD_X;
    let trailing = rect.right() - PILL_PAD_X - 2.0 * STAR_SIZE;
    let icon_width = SCHEME_ICON_SIZE + SCHEME_ICON_GAP;
    let room = (trailing - leading - icon_width).max(0.0);
    let font = egui::FontId::proportional(URL_TEXT_SIZE);
    let galley = ui
        .painter()
        .layout_no_wrap(host.to_owned(), font.clone(), colors.ink);
    let width = galley.size().x.min(room);
    let left = (rect.center().x - (icon_width + width) / 2.0)
        .min(trailing - icon_width - width)
        .max(leading);
    crate::ui::paint_icon(
        ui.painter(),
        egui::pos2(left + SCHEME_ICON_SIZE / 2.0, rect.center().y),
        SCHEME_ICON_SIZE,
        scheme_icon(page),
        colors.muted,
    );
    let at = egui::pos2(
        left + SCHEME_ICON_SIZE + SCHEME_ICON_GAP,
        rect.center().y - galley.size().y / 2.0,
    );
    if galley.size().x <= room {
        ui.painter().galley(at, galley, colors.ink);
        return;
    }
    // Keep the domain suffix or development port, not a misleading prefix.
    let dots = ui.painter().layout_no_wrap("…".into(), font, colors.ink);
    let clip = egui::Rect::from_min_max(
        egui::pos2(at.x + dots.size().x, rect.top()),
        egui::pos2(trailing, rect.bottom()),
    );
    ui.painter().galley(at, dots, colors.ink);
    ui.painter().with_clip_rect(clip).galley(
        egui::pos2(trailing - galley.size().x, at.y),
        galley,
        colors.ink,
    );
}

fn url_galley(
    ui: &egui::Ui,
    colors: &BarColors,
    lead: &str,
    rest: &str,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let font = egui::FontId::proportional(URL_TEXT_SIZE);
    let mut job = egui::text::LayoutJob::default();
    for (text, color) in [(lead, colors.ink), (rest, colors.muted)] {
        job.append(text, 0.0, egui::TextFormat::simple(font.clone(), color));
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

struct SuggestionList<'a> {
    suggestions: &'a [Suggestion],
    selected: Option<usize>,
    /// The address pill the card hangs from.
    pill: egui::Rect,
    area: egui::Rect,
}

/// The card under the address pill (browser.md §8), as many rows as fit in the
/// page area; `None` when none does.
fn suggestions_card(list: &SuggestionList<'_>) -> Option<(egui::Rect, usize)> {
    let area = list.area;
    let width = list
        .pill
        .width()
        .max(SUGGESTIONS_MIN_WIDTH)
        .min(area.width() - 2.0 * SUGGESTIONS_MARGIN);
    let top = list.pill.bottom() + SUGGESTIONS_GAP;
    let room = area.bottom() - SUGGESTIONS_MARGIN - top - 2.0 * SUGGESTIONS_PAD;
    let rows = ((room / SUGGESTION_HEIGHT).floor().max(0.0) as usize).min(list.suggestions.len());
    if width <= 0.0 || rows == 0 {
        return None;
    }
    let left = (list.pill.center().x - width / 2.0)
        .min(area.right() - SUGGESTIONS_MARGIN - width)
        .max(area.left() + SUGGESTIONS_MARGIN);
    let height = rows as f32 * SUGGESTION_HEIGHT + 2.0 * SUGGESTIONS_PAD;
    let card = egui::Rect::from_min_size(egui::pos2(left, top), egui::vec2(width, height));
    Some((card, rows))
}

/// The suggestions card, in the toolbar's colors; the URL clicked, if any.
fn suggestion_list(
    ui: &mut egui::Ui,
    colors: &BarColors,
    list: &SuggestionList<'_>,
) -> Option<BrowserIntent> {
    let (card, rows) = suggestions_card(list)?;
    // Swallows the clicks between rows: nothing under the card takes them.
    let _ = ui.interact(card, ui.id().with("suggestions"), egui::Sense::click());
    let radius = egui::CornerRadius::same(SUGGESTIONS_RADIUS);
    let shadow = egui::Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: colors.pill.shadow,
    };
    ui.painter().add(shadow.as_shape(card, radius));
    ui.painter().rect(
        card,
        radius,
        colors.pill.fill,
        egui::Stroke::new(1.0_f32, with_alpha(colors.ink, 18)),
        egui::StrokeKind::Inside,
    );
    let lit = lit_row(colors);
    let mut picked = None;
    let first = list.selected.map_or(0, |at| (at + 1).saturating_sub(rows));
    for (offset, suggestion) in list.suggestions.iter().skip(first).take(rows).enumerate() {
        let at = first + offset;
        let row = egui::Rect::from_min_size(
            card.min
                + egui::vec2(
                    SUGGESTIONS_PAD,
                    SUGGESTIONS_PAD + offset as f32 * SUGGESTION_HEIGHT,
                ),
            egui::vec2(card.width() - 2.0 * SUGGESTIONS_PAD, SUGGESTION_HEIGHT),
        );
        let response = ui
            .interact(row, ui.id().with(("suggestion", at)), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.hovered() || list.selected == Some(at) {
            ui.painter()
                .rect_filled(row, egui::CornerRadius::same(SUGGESTION_RADIUS), lit);
        }
        suggestion_row(ui, colors, row, suggestion);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &suggestion.url)
        });
        if response.middle_clicked() || (response.clicked() && ui.input(|i| i.modifiers.command)) {
            picked = Some(BrowserIntent::OpenInNewTab(suggestion.url.clone()));
        } else if response.clicked() {
            picked = Some(BrowserIntent::Open(suggestion.url.clone()));
        }
    }
    picked
}

fn suggestion_row(ui: &egui::Ui, colors: &BarColors, row: egui::Rect, suggestion: &Suggestion) {
    let (icon, tint) = if suggestion.favorite {
        (Icon::Star, colors.accent)
    } else {
        (Icon::Clock, colors.muted)
    };
    let icon_center = egui::pos2(row.left() + 10.0 + PILL_ICON_SIZE / 2.0, row.center().y);
    crate::ui::paint_icon(ui.painter(), icon_center, PILL_ICON_SIZE, icon, tint);
    let (host, path) = url::display_parts(&suggestion.url);
    let title = if suggestion.title.is_empty() {
        host
    } else {
        suggestion.title.as_str()
    };
    let text_left = icon_center.x + PILL_ICON_SIZE / 2.0 + 10.0;
    let galley = url_galley(
        ui,
        colors,
        title,
        &format!("  {host}{path}"),
        row.right() - 10.0 - text_left,
    );
    let at_text = egui::pos2(text_left, row.center().y - galley.size().y / 2.0);
    ui.painter().galley(at_text, galley, colors.ink);
}

/// How wide each tab is in the tab row (browser.md §4 *Tabs*).
struct TabWidths {
    shown: f32,
    other: f32,
}

impl TabWidths {
    /// Equal shares while each keeps 80 pt, else the shown tab titled and the
    /// others badges.
    fn fitting(room: f32, count: usize) -> Self {
        let count = count as f32;
        let share = ((room - TAB_GAP * (count - 1.0)) / count).floor();
        if share >= TAB_TITLED_MIN_WIDTH {
            let width = share.min(TAB_MAX_WIDTH);
            return Self {
                shown: width,
                other: width,
            };
        }
        Self {
            shown: TAB_SHOWN_WIDTH,
            other: TAB_BADGE_WIDTH,
        }
    }
}

/// What the tab row draws with.
struct TabRow<'a> {
    strip: &'a TabStrip,
    chrome: &'a BrowserChrome<'a>,
    colors: &'a BarColors,
    fills: TabFills,
}

/// The shown tab takes the page's color; the row behind it, a step toward the ink.
struct TabFills {
    shown: egui::Color32,
    band: egui::Color32,
    lit: egui::Color32,
    divider: egui::Color32,
}

impl TabFills {
    fn new(colors: &BarColors, page: egui::Color32) -> Self {
        let band = page.lerp_to_gamma(colors.ink, 0.07);
        Self {
            shown: page,
            band,
            lit: band.lerp_to_gamma(colors.ink, 0.07),
            divider: band.lerp_to_gamma(colors.ink, 0.18),
        }
    }
}

/// The browser's tabs at the foot of the bar, in order, the shown one opening
/// into the page, then New tab; they scroll sideways when they do not fit, the
/// shown one kept in view.
fn tab_row(ui: &mut egui::Ui, row: &TabRow<'_>, area: egui::Rect) -> Option<BrowserIntent> {
    let strip = row.strip;
    ui.painter().rect_filled(area, 0.0, row.fills.band);
    let tabs = egui::Rect::from_min_size(
        area.min + egui::vec2(BAR_PAD_X, TAB_ROW_HEIGHT - TAB_HEIGHT),
        egui::vec2(area.width() - 2.0 * BAR_PAD_X, TAB_HEIGHT),
    );
    let new_tab_room = TAB_GAP + BUTTON_SIZE;
    let widths = TabWidths::fitting(tabs.width() - new_tab_room, strip.tabs.len());
    let mut row_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(tabs)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    row_ui.shrink_clip_rect(area);
    // Its fade takes the panel's color, not the bar's tint.
    row_ui.spacing_mut().scroll.fade.strength = 0.0;
    let shown_id = row_ui.id().with("shown_tab");
    let newly_shown = row_ui.data_mut(|data| {
        let last = data.get_temp::<usize>(shown_id);
        data.insert_temp(shown_id, strip.active);
        last != Some(strip.active)
    });
    let picked = egui::ScrollArea::horizontal()
        .id_salt("tab_row")
        .max_width(tabs.width() - new_tab_room)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut row_ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(TAB_GAP, 0.0);
            let pair = TabPair::of(strip);
            let shows = |index: usize| index == strip.active || pair.shows(index);
            let rects = tab_rects(ui.cursor().min, strip.tabs.len(), |index| {
                if shows(index) {
                    widths.shown
                } else {
                    widths.other
                }
            });
            paint_tab_pair(ui, row, &pair, &rects);
            let mut intent = None;
            for (index, summary) in strip.tabs.iter().enumerate() {
                let shown = shows(index);
                let (rect, _) = ui.allocate_exact_size(rects[index].size(), egui::Sense::hover());
                if index == strip.active && newly_shown {
                    ui.scroll_to_rect(rect, None);
                }
                let next_shown = shows(index + 1);
                let inside_pair = pair.joins(index, index + 1);
                if !shown && !next_shown && !inside_pair && index + 1 < strip.tabs.len() {
                    let middle = lit_rect(rect).center().y;
                    ui.painter().vline(
                        rect.right() + TAB_GAP / 2.0,
                        (middle - 8.0)..=(middle + 8.0),
                        egui::Stroke::new(1.0_f32, row.fills.divider),
                    );
                }
                let tab = Tab {
                    index,
                    summary,
                    rect,
                    shown,
                    active: index == strip.active,
                    paired: pair.holds(index),
                    folded_in: pair.adjacent && pair.shown && pair.holds(index),
                };
                intent = intent.or_else(|| tab_chip(ui, row, &tab));
            }
            intent
        })
        .inner;
    row_ui.add_space(TAB_GAP);
    let new_tab = new_tab_button(&mut row_ui, row.colors).then_some(BrowserIntent::NewTab);
    picked.or(new_tab)
}

/// Drag payload of a tab being moved: its index in the row.
pub(super) struct DraggedTab(pub(super) usize);

struct Tab<'a> {
    index: usize,
    summary: &'a TabSummary,
    rect: egui::Rect,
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

    /// `first` and `second` are the pair, side by side.
    fn joins(&self, first: usize, second: usize) -> bool {
        self.adjacent && self.tabs == Some((first, second))
    }
}

/// Each tab's rect, laid left to right from `origin` as the row allocates them.
fn tab_rects(origin: egui::Pos2, count: usize, width: impl Fn(usize) -> f32) -> Vec<egui::Rect> {
    let mut left = origin.x;
    (0..count)
        .map(|index| {
            let rect = egui::Rect::from_min_size(
                egui::pos2(left, origin.y),
                egui::vec2(width(index), TAB_HEIGHT),
            );
            left = rect.right() + TAB_GAP;
            rect
        })
        .collect()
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
    if pair.shown {
        paint_folder_tab(ui, union, &row.fills);
        let middle = lit_rect(union).center().y;
        ui.painter().vline(
            first.right() + TAB_GAP / 2.0,
            (middle - 7.0)..=(middle + 7.0),
            egui::Stroke::new(1.0_f32, row.fills.divider),
        );
        return;
    }
    ui.painter().rect_filled(
        lit_rect(union),
        egui::CornerRadius::same(TAB_LIT_RADIUS),
        with_alpha(row.fills.lit, 150),
    );
}

/// One tab of the row: a click shows it, a drag moves it; its `×` (titled: on
/// hover, always on the shown tab) or a middle click closes it.
fn tab_chip(ui: &mut egui::Ui, row: &TabRow<'_>, tab: &Tab<'_>) -> Option<BrowserIntent> {
    let (rect, colors) = (tab.rect, row.colors);
    let label = tab.summary.label();
    let titled = rect.width() >= TAB_TITLED_MIN_WIDTH;
    let response = ui
        .interact(
            rect,
            ui.id().with(("tab", tab.index)),
            egui::Sense::click_and_drag(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label);
    response.dnd_set_drag_payload(DraggedTab(tab.index));
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    let hovered = ui.rect_contains_pointer(rect);
    if tab.shown && !tab.folded_in {
        paint_folder_tab(ui, rect, &row.fills);
    } else if hovered && !tab.shown {
        ui.painter().rect_filled(
            lit_rect(rect),
            egui::CornerRadius::same(TAB_LIT_RADIUS),
            row.fills.lit,
        );
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, tab.active, label)
    });
    let menu = tab_menu(&response, tab, row.strip);
    let middle = lit_rect(rect).center().y;
    let badge_x = if titled {
        rect.left() + 10.0 + TAB_BADGE_SIZE / 2.0
    } else {
        rect.center().x
    };
    let badge_center = egui::pos2(badge_x, middle);
    if tab.summary.loading {
        Spinner::new()
            .size(TAB_BADGE_SIZE)
            .color(colors.muted)
            .paint_at(
                ui,
                egui::Rect::from_center_size(badge_center, egui::Vec2::splat(TAB_BADGE_SIZE)),
            );
    } else {
        paint_tab_badge(
            ui.painter(),
            row.chrome.palette,
            &tab_badge(row.chrome, badge_center, tab.summary),
        );
    }
    if let Some(drop) = tab_drop(ui, row, tab, &response) {
        return Some(BrowserIntent::MoveTab(drop));
    }
    if titled {
        let crossed = hovered || tab.active;
        let close_room = if crossed { TAB_CLOSE_SIZE } else { 0.0 };
        let text_left = badge_x + TAB_BADGE_SIZE / 2.0 + 7.0;
        let ink = if tab.active || hovered {
            colors.ink
        } else {
            colors.secondary
        };
        let width = (rect.right() - 8.0 - close_room - text_left).max(0.0);
        let title = elided(ui.painter(), label, TAB_TITLE_SIZE, ink, width);
        paint_from_left(ui.painter(), title, egui::pos2(text_left, middle));
        let cross = TabCross {
            rect: egui::Rect::from_center_size(
                egui::pos2(rect.right() - 6.0 - TAB_CLOSE_SIZE / 2.0, middle),
                egui::vec2(TAB_CLOSE_SIZE, TAB_CLOSE_SIZE),
            ),
            label: &format!("Close {label}"),
        };
        let closed = crossed
            && ui
                .push_id(("tab_close", tab.index), |ui| {
                    close_button(ui, colors, &cross)
                })
                .inner;
        if closed {
            return Some(BrowserIntent::CloseTab(tab.index));
        }
    }
    if response.middle_clicked() {
        return Some(BrowserIntent::CloseTab(tab.index));
    }
    if menu.is_some() {
        return menu;
    }
    (response.clicked() && !tab.active).then_some(BrowserIntent::SelectTab(tab.index))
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
        .is_some_and(|pointer| pointer.x > tab.rect.center().x);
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
        tab.rect.right() + TAB_GAP / 2.0
    } else {
        tab.rect.left() - TAB_GAP / 2.0
    };
    let lit = lit_rect(tab.rect);
    ui.painter().vline(
        x,
        lit.top()..=lit.bottom(),
        egui::Stroke::new(2.0_f32, row.chrome.palette.accent),
    );
    None
}

/// An unshown tab's hover light, clear of the shown tab's flares and the page.
fn lit_rect(tab: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(
        tab.min + egui::vec2(2.0, 1.0),
        tab.max - egui::vec2(2.0, 3.0),
    )
}

/// The shown tab: the page's color, its top corners rounded, its foot flaring
/// into the page.
fn paint_folder_tab(ui: &egui::Ui, rect: egui::Rect, fills: &TabFills) {
    let radius = f32::from(TAB_RADIUS);
    let top = egui::CornerRadius {
        nw: TAB_RADIUS,
        ne: TAB_RADIUS,
        sw: 0,
        se: 0,
    };
    ui.painter().rect_filled(rect, top, fills.shown);
    let reach = ui.clip_rect().expand2(egui::vec2(radius, 0.0));
    for (outer_x, inner_x) in [
        (rect.left() - radius, rect.left()),
        (rect.right() + radius, rect.right()),
    ] {
        let flare = egui::Rect::from_two_pos(
            egui::pos2(outer_x, rect.bottom() - radius),
            egui::pos2(inner_x, rect.bottom()),
        );
        let painter = ui.painter().with_clip_rect(flare.intersect(reach));
        painter.rect_filled(flare, 0.0, fills.shown);
        painter.circle_filled(
            egui::pos2(outer_x, rect.bottom() - radius),
            radius,
            fills.band,
        );
    }
}

fn tab_badge<'a>(
    chrome: &BrowserChrome<'_>,
    center: egui::Pos2,
    summary: &'a TabSummary,
) -> Badge<'a> {
    let site = url::display_parts(&summary.url).0;
    Badge {
        center,
        size: TAB_BADGE_SIZE,
        site,
        name: if summary.title.trim().is_empty() {
            site
        } else {
            &summary.title
        },
        server: false,
        icon: chrome.site_icon(&summary.url),
    }
}

/// A tab's badge: its host's, or a globe in a grey badge while it has no page.
fn paint_tab_badge(painter: &egui::Painter, palette: &Palette, badge: &Badge<'_>) {
    if badge.site.is_empty() {
        painter.circle_filled(badge.center, badge.size / 2.0, palette.text_muted);
        crate::ui::paint_icon(
            painter,
            badge.center,
            badge.size * 0.6,
            Icon::Globe,
            egui::Color32::WHITE,
        );
        return;
    }
    paint_badge(painter, palette, badge);
}

struct TabCross<'a> {
    rect: egui::Rect,
    label: &'a str,
}

/// A `×` closing a tab; `true` when clicked.
fn close_button(ui: &mut egui::Ui, colors: &BarColors, cross: &TabCross<'_>) -> bool {
    let rect = cross.rect;
    let response = ui
        .interact(rect, ui.id().with("close_tab"), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Close tab");
    let tint = if response.hovered() {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(5), colors.button_hover);
        colors.ink
    } else {
        colors.muted
    };
    crate::ui::paint_icon(ui.painter(), rect.center(), 12.0, Icon::X, tint);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, cross.label));
    response.clicked()
}

/// `galley` from `left_center`, vertically centered on it.
fn paint_from_left(
    painter: &egui::Painter,
    galley: std::sync::Arc<egui::Galley>,
    left_center: egui::Pos2,
) {
    let at = egui::pos2(left_center.x, left_center.y - galley.size().y / 2.0);
    painter.galley(at, galley, egui::Color32::PLACEHOLDER);
}

fn lit_row(colors: &BarColors) -> egui::Color32 {
    colors.pill.fill.lerp_to_gamma(colors.ink, 0.07)
}

fn toolbar_button(
    ui: &mut egui::Ui,
    colors: &BarColors,
    button: &ToolButton<'_>,
) -> egui::Response {
    let (rect, response, hovered) =
        crate::ui::clickable(ui, egui::vec2(BUTTON_SIZE, BUTTON_SIZE), button.enabled);
    let fill = match (button.active, hovered) {
        (true, _) => Some(colors.accent_subtle),
        (false, true) => Some(colors.button_hover),
        (false, false) => None,
    };
    if let Some(fill) = fill {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(7), fill);
    }
    let tint = match (button.enabled, button.active, hovered) {
        (false, _, _) => colors.disabled,
        (true, true, _) => colors.accent,
        (true, false, true) => colors.ink,
        (true, false, false) => colors.secondary,
    };
    crate::ui::paint_icon(ui.painter(), rect.center(), ICON_SIZE, button.icon, tint);
    let label = button.label.as_ref();
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            button.enabled,
            button.active,
            label,
        )
    });
    response.on_hover_text(label)
}
