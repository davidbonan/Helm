//! The browser panel, headless (specs/browser.md §4, §7, §8).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;

use helm::browser::dialog::{DialogAnswer, DialogKind, PageDialog};
use helm::browser::download::{Download, DownloadStatus};
use helm::browser::import::{ImportSource, ImportStatus};
use helm::browser::library::{Favorite, Library, Visit};
use helm::browser::load_failure::{FailureReason, LoadFailure};
use helm::browser::split::Side;
use helm::browser::{Navigation, PageState};
use helm::theme::Palette;
use helm::ui::browser_panel::{
    browser_panel, BrowserChrome, BrowserIntent, BrowserPanelView, BrowserTabState, TabStrip,
    TabSummary,
};
use helm::ui::browser_split::SplitPartner;

/// What the pane reported on its last frame.
#[derive(Default)]
struct Shown {
    intents: Vec<BrowserIntent>,
    page_rect: Option<egui::Rect>,
    overlaid: bool,
    blocked: bool,
    /// A frame reported a press in the toolbar.
    toolbar_pressed: bool,
    /// The split partner's page area.
    partner_rect: Option<egui::Rect>,
    partner_intents: Vec<BrowserIntent>,
}

type Seen = Rc<RefCell<Shown>>;

const PROJECT: &str = "/dev/helm";

struct Fixture {
    page: Rc<RefCell<PageState>>,
    library: Library,
    palette: Palette,
    /// The other tabs, after the shown one.
    others: Vec<TabSummary>,
    width: f32,
    /// The worktree's server, and whether its Run strip runs it.
    server: Option<String>,
    server_running: bool,
    /// The split partner, second in the row, shown on the right.
    partner: Option<PageState>,
}

impl Fixture {
    fn new(page: PageState, library: Library) -> Self {
        Self {
            page: Rc::new(RefCell::new(page)),
            library,
            palette: Palette::dark(),
            others: Vec::new(),
            width: 800.0,
            server: None,
            server_running: false,
            partner: None,
        }
    }
}

fn mount(fixture: Fixture) -> (Harness<'static, ()>, Seen) {
    let seen = Seen::default();
    let sink = seen.clone();
    let Fixture {
        page,
        library,
        palette,
        others,
        width,
        server,
        server_running,
        partner,
    } = fixture;
    let mut tab = BrowserTabState::default();
    let mut partner_tab = BrowserTabState::default();
    let import = ImportStatus::Idle;
    let icons = HashMap::new();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(width, 500.0))
        .build_ui(move |ui| {
            let chrome = BrowserChrome {
                sites: Some(std::rc::Rc::new(vec!["example.org".into()])),
                palette: &palette,
                server: server.as_deref(),
                server_running,
                full_window: false,
                project: PROJECT,
                library: &library,
                import: &import,
                icons: &icons,
                shots: &icons,
                worktree: std::path::Path::new(PROJECT),
                hue: helm::theme::WORKTREE_HUES[0],
            };
            let page = page.borrow();
            let partner_summary = partner
                .as_ref()
                .map(|partner| tab_summary(&partner.title, &partner.url));
            let strip = TabStrip {
                can_reopen: false,
                tabs: std::iter::once(tab_summary(&page.title, &page.url))
                    .chain(partner_summary)
                    .chain(others.iter().cloned())
                    .collect(),
                active: 0,
                pair: partner.as_ref().map(|_| (0, 1)),
            };
            let view = BrowserPanelView {
                page: &page,
                tab: &mut tab,
                strip: &strip,
                partner: partner.as_ref().map(|partner| SplitPartner {
                    page: partner,
                    tab: &mut partner_tab,
                    side: Side::Right,
                    share: 0.5,
                }),
            };
            let out = browser_panel(ui, &chrome, view);
            let mut seen = sink.borrow_mut();
            seen.intents.extend(out.intents);
            seen.page_rect = out.page_rect;
            seen.overlaid = out.page_overlaid;
            seen.blocked = out.page_blocked;
            seen.toolbar_pressed |= out.clicked;
            seen.partner_rect = out.partner.as_ref().and_then(|half| half.page_rect);
            seen.partner_intents
                .extend(out.partner.into_iter().flat_map(|half| half.intents));
        });
    harness.run();
    (harness, seen)
}

