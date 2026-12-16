use std::cell::RefCell;
use std::rc::Rc;

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;

use helm::git::diff::{DiffLine, FileDiff, Hunk, ImageBlob, LineOrigin};
use helm::git::edit::EditRequest;
use helm::review::{FileComments, ForgeThreads, LineComment, ReviewIntent, ReviewPool};
use helm::theme::Palette;
use helm::ui::diff_view::{
    content_x_offset, diff_view, numbers_x_offset, DiffDisplay, DiffLayout, DiffReview,
    DiffSurface, DiffViewState,
};
use helm::ui::git_panel::GitIntent;

fn line(origin: LineOrigin, content: &str) -> DiffLine {
    DiffLine {
        origin,
        content: content.to_owned(),
        old_lineno: None,
        new_lineno: None,
    }
}

fn sample_diff() -> FileDiff {
    FileDiff {
        path: "src/main.rs".into(),
        binary: false,
        oversize: false,
        hunks: vec![Hunk {
            header: "@@ -1,2 +1,3 @@".into(),
            old_start: 1,
            old_lines: 2,
            new_start: 1,
            new_lines: 3,
            lines: vec![
                line(LineOrigin::Context, "fn main() {\n"),
                line(LineOrigin::Deletion, "    old();\n"),
                line(LineOrigin::Addition, "    new();\n"),
            ],
        }],
        source_lines: Vec::new(),
        image: None,
        editable: false,
    }
}

fn two_hunk_diff() -> FileDiff {
    let mut diff = sample_diff();
    diff.hunks.push(Hunk {
        header: "@@ -20,2 +20,3 @@".into(),
        old_start: 20,
        old_lines: 2,
        new_start: 20,
        new_lines: 3,
        lines: vec![
            line(LineOrigin::Context, "tail() {\n"),
            line(LineOrigin::Deletion, "    old_tail();\n"),
            line(LineOrigin::Addition, "    new_tail();\n"),
        ],
    });
    diff
}

fn adjacent_changed_lines_diff() -> FileDiff {
    FileDiff {
        path: "src/main.rs".into(),
        binary: false,
        oversize: false,
        hunks: vec![Hunk {
            header: "@@ -1,4 +1,4 @@".into(),
            old_start: 1,
            old_lines: 4,
            new_start: 1,
            new_lines: 4,
            lines: vec![
                line(LineOrigin::Deletion, "    delete_a();\n"),
                line(LineOrigin::Deletion, "    delete_b();\n"),
                line(LineOrigin::Addition, "    add_a();\n"),
                line(LineOrigin::Addition, "    add_b();\n"),
            ],
        }],
        source_lines: Vec::new(),
        image: None,
        editable: false,
    }
}

/// Single context-line hunk in the middle of a 9-line file: room to extend on
/// both sides (5 above, 2 below before the end of the file).
fn extendable_diff() -> FileDiff {
    FileDiff {
        path: "src/main.rs".into(),
        binary: false,
        oversize: false,
        hunks: vec![Hunk {
            header: "@@ -7,1 +7,1 @@".into(),
            old_start: 7,
            old_lines: 1,
            new_start: 7,
            new_lines: 1,
            lines: vec![DiffLine {
                origin: LineOrigin::Context,
                content: "mid()\n".to_owned(),
                old_lineno: Some(7),
                new_lineno: Some(7),
            }],
        }],
        source_lines: (1..=9).map(|n| format!("src-line-{n}")).collect(),
        image: None,
        editable: false,
    }
}

/// Clicks the line-number strip of the row containing `label` — the partial-staging
/// pick zone (git.md §4). A click in the content column would place the caret instead.
fn pick_line(harness: &mut Harness<'_, ()>, diff: &FileDiff, label: &str) {
    let row = harness.get_by_label_contains(label).rect();
    let char_w = harness.ctx.fonts_mut(|fonts| {
        fonts
            .glyph_width(&egui::FontId::monospace(12.0), ' ')
            .max(1.0)
    });
    let pos = egui::pos2(row.left() + numbers_x_offset(diff, char_w), row.center().y);
    click_text_at(harness, pos, 1);
}

/// Drives `diff_view` with shared state, returns (emitted intents, close request).
fn drive(
    diff: FileDiff,
    staged: bool,
    actions: impl Fn(&mut Harness<'_, ()>) + 'static,
) -> (Vec<GitIntent>, bool) {
    let palette = Palette::light();
    let intents = Rc::new(RefCell::new(Vec::new()));
    let sink = intents.clone();
    let closed = Rc::new(RefCell::new(false));
    let closed_sink = closed.clone();
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();

    let mut harness = Harness::new_ui(move |ui| {
        let did_close = diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged },
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut sink.borrow_mut(),
            None,
        );
        *closed_sink.borrow_mut() |= did_close;
    });
    harness.run();
    actions(&mut harness);
    harness.run();

    let out = intents.borrow().clone();
    let c = *closed.borrow();
    (out, c)
}

#[test]
fn renders_the_path_and_diff_lines() {
    let palette = Palette::light();
    let diff = sample_diff();
    let mut harness = Harness::new_ui(move |ui| {
        let mut state = DiffViewState::default();
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::Unified,
            },
            &mut state,
            &mut sink,
            None,
        );
    });
    harness.run();

    harness.get_by_label_contains("src/main.rs");
    harness.get_by_label_contains("fn main()");
    harness.get_by_label_contains("old()");
    harness.get_by_label_contains("new()");
}

#[test]
fn a_line_longer_than_the_preview_extends_the_row_past_the_viewport() {
    // The row must be allocated at the line's full width — not clamped to the
    // viewport — so egui exposes a horizontal scrollbar instead of silently
    // clipping the overflow with no way to reach it.
    let palette = Palette::light();
    let long = format!("scroll_marker_{}", "x".repeat(200));
    let diff = FileDiff {
        path: "src/main.rs".into(),
        binary: false,
        oversize: false,
        hunks: vec![Hunk {
            header: "@@ -1 +1 @@".into(),
            old_start: 1,
            old_lines: 1,
            new_start: 1,
            new_lines: 1,
            lines: vec![line(LineOrigin::Addition, &format!("{long}\n"))],
        }],
        source_lines: Vec::new(),
        image: None,
        editable: false,
    };
    let mut harness = Harness::new_ui(move |ui| {
        let mut state = DiffViewState::default();
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::Unified,
            },
            &mut state,
            &mut sink,
            None,
        );
    });
    harness.run();

    let char_w = harness.ctx.fonts_mut(|fonts| {
        fonts
            .glyph_width(&egui::FontId::monospace(12.0), ' ')
            .max(1.0)
    });
    // Same gutter (3 digits) as `copy_diff`, so the content offset matches.
    let content_left = content_x_offset(&copy_diff(""), char_w);
    let row = harness.get_by_label_contains("scroll_marker_").rect();
    assert!(
        row.width() > content_left + 200.0 * char_w,
        "a 200-char line must allocate a row wide enough to hold it (> {} px), got {} px",
        content_left + 200.0 * char_w,
        row.width(),
    );
}

/// Single-hunk diff of `path` whose one line carries `content` — the row width is
/// measured over it.
fn one_line_diff(path: &str, content: &str) -> FileDiff {
    FileDiff {
        path: path.into(),
        binary: false,
        oversize: false,
        hunks: vec![Hunk {
            header: "@@ -1 +1 @@".into(),
            old_start: 1,
            old_lines: 1,
            new_start: 1,
            new_lines: 1,
            lines: vec![line(LineOrigin::Addition, &format!("{content}\n"))],
        }],
        source_lines: Vec::new(),
        image: None,
        editable: false,
    }
}

/// 80-line hunk of `path`, each line tagged `<marker>_<n>` — taller than the
/// viewport, so the view scrolls.
fn tall_diff(path: &str, marker: &str) -> FileDiff {
    FileDiff {
        path: path.into(),
        binary: false,
        oversize: false,
        hunks: vec![Hunk {
            header: "@@ -1,80 +1,80 @@".into(),
            old_start: 1,
            old_lines: 80,
            new_start: 1,
            new_lines: 80,
            lines: (0..80)
                .map(|n| line(LineOrigin::Context, &format!("{marker}_{n:03}()\n")))
                .collect(),
        }],
        source_lines: Vec::new(),
        image: None,
        editable: false,
    }
}

#[test]
fn extending_context_re_measures_the_row_width() {
    // The row width is measured over every displayed line and kept across frames:
    // extended context can bring in a line longer than any hunk line.
    let mut diff = extendable_diff();
    diff.source_lines[1] = format!("src-line-2-{}", "y".repeat(300));
    let (_, _) = drive(diff, false, |h| {
        let narrow = h.get_by_label_contains("mid()").rect().width();
        h.get_by_label("Extend context").click();
        h.run();
        let wide = h.get_by_label_contains("mid()").rect().width();
        assert!(
            wide > narrow + 300.0,
            "the extension brings a 300-char line into view: rows must widen from \
             {narrow} px, got {wide} px"
        );
    });
}

#[test]
fn a_reload_that_keeps_the_hunk_shape_re_measures_the_row_width() {
    // Same path, same hunk geometry, a longer line: the kept width measure has to
    // be dropped or the row stays too narrow to scroll to the end of the line.
    let palette = Palette::light();
    let shown = Rc::new(RefCell::new(one_line_diff("src/main.rs", "short()")));
    let in_ui = shown.clone();
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &in_ui.borrow(),
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut sink,
            None,
        );
    });
    harness.run();
    let narrow = harness.get_by_label_contains("short()").rect().width();

    let reloaded = one_line_diff("src/main.rs", &format!("reload_marker_{}", "z".repeat(300)));
    state.borrow_mut().reconcile(&reloaded);
    *shown.borrow_mut() = reloaded;
    harness.run();

    let wide = harness
        .get_by_label_contains("reload_marker_")
        .rect()
        .width();
    assert!(
        wide > narrow + 300.0,
        "the reloaded line is 300 chars longer: rows must widen from {narrow} px, \
         got {wide} px"
    );
}

#[test]
fn opening_another_file_does_not_inherit_the_previous_scroll_offset() {
    // The scroll offset lives in egui, keyed on the scroll area's id: without a
    // per-file salt the next file opens scrolled where the previous one was left.
    let palette = Palette::light();
    let shown = Rc::new(RefCell::new(tall_diff("src/a.rs", "alpha")));
    let in_ui = shown.clone();
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &in_ui.borrow(),
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut sink,
            None,
        );
    });
    harness.run();
    let top = harness.get_by_label_contains("alpha_000()").rect().top();

    let over_diff = harness.get_by_label_contains("alpha_005()").rect().center();
    for _ in 0..10 {
        harness.event(egui::Event::PointerMoved(over_diff));
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -40.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::default(),
        });
        harness.step();
    }
    assert!(
        harness.query_by_label_contains("alpha_000()").is_none(),
        "the wheel must scroll the first row out of the viewport"
    );

    // What the app does when another file is opened: the view state is reset.
    *shown.borrow_mut() = tall_diff("src/b.rs", "beta");
    state.borrow_mut().clear();
    harness.run();

    let opened = harness.get_by_label_contains("beta_000()").rect().top();
    assert!(
        (opened - top).abs() < 10.0,
        "the newly opened file must start at the top ({top} px), got {opened} px"
    );
}

#[test]
fn adjacent_changed_lines_are_contiguous_so_backgrounds_connect() {
    let palette = Palette::light();
    let diff = adjacent_changed_lines_diff();
    let mut harness = Harness::new_ui(move |ui| {
        let mut state = DiffViewState::default();
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::Unified,
            },
            &mut state,
            &mut sink,
            None,
        );
    });
    harness.run();

    let delete_a = harness.get_by_label_contains("delete_a()").rect();
    let delete_b = harness.get_by_label_contains("delete_b()").rect();
    let add_a = harness.get_by_label_contains("add_a()").rect();
    let add_b = harness.get_by_label_contains("add_b()").rect();
    assert_eq!(delete_a.bottom(), delete_b.top());
    assert_eq!(add_a.bottom(), add_b.top());
}

