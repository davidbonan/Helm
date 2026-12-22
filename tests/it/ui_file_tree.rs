use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;

use helm::files::entry_change::{EntryChange, Naming};
use helm::files::file_type::FileType;
use helm::files::search::runner::Ranked;
use helm::files::search::{FileIndex, FileSearch, IndexedFile, SearchQuery};
use helm::files::sidebar::{FilesSidebar, TreeEdit};
use helm::files::tint::StatusTints;
use helm::files::tree::{EntryKind, FolderListing, Listings, TreeEntry};
use helm::git::status::{ChangeKind, FileEntry, RepoStatus};
use helm::theme::Palette;
use helm::ui::file_tree::{files_sidebar, FileTreeState, SearchResults, TreeMenu};
use helm::ui::git_panel::GitIntent;
use helm::workspace_launcher::WorkspaceOpener;

/// The sidebar as the app drives it: rows projected from the listings and the
/// worktree's sidebar state each frame, the frame's intents applied back to it.
struct World {
    listings: Listings,
    tints: StatusTints,
    sidebar: FilesSidebar,
    tree: FileTreeState,
    /// The worktree's files as the search reads them.
    search: FileSearch,
    intents: Vec<GitIntent>,
}

impl World {
    fn apply(&mut self, intent: &GitIntent) {
        let edit = match intent {
            GitIntent::SelectEntry(path) => TreeEdit::Select(path.clone()),
            GitIntent::FoldFolder(folder) => TreeEdit::Fold(folder.clone()),
            GitIntent::UnfoldFolder(folder) => TreeEdit::Unfold(folder.clone()),
            GitIntent::CollapseAllFolders => TreeEdit::CollapseAll,
            GitIntent::ToggleIgnoredFiles => TreeEdit::ToggleIgnored,
            _ => return,
        };
        self.sidebar.apply(edit);
    }
}

fn folder(path: &str, entries: &[(&str, EntryKind, bool)]) -> (String, FolderListing) {
    let entries: Vec<TreeEntry> = entries
        .iter()
        .map(|(name, kind, ignored)| TreeEntry {
            name: (*name).to_owned(),
            kind: *kind,
            ignored: *ignored,
        })
        .collect();
    let total = entries.len();
    (path.to_owned(), FolderListing { entries, total })
}

/// `src/` (`lib.rs`, `main.rs` modified), `target/` ignored (`debug/`), `link`,
/// `README.md` untracked.
fn sample_world(unfolded: &[&str]) -> World {
    let mut listings = Listings::default();
    listings.store(vec![
        folder(
            "",
            &[
                ("src", EntryKind::Folder, false),
                ("target", EntryKind::Folder, true),
                ("link", EntryKind::Symlink, false),
                ("README.md", EntryKind::File, false),
            ],
        ),
        folder(
            "src",
            &[
                ("lib.rs", EntryKind::File, false),
                ("main.rs", EntryKind::File, false),
            ],
        ),
        folder("target", &[("debug", EntryKind::Folder, true)]),
    ]);
    let change = |path: &str, kind| FileEntry {
        path: path.to_owned(),
        kind,
        additions: 0,
        deletions: 0,
    };
    let status = RepoStatus {
        staged: Vec::new(),
        unstaged: vec![
            change("src/main.rs", ChangeKind::Modified),
            change("README.md", ChangeKind::Untracked),
        ],
    };
    World {
        listings,
        tints: StatusTints::of(&status),
        sidebar: FilesSidebar {
            shown: true,
            unfolded: unfolded.iter().map(|folder| (*folder).to_owned()).collect(),
            selected: None,
            hide_ignored: false,
        },
        tree: FileTreeState::default(),
        search: FileSearch::new(FileIndex {
            files: ["README.md", "link", "src/lib.rs", "src/main.rs"]
                .into_iter()
                .map(|path| IndexedFile {
                    path: path.to_owned(),
                    symlink: path == "link",
                    ignored: false,
                })
                .collect(),
            truncated: false,
        }),
        intents: Vec::new(),
    }
}

fn tree_harness(world: World) -> Harness<'static, World> {
    let palette = Palette::dark();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(320.0, 400.0))
        .build_ui_state(
            move |ui, world: &mut World| {
                world.tree.rows = world.listings.rows(&world.sidebar, &world.tints);
                world.tree.selected = world.sidebar.selected.clone();
                world.tree.hide_ignored = world.sidebar.hide_ignored;
                let query = SearchQuery {
                    text: world.tree.query.trim().to_owned(),
                    hide_ignored: world.sidebar.hide_ignored,
                };
                world.tree.search = (!query.text.is_empty()).then(|| {
                    SearchResults::Ranked(Ranked {
                        hits: world.search.hits(&query).into(),
                        truncated: false,
                        query: query.clone(),
                    })
                });
                let menu = TreeMenu {
                    root: Some(std::path::Path::new("/repo")),
                    openers: &[WorkspaceOpener::Zed, WorkspaceOpener::Finder],
                };
                let intents = files_sidebar(ui, &palette, &mut world.tree, menu);
                for intent in &intents {
                    world.apply(intent);
                }
                world.intents.extend(intents);
            },
            world,
        );
    harness.run();
    harness
}