fn pane(page: PageState, library: Library) -> (Harness<'static, ()>, Seen) {
    mount(Fixture::new(page, library))
}

fn tab_summary(title: &str, url: &str) -> TabSummary {
    TabSummary {
        title: title.to_owned(),
        url: url.to_owned(),
        loading: false,
    }
}

/// The shown page, then Docs, Jira, Vite and a pull request.
fn five_tabs(width: f32) -> Fixture {
    Fixture {
        others: vec![
            tab_summary("Docs", "https://docs.rs/"),
            tab_summary("HELM-142", "https://jira.dev/browse/HELM-142"),
            tab_summary("Vite + React", "http://localhost:5173/"),
            tab_summary("Pull request #88", "https://github.com/helm/pull/88"),
        ],
        width,
        ..Fixture::new(page_at("https://kiln.studio/pricing"), Library::default())
    }
}

fn page_at(url: &str) -> PageState {
    PageState {
        url: url.to_owned(),
        title: "Admin".to_owned(),
        ..PageState::default()
    }
}

fn library_with_docs() -> Library {
    let mut library = Library::default();
    library.add_favorites(vec![Favorite {
        title: "Docs".to_owned(),
        url: "https://docs.rs/".to_owned(),
        ..Favorite::default()
    }]);
    library.merge_history(vec![Visit {
        url: "https://doc.rust-lang.org/std/".to_owned(),
        title: "std".to_owned(),
        count: 3,
        last: 1,
    }]);
    library
}

/// The address, or the start page's search: the first text input.
fn type_in_address(harness: &mut Harness<'static, ()>, text: &str) {
    let address = || {
        harness
            .get_all_by_role(egui::accesskit::Role::TextInput)
            .next()
    };
    address().expect("address field").click();
    harness.run();
    let address = || {
        harness
            .get_all_by_role(egui::accesskit::Role::TextInput)
            .next()
    };
    address().expect("address field").type_text(text);
    harness.run();
}

#[test]
fn enter_in_the_url_field_loads_what_was_typed() {
    let (mut harness, seen) = pane(PageState::default(), Library::default());
    type_in_address(&mut harness, "localhost:5173");
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert!(seen
        .borrow()
        .intents
        .contains(&BrowserIntent::Load("localhost:5173".into())));
}

#[test]
fn back_answers_only_when_there_is_history() {
    let (mut harness, seen) = pane(page_at("http://localhost:5173/"), Library::default());
    harness.get_by_label("Back").click();
    harness.run();
    assert!(seen.borrow().intents.is_empty());

    let history = PageState {
        can_go_back: true,
        ..page_at("http://localhost:5173/b")
    };
    let (mut harness, seen) = pane(history, Library::default());
    harness.get_by_label("Back").click();
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::Navigate(Navigation::Back)]
    );
}

#[test]
fn reload_sits_in_the_toolbar() {
    let (mut harness, seen) = pane(page_at("http://localhost:3000/admin"), Library::default());
    harness.get_by_label("Reload (⇧ ignores the cache)").click();
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::Navigate(Navigation::Reload)]
    );
}

fn press_and_release(harness: &mut Harness<'static, ()>, pos: egui::Pos2) {
    harness.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        });
        harness.run();
    }
}

#[test]
fn narrow_toolbar_keeps_the_address_editable_with_both_history_arrows() {
    let page = PageState {
        can_go_back: true,
        can_go_forward: true,
        ..page_at("file:///Users/test/index.html")
    };
    let (mut harness, seen) = mount(Fixture {
        width: 320.0,
        ..Fixture::new(page, Library::default())
    });
    type_in_address(&mut harness, "example.org");
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::Load("example.org".into())]
    );
    harness.get_by_label("Home").click();
    harness.run();
    assert_eq!(
        seen.borrow().intents.last(),
        Some(&BrowserIntent::ToggleStartPage)
    );
}

#[test]
fn a_folded_file_address_shows_the_file_name() {
    let fixture = Fixture::new(
        page_at("file:///Users/test/index.html?preview=1#top"),
        Library::default(),
    );
    let page = fixture.page.clone();
    let (mut harness, _) = mount(fixture);
    page.borrow_mut().scroll_y = 240.0;
    harness.run();
    harness.get_by_label("index.html");
}