#[test]
fn unstaged_diff_shows_stage_hunk_button_that_emits_intent() {
    let (intents, _) = drive(sample_diff(), false, |h| {
        h.get_by_label("Stage hunk").click()
    });
    assert!(
        intents.contains(&GitIntent::StageHunk(0)),
        "the Stage hunk button emits StageHunk for hunk 0, got {intents:?}"
    );
}

#[test]
fn staged_diff_shows_unstage_hunk_button_that_emits_intent() {
    let (intents, _) = drive(sample_diff(), true, |h| {
        h.get_by_label("Unstage hunk").click()
    });
    assert!(
        intents.contains(&GitIntent::UnstageHunk(0)),
        "the Unstage hunk button emits UnstageHunk for hunk 0, got {intents:?}"
    );
}

#[test]
fn unstaged_diff_shows_discard_hunk_button_that_emits_intent() {
    let (intents, _) = drive(sample_diff(), false, |h| {
        h.get_by_label("Discard hunk").click()
    });
    assert!(
        intents.contains(&GitIntent::DiscardHunk(0)),
        "the Discard hunk button emits DiscardHunk for hunk 0, got {intents:?}"
    );
}

#[test]
fn staged_diff_has_no_discard_hunk_button() {
    let (_, _) = drive(sample_diff(), true, |h| {
        assert!(
            h.query_by_label("Discard hunk").is_none(),
            "Discard reverts the working tree, so it is never offered on the staged side"
        );
    });
}

#[test]
fn clicking_last_stage_hunk_button_emits_last_hunk_intent() {
    let (intents, _) = drive(two_hunk_diff(), false, |h| {
        h.get_all_by_label("Stage hunk").last().unwrap().click()
    });
    assert!(
        intents.contains(&GitIntent::StageHunk(1)),
        "clicking the last hunk button emits StageHunk(1), got {intents:?}"
    );
}

#[test]
fn selecting_a_line_then_staging_emits_stage_lines_for_that_line() {
    // Line index 2 of the hunk is the `new();` addition. Once selected, the
    // button switches from "Stage hunk" to "Stage lines" and emits StageLines.
    let (intents, _) = drive(sample_diff(), false, |h| {
        pick_line(h, &sample_diff(), "new()");
        h.run();
        h.get_by_label("Stage lines").click();
    });
    assert!(
        intents.contains(&GitIntent::StageLines {
            hunk: 0,
            lines: vec![2],
        }),
        "selecting the addition line drives a partial stage of that line, got {intents:?}"
    );
}

#[test]
fn selecting_a_line_then_unstaging_emits_unstage_lines_for_that_line() {
    let (intents, _) = drive(sample_diff(), true, |h| {
        pick_line(h, &sample_diff(), "new()");
        h.run();
        h.get_by_label("Unstage lines").click();
    });
    assert!(
        intents.contains(&GitIntent::UnstageLines {
            hunk: 0,
            lines: vec![2],
        }),
        "selecting an already-staged line drives a partial unstage of that line, got {intents:?}"
    );
}

#[test]
fn clicking_stage_line_action_emits_stage_lines_for_that_line() {
    let (intents, _) = drive(sample_diff(), false, |h| {
        h.get_all_by_label("Stage line").last().unwrap().click()
    });
    assert!(
        intents.contains(&GitIntent::StageLines {
            hunk: 0,
            lines: vec![2],
        }),
        "clicking the + line action stages that line, got {intents:?}"
    );
}

#[test]
fn clicking_unstage_line_action_emits_unstage_lines_for_that_line() {
    let (intents, _) = drive(sample_diff(), true, |h| {
        h.get_all_by_label("Unstage line").last().unwrap().click()
    });
    assert!(
        intents.contains(&GitIntent::UnstageLines {
            hunk: 0,
            lines: vec![2],
        }),
        "clicking the - line action unstages that line, got {intents:?}"
    );
}

#[test]
fn close_button_requests_close() {
    let (_, closed) = drive(sample_diff(), false, |h| h.get_by_label("Close").click());
    assert!(closed, "clicking Close requests the overlay to close");
}

/// Drives `diff_view` read-only (full-screen commit diff, M9-7).
fn copied_text(harness: &Harness) -> Option<String> {
    harness
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|cmd| match cmd {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
}

fn text_cell(harness: &mut Harness<'_, ()>, label: &str, col: usize) -> egui::Pos2 {
    let row = harness.get_by_label_contains(label).rect();
    let char_w = harness.ctx.fonts_mut(|fonts| {
        fonts
            .glyph_width(&egui::FontId::monospace(12.0), ' ')
            .max(1.0)
    });
    // Same layout as the copy-test diffs (3-digit gutter).
    let content_left = row.left() + content_x_offset(&copy_diff(""), char_w);
    egui::pos2(content_left + (col as f32 + 0.5) * char_w, row.center().y)
}

fn copy_diff(content: &str) -> FileDiff {
    FileDiff {
        path: "notes.txt".into(),
        binary: false,
        oversize: false,
        hunks: vec![Hunk {
            header: "@@ -1 +1 @@".into(),
            old_start: 1,
            old_lines: 1,
            new_start: 1,
            new_lines: 1,
            lines: vec![line(LineOrigin::Addition, content)],
        }],
        source_lines: Vec::new(),
        image: None,
        editable: false,
    }
}

fn click_text_at(harness: &mut Harness<'_, ()>, pos: egui::Pos2, clicks: usize) {
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(pos));
    for _ in 0..clicks {
        for pressed in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            });
        }
    }
    harness.step();
}

fn drive_copy_diff(
    content: &'static str,
    actions: impl Fn(&mut Harness<'_, ()>) + 'static,
) -> Option<String> {
    let palette = Palette::light();
    let diff = copy_diff(content);
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut sink,
            None,
        );
    });
    harness.run();
    actions(&mut harness);
    harness.event(egui::Event::Copy);
    harness.step();
    copied_text(&harness)
}

fn drive_read_only(
    diff: FileDiff,
    actions: impl Fn(&mut Harness<'_, ()>) + 'static,
) -> (Vec<GitIntent>, bool) {
    drive_surface(diff, DiffSurface::Commit, actions)
}

fn drive_surface(
    diff: FileDiff,
    surface: DiffSurface,
    actions: impl Fn(&mut Harness<'_, ()>) + 'static,
) -> (Vec<GitIntent>, bool) {
    drive_as(
        diff,
        DiffDisplay {
            surface,
            layout: DiffLayout::Unified,
        },
        actions,
    )
}

fn drive_side_by_side(
    diff: FileDiff,
    surface: DiffSurface,
    actions: impl Fn(&mut Harness<'_, ()>) + 'static,
) -> (Vec<GitIntent>, bool) {
    drive_as(
        diff,
        DiffDisplay {
            surface,
            layout: DiffLayout::SideBySide,
        },
        actions,
    )
}

fn drive_as(
    diff: FileDiff,
    display: DiffDisplay,
    actions: impl Fn(&mut Harness<'_, ()>) + 'static,
) -> (Vec<GitIntent>, bool) {
    let palette = Palette::light();
    let intents = Rc::new(RefCell::new(Vec::new()));
    let sink = intents.clone();
    let closed = Rc::new(RefCell::new(false));
    let closed_sink = closed.clone();
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();

    let mut harness = Harness::new_ui(move |ui| {
        let did_close = diff_view(
            ui,
            &palette,
            &diff,
            display,
            &mut state_in_ui.borrow_mut(),
            &mut sink.borrow_mut(),
            None,
        );
        *closed_sink.borrow_mut() |= did_close;
    });
    harness.run();
    actions(&mut harness);
    harness.run();

    let out = intents.borrow().clone();
    let c = *closed.borrow();
    (out, c)
}

#[test]
fn read_only_diff_renders_lines_but_no_staging_controls() {
    // Clicking an addition line emits no intent and no staging control is
    // rendered: this is history (git.md §9), not the current index.
    let (intents, _) = drive_read_only(two_hunk_diff(), |h| {
        h.get_by_label_contains("new()").click();
        h.run();
        assert!(h.query_by_label("Stage hunk").is_none());
        assert!(h.query_by_label("Stage line").is_none());
        assert!(h.query_by_label("Unstage hunk").is_none());
        assert!(h.query_by_label("Discard hunk").is_none());
        h.get_by_label_contains("src/main.rs");
        h.get_by_label_contains("new()");
    });
    assert!(
        intents.is_empty(),
        "clicking a line in a read-only diff emits no intent, got {intents:?}"
    );
}

#[test]
fn frozen_inherited_diff_shows_its_content_without_any_staging_control() {
    // While the requested file loads, the previous one stays on screen frozen:
    // its hunks belong to another path, so no granular control is offered and a
    // click on a line emits nothing.
    let (intents, _) = drive_surface(
        two_hunk_diff(),
        DiffSurface::WorkingTreeFrozen { staged: false },
        |h| {
            h.get_by_label_contains("new()").click();
            h.run();
            assert!(h.query_by_label("Stage hunk").is_none());
            assert!(h.query_by_label("Stage lines").is_none());
            assert!(h.query_by_label("Stage line").is_none());
            assert!(h.query_by_label("Unstage hunk").is_none());
            assert!(h.query_by_label("Unstage line").is_none());
            assert!(h.query_by_label("Discard hunk").is_none());
            h.get_by_label_contains("src/main.rs");
            h.get_by_label_contains("new()");
        },
    );
    assert!(
        intents.is_empty(),
        "a frozen inherited diff emits no staging intent, got {intents:?}"
    );
}

#[test]
fn read_only_diff_close_button_requests_close() {
    let (_, closed) = drive_read_only(sample_diff(), |h| h.get_by_label("Close").click());
    assert!(
        closed,
        "Close in a read-only commit diff requests a return to the graph"
    );
}

#[test]
fn drag_then_cmd_c_copies_diff_text_to_clipboard() {
    let text = drive_copy_diff("hello world\n", |harness| {
        let start = text_cell(harness, "hello world", 0);
        let end = text_cell(harness, "hello world", 4);
        harness.event(egui::Event::PointerMoved(start));
        harness.event(egui::Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        });
        harness.run();
        harness.event(egui::Event::PointerMoved(end));
        harness.run();
        harness.event(egui::Event::PointerButton {
            pos: end,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        });
        harness.run();
    });

    assert_eq!(text.as_deref(), Some("hello"));
}

#[test]
fn double_click_then_cmd_c_copies_the_word() {
    let text = drive_copy_diff("hello world\n", |harness| {
        let pos = text_cell(harness, "hello world", 7);
        click_text_at(harness, pos, 2);
        assert!(harness.query_by_label("Stage lines").is_none());
    });

    assert_eq!(text.as_deref(), Some("world"));
}

#[test]
fn triple_click_then_cmd_c_copies_the_whole_line() {
    let text = drive_copy_diff("    hello world\n", |harness| {
        let pos = text_cell(harness, "hello world", 6);
        click_text_at(harness, pos, 3);
    });

    assert_eq!(text.as_deref(), Some("    hello world"));
}

#[test]
fn binary_file_offers_no_line_staging() {
    let palette = Palette::light();
    let diff = FileDiff {
        path: "logo.png".into(),
        binary: true,
        oversize: false,
        hunks: vec![],
        source_lines: vec![],
        image: None,
        editable: false,
    };
    let mut harness = Harness::new_ui(move |ui| {
        let mut state = DiffViewState::default();
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::Unified,
            },
            &mut state,
            &mut sink,
            None,
        );
    });
    harness.run();

    harness.get_by_label_contains("Binary file");
    assert!(
        harness.query_by_label("Stage hunk").is_none(),
        "a binary file shows no per-hunk staging button"
    );
}

#[test]
fn oversize_diff_shows_summary_and_no_line_staging() {
    let palette = Palette::light();
    let diff = FileDiff {
        path: "huge.txt".into(),
        binary: false,
        oversize: true,
        hunks: vec![],
        source_lines: vec![],
        image: None,
        editable: false,
    };
    let mut harness = Harness::new_ui(move |ui| {
        let mut state = DiffViewState::default();
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::Unified,
            },
            &mut state,
            &mut sink,
            None,
        );
    });
    harness.run();

    harness.get_by_label_contains("Large diff");
    assert!(
        harness.query_by_label("Stage hunk").is_none(),
        "an oversize diff shows no per-hunk staging button"
    );
}