fn selected(harness: &Harness<'_, World>) -> Option<String> {
    harness.state().sidebar.selected.clone()
}

fn text_color(harness: &Harness<'_, World>, text: &str) -> egui::Color32 {
    harness
        .output()
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(shape) if shape.galley.job.text == text => {
                Some(shape.galley.job.sections[0].format.color)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("no text {text:?} painted"))
}

fn dot_colors(harness: &Harness<'_, World>) -> Vec<egui::Color32> {
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Circle(circle) => Some(circle.fill),
            _ => None,
        })
        .collect()
}

/// Ink of the icon painted as `glyph` — a Nerd Font glyph paints in its fallback color.
fn glyph_color(harness: &Harness<'_, World>, glyph: char) -> egui::Color32 {
    harness
        .output()
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(shape) if shape.galley.job.text == glyph.to_string() => {
                Some(shape.fallback_color)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("no glyph U+{:04X} painted", glyph as u32))
}

#[test]
fn a_known_file_type_shows_its_glyph_in_its_color_muted_when_ignored() {
    let palette = Palette::dark();
    let mut world = sample_world(&[]);
    world.listings.store(vec![folder(
        "",
        &[
            ("Cargo.toml", EntryKind::File, false),
            ("build.log", EntryKind::File, true),
            ("notes.xyz", EntryKind::File, false),
        ],
    )]);
    let harness = tree_harness(world);

    assert_eq!(
        glyph_color(&harness, FileType::Cargo.glyph()),
        palette.file_type_color(FileType::Cargo)
    );
    assert_eq!(
        glyph_color(&harness, FileType::Log.glyph()),
        palette.text_muted
    );
    assert_eq!(
        text_color(&harness, &lucide_icons::Icon::File.unicode().to_string()),
        palette.text_secondary,
        "an unknown type keeps the plain file icon"
    );
}

#[test]
fn a_folder_click_unfolds_it_and_shows_its_children() {
    let mut harness = tree_harness(sample_world(&[]));
    assert!(harness.query_by_label("src/main.rs").is_none());

    harness.get_by_label("src").click();
    harness.run();

    assert_eq!(
        harness.state().intents,
        [
            GitIntent::SelectEntry("src".to_owned()),
            GitIntent::UnfoldFolder("src".to_owned())
        ]
    );
    harness.get_by_label("src/main.rs");
    harness.get_by_label("src/lib.rs");
}

#[test]
fn a_file_click_selects_it_and_asks_the_viewer_to_open_it() {
    let mut harness = tree_harness(sample_world(&["src"]));

    harness.get_by_label("src/main.rs").click();
    harness.run();

    assert_eq!(
        harness.state().intents,
        [
            GitIntent::SelectEntry("src/main.rs".to_owned()),
            GitIntent::OpenFile("src/main.rs".to_owned())
        ]
    );
    assert_eq!(
        format!(
            "{:?}",
            harness
                .get_by_label("src/main.rs")
                .accesskit_node()
                .toggled()
        ),
        "Some(True)"
    );
}

#[test]
fn a_right_click_reveals_the_entry_in_the_app_picked_from_the_reveal_submenu() {
    let mut harness = tree_harness(sample_world(&["src"]));

    harness.get_by_label("src").click_secondary();
    harness.run();
    harness.get_by_label("Reveal ⏵").hover();
    harness.run();
    assert!(harness.query_by_label("Zed").is_some());
    harness.get_by_label("Finder").click();
    harness.run();

    assert_eq!(
        harness.state().intents,
        [GitIntent::RevealEntry {
            path: "src".to_owned(),
            opener: WorkspaceOpener::Finder,
        }]
    );
    assert!(harness.query_by_label("Reveal ⏵").is_none(), "menu closed");
}

#[test]
fn a_right_click_copies_the_entry_path_absolute_or_relative() {
    for (entry, copied) in [
        ("Copy path", "/repo/src/main.rs"),
        ("Copy relative path", "src/main.rs"),
    ] {
        let mut harness = tree_harness(sample_world(&["src"]));

        harness.get_by_label("src/main.rs").click_secondary();
        harness.run();
        harness.get_by_label(entry).click();
        harness.step();

        let text =
            harness
                .output()
                .platform_output
                .commands
                .iter()
                .find_map(|command| match command {
                    egui::OutputCommand::CopyText(text) => Some(text.clone()),
                    _ => None,
                });
        assert_eq!(text.as_deref(), Some(copied), "{entry}");
    }
}