#[test]
fn a_press_on_the_url_field_keeps_the_keyboard_off_the_page() {
    let (mut harness, seen) = pane(page_at("http://localhost:3000/admin"), Library::default());
    let address = harness
        .get_all_by_role(egui::accesskit::Role::TextInput)
        .next()
        .expect("address field")
        .rect()
        .center();
    press_and_release(&mut harness, address);
    assert!(!seen.borrow().toolbar_pressed);
}

#[test]
fn a_press_on_reload_gives_the_page_the_keyboard() {
    let (mut harness, seen) = pane(page_at("http://localhost:3000/admin"), Library::default());
    let reload = harness
        .get_by_label("Reload (⇧ ignores the cache)")
        .rect()
        .center();
    press_and_release(&mut harness, reload);
    assert!(seen.borrow().toolbar_pressed);
}

#[test]
fn the_star_toggles_the_page_as_a_favorite() {
    let (mut harness, seen) = pane(page_at("http://localhost:3000/admin"), Library::default());
    harness.get_by_label("Add to favorites").click();
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::ToggleFavorite {
            url: "http://localhost:3000/admin".into(),
            title: "Admin".into(),
        }]
    );
}

#[test]
fn without_a_favorite_home_offers_the_import() {
    let (mut harness, seen) = pane(PageState::default(), Library::default());
    harness.get_by_label("Import from Chrome").click();
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::Import(ImportSource::Chrome)]
    );
}

#[test]
fn a_lone_blank_tab_is_home_not_a_tab() {
    let (harness, _) = pane(PageState::default(), Library::default());
    assert!(harness.query_by_label("Close New tab").is_none());
    let (harness, _) = mount(Fixture {
        others: vec![tab_summary("Docs", "https://docs.rs/")],
        ..Fixture::new(PageState::default(), Library::default())
    });
    harness.get_by_label("Close New tab");
}

#[test]
fn the_go_button_opens_what_was_typed() {
    let (mut harness, seen) = pane(PageState::default(), Library::default());
    type_in_address(&mut harness, "localhost:5173");
    harness.get_by_label("Go").click();
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::Load("localhost:5173".into())]
    );
}

#[test]
fn the_dev_server_shows_its_own_tab_and_no_second_site() {
    let mut library = Library::default();
    library.merge_history(vec![Visit {
        url: "http://localhost:3000/admin".to_owned(),
        title: "Local admin".to_owned(),
        count: 9,
        last: 1,
    }]);
    let (mut harness, seen) = mount(Fixture {
        others: vec![tab_summary("App", "http://localhost:3000/login")],
        server: Some("http://localhost:3000/".to_owned()),
        ..Fixture::new(PageState::default(), library)
    });
    assert!(harness.query_by_label("Local admin").is_none());
    harness.get_by_label("Dev server").click();
    harness.run();
    assert_eq!(seen.borrow().intents, vec![BrowserIntent::SelectTab(1)]);
}

#[test]
fn hovering_a_tab_moves_nothing_in_the_row() {
    let (mut harness, _) = mount(five_tabs(800.0));
    let lefts = |harness: &Harness<'static, ()>| {
        ["Docs", "HELM-142", "Vite + React", "New tab"].map(|label| {
            let tab = harness.get_by_role_and_label(egui::accesskit::Role::Button, label);
            tab.rect().left()
        })
    };
    let at_rest = lefts(&harness);
    let docs = harness.get_by_label("Docs").rect().center();
    harness.event(egui::Event::PointerMoved(docs));
    harness.run();
    assert_eq!(lefts(&harness), at_rest);
}

#[test]
fn home_shows_the_favorites_the_import_in_its_more_menu() {
    let (mut harness, seen) = pane(PageState::default(), library_with_docs());
    harness.get_by_label("Docs").click();
    harness.run();
    harness.get_by_label("More").click();
    harness.run();
    harness.get_by_label("Import from Safari").click();
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![
            BrowserIntent::Open("https://docs.rs/".into()),
            BrowserIntent::Import(ImportSource::Safari),
        ]
    );
}