#[test]
fn gutter_shows_old_and_new_line_numbers() {
    let palette = Palette::light();
    let diff = FileDiff {
        path: "src/main.rs".into(),
        binary: false,
        oversize: false,
        hunks: vec![Hunk {
            header: "@@ -96,2 +96,2 @@".into(),
            old_start: 96,
            old_lines: 2,
            new_start: 96,
            new_lines: 2,
            lines: vec![
                DiffLine {
                    origin: LineOrigin::Context,
                    content: "fn main() {\n".into(),
                    old_lineno: Some(96),
                    new_lineno: Some(96),
                },
                DiffLine {
                    origin: LineOrigin::Deletion,
                    content: "    old();\n".into(),
                    old_lineno: Some(97),
                    new_lineno: None,
                },
                DiffLine {
                    origin: LineOrigin::Addition,
                    content: "    new();\n".into(),
                    old_lineno: None,
                    new_lineno: Some(97),
                },
            ],
        }],
        source_lines: Vec::new(),
        image: None,
        editable: false,
    };
    let mut harness = Harness::new_ui(move |ui| {
        let mut state = DiffViewState::default();
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::Unified,
            },
            &mut state,
            &mut sink,
            None,
        );
    });
    harness.run();

    // Context: both numbers; deletion: old only; addition: new only.
    harness.get_by_label_contains("96 96  fn main() {");
    harness.get_by_label_contains("97  -    old();");
    harness.get_by_label_contains(" 97 +    new();");
}

#[test]
fn header_shows_addition_and_deletion_totals() {
    let palette = Palette::light();
    let diff = sample_diff();
    let mut harness = Harness::new_ui(move |ui| {
        let mut state = DiffViewState::default();
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::Unified,
            },
            &mut state,
            &mut sink,
            None,
        );
    });
    harness.run();

    harness.get_by_label("+1");
    harness.get_by_label("−1");
}

#[test]
fn extend_context_reveals_five_more_lines_above_and_below() {
    let (_, _) = drive(extendable_diff(), false, |h| {
        assert!(
            h.query_by_label_contains("src-line-2").is_none(),
            "before extension, only the hunk lines are rendered"
        );
        h.get_by_label("Extend context").click();
        h.run();
        // Above: 5 lines (2..6); below: clamped to the end of the file (8..9).
        h.get_by_label_contains("src-line-2");
        h.get_by_label_contains("src-line-6");
        h.get_by_label_contains("src-line-8");
        h.get_by_label_contains("src-line-9");
        assert!(
            h.query_by_label_contains("src-line-1").is_none(),
            "the first line only enters at the next extension"
        );
        h.get_by_label("Extend context").click();
        h.run();
        h.get_by_label_contains("src-line-1");
        assert!(
            h.query_by_label("Extend context").is_none(),
            "the whole file is shown: the button disappears"
        );
    });
}

#[test]
fn extend_context_is_absent_without_source_lines() {
    let (_, _) = drive(sample_diff(), false, |h| {
        assert!(
            h.query_by_label("Extend context").is_none(),
            "without source content (deleted file...), nothing to extend"
        );
    });
}

#[test]
fn read_only_diff_still_offers_context_extension() {
    // Extending context is a view action, not a staging one: also available on
    // the full-screen commit diff (M9-7).
    let (intents, _) = drive_read_only(extendable_diff(), |h| {
        h.get_by_label("Extend context").click();
        h.run();
        h.get_by_label_contains("src-line-2");
        assert!(h.query_by_label("Stage hunk").is_none());
    });
    assert!(intents.is_empty());
}

#[test]
fn reloading_a_shrunk_diff_drops_a_stale_selection_and_signals_it() {
    let palette = Palette::light();
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    // The selection targets line 2 of hunk 0; after reload the file has no hunk
    // ⇒ the selection no longer applies.
    let diff = Rc::new(RefCell::new(sample_diff()));
    let diff_in_ui = diff.clone();

    let mut harness = Harness::new_ui(move |ui| {
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff_in_ui.borrow(),
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut sink,
            None,
        );
    });
    harness.run();
    pick_line(&mut harness, &sample_diff(), "new()");
    harness.run();

    // Disk edit: the diff reloads empty ⇒ reconciliation on the app side.
    let reloaded = FileDiff {
        path: "src/main.rs".into(),
        binary: false,
        oversize: false,
        hunks: vec![],
        source_lines: vec![],
        image: None,
        editable: false,
    };
    let dropped = state.borrow_mut().reconcile(&reloaded);
    *diff.borrow_mut() = reloaded;
    assert!(
        dropped,
        "the selection on a now-absent hunk no longer applies"
    );
    harness.run();

    harness.get_by_label_contains("selection no longer applies");
}

#[test]
fn reloading_a_rewritten_line_drops_the_selection_and_refuses_granular_staging() {
    let palette = Palette::light();
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let diff = Rc::new(RefCell::new(sample_diff()));
    let diff_in_ui = diff.clone();

    let mut harness = Harness::new_ui(move |ui| {
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff_in_ui.borrow(),
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut sink,
            None,
        );
    });
    harness.run();
    pick_line(&mut harness, &sample_diff(), "new()");
    harness.run();
    harness.get_by_label("Stage lines");

    // Disk edit: same hunk shape, same origins, but the picked line was rewritten
    // ⇒ line index 2 no longer points at what the user selected.
    let mut reloaded = sample_diff();
    reloaded.hunks[0].lines[2] = line(LineOrigin::Addition, "    something_else();\n");
    let dropped = state.borrow_mut().reconcile(&reloaded);
    *diff.borrow_mut() = reloaded;
    assert!(
        dropped,
        "a selection whose line content changed no longer applies"
    );
    harness.run();

    harness.get_by_label_contains("selection no longer applies");
    assert!(
        harness.query_by_label("Stage lines").is_none(),
        "the dropped selection leaves whole-hunk staging only"
    );
    harness.get_by_label("Stage hunk");
}

fn tiny_png() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 40, 40, 255]));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("encode a 2x2 PNG");
    bytes
}

#[test]
fn an_image_diff_shows_a_zoomable_preview_instead_of_the_binary_placeholder() {
    let palette = Palette::light();
    let diff = FileDiff {
        path: "assets/logo.png".into(),
        binary: true,
        oversize: false,
        hunks: Vec::new(),
        source_lines: Vec::new(),
        image: Some(ImageBlob {
            bytes: tiny_png(),
            fingerprint: 1,
        }),
        editable: false,
    };
    let mut harness = Harness::new_ui(move |ui| {
        let mut state = DiffViewState::default();
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::Unified,
            },
            &mut state,
            &mut sink,
            None,
        );
    });
    harness.run();

    // The zoom toolbar only exists in the image branch — its presence proves the
    // preview replaced the binary placeholder.
    harness.get_by_label("Fit");
    harness.get_by_label("+");
    assert!(
        harness.query_by_label_contains("Binary file").is_none(),
        "an image file must render a preview, not the binary placeholder",
    );
}

/// Addition line carrying a real `new_lineno`, so the inline editor anchors to a
/// single line (unlike the `None`/`None` lines of `sample_diff`).
fn review_diff() -> FileDiff {
    FileDiff {
        path: "src/main.rs".into(),
        binary: false,
        oversize: false,
        hunks: vec![Hunk {
            header: "@@ -1,1 +1,2 @@".into(),
            old_start: 1,
            old_lines: 1,
            new_start: 1,
            new_lines: 2,
            lines: vec![
                DiffLine {
                    origin: LineOrigin::Context,
                    content: "fn main() {\n".into(),
                    old_lineno: Some(1),
                    new_lineno: Some(1),
                },
                DiffLine {
                    origin: LineOrigin::Addition,
                    content: "    work();\n".into(),
                    old_lineno: None,
                    new_lineno: Some(2),
                },
            ],
        }],
        source_lines: Vec::new(),
        image: None,
        editable: false,
    }
}

/// Drives `diff_view` with review enabled and shared state, returns the emitted
/// review intents after the scripted actions.
fn drive_review(
    diff: FileDiff,
    comments: FileComments,
    actions: impl Fn(&mut Harness<'_, ()>) + 'static,
) -> Vec<ReviewIntent> {
    drive_review_full(diff, comments, actions).0
}

/// Same, also handing back the view state the run left behind.
fn drive_review_full(
    diff: FileDiff,
    comments: FileComments,
    actions: impl Fn(&mut Harness<'_, ()>) + 'static,
) -> (Vec<ReviewIntent>, Rc<RefCell<DiffViewState>>) {
    let palette = Palette::light();
    let git = Rc::new(RefCell::new(Vec::new()));
    let review = Rc::new(RefCell::new(Vec::new()));
    let review_sink = review.clone();
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let comments = Rc::new(comments);
    let comments_in_ui = comments.clone();
    let threads_in_ui = ForgeThreads::new();

    let mut harness = Harness::new_ui(move |ui| {
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut git.borrow_mut(),
            Some(&mut DiffReview {
                comments: comments_in_ui.as_ref(),
                forge: None,
                existing: &threads_in_ui,
                agent: "claude",
                intents: &mut review_sink.borrow_mut(),
                worktree: None,
            }),
        );
    });
    harness.run();
    actions(&mut harness);
    harness.run();

    let out = review.borrow().clone();
    (out, state)
}

#[test]
fn an_open_note_editor_takes_the_keyboard_from_the_sidebar() {
    // The right sidebar renders before the diff, so its `Cmd+Enter` (commit) would
    // fire on the very keystroke that sends the review: the app disarms it off this
    // flag while a note editor holds the text input.
    let (_, idle) = drive_review_full(review_diff(), FileComments::new(), |_| {});
    assert!(
        !idle.borrow().note_editing(),
        "control: no editor open, the sidebar keeps its keys"
    );

    let (_, editing) = drive_review_full(review_diff(), FileComments::new(), |h| {
        h.get_all_by_label("Comment line").last().unwrap().click();
    });
    assert!(
        editing.borrow().note_editing(),
        "an open note editor must disarm the sidebar keys"
    );

    let (_, validated) = drive_review_full(review_diff(), FileComments::new(), |h| {
        h.get_all_by_label("Comment line").last().unwrap().click();
        h.run();
        h.get_by_label("Save note").click();
    });
    assert!(
        !validated.borrow().note_editing(),
        "the sidebar gets its keys back once the note is validated"
    );
}

#[test]
fn clicking_the_note_icon_then_validating_emits_save_comment() {
    let intents = drive_review(review_diff(), FileComments::new(), |h| {
        // The note (✦) icon for the added line opens its inline editor.
        h.get_all_by_label("Comment line").last().unwrap().click();
        h.run();
        h.get_by(|n| format!("{:?}", n.role()) == "MultilineTextInput")
            .type_text("needs rename");
        h.run();
        h.get_by_label("Save note").click();
    });

    assert!(
        intents.iter().any(|i| matches!(
            i,
            ReviewIntent::SaveComment { pool, file, comment }
                if *pool == ReviewPool::Agent
                    && file == "src/main.rs"
                    && comment.new_lineno == Some(2)
                    && comment.note == "needs rename"
        )),
        "Validate must emit SaveComment for the annotated line, got {intents:?}",
    );
}

#[test]
fn the_sparkles_button_saves_the_note_then_sends_the_batch() {
    let intents = drive_review(review_diff(), FileComments::new(), |h| {
        h.get_all_by_label("Comment line").last().unwrap().click();
        h.run();
        h.get_by(|n| format!("{:?}", n.role()) == "MultilineTextInput")
            .type_text("needs rename");
        h.run();
        h.get_by_label("Send review").click();
    });

    let saved = intents
        .iter()
        .position(|i| matches!(i, ReviewIntent::SaveComment { comment, .. } if comment.note == "needs rename"));
    let sent = intents
        .iter()
        .position(|i| matches!(i, ReviewIntent::SendToAgent));
    assert!(
        matches!((saved, sent), (Some(s), Some(t)) if s < t),
        "the Sparkles button must save the note before sending the batch, got {intents:?}",
    );
}

#[test]
fn cmd_enter_saves_the_note_then_sends_the_batch() {
    let intents = drive_review(review_diff(), FileComments::new(), |h| {
        h.get_all_by_label("Comment line").last().unwrap().click();
        h.run();
        h.get_by(|n| format!("{:?}", n.role()) == "MultilineTextInput")
            .type_text("needs rename");
        h.run();
        h.input_mut().events.push(egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        });
    });

    let saved = intents
        .iter()
        .position(|i| matches!(i, ReviewIntent::SaveComment { comment, .. } if comment.note == "needs rename"));
    let sent = intents
        .iter()
        .position(|i| matches!(i, ReviewIntent::SendToAgent));
    assert!(
        matches!((saved, sent), (Some(s), Some(t)) if s < t),
        "⌘↵ must save the note before sending the batch, got {intents:?}",
    );
}