/// What picking `entry` in the right-click menu of the row `path` asks for.
fn picked(path: &str, entry: &str) -> Vec<GitIntent> {
    let mut harness = tree_harness(sample_world(&["src"]));
    harness.get_by_label(path).click_secondary();
    harness.run();
    harness.get_by_label(entry).click();
    harness.run();
    std::mem::take(&mut harness.state_mut().intents)
}

#[test]
fn a_right_click_creates_in_the_folder_clicked_or_beside_the_file_clicked() {
    let new_file = |folder: &str| {
        let folder = folder.to_owned();
        [GitIntent::NameEntry(Naming::NewFile { folder })]
    };

    assert_eq!(picked("src", "New file…"), new_file("src"));
    assert_eq!(picked("src/main.rs", "New file…"), new_file("src"));
    assert_eq!(picked("README.md", "New file…"), new_file(""));
    assert_eq!(
        picked("src", "New folder…"),
        [GitIntent::NameEntry(Naming::NewFolder {
            folder: "src".to_owned()
        })]
    );
}

#[test]
fn a_right_click_renames_duplicates_or_trashes_the_entry() {
    let path = "src/main.rs".to_owned();

    assert_eq!(
        picked(&path, "Rename…"),
        [GitIntent::NameEntry(Naming::Rename(path.clone()))]
    );
    assert_eq!(
        picked(&path, "Duplicate"),
        [GitIntent::ChangeEntry(EntryChange::DuplicateFile(
            path.clone()
        ))]
    );
    assert_eq!(
        picked(&path, "Move to Trash"),
        [GitIntent::ChangeEntry(EntryChange::Trash(path.clone()))]
    );
}

#[test]
fn only_a_file_offers_duplicate() {
    for path in ["src", "link"] {
        let mut harness = tree_harness(sample_world(&[]));
        harness.get_by_label(path).click_secondary();
        harness.run();

        assert!(harness.query_by_label("Rename…").is_some(), "{path}");
        assert!(harness.query_by_label("Duplicate").is_none(), "{path}");
    }
}

#[test]
fn a_right_click_below_the_rows_creates_at_the_root() {
    let mut harness = tree_harness(sample_world(&[]));
    let below = egui::pos2(160.0, 380.0);
    harness.hover_at(below);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: below,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    harness.run();

    assert!(harness.query_by_label("Rename…").is_none());
    harness.get_by_label("New file…").click();
    harness.run();

    assert_eq!(
        harness.state().intents,
        [GitIntent::NameEntry(Naming::NewFile {
            folder: String::new()
        })]
    );
}

#[test]
fn ignored_entries_are_muted_and_changes_take_their_git_color() {
    let palette = Palette::dark();
    let harness = tree_harness(sample_world(&["src", "target"]));

    assert_eq!(text_color(&harness, "target"), palette.text_muted);
    assert_eq!(text_color(&harness, "debug"), palette.text_muted);
    assert_eq!(text_color(&harness, "lib.rs"), palette.text_primary);
    assert_eq!(text_color(&harness, "main.rs"), palette.git_modified);
    assert_eq!(text_color(&harness, "README.md"), palette.git_added);
    assert_eq!(
        text_color(&harness, "src"),
        palette.text_primary,
        "a folder shows its change as a dot, not a color"
    );
    assert_eq!(dot_colors(&harness), [palette.git_modified]);
}

#[test]
fn the_arrows_walk_fold_and_unfold_once_a_row_was_clicked() {
    let mut harness = tree_harness(sample_world(&[]));
    harness.get_by_label("src").click();
    harness.run();
    let mut press = |key| {
        harness.key_press(key);
        harness.run();
        selected(&harness)
    };

    assert_eq!(press(egui::Key::ArrowDown).as_deref(), Some("src/lib.rs"));
    assert_eq!(press(egui::Key::ArrowDown).as_deref(), Some("src/main.rs"));
    assert_eq!(press(egui::Key::ArrowLeft).as_deref(), Some("src"));
    assert_eq!(press(egui::Key::ArrowLeft).as_deref(), Some("src"));
    assert!(harness.query_by_label("src/lib.rs").is_none(), "← folds");
    harness.key_press(egui::Key::ArrowRight);
    harness.run();
    harness.get_by_label("src/lib.rs");
    harness.key_press(egui::Key::ArrowRight);
    harness.run();
    assert_eq!(selected(&harness).as_deref(), Some("src/lib.rs"));
    harness.key_press(egui::Key::ArrowUp);
    harness.run();
    assert_eq!(selected(&harness).as_deref(), Some("src"));
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert!(
        harness.query_by_label("src/lib.rs").is_none(),
        "Enter folds"
    );

    let opened: Vec<&GitIntent> = harness
        .state()
        .intents
        .iter()
        .filter(|intent| matches!(intent, GitIntent::OpenFile(_)))
        .collect();
    assert_eq!(
        opened,
        [
            &GitIntent::OpenFile("src/lib.rs".to_owned()),
            &GitIntent::OpenFile("src/main.rs".to_owned())
        ],
        "↓ onto a file opens it, → onto one only selects it"
    );
}