#[test]
fn arrow_down_then_enter_opens_the_picked_suggestion() {
    let (mut harness, seen) = pane(PageState::default(), library_with_docs());
    type_in_address(&mut harness, "doc");
    assert!(harness
        .query_by_label("https://doc.rust-lang.org/std/")
        .is_some());
    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::Open("https://doc.rust-lang.org/std/".into())]
    );
}

#[test]
fn keyboard_selection_scrolls_into_view_before_enter() {
    let mut library = Library::default();
    for i in 1..=8 {
        library.record_visit(&format!("https://example.org/{i}"), "Example", i);
    }
    let (mut harness, seen) = pane(page_at("https://docs.rs/"), library);
    harness.set_size(egui::vec2(520.0, 260.0));
    harness.run();
    type_in_address(&mut harness, "example");
    assert!(harness.query_by_label("https://example.org/1").is_none());
    for _ in 0..7 {
        harness.key_press(egui::Key::ArrowDown);
        harness.run();
    }
    harness.get_by_label("https://example.org/1");
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::Open("https://example.org/1".into())]
    );
}

#[test]
fn clicking_a_suggestion_opens_it() {
    let (mut harness, seen) = pane(PageState::default(), library_with_docs());
    type_in_address(&mut harness, "doc");
    harness
        .get_by_label("https://doc.rust-lang.org/std/")
        .click();
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::Open("https://doc.rust-lang.org/std/".into())]
    );
}

#[test]
fn imported_favorites_sit_under_their_folder() {
    let mut library = Library::default();
    library.add_favorites(vec![Favorite {
        title: "Jira".to_owned(),
        url: "https://jira.dev/".to_owned(),
        folder: Some("Bookmarks Bar › Work".to_owned()),
        ..Favorite::default()
    }]);
    let (mut harness, seen) = pane(PageState::default(), library);
    harness.get_by_label("Jira").click();
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::Open("https://jira.dev/".into())]
    );
}

#[test]
fn scrolling_down_folds_the_toolbar_to_the_host_and_a_click_unfolds_it() {
    let fixture = Fixture::new(page_at("https://kiln.studio/pricing"), Library::default());
    let page = fixture.page.clone();
    let (mut harness, _) = mount(fixture);
    page.borrow_mut().scroll_y = 240.0;
    harness.run();
    assert!(harness
        .query_by_label("Reload (⇧ ignores the cache)")
        .is_none());

    harness.get_by_label("kiln.studio").click();
    harness.run();
    assert!(harness
        .query_by_label("Reload (⇧ ignores the cache)")
        .is_some());
}

#[test]
fn suggestions_fall_over_the_page_without_taking_its_place() {
    let fixture = Fixture {
        palette: Palette::light(),
        ..Fixture::new(page_at("https://kiln.studio/pricing"), library_with_docs())
    };
    let (mut harness, seen) = mount(fixture);
    type_in_address(&mut harness, "doc");
    harness.get_by_label("https://docs.rs/");
    let seen = seen.borrow();
    assert!(seen.page_rect.is_some() && seen.overlaid);
}

#[test]
fn a_click_on_a_tab_shows_it() {
    let (mut harness, seen) = mount(five_tabs(1280.0));
    harness.get_by_label("HELM-142").click();
    harness.run();
    assert_eq!(seen.borrow().intents, vec![BrowserIntent::SelectTab(2)]);
}

#[test]
fn a_tab_closes_from_its_cross() {
    let (mut harness, seen) = mount(five_tabs(1280.0));
    harness.get_by_label("Docs").hover();
    harness.run();
    harness.get_by_label("Close Docs").click();
    harness.run();
    assert_eq!(seen.borrow().intents, vec![BrowserIntent::CloseTab(1)]);
}

#[test]
fn a_quarter_pane_still_reaches_every_tab() {
    let (mut harness, seen) = mount(five_tabs(400.0));
    harness.get_by_label("Pull request #88").click();
    harness.run();
    assert_eq!(seen.borrow().intents, vec![BrowserIntent::SelectTab(4)]);
}