#[test]
fn a_bare_enter_only_queues_the_note() {
    let intents = drive_review(review_diff(), FileComments::new(), |h| {
        h.get_all_by_label("Comment line").last().unwrap().click();
        h.run();
        h.get_by(|n| format!("{:?}", n.role()) == "MultilineTextInput")
            .type_text("needs rename");
        h.run();
        h.input_mut().events.push(egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
    });

    assert!(
        intents
            .iter()
            .any(|i| matches!(i, ReviewIntent::SaveComment { .. })),
        "Enter must still validate the note, got {intents:?}",
    );
    assert!(
        !intents
            .iter()
            .any(|i| matches!(i, ReviewIntent::SendToAgent)),
        "Enter must queue only — sending is ⌘↵, got {intents:?}",
    );
}

/// Drives the PR review surface (two pools) and returns the emitted intents after
/// clicking the gutter button labelled `button`, typing `note`, and validating.
fn drive_pr_review(button: &'static str, note: &'static str) -> Vec<ReviewIntent> {
    drive_pr_review_with(button, move |h| {
        h.get_by(|n| format!("{:?}", n.role()) == "MultilineTextInput")
            .type_text(note);
        h.run();
        h.get_by_label("Save note").click();
    })
}

/// Same, with the note editor open on `button`'s pool and the scripted `actions`
/// driving it instead of the plain type-then-validate.
fn drive_pr_review_with(
    button: &'static str,
    actions: impl Fn(&mut Harness<'_, ()>) + 'static,
) -> Vec<ReviewIntent> {
    let palette = Palette::light();
    let diff = review_diff();
    let review = Rc::new(RefCell::new(Vec::new()));
    let review_sink = review.clone();
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let agent_notes = Rc::new(FileComments::new());
    let agent_in_ui = agent_notes.clone();
    let forge = Rc::new(FileComments::new());
    let forge_in_ui = forge.clone();
    let threads = ForgeThreads::new();

    let mut harness = Harness::new_ui(move |ui| {
        let mut git: Vec<GitIntent> = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::PrReview,
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut git,
            Some(&mut DiffReview {
                comments: agent_in_ui.as_ref(),
                forge: Some(forge_in_ui.as_ref()),
                existing: &threads,
                agent: "claude",
                intents: &mut review_sink.borrow_mut(),
                worktree: None,
            }),
        );
    });
    harness.run();
    harness.get_all_by_label(button).last().unwrap().click();
    harness.run();
    actions(&mut harness);
    harness.run();

    let out = review.borrow().clone();
    out
}

#[test]
fn pr_forge_button_records_a_forge_pool_comment() {
    // The MessageSquarePlus button (slot 0) feeds the forge pool — the comments
    // posted to GitHub / Bitbucket on submit, never sent to the agent.
    let intents = drive_pr_review("Comment for review", "needs rename");
    assert!(
        intents.iter().any(|i| matches!(
            i,
            ReviewIntent::SaveComment { pool, file, comment }
                if *pool == ReviewPool::Forge
                    && file == "src/main.rs"
                    && comment.new_lineno == Some(2)
                    && comment.note == "needs rename"
        )),
        "the forge note button must record a Forge-pool comment, got {intents:?}",
    );
}

#[test]
fn pr_agent_button_records_an_agent_pool_note() {
    // The Sparkles button (slot 1) feeds the separate agent pool — batched to the
    // agent via "Send to …", never posted to the forge.
    let intents = drive_pr_review("Comment line", "ask claude");
    assert!(
        intents.iter().any(|i| matches!(
            i,
            ReviewIntent::SaveComment { pool, file, comment }
                if *pool == ReviewPool::Agent
                    && file == "src/main.rs"
                    && comment.new_lineno == Some(2)
                    && comment.note == "ask claude"
        )),
        "the agent note button must record an Agent-pool note, got {intents:?}",
    );
}

#[test]
fn the_forge_editor_offers_no_send_shortcut() {
    // A forge note is posted publicly on submit: it must never leave on a
    // keystroke, so the pool carries neither the Sparkles button nor ⌘↵.
    let intents = drive_pr_review_with("Comment for review", |h| {
        assert!(
            h.query_by_label("Send review").is_none(),
            "the forge editor must not offer the agent send button",
        );
        h.get_by(|n| format!("{:?}", n.role()) == "MultilineTextInput")
            .type_text("needs rename");
        h.run();
        h.input_mut().events.push(egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        });
    });

    assert!(
        intents.iter().any(|i| matches!(
            i,
            ReviewIntent::SaveComment { pool, comment, .. }
                if *pool == ReviewPool::Forge && comment.note == "needs rename"
        )),
        "⌘↵ must still validate the forge note, got {intents:?}",
    );
    assert!(
        !intents
            .iter()
            .any(|i| matches!(i, ReviewIntent::SendToAgent)),
        "the forge pool must never raise SendToAgent, got {intents:?}",
    );
}

#[test]
fn existing_pr_thread_renders_anchored_read_only() {
    let palette = Palette::light();
    let diff = review_diff();
    let mut existing = ForgeThreads::new();
    existing.insert(
        "src/main.rs".into(),
        std::iter::once((
            (None, Some(2u32)),
            vec![helm::review::ThreadComment {
                author: "octocat".into(),
                body: "please rename work()".into(),
                id: Some(11),
                created_at: String::new(),
                context: None,
                resolved: false,
                thread_id: None,
            }],
        ))
        .collect(),
    );
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let mut git: Vec<GitIntent> = Vec::new();
        let mut intents: Vec<ReviewIntent> = Vec::new();
        let empty = FileComments::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::Commit,
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut git,
            Some(&mut DiffReview {
                comments: &empty,
                forge: None,
                existing: &existing,
                agent: "claude",
                intents: &mut intents,
                worktree: None,
            }),
        );
    });
    harness.run();
    // The posted comment shows anchored under its line (author + body), read-only.
    harness.get_by_label("octocat");
    harness.get_by_label("please rename work()");
}

#[test]
fn new_side_thread_on_a_modified_line_renders_once_not_on_the_deleted_row() {
    let palette = Palette::light();
    // A line modified in place: the deleted row (old 2) and the added row (new 2)
    // share the number 2. A new-side thread keyed (None, Some(2)) must land on the
    // added row only — not duplicate onto the deleted row whose old line is also 2.
    let diff = FileDiff {
        path: "src/main.rs".into(),
        binary: false,
        oversize: false,
        hunks: vec![Hunk {
            header: "@@ -1,2 +1,2 @@".into(),
            old_start: 1,
            old_lines: 2,
            new_start: 1,
            new_lines: 2,
            lines: vec![
                DiffLine {
                    origin: LineOrigin::Context,
                    content: "fn main() {\n".into(),
                    old_lineno: Some(1),
                    new_lineno: Some(1),
                },
                DiffLine {
                    origin: LineOrigin::Deletion,
                    content: "    old();\n".into(),
                    old_lineno: Some(2),
                    new_lineno: None,
                },
                DiffLine {
                    origin: LineOrigin::Addition,
                    content: "    new();\n".into(),
                    old_lineno: None,
                    new_lineno: Some(2),
                },
            ],
        }],
        source_lines: Vec::new(),
        image: None,
        editable: false,
    };
    let mut existing = ForgeThreads::new();
    existing.insert(
        "src/main.rs".into(),
        std::iter::once((
            (None, Some(2u32)),
            vec![helm::review::ThreadComment {
                author: "octocat".into(),
                body: "please rename new()".into(),
                id: Some(22),
                created_at: String::new(),
                context: None,
                resolved: false,
                thread_id: None,
            }],
        ))
        .collect(),
    );
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let mut git: Vec<GitIntent> = Vec::new();
        let mut intents: Vec<ReviewIntent> = Vec::new();
        let empty = FileComments::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::Commit,
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut git,
            Some(&mut DiffReview {
                comments: &empty,
                forge: None,
                existing: &existing,
                agent: "claude",
                intents: &mut intents,
                worktree: None,
            }),
        );
    });
    harness.run();
    assert_eq!(
        harness.get_all_by_label("please rename new()").count(),
        1,
        "a new-side thread on a modified line must render once, not on both rows",
    );
}

#[test]
fn ask_agent_pill_on_a_thread_emits_the_intent() {
    let palette = Palette::light();
    let diff = review_diff();
    let mut existing = ForgeThreads::new();
    existing.insert(
        "src/main.rs".into(),
        std::iter::once((
            (None, Some(2u32)),
            vec![helm::review::ThreadComment {
                author: "octocat".into(),
                body: "please rename work()".into(),
                id: Some(33),
                created_at: String::new(),
                context: None,
                resolved: false,
                thread_id: None,
            }],
        ))
        .collect(),
    );
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let intents = Rc::new(RefCell::new(Vec::<ReviewIntent>::new()));
    let intents_in_ui = intents.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let mut git: Vec<GitIntent> = Vec::new();
        let empty = FileComments::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::Commit,
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut git,
            Some(&mut DiffReview {
                comments: &empty,
                forge: None,
                existing: &existing,
                agent: "claude",
                intents: &mut intents_in_ui.borrow_mut(),
                worktree: None,
            }),
        );
    });
    harness.run();
    harness.get_by_label("Ask claude").click();
    harness.run();

    assert!(
        intents.borrow().iter().any(|i| matches!(
            i,
            ReviewIntent::AskAgentOnThread { file, old, new }
                if file == "src/main.rs" && old.is_none() && *new == Some(2)
        )),
        "the Ask pill must emit AskAgentOnThread anchored at the thread, got {:?}",
        intents.borrow(),
    );
}