#[test]
fn the_arrows_do_nothing_until_a_row_is_clicked() {
    let mut world = sample_world(&[]);
    world.sidebar.selected = Some("src".to_owned());
    let mut harness = tree_harness(world);

    harness.key_press(egui::Key::ArrowDown);
    harness.key_press(egui::Key::ArrowRight);
    harness.run();

    assert!(harness.state().intents.is_empty());
}

#[test]
fn an_empty_worktree_says_so_and_a_capped_folder_counts_what_it_leaves_out() {
    let mut empty = sample_world(&[]);
    empty.listings = Listings::default();
    empty.listings.store(vec![folder("", &[])]);
    tree_harness(empty).get_by_label("No files");

    let mut capped = sample_world(&[]);
    let (root, mut listing) = folder("", &[("a.txt", EntryKind::File, false)]);
    listing.total = 2_400;
    capped.listings.store(vec![(root, listing)]);
    tree_harness(capped).get_by_label("2399 more not shown");
}

#[test]
fn nothing_shows_until_the_root_is_read() {
    let mut world = sample_world(&[]);
    world.listings = Listings::default();
    let harness = tree_harness(world);

    assert!(harness.query_by_label("No files").is_none());
}

#[test]
fn the_header_names_the_sidebar_and_collapse_all_folds_the_whole_tree() {
    let mut harness = tree_harness(sample_world(&["src", "target"]));
    harness.get_by_label("Files");

    harness.get_by_label("Collapse all").click();
    harness.run();

    assert!(harness.state().sidebar.unfolded.is_empty());
    assert!(harness.query_by_label("src/lib.rs").is_none());
}

fn search_field<'h>(harness: &'h Harness<'static, World>) -> egui_kittest::Node<'h> {
    harness.get_by(|node| format!("{:?}", node.role()) == "TextInput")
}

/// `query` typed in the header's field, the hits projected on the next frame.
fn type_query(harness: &mut Harness<'static, World>, query: &str) {
    search_field(harness).focus();
    harness.run();
    search_field(harness).type_text(query);
    harness.run();
}

#[test]
fn a_query_shows_the_matching_files_in_place_of_the_tree() {
    let mut harness = tree_harness(sample_world(&[]));

    type_query(&mut harness, "lib");

    harness.get_by_label("src/lib.rs");
    assert!(harness.query_by_label("src").is_none(), "the tree is gone");
    assert!(harness.query_by_label("src/main.rs").is_none());
}

#[test]
fn arrows_move_through_the_hits_and_enter_opens_one_revealed_in_the_tree() {
    let mut harness = tree_harness(sample_world(&[]));
    type_query(&mut harness, "src");

    harness.key_press(egui::Key::ArrowDown);
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(
        harness.state().intents,
        [
            GitIntent::RevealInFiles("src/main.rs".to_owned()),
            GitIntent::OpenFile("src/main.rs".to_owned()),
        ]
    );
    assert_eq!(
        harness.state().tree.query,
        "src",
        "the hits stay for the next pick"
    );
}

#[test]
fn escape_clears_the_query_then_leaves_the_field() {
    let mut harness = tree_harness(sample_world(&[]));
    type_query(&mut harness, "lib");

    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(harness.state().tree.query.is_empty());
    harness.get_by_label("src");
    assert!(
        search_field(&harness).is_focused(),
        "the field keeps the keys"
    );

    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(!search_field(&harness).is_focused());
}

#[test]
fn the_eye_hides_the_ignored_entries_until_clicked_again() {
    let mut harness = tree_harness(sample_world(&["target"]));
    harness.get_by_label("target/debug");

    harness.get_by_label("Hide ignored files").click();
    harness.run();
    assert!(harness.state().sidebar.hide_ignored);
    assert!(harness.query_by_label("target").is_none());
    assert!(harness.query_by_label("target/debug").is_none());
    harness.get_by_label("src");

    harness.get_by_label("Hide ignored files").click();
    harness.run();
    harness.get_by_label("target/debug");
}
