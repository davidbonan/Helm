//! Typing an address (browser.md §4, §8): the toolbar's field, the start page's
//! search, and the suggestions both hang.

use lucide_icons::Icon;

use crate::browser::library::Suggestion;
use crate::browser::{url, PageState};
use crate::ui::browser_badge::{paint_badge, Badge, Line};
use crate::ui::browser_colors::BarColors;
use crate::ui::browser_panel::{BrowserChrome, BrowserIntent};
use crate::ui::with_alpha;

pub(super) const FIELD_HEIGHT: f32 = 32.0;
const FIELD_RADIUS: u8 = 9;
const FIELD_PAD: f32 = 10.0;
const FIELD_TEXT_SIZE: f32 = 13.0;
const SCHEME_ICON_SIZE: f32 = 13.0;
const SCHEME_ICON_GAP: f32 = 8.0;
const STAR_SIZE: f32 = 24.0;
pub(super) const SEARCH_HEIGHT: f32 = 60.0;
const SEARCH_PAD: f32 = 24.0;
const SEARCH_TEXT_SIZE: f32 = 17.0;
const SEARCH_ICON_SIZE: f32 = 20.0;
const GO_SIZE: f32 = 40.0;
const GO_ICON_SIZE: f32 = 18.0;
const PROGRESS_GLOW_ALPHA: u8 = 70;
/// How fast the glow closes on WebKit's progress, per second.
const PROGRESS_EASE: f32 = 6.0;
/// Where the glow creeps while WebKit's progress stalls.
const PROGRESS_CREEP_CEILING: f32 = 0.9;
const PROGRESS_CREEP_RATE: f32 = 0.25;
const PROGRESS_FADE: f32 = 0.25;
const ADDRESS_HINT: &str = "Search or enter address";
const ROW_HEIGHT: f32 = 44.0;
const ROW_RADIUS: u8 = 11;
const ROW_PAD: f32 = 10.0;
const ROW_BADGE_SIZE: f32 = 28.0;
const ROW_TITLE_SIZE: f32 = 14.0;
const ROW_DETAIL_SIZE: f32 = 13.0;
const CARD_RADIUS: u8 = 16;
const CARD_PAD: f32 = 8.0;
/// Between the toolbar's field and its card.
const CARD_GAP: f32 = 6.0;
/// Kept from the page area's edges.
const CARD_MARGIN: f32 = 8.0;
const CARD_MIN_WIDTH: f32 = 360.0;

/// The URL field of one tab.
#[derive(Debug, Default)]
pub struct AddressBar {
    pub text: String,
    /// Set to give the field focus, its text selected, on the next frame.
    pub focus_requested: bool,
    /// The suggestion `↑`/`↓` picked (browser.md §8).
    pub selected: Option<usize>,
}

pub(super) fn address_id(ui: &egui::Ui) -> egui::Id {
    ui.id().with("browser_address")
}

fn is_edited(ui: &egui::Ui) -> bool {
    ui.ctx().memory(|memory| memory.has_focus(address_id(ui)))
}

/// What a typed text offers: a page known to helm, or a search of the words.
enum SuggestionRow {
    Page(Suggestion),
    Search(String),
}

impl SuggestionRow {
    fn url(&self) -> String {
        match self {
            Self::Page(suggestion) => suggestion.url.clone(),
            Self::Search(words) => url::search_url(words),
        }
    }
}

/// The rows for `bar`'s text; none while it still is the page's own URL.
fn suggestion_rows(
    chrome: &BrowserChrome<'_>,
    page_url: &str,
    bar: &AddressBar,
) -> Vec<SuggestionRow> {
    let words = bar.text.trim();
    if words.is_empty() || bar.text == page_url {
        return Vec::new();
    }
    let pages = chrome.library.suggestions(words, chrome.project);
    pages
        .into_iter()
        .map(SuggestionRow::Page)
        .chain(std::iter::once(SuggestionRow::Search(words.to_owned())))
        .collect()
}