#[test]
fn reply_pill_on_a_thread_emits_reply_to_thread() {
    let palette = Palette::light();
    let diff = review_diff();
    let mut existing = ForgeThreads::new();
    existing.insert(
        "src/main.rs".into(),
        std::iter::once((
            (None, Some(2u32)),
            vec![helm::review::ThreadComment {
                author: "octocat".into(),
                body: "please rename work()".into(),
                id: Some(77),
                created_at: String::new(),
                context: None,
                resolved: false,
                thread_id: None,
            }],
        ))
        .collect(),
    );
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let intents = Rc::new(RefCell::new(Vec::<ReviewIntent>::new()));
    let intents_in_ui = intents.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let mut git: Vec<GitIntent> = Vec::new();
        let empty = FileComments::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::PrReview,
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut git,
            Some(&mut DiffReview {
                comments: &empty,
                forge: Some(&empty),
                existing: &existing,
                agent: "claude",
                intents: &mut intents_in_ui.borrow_mut(),
                worktree: None,
            }),
        );
    });
    harness.run();
    // Open the reply editor, type a reply, send it.
    harness.get_by_label("Reply").click();
    harness.run();
    harness
        .get_by(|n| format!("{:?}", n.role()) == "MultilineTextInput")
        .type_text("on it");
    harness.run();
    harness.get_by_label("Send reply").click();
    harness.run();

    assert!(
        intents.borrow().iter().any(|i| matches!(
            i,
            ReviewIntent::ReplyToThread { comment_id, body }
                if *comment_id == 77 && body == "on it"
        )),
        "the Reply editor must emit ReplyToThread for the thread root, got {:?}",
        intents.borrow(),
    );
}

#[test]
fn a_thread_renders_as_one_block_with_a_single_action_bar() {
    // A thread is one block — root plus replies — closed by a single action bar: never
    // one card per comment, never a set of controls per comment, never a detached row
    // floating under the cards.
    let palette = Palette::light();
    let diff = review_diff();
    let comment = |author: &str, body: &str, id: u64| helm::review::ThreadComment {
        author: author.into(),
        body: body.into(),
        id: Some(id),
        created_at: String::new(),
        context: None,
        resolved: false,
        thread_id: None,
    };
    let mut existing = ForgeThreads::new();
    existing.insert(
        "src/main.rs".into(),
        std::iter::once((
            (None, Some(2u32)),
            vec![
                comment("octocat", "please rename work()", 77),
                comment("valentin", "good catch", 78),
            ],
        ))
        .collect(),
    );
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let mut git: Vec<GitIntent> = Vec::new();
        let mut intents: Vec<ReviewIntent> = Vec::new();
        let empty = FileComments::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::PrReview,
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut git,
            Some(&mut DiffReview {
                comments: &empty,
                forge: Some(&empty),
                existing: &existing,
                agent: "claude",
                intents: &mut intents,
                worktree: None,
            }),
        );
    });
    harness.run();

    for label in ["Reply", "Resolve", "Ask claude"] {
        assert_eq!(
            harness.query_all_by_label(label).count(),
            1,
            "a two-comment thread must expose exactly one {label}",
        );
    }

    // Both comments live in the same block, so the thread never renders as a stack of
    // cards: one avatar per comment, one card.
    assert!(
        harness.query_by_label("please rename work()").is_some()
            && harness.query_by_label("good catch").is_some(),
        "the root and its reply must both render inside the thread block",
    );

    // The composer takes the bar's place: the whole bar steps aside, so the thread
    // stays one object while it is being answered.
    harness.get_by_label("Reply").click();
    harness.run();
    assert!(
        harness.query_by_label("Send reply").is_some(),
        "the reply editor must open in the bar's place",
    );
    for label in ["Reply", "Resolve", "Ask claude"] {
        assert!(
            harness.query_by_label(label).is_none(),
            "{label} must step aside while the composer holds the foot",
        );
    }
}

#[test]
fn a_thread_over_an_overflowing_diff_keeps_its_controls_on_screen() {
    // Diff rows are allocated at the width of the longest line so egui exposes a
    // horizontal scrollbar; a comment card sized on that available width would push its
    // right-edge controls past the viewport, out of reach.
    let long = "x".repeat(400);
    let diff = FileDiff {
        path: "src/main.rs".into(),
        binary: false,
        oversize: false,
        hunks: vec![Hunk {
            header: "@@ -1,1 +1,2 @@".into(),
            old_start: 1,
            old_lines: 1,
            new_start: 1,
            new_lines: 2,
            lines: vec![DiffLine {
                origin: LineOrigin::Addition,
                content: format!("{long}\n"),
                old_lineno: None,
                new_lineno: Some(2),
            }],
        }],
        source_lines: Vec::new(),
        image: None,
        editable: false,
    };
    let palette = Palette::light();
    let mut existing = ForgeThreads::new();
    existing.insert(
        "src/main.rs".into(),
        std::iter::once((
            (None, Some(2u32)),
            vec![helm::review::ThreadComment {
                author: "octocat".into(),
                body: "please rename work()".into(),
                id: Some(77),
                created_at: String::new(),
                context: None,
                resolved: false,
                thread_id: None,
            }],
        ))
        .collect(),
    );
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(600.0, 400.0))
        .build_ui(move |ui| {
            let mut git: Vec<GitIntent> = Vec::new();
            let mut intents: Vec<ReviewIntent> = Vec::new();
            let empty = FileComments::new();
            diff_view(
                ui,
                &palette,
                &diff,
                DiffDisplay {
                    surface: DiffSurface::PrReview,
                    layout: DiffLayout::Unified,
                },
                &mut state_in_ui.borrow_mut(),
                &mut git,
                Some(&mut DiffReview {
                    comments: &empty,
                    forge: Some(&empty),
                    existing: &existing,
                    agent: "claude",
                    intents: &mut intents,
                    worktree: None,
                }),
            );
        });
    harness.run();
    harness.run();

    let viewport = 600.0_f32;
    for label in ["Reply", "Resolve", "Ask claude"] {
        let rect = harness.get_by_label(label).rect();
        assert!(
            rect.right() <= viewport,
            "{label} is off the viewport at {rect:?} — the card must clamp to what is \
             visible, not to the widest diff line",
        );
    }
}

#[test]
fn a_resolved_thread_folds_to_one_row_until_it_is_opened() {
    // What is settled must not push the code apart: a resolved thread renders as a
    // single summary row, its body only on demand.
    let palette = Palette::light();
    let diff = review_diff();
    let mut existing = ForgeThreads::new();
    existing.insert(
        "src/main.rs".into(),
        std::iter::once((
            (None, Some(2u32)),
            vec![helm::review::ThreadComment {
                author: "octocat".into(),
                body: "please rename work()".into(),
                id: Some(77),
                created_at: String::new(),
                context: None,
                resolved: true,
                thread_id: None,
            }],
        ))
        .collect(),
    );
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let mut git: Vec<GitIntent> = Vec::new();
        let mut intents: Vec<ReviewIntent> = Vec::new();
        let empty = FileComments::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::PrReview,
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut git,
            Some(&mut DiffReview {
                comments: &empty,
                forge: Some(&empty),
                existing: &existing,
                agent: "claude",
                intents: &mut intents,
                worktree: None,
            }),
        );
    });
    harness.run();

    assert!(
        harness.query_by_label("please rename work()").is_none(),
        "a resolved thread must stay folded: its body is not drawn",
    );
    for label in ["Reply", "Reopen", "Ask claude"] {
        assert!(
            harness.query_by_label(label).is_none(),
            "{label} belongs to the body, which is folded away",
        );
    }

    harness.get_by_label_contains("Resolved thread").click();
    harness.run();
    assert!(
        harness.query_by_label("please rename work()").is_some(),
        "clicking the summary row must open the thread",
    );
    assert!(
        harness.query_by_label("Reopen").is_some(),
        "an opened resolved thread offers Reopen in its bar",
    );
    assert!(
        harness.query_by_label_contains("Resolved thread").is_some(),
        "the summary row stays as the block's head, now a fold-back control",
    );
}

#[test]
fn review_chip_opens_a_popover_listing_comments_with_send() {
    let mut comments = FileComments::new();
    helm::review::add_comment(
        &mut comments,
        "src/main.rs",
        LineComment {
            old_lineno: None,
            new_lineno: Some(2),
            code: "    work();".into(),
            note: "needs rename".into(),
        },
    );

    let intents = drive_review(review_diff(), comments, |h| {
        // The recap chip carries the count and toggles the popover.
        h.get_by_label("Review notes").click();
        h.run();
        assert!(
            h.query_all_by_label_contains("needs rename")
                .next()
                .is_some(),
            "the popover lists the stored note",
        );
        h.get_by_label("Delete review note");
        h.get_by_label("Send to claude").click();
    });

    assert!(
        intents
            .iter()
            .any(|i| matches!(i, ReviewIntent::SendToAgent)),
        "the popover Send button must emit SendToAgent, got {intents:?}",
    );
}

#[test]
fn the_editor_delete_icon_removes_the_comment() {
    let mut comments = FileComments::new();
    helm::review::add_comment(
        &mut comments,
        "src/main.rs",
        LineComment {
            old_lineno: None,
            new_lineno: Some(2),
            code: "    work();".into(),
            note: "needs rename".into(),
        },
    );

    let intents = drive_review(review_diff(), comments, |h| {
        // Click the saved note card to re-open its editor, then ✕ deletes it.
        h.get_by_label("Edit review note").click();
        h.run();
        h.get_by_label("Delete note").click();
    });

    assert!(
        intents.iter().any(|i| matches!(
            i,
            ReviewIntent::DeleteComment { file, line, .. }
                if file == "src/main.rs" && *line == Some(2)
        )),
        "the editor ✕ must emit DeleteComment for the line, got {intents:?}",
    );
}

#[test]
fn clicking_outside_the_editor_validates_the_note() {
    let intents = drive_review(review_diff(), FileComments::new(), |h| {
        // Open the added line's editor, type, then click outside (the header
        // Close button): the field loses focus, which validates.
        h.get_all_by_label("Comment line").last().unwrap().click();
        h.run();
        h.get_by(|n| format!("{:?}", n.role()) == "MultilineTextInput")
            .type_text("outside save");
        h.run();
        h.get_by_label("Close").click();
        h.run();
        h.run();
    });

    assert!(
        intents.iter().any(|i| matches!(
            i,
            ReviewIntent::SaveComment { file, comment, .. }
                if file == "src/main.rs"
                    && comment.new_lineno == Some(2)
                    && comment.note == "outside save"
        )),
        "losing focus must emit SaveComment for the annotated line, got {intents:?}",
    );
}

#[test]
fn freezing_the_diff_keeps_the_scroll_of_the_file_still_on_screen() {
    // Clicking another file freezes the one on screen for the worker round-trip:
    // same path, same content, only the granular controls withdrawn. Keying the
    // scroll offset on the surface variant would send it back to the top for the
    // whole window.
    let palette = Palette::light();
    let diff = tall_diff("src/a.rs", "alpha");
    let surface = Rc::new(RefCell::new(DiffSurface::WorkingTree { staged: false }));
    let surface_in_ui = surface.clone();
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: *surface_in_ui.borrow(),
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut sink,
            None,
        );
    });
    harness.run();

    let over_diff = harness.get_by_label_contains("alpha_005()").rect().center();
    for _ in 0..10 {
        harness.event(egui::Event::PointerMoved(over_diff));
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -40.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::default(),
        });
        harness.step();
    }
    assert!(
        harness.query_by_label_contains("alpha_000()").is_none(),
        "the wheel must scroll the first row out of the viewport"
    );
    let first_visible = |h: &mut Harness<'_, ()>| -> usize {
        (0..80)
            .find(|n| {
                h.query_by_label_contains(&format!("alpha_{n:03}()"))
                    .is_some()
            })
            .expect("some row must remain visible")
    };
    let scrolled = first_visible(&mut harness);
    assert!(scrolled > 10, "the wheel barely moved: row {scrolled}");

    *surface.borrow_mut() = DiffSurface::WorkingTreeFrozen { staged: false };
    harness.run();

    let frozen = first_visible(&mut harness);
    assert!(
        frozen.abs_diff(scrolled) <= 5,
        "freezing the diff moved the view from row {scrolled} to row {frozen} \
         (row 0 = scrolled back to the top)"
    );
}