#[test]
fn the_plus_opens_a_tab() {
    let (mut harness, seen) = pane(page_at("https://kiln.studio/pricing"), Library::default());
    harness.get_by_label("New tab").click();
    harness.run();
    assert_eq!(seen.borrow().intents, vec![BrowserIntent::NewTab]);
}

#[test]
fn with_several_tabs_new_tab_ends_the_tab_row() {
    let (mut harness, seen) = mount(five_tabs(1280.0));
    harness.get_by_label("New tab").click();
    harness.run();
    assert_eq!(seen.borrow().intents, vec![BrowserIntent::NewTab]);
}

fn open_find_bar(harness: &mut Harness<'static, ()>) {
    harness.get_by_label("More").click();
    harness.run();
    harness.get_by_label("Find in Page ⌘F").click();
    harness.run();
}

fn find(text: &str, backwards: bool) -> BrowserIntent {
    BrowserIntent::Find {
        text: text.to_owned(),
        backwards,
    }
}

#[test]
fn the_find_bar_finds_as_typed_then_next_and_previous() {
    let (mut harness, seen) = pane(page_at("https://kiln.studio/pricing"), Library::default());
    open_find_bar(&mut harness);
    harness
        .get_all_by_role(egui::accesskit::Role::TextInput)
        .nth(1)
        .expect("find field after the address")
        .type_text("plan");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![find("plan", false), find("plan", false), find("plan", true)]
    );
}

#[test]
fn esc_closes_the_find_bar_and_gives_the_page_the_keyboard() {
    let (mut harness, seen) = pane(page_at("https://kiln.studio/pricing"), Library::default());
    open_find_bar(&mut harness);
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert_eq!(seen.borrow().intents, vec![BrowserIntent::FocusPage]);
    assert!(harness.query_by_label("Close find bar").is_none());
}

#[test]
fn a_mobile_viewport_centers_a_390_pt_page() {
    let (mut harness, seen) = pane(page_at("https://kiln.studio/pricing"), Library::default());
    harness.get_by_label("More").click();
    harness.run();
    harness.get_by_label("Mobile").click();
    harness.run();
    let page = seen.borrow().page_rect.expect("page shown");
    assert_eq!(page.width(), 390.0);
    assert_eq!(page.center().x, 400.0);
}

fn library_with_work_folder() -> Library {
    let mut library = library_with_docs();
    library.add_favorites(vec![Favorite {
        title: "Jira docs".to_owned(),
        url: "https://jira.dev/docs".to_owned(),
        folder: Some("Bookmarks Bar › Work".to_owned()),
        source: Some(ImportSource::Chrome),
        ..Favorite::default()
    }]);
    library
}

#[test]
fn the_search_finds_favorites_of_every_folder() {
    let (mut harness, seen) = pane(PageState::default(), library_with_work_folder());
    type_in_address(&mut harness, "DOCS");
    harness.get_by_label("https://docs.rs/");
    harness.get_by_label("https://jira.dev/docs").click();
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::Open("https://jira.dev/docs".into())]
    );
}

#[test]
fn the_last_suggestion_searches_the_typed_words() {
    let (mut harness, seen) = pane(PageState::default(), library_with_docs());
    type_in_address(&mut harness, "docs");
    harness.get_by_label("Search Google for “docs”").click();
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::Open(helm::browser::url::search_url("docs"))]
    );
}

#[test]
fn a_cmd_click_opens_the_tile_in_a_new_tab() {
    let (mut harness, seen) = pane(PageState::default(), library_with_docs());
    harness
        .get_by_label("Docs")
        .click_modifiers(egui::Modifiers::COMMAND);
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::OpenInNewTab("https://docs.rs/".into())]
    );
}

#[test]
fn rename_from_the_tile_menu_reports_the_new_title() {
    let (mut harness, seen) = pane(PageState::default(), library_with_docs());
    harness.get_by_label("Docs").click_secondary();
    harness.run();
    harness.get_by_label("Rename…").click();
    harness.run();
    harness.run();
    harness
        .get_all_by_role(egui::accesskit::Role::TextInput)
        .find(|field| field.value().as_deref() == Some("Docs"))
        .expect("rename field")
        .type_text("Rust docs");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::RenameFavorite {
            url: "https://docs.rs/".into(),
            title: "Rust docs".into(),
        }]
    );
}