/// The row `Enter` opens: the picked one, else the first for typed words; `None`
/// loads a typed address as it is.
fn chosen_row(bar: &AddressBar) -> Option<usize> {
    bar.selected
        .or_else(|| url::is_searched(&bar.text).then_some(0))
}

fn move_selection(ui: &egui::Ui, bar: &mut AddressBar, count: usize) {
    let (down, up) = ui.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
        )
    });
    bar.selected = match (down, up, chosen_row(bar)) {
        (true, _, None) => Some(0),
        (true, _, Some(at)) => Some((at + 1).min(count - 1)),
        (_, true, Some(0)) => None,
        (_, true, Some(at)) => Some(at - 1),
        _ => bar.selected.filter(|&at| at < count),
    };
}

/// Where an address is typed: the panel's app side, the page's URL, the field's
/// place.
pub(super) struct AddressView<'a> {
    pub(super) chrome: &'a BrowserChrome<'a>,
    pub(super) page: &'a PageState,
    pub(super) rect: egui::Rect,
}

pub(super) struct AddressOutput {
    pub(super) has_focus: bool,
    pub(super) pressed: bool,
    pub(super) intent: Option<BrowserIntent>,
    rows: Vec<SuggestionRow>,
}

impl AddressOutput {
    pub(super) fn is_suggesting(&self) -> bool {
        !self.rows.is_empty()
    }
}

struct FieldOutput {
    has_focus: bool,
    pressed: bool,
    /// What the field held on `Enter`.
    entered: Option<String>,
    star_clicked: bool,
}

/// `field` drawn, with what its text suggests: `↑`/`↓` pick a row, `Enter` opens
/// the chosen one, else loads the typed text.
fn with_suggestions(
    ui: &mut egui::Ui,
    view: &AddressView<'_>,
    bar: &mut AddressBar,
    field: impl FnOnce(&mut egui::Ui, &mut AddressBar) -> FieldOutput,
) -> AddressOutput {
    let was_edited = is_edited(ui);
    let mut rows = Vec::new();
    if was_edited {
        rows = suggestion_rows(view.chrome, &view.page.url, bar);
    }
    if !rows.is_empty() {
        move_selection(ui, bar, rows.len());
    }
    let typed_before = bar.text.clone();
    let field = field(ui, bar);
    let intent = match field.entered {
        Some(typed) => Some(match chosen_row(bar).and_then(|at| rows.get(at)) {
            Some(row) => BrowserIntent::Open(row.url()),
            None => BrowserIntent::Load(typed),
        }),
        None => field.star_clicked.then(|| BrowserIntent::ToggleFavorite {
            url: view.page.url.clone(),
            title: view.page.title.clone(),
        }),
    };
    if intent.is_some() {
        bar.selected = None;
    }
    if bar.text != typed_before {
        bar.selected = None;
        rows = suggestion_rows(view.chrome, &view.page.url, bar);
    }
    // A click on a row takes the field's focus on release: the rows stay that
    // frame so the click lands.
    let released = was_edited && ui.input(|i| i.pointer.any_released());
    if !(field.has_focus || released) {
        bar.selected = None;
        rows.clear();
    }
    AddressOutput {
        has_focus: field.has_focus,
        pressed: field.pressed,
        intent,
        rows,
    }
}