/// Editable working-tree diff (git.md §4): a 3-line file whose single hunk covers all of
/// it, carrying the `source_lines` the inline editor seeds its buffer from.
fn editable_diff() -> FileDiff {
    let row = |origin, content: &str, old, new| DiffLine {
        origin,
        content: content.to_owned(),
        old_lineno: old,
        new_lineno: new,
    };
    FileDiff {
        path: "src/main.rs".into(),
        binary: false,
        oversize: false,
        hunks: vec![Hunk {
            header: "@@ -1,3 +1,3 @@".into(),
            old_start: 1,
            old_lines: 3,
            new_start: 1,
            new_lines: 3,
            lines: vec![
                row(LineOrigin::Context, "fn main() {\n", Some(1), Some(1)),
                row(LineOrigin::Deletion, "    old();\n", Some(2), None),
                row(LineOrigin::Addition, "    new();\n", None, Some(2)),
                row(LineOrigin::Context, "}\n", Some(3), Some(3)),
            ],
        }],
        source_lines: vec!["fn main() {".into(), "    new();".into(), "}".into()],
        image: None,
        editable: true,
    }
}

fn char_width(harness: &mut Harness<'_, ()>) -> f32 {
    harness.ctx.fonts_mut(|fonts| {
        fonts
            .glyph_width(&egui::FontId::monospace(12.0), ' ')
            .max(1.0)
    })
}

/// Pointer position at column `col` of the content column of the row containing `label`.
fn content_cell(
    harness: &mut Harness<'_, ()>,
    diff: &FileDiff,
    label: &str,
    col: usize,
) -> egui::Pos2 {
    let row = harness.get_by_label_contains(label).rect();
    let char_w = char_width(harness);
    let content_left = row.left() + content_x_offset(diff, char_w);
    egui::pos2(content_left + (col as f32 + 0.5) * char_w, row.center().y)
}

/// Drives `diff_view` on the working tree and hands the shared state back, so a test can
/// read the inline editor the interaction opened.
fn drive_edit(
    diff: FileDiff,
    actions: impl Fn(&mut Harness<'_, ()>) + 'static,
) -> Rc<RefCell<DiffViewState>> {
    let palette = Palette::light();
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut sink,
            None,
        );
    });
    harness.run();
    actions(&mut harness);
    harness.run();
    state
}

#[test]
fn a_content_click_opens_the_inline_editor_with_the_caret_where_it_landed() {
    // Column 4 of the `    new();` addition — the caret must land there, not at the
    // start of the buffer: the typed character proves where it went.
    let state = drive_edit(editable_diff(), |h| {
        let pos = content_cell(h, &editable_diff(), "new()", 4);
        click_text_at(h, pos, 1);
        h.run();
        h.input_mut().events.push(egui::Event::Text("X".to_owned()));
        h.run();
    });

    let edit = state
        .borrow()
        .inline_edit()
        .cloned()
        .expect("a click in the content column opens the editor");
    assert_eq!(edit.anchor, 0);
    assert_eq!(
        edit.target.range,
        0..3,
        "the editor writes back the hunk's new side"
    );
    assert_eq!(edit.target.original, vec!["fn main() {", "    new();", "}"]);
    assert_eq!(
        edit.buffer, "fn main() {\n    Xnew();\n}",
        "the character must land at the clicked column of the clicked line"
    );
}

#[test]
fn a_content_click_on_a_non_editable_diff_places_no_caret() {
    let mut diff = editable_diff();
    diff.editable = false;
    let state = drive_edit(diff, |h| {
        let pos = content_cell(h, &editable_diff(), "new()", 4);
        click_text_at(h, pos, 1);
        h.run();
        h.get_by_label_contains("new()");
    });

    assert!(
        state.borrow().inline_edit().is_none(),
        "a diff the worker judged unwritable keeps its rows: the click does nothing"
    );
}

#[test]
fn the_open_editor_keeps_the_rows_horizontal_metrics() {
    drive_edit(editable_diff(), |h| {
        let row = h.get_by_label_contains("new()").rect();
        let char_w = char_width(h);
        let content_left = row.left() + content_x_offset(&editable_diff(), char_w);
        click_text_at(
            h,
            egui::pos2(content_left + 0.5 * char_w, row.center().y),
            1,
        );
        h.run();

        let editor = h
            .get_by(|n| format!("{:?}", n.role()) == "MultilineTextInput")
            .rect();
        assert!(
            (editor.left() - content_left).abs() <= 1.0,
            "the buffer's text must start where the rows' content started \
             ({content_left} px), got {} px",
            editor.left(),
        );
        assert!(
            (editor.height() - 3.0 * row.height()).abs() <= 1.0,
            "3 buffer lines must occupy the band of 3 diff rows ({} px), got {} px",
            3.0 * row.height(),
            editor.height(),
        );
    });
}

#[test]
fn escape_closes_the_inline_editor_before_the_diff() {
    let state = drive_edit(editable_diff(), |h| {
        let pos = content_cell(h, &editable_diff(), "new()", 0);
        click_text_at(h, pos, 1);
        h.run();
        h.key_press(egui::Key::Escape);
        h.run();
        h.get_by_label_contains("new()");
    });

    assert!(
        state.borrow().inline_edit().is_none(),
        "the first Esc leaves the editor and gives the rows back"
    );
}

#[test]
fn the_number_strip_still_picks_a_line_when_the_diff_is_editable() {
    // Same gesture as on a read-only-ish diff: the pick moved to the strip, so an
    // editable diff keeps partial staging alongside the caret.
    let (intents, _) = drive(editable_diff(), false, |h| {
        pick_line(h, &editable_diff(), "new()");
        h.run();
        h.get_by_label("Stage lines").click();
    });

    assert!(
        intents.contains(&GitIntent::StageLines {
            hunk: 0,
            lines: vec![2],
        }),
        "a click on the number strip picks the line for partial staging, got {intents:?}"
    );
}

/// Two editable hunks far enough apart to anchor two distinct windows (git.md §4).
fn two_hunk_editable_diff() -> FileDiff {
    let row = |origin, content: &str, old, new| DiffLine {
        origin,
        content: content.to_owned(),
        old_lineno: old,
        new_lineno: new,
    };
    FileDiff {
        path: "src/main.rs".into(),
        binary: false,
        oversize: false,
        hunks: vec![
            Hunk {
                header: "@@ -1,2 +1,2 @@".into(),
                old_start: 1,
                old_lines: 2,
                new_start: 1,
                new_lines: 2,
                lines: vec![
                    row(LineOrigin::Deletion, "aaa\n", Some(1), None),
                    row(LineOrigin::Addition, "AAA\n", None, Some(1)),
                    row(LineOrigin::Context, "two\n", Some(2), Some(2)),
                ],
            },
            Hunk {
                header: "@@ -5,2 +5,2 @@".into(),
                old_start: 5,
                old_lines: 2,
                new_start: 5,
                new_lines: 2,
                lines: vec![
                    row(LineOrigin::Deletion, "bbb\n", Some(5), None),
                    row(LineOrigin::Addition, "BBB\n", None, Some(5)),
                    row(LineOrigin::Context, "six\n", Some(6), Some(6)),
                ],
            },
        ],
        source_lines: [
            "AAA", "two", "three", "four", "BBB", "six", "seven", "eight",
        ]
        .iter()
        .map(|l| (*l).to_owned())
        .collect(),
        image: None,
        editable: true,
    }
}

/// Opens the editor on the row carrying `label` and lets it take the focus.
fn open_editor(harness: &mut Harness<'_, ()>, diff: &FileDiff, label: &str) {
    let pos = content_cell(harness, diff, label, 0);
    click_text_at(harness, pos, 1);
    harness.run();
    harness.run();
}

#[test]
fn reopening_the_editor_starts_a_fresh_undo_history() {
    // egui keys the undo history on the widget id, which every hunk shares: a `Cmd+Z`
    // here must never resurrect the buffer of the hunk edited before — the save would
    // write it to *this* hunk's range.
    let state = drive_edit(two_hunk_editable_diff(), |h| {
        open_editor(h, &two_hunk_editable_diff(), "AAA");
        h.input_mut().events.push(egui::Event::Text("X".to_owned()));
        h.run();
        h.key_press(egui::Key::Escape);
        h.run();
        open_editor(h, &two_hunk_editable_diff(), "BBB");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run();
    });

    let edit = state.borrow().inline_edit().cloned().expect("editor open");
    assert_eq!(
        edit.target.range,
        4..6,
        "the second editor anchors on its own hunk"
    );
    assert_eq!(
        edit.buffer, "BBB\nsix",
        "`Cmd+Z` must undo inside this buffer, not restore the previous hunk's"
    );
}

#[test]
fn cmd_z_undoes_inside_the_buffer() {
    let state = drive_edit(two_hunk_editable_diff(), |h| {
        open_editor(h, &two_hunk_editable_diff(), "AAA");
        h.input_mut().events.push(egui::Event::Text("X".to_owned()));
        h.run();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run();
    });

    let edit = state.borrow().inline_edit().cloned().expect("editor open");
    assert_eq!(
        edit.buffer, "AAA\ntwo",
        "resetting the undo history must not cost the undo of what was just typed"
    );
}

#[test]
fn cmd_s_leaves_the_editor() {
    let state = drive_edit(two_hunk_editable_diff(), |h| {
        open_editor(h, &two_hunk_editable_diff(), "AAA");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
        h.run();
    });

    assert!(
        state.borrow().inline_edit().is_none(),
        "`Cmd+S` steps out of the buffer, exactly as clicking elsewhere does"
    );
}

#[test]
fn a_click_outside_the_buffer_leaves_the_editor() {
    let state = drive_edit(two_hunk_editable_diff(), |h| {
        open_editor(h, &two_hunk_editable_diff(), "AAA");
        // The other hunk's number strip: outside the buffer, and not a content column.
        pick_line(h, &two_hunk_editable_diff(), "BBB");
        h.run();
    });

    assert!(
        state.borrow().inline_edit().is_none(),
        "a click anywhere but the buffer leaves the editor (git.md §4)"
    );
}

#[test]
fn a_reload_that_renumbers_the_hunks_drops_the_editor() {
    let state = drive_edit(two_hunk_editable_diff(), |h| {
        open_editor(h, &two_hunk_editable_diff(), "BBB");
    });
    assert_eq!(
        state.borrow().inline_edit().map(|e| e.anchor),
        Some(1),
        "the editor opened on the second hunk"
    );

    // The first hunk vanished (staged elsewhere, or reverted): index 1 now addresses a
    // hunk the user never pointed at.
    let mut reloaded = two_hunk_editable_diff();
    reloaded.hunks.remove(0);
    state.borrow_mut().reconcile(&reloaded);

    assert!(
        state.borrow().inline_edit().is_none(),
        "a reload that renumbers the hunks must not leave the caret on another one"
    );
}

#[test]
fn a_reload_that_rewrites_the_anchored_lines_drops_the_editor() {
    let state = drive_edit(two_hunk_editable_diff(), |h| {
        open_editor(h, &two_hunk_editable_diff(), "BBB");
    });

    let mut reloaded = two_hunk_editable_diff();
    reloaded.source_lines[5] = "SIX".into();
    state.borrow_mut().reconcile(&reloaded);

    assert!(
        state.borrow().inline_edit().is_none(),
        "lines rewritten on disk under the buffer void its anchor"
    );
}

#[test]
fn a_reload_of_another_file_drops_the_editor() {
    let state = drive_edit(two_hunk_editable_diff(), |h| {
        open_editor(h, &two_hunk_editable_diff(), "AAA");
    });

    let mut other = two_hunk_editable_diff();
    other.path = "src/other.rs".into();
    state.borrow_mut().reconcile(&other);

    assert!(
        state.borrow().inline_edit().is_none(),
        "the buffer belongs to the file it was opened on, never to the next one"
    );
}