fn asking(kind: DialogKind) -> PageState {
    PageState {
        dialog: Some(PageDialog {
            kind,
            message: "Delete this invoice?".to_owned(),
            site: "localhost:3000".to_owned(),
        }),
        ..page_at("http://localhost:3000/invoices")
    }
}

#[test]
fn a_confirm_freezes_the_page_under_its_card_and_cancel_answers_it() {
    let (mut harness, seen) = pane(asking(DialogKind::Confirm), Library::default());
    harness.get_by_label("localhost:3000 says");
    harness.get_by_label("Delete this invoice?");
    assert!(seen.borrow().blocked, "the native page would hide the card");
    harness.get_by_label("Cancel").click();
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::AnswerDialog(DialogAnswer::Cancel)]
    );
}

#[test]
fn enter_accepts_a_prompt_with_what_was_typed() {
    let kind = DialogKind::Prompt {
        default: "INV-".to_owned(),
    };
    let (mut harness, seen) = pane(asking(kind), Library::default());
    harness
        .get_all_by_role(egui::accesskit::Role::TextInput)
        .last()
        .expect("prompt field")
        .type_text("42");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::AnswerDialog(DialogAnswer::Accept(
            "INV-42".into()
        ))]
    );
}

fn refused(url: &str) -> PageState {
    PageState {
        failure: Some(LoadFailure {
            url: url.to_owned(),
            reason: FailureReason::Refused,
        }),
        ..page_at(url)
    }
}

#[test]
fn the_stopped_dev_server_s_failure_page_offers_to_run_it() {
    let fixture = Fixture {
        server: Some("http://localhost:3000/".to_owned()),
        ..Fixture::new(
            refused("http://localhost:3000/invoices"),
            Library::default(),
        )
    };
    let (mut harness, seen) = mount(fixture);
    harness.get_by_label("Can't reach localhost:3000");
    assert_eq!(seen.borrow().page_rect, None, "the page view must hide");
    harness.get_by_label("Run server").click();
    harness.run();
    assert_eq!(seen.borrow().intents, vec![BrowserIntent::RunServer]);
}

#[test]
fn another_site_s_failure_page_only_tries_again() {
    let fixture = Fixture {
        server: Some("http://localhost:3000/".to_owned()),
        ..Fixture::new(refused("http://localhost:6006/"), Library::default())
    };
    let (mut harness, seen) = mount(fixture);
    assert!(harness.query_by_label("Run server").is_none());
    harness.get_by_label("Try again").click();
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::Navigate(Navigation::Reload)]
    );
}

#[test]
fn history_clear_requires_confirmation() {
    let (mut harness, seen) = pane(page_at("https://example.org/"), library_with_docs());
    for label in ["More", "History", "Clear History…"] {
        harness.get_by_label(label).click();
        harness.run();
    }
    assert!(seen.borrow().intents.is_empty());
    harness.get_by_label("Clear All History").click();
    harness.run();
    assert_eq!(seen.borrow().intents, vec![BrowserIntent::ClearHistory]);
}

#[test]
fn website_data_removal_targets_only_the_confirmed_site() {
    let (mut harness, seen) = pane(page_at("https://example.org/"), Library::default());
    for label in ["More", "Website Data", "Remove…", "Remove Website Data"] {
        harness.get_by_label(label).click();
        harness.run();
    }
    assert_eq!(
        seen.borrow().intents,
        vec![
            BrowserIntent::RefreshSites,
            BrowserIntent::ClearSite("example.org".into())
        ]
    );
}

#[test]
fn download_controls_target_the_correct_transfer() {
    let download = |id, status| Download {
        id,
        file_name: format!("report-{id}"),
        path: None,
        status,
    };
    let page = PageState {
        downloads: vec![
            download(7, DownloadStatus::Running(None)),
            download(9, DownloadStatus::Interrupted("Offline".into())),
        ],
        ..page_at("https://example.org/")
    };
    let fixture = Fixture::new(page_at("https://example.org/"), Library::default());
    let current = fixture.page.clone();
    let (mut harness, seen) = mount(fixture);
    current.replace(page);
    harness.run_steps(3);
    for label in ["Cancel", "Resume"] {
        harness.get_by_label(label).click();
        harness.run_steps(3);
    }
    assert_eq!(
        seen.borrow().intents,
        vec![
            BrowserIntent::CancelDownload(7),
            BrowserIntent::ResumeDownload(9)
        ]
    );
}