/// The toolbar's field: the page's host at rest, ended by its favorite star; the
/// full URL (selected) once clicked.
pub(super) fn address_field(
    ui: &mut egui::Ui,
    colors: &BarColors,
    view: &AddressView<'_>,
    bar: &mut AddressBar,
) -> AddressOutput {
    with_suggestions(ui, view, bar, |ui, bar| {
        let (rect, page) = (view.rect, view.page);
        let edited = is_edited(ui);
        if !edited {
            bar.text.clone_from(&page.url);
        }
        let response = ui
            .interact(rect, ui.id().with("address_field"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::Text);
        if response.clicked() {
            bar.focus_requested = true;
        }
        let radius = egui::CornerRadius::same(FIELD_RADIUS);
        ui.painter().rect_filled(rect, radius, colors.field);
        paint_load_glow(ui, colors, rect, page);
        if !(edited || bar.focus_requested || page.url.is_empty()) {
            response.widget_info(|| egui::WidgetInfo::text_edit(true, "", &page.url, ADDRESS_HINT));
            let star_at = egui::pos2(rect.right() - 5.0 - STAR_SIZE / 2.0, rect.center().y);
            paint_host(
                ui,
                colors,
                rect.with_max_x(star_at.x - STAR_SIZE / 2.0),
                page,
            );
            return FieldOutput {
                has_focus: false,
                pressed: response.is_pointer_button_down_on(),
                entered: None,
                star_clicked: favorite_star(ui, colors, view, star_at),
            };
        }
        if edited {
            ui.painter().rect_stroke(
                rect,
                radius,
                egui::Stroke::new(1.5_f32, colors.accent),
                egui::StrokeKind::Inside,
            );
        }
        let icon_at = egui::pos2(
            rect.left() + FIELD_PAD + SCHEME_ICON_SIZE / 2.0,
            rect.center().y,
        );
        let icon = scheme_icon(page);
        crate::ui::paint_icon(ui.painter(), icon_at, SCHEME_ICON_SIZE, icon, colors.muted);
        let edit = TextInput {
            rect: egui::Rect::from_min_max(
                egui::pos2(
                    icon_at.x + SCHEME_ICON_SIZE / 2.0 + SCHEME_ICON_GAP,
                    rect.top(),
                ),
                egui::pos2(rect.right() - FIELD_PAD, rect.bottom()),
            ),
            text_size: FIELD_TEXT_SIZE,
            colors,
        };
        let mut output = edit.show(ui, bar);
        output.pressed |= response.is_pointer_button_down_on();
        output
    })
}

/// The start page's search: a pill, emptied at rest, ended by its Go button; its
/// suggestions unfold it downward.
pub(super) fn search_field(
    ui: &mut egui::Ui,
    view: &AddressView<'_>,
    bar: &mut AddressBar,
) -> AddressOutput {
    let colors = BarColors::start_page(&view.chrome.hue);
    let backing = ui.painter().add(egui::Shape::Noop);
    let unfolded_id = ui.id().with("search_card");
    // Under the field and the rows, over the page: it swallows the clicks between.
    if let Some(unfolded) = ui.data(|data| data.get_temp::<egui::Rect>(unfolded_id)) {
        ui.interact(unfolded, unfolded_id, egui::Sense::click());
    }
    let rect = view.rect;
    let mut output = with_suggestions(ui, view, bar, |ui, bar| {
        if !(is_edited(ui) || bar.focus_requested) {
            bar.text.clear();
        }
        let icon_at = egui::pos2(
            rect.left() + SEARCH_PAD + SEARCH_ICON_SIZE / 2.0,
            rect.center().y,
        );
        let icon = Icon::Search;
        crate::ui::paint_icon(ui.painter(), icon_at, SEARCH_ICON_SIZE, icon, colors.muted);
        let go = egui::Rect::from_center_size(
            egui::pos2(rect.right() - SEARCH_HEIGHT / 2.0, rect.center().y),
            egui::Vec2::splat(GO_SIZE),
        );
        let typed = bar.text.trim().to_owned();
        let sent = go_button(ui, &colors, go, !typed.is_empty());
        let edit = TextInput {
            rect: egui::Rect::from_min_max(
                egui::pos2(icon_at.x + SEARCH_ICON_SIZE / 2.0 + 13.0, rect.top()),
                egui::pos2(go.left() - 10.0, rect.bottom()),
            ),
            text_size: SEARCH_TEXT_SIZE,
            colors: &colors,
        };
        let mut output = edit.show(ui, bar);
        output.entered = output.entered.or(sent.then_some(typed));
        output
    });
    let surface = SearchSurface {
        fill: colors.field,
        focused: output.has_focus,
    };
    if !output.is_suggesting() {
        ui.data_mut(|data| data.remove::<egui::Rect>(unfolded_id));
        ui.painter().set(backing, surface.shape(rect));
        return output;
    }
    let bottom = ui.clip_rect().bottom() - CARD_MARGIN;
    let shown = rows_in(bottom - rect.bottom() - 2.0 * CARD_PAD, output.rows.len()).max(1);
    let unfolded = rect.with_max_y(rect.bottom() + shown as f32 * ROW_HEIGHT + 2.0 * CARD_PAD);
    ui.data_mut(|data| data.insert_temp(unfolded_id, unfolded));
    ui.painter().set(backing, surface.shape(unfolded));
    ui.painter().hline(
        unfolded.shrink(SEARCH_PAD).x_range(),
        rect.bottom(),
        egui::Stroke::new(1.0_f32, colors.hover),
    );
    let list = SuggestionList {
        chrome: view.chrome,
        colors: &colors,
        rows: &output.rows,
        chosen: chosen_row(bar),
        shown,
        rect: unfolded.with_min_y(rect.bottom()).shrink(CARD_PAD),
    };
    let picked = list.show(ui);
    output.intent = output.intent.or(picked);
    output
}

/// The search's round Go button, lit once there is something to open; `true`
/// when clicked.
fn go_button(ui: &mut egui::Ui, colors: &BarColors, rect: egui::Rect, lit: bool) -> bool {
    let sense = if lit {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let mut response = ui.interact(rect, ui.id().with("search_go"), sense);
    if lit {
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let (fill, ink) = if lit {
        (colors.ink, colors.fill)
    } else {
        (colors.hover, colors.muted)
    };
    ui.painter()
        .circle_filled(rect.center(), GO_SIZE / 2.0, fill);
    crate::ui::paint_icon(
        ui.painter(),
        rect.center(),
        GO_ICON_SIZE,
        Icon::ArrowRight,
        ink,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, lit, "Go"));
    response.clicked()
}

/// What the search and its suggestions stand on.
struct SearchSurface {
    fill: egui::Color32,
    focused: bool,
}

impl SearchSurface {
    fn shape(&self, rect: egui::Rect) -> egui::Shape {
        let radius = egui::CornerRadius::same((SEARCH_HEIGHT / 2.0) as u8);
        let shadow = egui::Shadow {
            offset: [0, 4],
            blur: 24,
            spread: 0,
            color: with_alpha(egui::Color32::BLACK, 70),
        };
        let line = with_alpha(egui::Color32::WHITE, if self.focused { 87 } else { 36 });
        let stroke = egui::Stroke::new(1.0_f32, line);
        let inside = egui::StrokeKind::Inside;
        egui::Shape::Vec(vec![
            shadow.as_shape(rect, radius).into(),
            egui::epaint::RectShape::new(rect, radius, self.fill, stroke, inside).into(),
        ])
    }
}

fn card_shape(rect: egui::Rect) -> egui::Shape {
    let radius = egui::CornerRadius::same(CARD_RADIUS);
    let shadow = egui::Shadow {
        offset: [0, 16],
        blur: 44,
        spread: 0,
        color: with_alpha(egui::Color32::BLACK, 120),
    };
    egui::Shape::Vec(vec![
        shadow.as_shape(rect, radius).into(),
        egui::epaint::RectShape::filled(rect, radius, egui::Color32::WHITE).into(),
    ])
}

fn rows_in(height: f32, count: usize) -> usize {
    ((height / ROW_HEIGHT).floor().max(0.0) as usize).min(count)
}

/// The card under the toolbar's field (browser.md §8), as many rows as fit in
/// the page's `area`; the row clicked, if any.
pub(super) fn suggestions_card(
    ui: &mut egui::Ui,
    view: &AddressView<'_>,
    bar: &AddressBar,
    output: &AddressOutput,
    area: egui::Rect,
) -> Option<BrowserIntent> {
    let field = view.rect;
    let width = field
        .width()
        .max(CARD_MIN_WIDTH)
        .min(area.width() - 2.0 * CARD_MARGIN);
    let top = field.bottom() + CARD_GAP;
    let shown = rows_in(
        area.bottom() - CARD_MARGIN - top - 2.0 * CARD_PAD,
        output.rows.len(),
    );
    if width <= 0.0 || shown == 0 {
        return None;
    }
    let left = (field.center().x - width / 2.0)
        .min(area.right() - CARD_MARGIN - width)
        .max(area.left() + CARD_MARGIN);
    let size = egui::vec2(width, shown as f32 * ROW_HEIGHT + 2.0 * CARD_PAD);
    let card = egui::Rect::from_min_size(egui::pos2(left, top), size);
    // Swallows the clicks between rows: nothing under the card takes them.
    let _ = ui.interact(card, ui.id().with("suggestions"), egui::Sense::click());
    ui.painter().add(card_shape(card));
    let list = SuggestionList {
        chrome: view.chrome,
        colors: &BarColors::card(&view.chrome.hue),
        rows: &output.rows,
        chosen: chosen_row(bar),
        shown,
        rect: card.shrink(CARD_PAD),
    };
    list.show(ui)
}

struct SuggestionList<'a> {
    chrome: &'a BrowserChrome<'a>,
    colors: &'a BarColors,
    rows: &'a [SuggestionRow],
    chosen: Option<usize>,
    /// How many rows show at once, the chosen one among them.
    shown: usize,
    rect: egui::Rect,
}

impl SuggestionList<'_> {
    fn show(&self, ui: &mut egui::Ui) -> Option<BrowserIntent> {
        let colors = self.colors;
        let first = self
            .chosen
            .map_or(0, |at| (at + 1).saturating_sub(self.shown));
        let mut picked = None;
        for (offset, row) in self.rows.iter().skip(first).take(self.shown).enumerate() {
            let at = first + offset;
            let rect = egui::Rect::from_min_size(
                self.rect.min + egui::vec2(0.0, offset as f32 * ROW_HEIGHT),
                egui::vec2(self.rect.width(), ROW_HEIGHT),
            );
            let response = ui
                .interact(rect, ui.id().with(("suggestion", at)), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let chosen = self.chosen == Some(at);
            if chosen || response.hovered() {
                let radius = egui::CornerRadius::same(ROW_RADIUS);
                ui.painter().rect_filled(rect, radius, colors.hover);
            }
            let label = match row {
                SuggestionRow::Page(suggestion) => {
                    self.page_row(ui, rect, suggestion);
                    suggestion.url.clone()
                }
                SuggestionRow::Search(words) => search_row(ui, colors, rect, words),
            };
            if chosen {
                let at = egui::pos2(rect.right() - ROW_PAD - 8.0, rect.center().y);
                crate::ui::paint_icon(ui.painter(), at, 15.0, Icon::CornerDownLeft, colors.ink);
            }
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
            let in_new_tab = response.middle_clicked()
                || (response.clicked() && ui.input(|i| i.modifiers.command));
            if in_new_tab {
                picked = Some(BrowserIntent::OpenInNewTab(row.url()));
            } else if response.clicked() {
                picked = Some(BrowserIntent::Open(row.url()));
            }
        }
        picked
    }

    /// Badge, title, address; at the right its folder, or where helm knows it from.
    fn page_row(&self, ui: &egui::Ui, rect: egui::Rect, suggestion: &Suggestion) {
        let colors = self.colors;
        let painter = ui.painter();
        let (host, path) = url::display_parts(&suggestion.url);
        let title = match suggestion.title.trim() {
            "" => host,
            title => title,
        };
        let badge = Badge {
            center: egui::pos2(
                rect.left() + ROW_PAD + ROW_BADGE_SIZE / 2.0,
                rect.center().y,
            ),
            size: ROW_BADGE_SIZE,
            site: host,
            name: title,
            icon: self.chrome.site_icon(&suggestion.url),
        };
        paint_badge(painter, self.chrome.palette, &badge);
        let origin = match (&suggestion.folder, suggestion.favorite) {
            (Some(folder), _) => folder.as_str(),
            (None, true) => "Favorites",
            (None, false) => "History",
        };
        let detail = |text| Line {
            text,
            font: egui::FontId::proportional(ROW_DETAIL_SIZE),
            color: colors.muted,
            width: rect.width() * 0.25,
        };
        let middle = rect.center().y;
        let origin = detail(origin).galley(painter);
        let origin_left = rect.right() - ROW_PAD - 24.0 - origin.size().x;
        let left = rect.left() + 2.0 * ROW_PAD + ROW_BADGE_SIZE + 2.0;
        let title = Line {
            text: title,
            font: egui::FontId::proportional(ROW_TITLE_SIZE),
            color: colors.ink,
            width: (origin_left - ROW_PAD - left) * 0.7,
        };
        let address_left = title.paint(painter, egui::pos2(left, middle)) + ROW_PAD;
        let address = format!("{host}{path}");
        let address = Line {
            width: origin_left - ROW_PAD - address_left,
            ..detail(&address)
        };
        if address.width > 24.0 {
            address.paint(painter, egui::pos2(address_left, middle));
        }
        painter.galley(
            egui::pos2(origin_left, middle - origin.size().y / 2.0),
            origin,
            colors.muted,
        );
    }
}

/// The words searched on the web, a hairline above; its label.
fn search_row(ui: &egui::Ui, colors: &BarColors, rect: egui::Rect, words: &str) -> String {
    let label = format!("Search Google for “{words}”");
    let icon_at = egui::pos2(
        rect.left() + ROW_PAD + ROW_BADGE_SIZE / 2.0,
        rect.center().y,
    );
    ui.painter().hline(
        rect.x_range(),
        rect.top(),
        egui::Stroke::new(1.0_f32, colors.hover),
    );
    crate::ui::paint_icon(ui.painter(), icon_at, 17.0, Icon::Search, colors.muted);
    let left = rect.left() + 2.0 * ROW_PAD + ROW_BADGE_SIZE + 2.0;
    let line = Line {
        text: &label,
        font: egui::FontId::proportional(ROW_TITLE_SIZE),
        color: colors.ink,
        width: rect.right() - ROW_PAD - 24.0 - left,
    };
    line.paint(ui.painter(), egui::pos2(left, rect.center().y));
    label
}

/// The bare text input of an address, on whatever holds it.
struct TextInput<'a> {
    rect: egui::Rect,
    text_size: f32,
    colors: &'a BarColors,
}