#[test]
fn a_reload_leaves_an_untouched_anchor_alone() {
    let state = drive_edit(two_hunk_editable_diff(), |h| {
        open_editor(h, &two_hunk_editable_diff(), "BBB");
        h.input_mut().events.push(egui::Event::Text("X".to_owned()));
        h.run();
    });

    state.borrow_mut().reconcile(&two_hunk_editable_diff());

    let edit = state.borrow().inline_edit().cloned().expect("editor kept");
    assert_eq!(
        edit.buffer, "XBBB\nsix",
        "the 1 s poll must not cost what is being typed"
    );
}

#[test]
fn a_frozen_surface_leaves_the_editor() {
    let palette = Palette::light();
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let frozen = Rc::new(std::cell::Cell::new(false));
    let frozen_in_ui = frozen.clone();
    let diff = two_hunk_editable_diff();
    let mut harness = Harness::new_ui(move |ui| {
        let mut sink = Vec::new();
        let surface = if frozen_in_ui.get() {
            DiffSurface::WorkingTreeFrozen { staged: false }
        } else {
            DiffSurface::WorkingTree { staged: false }
        };
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface,
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut sink,
            None,
        );
    });
    harness.run();
    open_editor(&mut harness, &two_hunk_editable_diff(), "AAA");
    assert!(state.borrow().inline_edit().is_some(), "editor opened");

    // A file switch freezes the previous file's rows while the new diff is computed.
    frozen.set(true);
    harness.run();

    assert!(
        state.borrow().inline_edit().is_none(),
        "a read-only surface keeps no caret: the rows on screen are no longer writable"
    );
}

/// Drives `diff_view` on a working-tree surface with a caller-owned state, and hands
/// back the intents it emitted — an inline editor's writes leave that way (git.md §4).
/// `step_dt` is the clock each frame advances by: a test about idle typing steps in
/// tenths of a second rather than sixtieths.
fn drive_editor(
    state: Rc<RefCell<DiffViewState>>,
    diff: FileDiff,
    staged: bool,
    step_dt: f32,
    actions: impl Fn(&mut Harness<'_, ()>) + 'static,
) -> Vec<GitIntent> {
    let palette = Palette::light();
    let intents = Rc::new(RefCell::new(Vec::new()));
    let sink = intents.clone();
    let mut harness = Harness::builder()
        .with_step_dt(step_dt)
        .build_ui(move |ui| {
            diff_view(
                ui,
                &palette,
                &diff,
                DiffDisplay {
                    surface: DiffSurface::WorkingTree { staged },
                    layout: DiffLayout::Unified,
                },
                &mut state.borrow_mut(),
                &mut sink.borrow_mut(),
                None,
            );
        });
    harness.run();
    actions(&mut harness);
    harness.run();
    let out = intents.borrow().clone();
    out
}

/// The writes a run asked for, in order.
fn writes(intents: &[GitIntent]) -> Vec<EditRequest> {
    intents
        .iter()
        .filter_map(|intent| match intent {
            GitIntent::FlushEdit(request) => Some(request.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn cmd_s_writes_the_buffer_it_leaves() {
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let intents = drive_editor(state.clone(), editable_diff(), false, 1.0 / 60.0, |h| {
        open_editor(h, &editable_diff(), "new()");
        h.input_mut().events.push(egui::Event::Text("X".to_owned()));
        h.run();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
        h.run();
    });

    assert!(state.borrow().inline_edit().is_none(), "the editor is left");
    let written = writes(&intents);
    assert_eq!(written.len(), 1, "one write, got {written:?}");
    assert_eq!(written[0].path, "src/main.rs");
    assert_eq!(written[0].range, 0..3);
    assert_eq!(written[0].original, vec!["fn main() {", "    new();", "}"]);
    assert_eq!(written[0].replacement, "fn main() {\nX    new();\n}");
    assert!(!written[0].stage_after, "the Unstaged side stays unstaged");
    assert!(!written[0].force, "a first write never overrides anything");
}

#[test]
fn esc_rolls_the_typed_buffer_back() {
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let intents = drive_editor(state.clone(), editable_diff(), false, 1.0 / 60.0, |h| {
        open_editor(h, &editable_diff(), "new()");
        h.input_mut().events.push(egui::Event::Text("Y".to_owned()));
        h.run();
        h.key_press(egui::Key::Escape);
        h.run();
    });

    assert!(state.borrow().inline_edit().is_none(), "the editor is left");
    assert!(
        writes(&intents).is_empty(),
        "`Esc` discards the session: nothing reaches the working tree, got {intents:?}"
    );
}

#[test]
fn an_untouched_buffer_leaves_without_a_write() {
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let intents = drive_editor(state, editable_diff(), false, 1.0 / 60.0, |h| {
        open_editor(h, &editable_diff(), "new()");
        // The exit that keeps the change: even it has nothing to write here.
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
        h.run();
    });

    assert!(
        writes(&intents).is_empty(),
        "a caret that typed nothing writes nothing, got {intents:?}"
    );
}

#[test]
fn a_click_outside_writes_the_buffer_it_leaves() {
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let intents = drive_editor(
        state.clone(),
        two_hunk_editable_diff(),
        false,
        1.0 / 60.0,
        |h| {
            open_editor(h, &two_hunk_editable_diff(), "AAA");
            h.input_mut().events.push(egui::Event::Text("Z".to_owned()));
            h.run();
            // The other hunk's number strip: outside the buffer, not a content column.
            pick_line(h, &two_hunk_editable_diff(), "BBB");
            h.run();
        },
    );

    assert!(state.borrow().inline_edit().is_none());
    assert_eq!(
        writes(&intents).first().map(|r| r.replacement.clone()),
        Some("ZAAA\ntwo".to_owned()),
        "got {intents:?}"
    );
}

#[test]
fn a_pause_in_the_typing_writes_nothing() {
    // What makes `Esc` a rollback: an open buffer only travels on a deliberate exit, so
    // seconds of idle typing leave the working tree untouched (git.md §4).
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let intents = drive_editor(state.clone(), editable_diff(), false, 0.5, |h| {
        open_editor(h, &editable_diff(), "new()");
        h.input_mut().events.push(egui::Event::Text("W".to_owned()));
        h.run_steps(6);
    });

    assert!(
        state.borrow().inline_edit().is_some(),
        "the editor stays open on its buffer"
    );
    assert!(
        writes(&intents).is_empty(),
        "nothing is written without an exit gesture, got {intents:?}"
    );
}

#[test]
fn an_edit_made_from_the_staged_side_asks_for_its_stage() {
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let intents = drive_editor(state, editable_diff(), true, 1.0 / 60.0, |h| {
        open_editor(h, &editable_diff(), "new()");
        h.input_mut().events.push(egui::Event::Text("S".to_owned()));
        h.run();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
        h.run();
    });

    assert!(
        writes(&intents).first().is_some_and(|r| r.stage_after),
        "an edit lands in the section it was made from, got {intents:?}"
    );
}

#[test]
fn moving_the_caret_to_another_hunk_writes_the_buffer_it_leaves() {
    // The caret moves in a single gesture (git.md §4) — including *up*, where the new
    // editor is opened before the old one's rows are reached again.
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let intents = drive_editor(
        state.clone(),
        two_hunk_editable_diff(),
        false,
        1.0 / 60.0,
        |h| {
            open_editor(h, &two_hunk_editable_diff(), "BBB");
            h.input_mut().events.push(egui::Event::Text("Q".to_owned()));
            h.run();
            let pos = content_cell(h, &two_hunk_editable_diff(), "AAA", 0);
            click_text_at(h, pos, 1);
            h.run();
        },
    );

    let written = writes(&intents);
    assert_eq!(written.len(), 1, "got {intents:?}");
    assert_eq!(written[0].range, 4..6, "the range the caret is leaving");
    assert_eq!(written[0].replacement, "QBBB\nsix");
    assert_eq!(
        state.borrow().inline_edit().map(|edit| edit.anchor),
        Some(0),
        "the caret has moved to the clicked hunk"
    );
}

/// A write the worker refused, as `on_edit` hands it to the view.
fn refused_write() -> EditRequest {
    EditRequest {
        path: "src/main.rs".to_owned(),
        range: 0..3,
        original: vec!["fn main() {".into(), "    new();".into(), "}".into()],
        replacement: "fn main() {\n    typed();\n}".to_owned(),
        stage_after: false,
        whole_file: false,
        force: false,
    }
}

#[test]
fn overwrite_re_sends_the_refused_write_without_its_precondition() {
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    state.borrow_mut().edit_diverged(refused_write());
    let intents = drive_editor(state.clone(), editable_diff(), false, 1.0 / 60.0, |h| {
        h.get_by_label("Overwrite").click();
        h.run();
    });

    let written = writes(&intents);
    assert_eq!(written.len(), 1, "got {intents:?}");
    assert!(written[0].force, "Overwrite drops the precondition");
    assert_eq!(
        written[0].replacement, "fn main() {\n    typed();\n}",
        "the typed buffer is what gets written — it was never dropped"
    );
}

#[test]
fn reload_drops_the_buffer_and_re_reads_the_file() {
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    state.borrow_mut().edit_diverged(refused_write());
    let intents = drive_editor(state.clone(), editable_diff(), false, 1.0 / 60.0, |h| {
        open_editor(h, &editable_diff(), "new()");
        h.input_mut().events.push(egui::Event::Text("T".to_owned()));
        h.run();
        h.get_by_label("Reload").click();
        h.run();
    });

    assert!(
        state.borrow().inline_edit().is_none(),
        "Reload takes the disk's version: the editor goes with the buffer"
    );
    assert!(
        intents.contains(&GitIntent::OpenDiff {
            path: "src/main.rs".to_owned(),
            staged: false,
        }),
        "got {intents:?}"
    );
    assert!(
        writes(&intents).is_empty(),
        "the dropped buffer is not written on the way out, got {intents:?}"
    );
}

#[test]
fn a_notice_answered_leaves_the_screen() {
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    state.borrow_mut().edit_diverged(refused_write());
    drive_editor(state.clone(), editable_diff(), false, 1.0 / 60.0, |h| {
        h.get_by_label("Overwrite").click();
        h.run();
        assert!(
            h.query_by_label("Overwrite").is_none(),
            "an answered notice is gone"
        );
    });
}

#[test]
fn a_file_switch_writes_the_buffer_of_the_section_it_was_typed_in() {
    // The freeze that comes with a switch is the flush point: the buffer must reach the
    // file — and the section — it came from, not the diff about to replace it.
    let palette = Palette::light();
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let intents = Rc::new(RefCell::new(Vec::new()));
    let sink = intents.clone();
    let frozen = Rc::new(std::cell::Cell::new(false));
    let frozen_in_ui = frozen.clone();
    let diff = editable_diff();
    let mut harness = Harness::new_ui(move |ui| {
        let surface = if frozen_in_ui.get() {
            DiffSurface::WorkingTreeFrozen { staged: true }
        } else {
            DiffSurface::WorkingTree { staged: true }
        };
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface,
                layout: DiffLayout::Unified,
            },
            &mut state_in_ui.borrow_mut(),
            &mut sink.borrow_mut(),
            None,
        );
    });
    harness.run();
    open_editor(&mut harness, &editable_diff(), "new()");
    harness
        .input_mut()
        .events
        .push(egui::Event::Text("F".to_owned()));
    harness.run();

    frozen.set(true);
    harness.run();

    let written = writes(&intents.borrow());
    assert_eq!(written.len(), 1, "got {:?}", intents.borrow());
    assert_eq!(written[0].replacement, "fn main() {\nF    new();\n}");
    assert!(
        written[0].stage_after,
        "a Staged edit stays staged even when the freeze is what flushed it"
    );
}

/// Editable diff whose only hunk **deletes** lines: nothing on the new side, so no
/// working-tree text a caret could land on (git.md §4).
fn deletion_only_diff() -> FileDiff {
    FileDiff {
        path: "src/main.rs".into(),
        binary: false,
        oversize: false,
        hunks: vec![Hunk {
            header: "@@ -2,1 +1,0 @@".into(),
            old_start: 2,
            old_lines: 1,
            new_start: 1,
            new_lines: 0,
            lines: vec![DiffLine {
                origin: LineOrigin::Deletion,
                content: "    gone();\n".to_owned(),
                old_lineno: Some(2),
                new_lineno: None,
            }],
        }],
        source_lines: vec!["fn main() {".into()],
        image: None,
        editable: true,
    }
}

#[test]
fn a_hunk_with_no_new_side_takes_no_caret() {
    let state = drive_edit(deletion_only_diff(), |h| {
        let pos = content_cell(h, &deletion_only_diff(), "gone()", 0);
        click_text_at(h, pos, 1);
        h.run();
    });

    assert!(
        state.borrow().inline_edit().is_none(),
        "a hunk that only deletes lines has no buffer to open"
    );
}

#[test]
fn a_hunk_past_the_line_cap_takes_no_caret() {
    // `new_lines` past `MAX_EDIT_LINES` (2 000): the cap is judged on the hunk's claim,
    // before its new side is even read.
    let mut diff = editable_diff();
    diff.hunks[0].new_lines = 2_001;
    let state = drive_edit(diff, |h| {
        let pos = content_cell(h, &editable_diff(), "new()", 0);
        click_text_at(h, pos, 1);
        h.run();
    });

    assert!(state.borrow().inline_edit().is_none());
}

fn numbered(origin: LineOrigin, content: &str, old: Option<u32>, new: Option<u32>) -> DiffLine {
    DiffLine {
        origin,
        content: format!("{content}\n"),
        old_lineno: old,
        new_lineno: new,
    }
}

/// `docs/notes.md`: a kept paragraph, a rewritten one, a brand new one.
fn markdown_diff() -> FileDiff {
    use LineOrigin::*;
    FileDiff {
        path: "docs/notes.md".into(),
        binary: false,
        oversize: false,
        hunks: vec![Hunk {
            header: "@@ -3,3 +3,5 @@".into(),
            old_start: 3,
            old_lines: 3,
            new_start: 3,
            new_lines: 5,
            lines: vec![
                numbered(Context, "Kept paragraph.", Some(3), Some(3)),
                numbered(Context, "", Some(4), Some(4)),
                numbered(Deletion, "Old paragraph.", Some(5), None),
                numbered(Addition, "Rewritten paragraph.", None, Some(5)),
                numbered(Context, "", Some(6), Some(6)),
                numbered(Addition, "Brand new paragraph.", None, Some(7)),
            ],
        }],
        source_lines: [
            "# Title",
            "",
            "Kept paragraph.",
            "",
            "Rewritten paragraph.",
            "",
            "Brand new paragraph.",
        ]
        .map(str::to_owned)
        .to_vec(),
        image: None,
        editable: false,
    }
}

struct MarkdownDiff {
    diff: FileDiff,
    worktree: Option<std::path::PathBuf>,
    state: DiffViewState,
    intents: Vec<GitIntent>,
}

fn markdown_harness(worktree: Option<&str>) -> Harness<'static, MarkdownDiff> {
    let palette = Palette::dark();
    let comments = FileComments::new();
    let threads = ForgeThreads::new();
    let mut harness = Harness::new_ui_state(
        move |ui, md: &mut MarkdownDiff| {
            let mut review = Vec::new();
            diff_view(
                ui,
                &palette,
                &md.diff,
                DiffDisplay {
                    surface: DiffSurface::WorkingTree { staged: false },
                    layout: DiffLayout::Unified,
                },
                &mut md.state,
                &mut md.intents,
                Some(&mut DiffReview {
                    comments: &comments,
                    forge: None,
                    existing: &threads,
                    agent: "claude",
                    intents: &mut review,
                    worktree: md.worktree.as_deref(),
                }),
            );
        },
        MarkdownDiff {
            diff: markdown_diff(),
            worktree: worktree.map(std::path::PathBuf::from),
            state: DiffViewState::default(),
            intents: Vec::new(),
        },
    );
    harness.run();
    harness
}

#[test]
fn a_markdown_diff_previews_the_whole_file_marking_the_blocks_it_touches() {
    let mut harness = markdown_harness(Some("/repo"));
    harness.get_by_label("Preview").click();
    harness.run();

    harness.get_by_label("Title");
    harness.get_by_label("Kept paragraph.");
    assert_eq!(harness.query_all_by_label("Modified").count(), 1);
    assert_eq!(harness.query_all_by_label("Added").count(), 1);
}

#[test]
fn another_file_opens_on_its_code() {
    let mut harness = markdown_harness(Some("/repo"));
    harness.get_by_label("Preview").click();
    harness.run();

    harness.state_mut().diff.path = "docs/other.md".into();
    harness.run();

    assert!(harness.query_by_label("Added").is_none());
    harness.get_by_label_contains("Brand new paragraph.");
}

#[test]
fn without_a_worktree_to_resolve_in_there_is_no_preview() {
    let harness = markdown_harness(None);
    assert!(harness.query_by_label("Preview").is_none());
}

#[test]
fn layout_toggle_asks_for_the_side_by_side_layout() {
    let (intents, _) = drive(sample_diff(), false, |h| {
        h.get_by_label("Side-by-side diff").click();
    });
    assert!(
        intents.contains(&GitIntent::SetDiffLayout(DiffLayout::SideBySide)),
        "the header toggle switches every diff to side by side, got {intents:?}"
    );
}

#[test]
fn side_by_side_shows_a_context_line_on_both_sides() {
    drive_side_by_side(sample_diff(), DiffSurface::Commit, |h| {
        assert_eq!(h.get_all_by_label_contains("fn main()").count(), 2);
        h.get_by_label("Unified diff");
    });
}

#[test]
fn side_by_side_stage_line_action_stages_the_addition_facing_its_deletion() {
    let (intents, _) = drive_side_by_side(
        sample_diff(),
        DiffSurface::WorkingTree { staged: false },
        |h| h.get_all_by_label("Stage line").last().unwrap().click(),
    );
    assert!(
        intents.contains(&GitIntent::StageLines {
            hunk: 0,
            lines: vec![2],
        }),
        "the right half's + stages the addition, got {intents:?}"
    );
}

#[test]
fn side_by_side_picking_the_deletion_then_staging_emits_that_line() {
    let (intents, _) = drive_side_by_side(
        sample_diff(),
        DiffSurface::WorkingTree { staged: false },
        |h| {
            pick_line(h, &sample_diff(), "old()");
            h.run();
            h.get_by_label("Stage lines").click();
        },
    );
    assert!(
        intents.contains(&GitIntent::StageLines {
            hunk: 0,
            lines: vec![1],
        }),
        "the left half's number strip picks the deletion, got {intents:?}"
    );
}

/// Side by side numbers one column fewer: the unified content offset lands a few
/// columns into the code, which is all a triple click needs.
fn side_by_side_code_point(
    harness: &mut Harness<'_, ()>,
    diff: &FileDiff,
    label: &str,
) -> egui::Pos2 {
    content_cell(harness, diff, label, 0)
}

#[test]
fn side_by_side_triple_click_copies_its_own_side_only() {
    let palette = Palette::light();
    let diff = sample_diff();
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::Commit,
                layout: DiffLayout::SideBySide,
            },
            &mut state_in_ui.borrow_mut(),
            &mut sink,
            None,
        );
    });
    harness.run();
    let pos = side_by_side_code_point(&mut harness, &sample_diff(), "new()");
    click_text_at(&mut harness, pos, 3);
    harness.event(egui::Event::Copy);
    harness.step();
    assert_eq!(copied_text(&harness).as_deref(), Some("    new();"));
}