#[test]
fn a_finished_download_reveals_its_file_then_its_row_closes() {
    let path = std::path::PathBuf::from("/Users/me/Downloads/invoices.csv");
    let page = PageState {
        downloads: vec![Download {
            id: 0,
            file_name: "invoices.csv".to_owned(),
            path: Some(path.clone()),
            status: DownloadStatus::Done,
        }],
        ..page_at("http://localhost:3000/invoices")
    };
    let (mut harness, seen) = pane(page, Library::default());
    harness.get_by_label("Show in Finder").click();
    harness.run();
    assert_eq!(
        seen.borrow().intents,
        vec![BrowserIntent::RevealDownload(path)]
    );
    harness.get_by_label("Dismiss").click();
    harness.run();
    assert!(harness.query_by_label("invoices.csv").is_none());
}

fn split_with(partner: PageState, width: f32) -> Fixture {
    Fixture {
        partner: Some(partner),
        width,
        ..Fixture::new(page_at("http://localhost:3000/admin"), Library::default())
    }
}

#[test]
fn a_split_shows_the_partner_on_the_right_of_the_shown_page() {
    let (_harness, seen) = mount(split_with(page_at("https://docs.rs/"), 900.0));
    let seen = seen.borrow();
    let (shown, partner) = (seen.page_rect.unwrap(), seen.partner_rect.unwrap());
    assert!(shown.right() < partner.left(), "{shown:?} then {partner:?}");
    assert!(shown.width() >= 320.0 && partner.width() >= 320.0);
}

#[test]
fn a_panel_too_narrow_for_two_halves_shows_the_shown_page_alone() {
    let (_harness, seen) = mount(split_with(page_at("https://docs.rs/"), 600.0));
    assert!(seen.borrow().page_rect.is_some());
    assert_eq!(seen.borrow().partner_rect, None);
}

#[test]
fn the_partner_s_start_page_answers_for_the_partner() {
    let fixture = Fixture {
        library: library_with_docs(),
        ..split_with(PageState::default(), 900.0)
    };
    let (mut harness, seen) = mount(fixture);
    harness.get_by_label("Docs").click();
    harness.run();
    let seen = seen.borrow();
    assert_eq!(
        seen.partner_intents,
        vec![BrowserIntent::Open("https://docs.rs/".to_owned())]
    );
    assert!(seen.intents.contains(&BrowserIntent::ShowPartner));
}

#[test]
fn a_tab_s_menu_splits_it_with_the_shown_tab() {
    let (mut harness, seen) = mount(five_tabs(900.0));
    harness.get_by_label("Docs").click_secondary();
    harness.run();
    harness.get_by_label("Split with Current Tab").click();
    harness.run();
    assert_eq!(seen.borrow().intents, vec![BrowserIntent::SplitWith(1)]);
}

#[test]
fn a_tab_dropped_on_the_page_s_right_side_joins_the_shown_tab_there() {
    let (mut harness, seen) = mount(five_tabs(900.0));
    let docs = harness.get_by_label("Docs").rect().center();
    let page = seen.borrow().page_rect.unwrap();
    let right_side = egui::pos2(page.right() - 80.0, page.center().y);
    harness.event(egui::Event::PointerMoved(docs));
    harness.event(egui::Event::PointerButton {
        pos: docs,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::default(),
    });
    harness.run();
    for step in 1..=8 {
        harness.event(egui::Event::PointerMoved(
            docs.lerp(right_side, step as f32 / 8.0),
        ));
        harness.run();
    }
    assert!(
        harness.query_by_label("Open on the right").is_none(),
        "painted, not a widget"
    );
    harness.event(egui::Event::PointerButton {
        pos: right_side,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::default(),
    });
    harness.run();
    assert_eq!(seen.borrow().intents, vec![BrowserIntent::SplitWith(1)]);
}