impl TextInput<'_> {
    fn show(&self, ui: &mut egui::Ui, bar: &mut AddressBar) -> FieldOutput {
        let id = address_id(ui);
        let mut edit_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(self.rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        ink_text_input(&mut edit_ui, self.colors);
        let output = egui::TextEdit::singleline(&mut bar.text)
            .id(id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .hint_text(
                egui::RichText::new(ADDRESS_HINT)
                    .size(self.text_size)
                    .color(self.colors.secondary),
            )
            .font(egui::FontId::proportional(self.text_size))
            .text_color(self.colors.ink)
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
            has_focus: output.response.has_focus(),
            pressed: output.response.is_pointer_button_down_on(),
            entered: entered.then(|| bar.text.clone()),
            star_clicked: false,
        }
    }
}

/// The hint, the caret and the selection of a text input on one of the browser's
/// surfaces, whatever the theme behind.
pub(super) fn ink_text_input(ui: &mut egui::Ui, colors: &BarColors) {
    let visuals = ui.visuals_mut();
    visuals.weak_text_color = Some(colors.secondary);
    visuals.text_cursor.stroke.color = colors.accent;
    visuals.selection.bg_fill = with_alpha(colors.accent, 70);
    visuals.selection.stroke.color = colors.ink;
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

/// The scheme icon and the page's host from `rect`'s left.
pub(super) fn paint_host(ui: &egui::Ui, colors: &BarColors, rect: egui::Rect, page: &PageState) {
    let host = url::address_label(&page.url);
    let icon_at = egui::pos2(
        rect.left() + FIELD_PAD + SCHEME_ICON_SIZE / 2.0,
        rect.center().y,
    );
    let icon = scheme_icon(page);
    crate::ui::paint_icon(ui.painter(), icon_at, SCHEME_ICON_SIZE, icon, colors.muted);
    let left = icon_at.x + SCHEME_ICON_SIZE / 2.0 + SCHEME_ICON_GAP;
    let font = egui::FontId::proportional(FIELD_TEXT_SIZE);
    let galley = ui
        .painter()
        .layout_no_wrap(host.to_owned(), font.clone(), colors.ink);
    let top = rect.center().y - galley.size().y / 2.0;
    if galley.size().x <= rect.right() - left {
        ui.painter()
            .galley(egui::pos2(left, top), galley, colors.ink);
        return;
    }
    // Keep the domain suffix or development port, not a misleading prefix.
    let dots = ui.painter().layout_no_wrap("…".into(), font, colors.ink);
    let clip = rect.with_min_x(left + dots.size().x);
    ui.painter().galley(egui::pos2(left, top), dots, colors.ink);
    ui.painter().with_clip_rect(clip).galley(
        egui::pos2(rect.right() - galley.size().x, top),
        galley,
        colors.ink,
    );
}

/// The field's star, filled when the page is a favorite. `true` when clicked.
fn favorite_star(
    ui: &mut egui::Ui,
    colors: &BarColors,
    view: &AddressView<'_>,
    center: egui::Pos2,
) -> bool {
    let chrome = view.chrome;
    let favorite = chrome.library.is_favorite(&view.page.url, chrome.project);
    let label = if favorite {
        "Remove from favorites"
    } else {
        "Add to favorites"
    };
    let rect = egui::Rect::from_center_size(center, egui::Vec2::splat(STAR_SIZE));
    let response = ui
        .interact(rect, ui.id().with("favorite_star"), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label);
    if favorite {
        paint_filled_star(ui.painter(), center, colors.accent);
    } else {
        let ink = if response.hovered() {
            colors.ink
        } else {
            colors.muted
        };
        crate::ui::paint_icon(ui.painter(), center, 14.0, Icon::Star, ink);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    response.clicked()
}

fn paint_filled_star(painter: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
    const POINTS: usize = 5;
    const OUTER: f32 = 6.6;
    const INNER: f32 = 3.0;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, color);
    for step in 0..2 * POINTS {
        let radius = if step % 2 == 0 { OUTER } else { INNER };
        let angle =
            std::f32::consts::PI * step as f32 / POINTS as f32 - std::f32::consts::FRAC_PI_2;
        mesh.colored_vertex(center + radius * egui::Vec2::angled(angle), color);
    }
    for step in 0..2 * POINTS as u32 {
        mesh.add_triangle(0, 1 + step, 1 + (step + 1) % (2 * POINTS as u32));
    }
    painter.add(mesh);
    crate::ui::paint_icon(painter, center, 14.0, Icon::Star, color);
}

/// The load progress, a glow filling the field from the left.
fn paint_load_glow(ui: &egui::Ui, colors: &BarColors, rect: egui::Rect, page: &PageState) {
    let Some(glow) = load_glow(ui, page) else {
        return;
    };
    let alpha = (f32::from(PROGRESS_GLOW_ALPHA) * glow.opacity) as u8;
    let clear = with_alpha(colors.accent, 0);
    let bright = with_alpha(colors.accent, alpha);
    let track = rect.shrink2(egui::vec2(f32::from(FIELD_RADIUS), 0.0));
    let head = track.left() + track.width() * glow.progress;
    let span = egui::Rect::from_x_y_ranges(rect.left()..=head, rect.y_range());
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
    ui.painter().add(mesh);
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