#[test]
fn side_by_side_click_in_the_code_opens_no_editor() {
    let palette = Palette::light();
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &editable_diff(),
            DiffDisplay {
                surface: DiffSurface::WorkingTree { staged: false },
                layout: DiffLayout::SideBySide,
            },
            &mut state_in_ui.borrow_mut(),
            &mut sink,
            None,
        );
    });
    harness.run();
    let pos = side_by_side_code_point(&mut harness, &editable_diff(), "new()");
    click_text_at(&mut harness, pos, 1);
    harness.run();
    assert!(
        state.borrow().inline_edit().is_none(),
        "the inline editor stays a unified-layout gesture"
    );
}

#[test]
fn side_by_side_shows_a_thread_on_an_unpaired_deletion_once() {
    let palette = Palette::light();
    let numbered = |origin, content: &str, old, new| DiffLine {
        origin,
        content: content.to_owned(),
        old_lineno: old,
        new_lineno: new,
    };
    let diff = FileDiff {
        path: "src/main.rs".into(),
        binary: false,
        oversize: false,
        hunks: vec![Hunk {
            header: "@@ -1,3 +1,2 @@".into(),
            old_start: 1,
            old_lines: 3,
            new_start: 1,
            new_lines: 2,
            lines: vec![
                numbered(LineOrigin::Context, "fn main() {\n", Some(1), Some(1)),
                numbered(LineOrigin::Deletion, "    gone();\n", Some(2), None),
                numbered(LineOrigin::Context, "}\n", Some(3), Some(2)),
            ],
        }],
        source_lines: Vec::new(),
        image: None,
        editable: false,
    };
    let mut existing = ForgeThreads::new();
    existing.insert(
        "src/main.rs".into(),
        std::iter::once((
            (Some(2u32), None),
            vec![helm::review::ThreadComment {
                author: "octocat".into(),
                body: "why remove gone()?".into(),
                id: Some(33),
                created_at: String::new(),
                context: None,
                resolved: false,
                thread_id: None,
            }],
        ))
        .collect(),
    );
    let mut harness = Harness::new_ui(move |ui| {
        let mut git: Vec<GitIntent> = Vec::new();
        let mut intents: Vec<ReviewIntent> = Vec::new();
        let empty = FileComments::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::Commit,
                layout: DiffLayout::SideBySide,
            },
            &mut DiffViewState::default(),
            &mut git,
            Some(&mut DiffReview {
                comments: &empty,
                forge: None,
                existing: &existing,
                agent: "claude",
                intents: &mut intents,
                worktree: None,
            }),
        );
    });
    harness.run();
    assert_eq!(harness.get_all_by_label("why remove gone()?").count(), 1);
}

#[test]
fn side_by_side_scrolled_gutter_is_not_text() {
    let palette = Palette::light();
    let long = format!("    {}\n", "word ".repeat(60));
    let diff = copy_diff(&long);
    let state = Rc::new(RefCell::new(DiffViewState::default()));
    let state_in_ui = state.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let mut sink = Vec::new();
        diff_view(
            ui,
            &palette,
            &diff,
            DiffDisplay {
                surface: DiffSurface::Commit,
                layout: DiffLayout::SideBySide,
            },
            &mut state_in_ui.borrow_mut(),
            &mut sink,
            None,
        );
    });
    harness.run();
    let row = harness.get_by_label_contains("word word").rect();
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(row.center()));
    harness.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(-300.0, 0.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::default(),
    });
    for _ in 0..20 {
        harness.step();
    }
    // The number strip, now with scrolled-away code underneath it.
    let gutter = egui::pos2(row.left() + 50.0, row.center().y);
    click_text_at(&mut harness, gutter, 2);
    harness.event(egui::Event::Copy);
    harness.step();
    assert_eq!(copied_text(&harness), None);
}
