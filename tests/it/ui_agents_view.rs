//! UI E2E for the cross-repo agents dashboard (specs/agents.md §5): drives
//! `agents_page` headless and checks the **wall** — the empty state, the header chip per
//! running agent, the toggle that puts one on the wall or takes it off, the cap of four,
//! the mirrored terminal per tile, the band → select vs jump-icon → focus split, and the
//! split-tree gestures (seam resize, grip drop) it reports back.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;

use helm::agent_watch::AgentBadge;
use helm::agents_wall::AgentWall;
use helm::terminal::layout::{Dir, PaneId, Rect};
use helm::theme::Palette;
use helm::ui::agents_view::{agents_page, AgentRow, WallView};
use helm::ui::terminal_view::{DropZone, PaneDrop, ResizeDrag};

const WINDOW: egui::Vec2 = egui::vec2(1500.0, 1200.0);
/// Nominal wall area the test wall splits with — only its proportions matter, and they
/// match the window the harness renders in.
const AREA: Rect = Rect {
    x: 0.0,
    y: 0.0,
    w: 1500.0,
    h: 1140.0,
};
/// Center of the tile's drag grip, measured off its band: the tree paints it at the
/// tile's top-right corner, mirroring GRIP_W / GRIP_TOP / PANE_CONTROL_HEIGHT in
/// `terminal_view` (26 wide, inset 3, 26 tall).
fn grip_pos(band: egui::Rect) -> egui::Pos2 {
    egui::pos2(band.right() - 16.0, band.top() + 16.0)
}
/// The band's jump icon, clear of the grip: `GRIP_RESERVE` (33) + `CARD_JUMP_PAD` (14)
/// + half the 15px glyph in from the band's right edge.
const JUMP_INSET: f32 = 54.5;

#[derive(Default)]
struct Captured {
    select: Cell<Option<usize>>,
    jump: Cell<Option<usize>>,
    toggle: Cell<Option<usize>>,
    page: Cell<Option<usize>>,
    resize: Cell<Option<ResizeDrag>>,
    drop: Cell<Option<PaneDrop>>,
    drawn: RefCell<Vec<usize>>,
    /// Rect of each mirrored terminal drawn, by row — the tile geometry a test asserts.
    term_rects: RefCell<Vec<(usize, egui::Rect)>>,
}

impl Captured {
    fn drawn_rows(&self) -> Vec<usize> {
        let mut drawn = self.drawn.borrow().clone();
        drawn.sort_unstable();
        drawn.dedup();
        drawn
    }

    fn term_rect(&self, row: usize) -> egui::Rect {
        self.term_rects
            .borrow()
            .iter()
            .rev()
            .find(|(idx, _)| *idx == row)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("row {row} drew no terminal"))
    }
}

struct Row {
    repo: &'static str,
    branch: Option<&'static str>,
    tab: &'static str,
    agent: &'static str,
    badge: AgentBadge,
    detail: &'static str,
    done_ago_ms: Option<u64>,
}

fn row(repo: &'static str, agent: &'static str, tab: &'static str, badge: AgentBadge) -> Row {
    Row {
        repo,
        branch: Some("main"),
        tab,
        agent,
        badge,
        detail: "",
        done_ago_ms: None,
    }
}

fn harness(data: Vec<Row>, selected: Option<usize>) -> (Harness<'static>, Rc<Captured>) {
    wall_harness(data, selected, &[])
}

/// Same, with `shown` naming the rows the wall mirrors — in the order they were put on
/// it, so the tree splits exactly as the app's would.
fn wall_harness(
    data: Vec<Row>,
    selected: Option<usize>,
    shown: &[usize],
) -> (Harness<'static>, Rc<Captured>) {
    wall_harness_with(data, selected, shown, true)
}

/// Same again, saying whether the workspace sidebar holds the window's left edge — what
/// places the pager in the title row.
fn wall_harness_with(
    data: Vec<Row>,
    selected: Option<usize>,
    shown: &[usize],
    workspace_shown: bool,
) -> (Harness<'static>, Rc<Captured>) {
    let palette = Palette::light();
    let cap = Rc::new(Captured::default());
    let sink = cap.clone();
    let mut wall: AgentWall<usize> = AgentWall::new();
    for row in shown {
        wall.show(*row, AREA);
    }
    let slots: Vec<(PaneId, usize)> = wall.slots().to_vec();
    let layout = wall.layout().cloned();
    let full = wall.full();
    // Page one is the one on screen; the pager also marks page two as carrying something,
    // so the "holds terminals" state renders alongside the empty ones.
    let page_counts = [wall.len(), 1, 0, 0];
    let mut harness = Harness::builder().with_size(WINDOW).build_ui(move |ui| {
        let rows: Vec<AgentRow> = data
            .iter()
            .map(|r| AgentRow {
                repo: r.repo,
                branch: r.branch,
                tab: r.tab,
                agent: r.agent,
                badge: r.badge,
                detail: r.detail.to_owned(),
                done_ago_ms: r.done_ago_ms,
                lane: 0,
            })
            .collect();
        let wall = WallView {
            layout: layout.as_ref(),
            slots: &slots,
            full,
            page: 0,
            page_counts,
        };
        let action = agents_page(
            ui,
            &palette,
            &rows,
            selected,
            &wall,
            workspace_shown,
            |idx, term_ui| {
                sink.drawn.borrow_mut().push(idx);
                sink.term_rects.borrow_mut().push((idx, term_ui.max_rect()));
                term_ui.label(format!("TERM-{idx}"));
                false
            },
        );
        // Latch: a Working row repaints (spinner), so later settle frames see no
        // click and would otherwise clear the action captured on the click frame.
        if action.select.is_some() {
            sink.select.set(action.select);
        }
        if action.jump.is_some() {
            sink.jump.set(action.jump);
        }
        if action.toggle.is_some() {
            sink.toggle.set(action.toggle);
        }
        if action.page.is_some() {
            sink.page.set(action.page);
        }
        if action.resize.is_some() {
            sink.resize.set(action.resize);
        }
        if action.drop.is_some() {
            sink.drop.set(action.drop);
        }
    });
    // A Working row paints a spinner that repaints forever, so `run()` would
    // exceed max_steps — step a fixed number of frames to settle the a11y tree.
    harness.step();
    harness.step();
    (harness, cap)
}

/// Press-drag-release from `from` to `to`, stepping the pointer so egui registers a real
/// drag (not a click) and a drop target sees the hover payload before the release.
fn drag(harness: &mut Harness<'static>, from: egui::Pos2, to: egui::Pos2) {
    harness.event(egui::Event::PointerMoved(from));
    harness.step();
    harness.step();
    harness.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::default(),
    });
    harness.step();
    harness.step();
    for step in 1..=6 {
        let t = step as f32 / 6.0;
        let p = egui::pos2(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        harness.event(egui::Event::PointerMoved(p));
        harness.step();
        harness.step();
    }
    harness.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::default(),
    });
    harness.step();
    harness.step();
}

fn click_at(harness: &mut Harness<'static>, pos: egui::Pos2) {
    harness.event(egui::Event::PointerMoved(pos));
    harness.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::default(),
    });
    harness.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::default(),
    });
    harness.step();
}

#[test]
fn empty_state_when_no_agents() {
    // Nothing runs at all: the header would be empty too, so there is nothing to pick.
    let (wall, _) = harness(Vec::new(), None);
    wall.get_by_label("No agents running");
}

#[test]
fn the_header_carries_a_chip_per_running_agent() {
    // Every agent is listed whether or not it is on the wall: the chip names it, the
    // worktree it runs in and its tab, and carries its live state indicator.
    let (harness, _) = wall_harness(
        vec![
            row("helm", "claude", "Tab 1", AgentBadge::Working),
            Row {
                branch: Some("feature"),
                ..row("helm", "codex", "Tab 2", AgentBadge::Done)
            },
            Row {
                branch: None,
                ..row("api", "aider", "Tab 1", AgentBadge::Idle)
            },
        ],
        None,
        &[0],
    );
    harness.get_by_label("Claude · helm · main · Tab 1");
    harness.get_by_label("Codex · helm · feature · Tab 2");
    // A worktree with no branch (detached) still gets a chip.
    harness.get_by_label("Aider · api · Tab 1");
}

#[test]
fn the_chips_of_one_project_share_a_single_header() {
    // The project is named once, by its cluster's header, and the chips under it spend
    // their room on the branch and the tab instead of repeating it.
    let (harness, _) = wall_harness(
        vec![
            row("helm", "claude", "Tab 1", AgentBadge::Working),
            Row {
                branch: Some("agents"),
                ..row("helm", "codex", "Tab 2", AgentBadge::Idle)
            },
            row("api", "aider", "Tab 1", AgentBadge::Idle),
        ],
        None,
        &[],
    );
    assert_eq!(
        harness.get_all_by_label("helm").count(),
        1,
        "two agents of one project, one header"
    );
    assert_eq!(harness.get_all_by_label("api").count(), 1);
}

#[test]
fn identical_terminals_of_one_worktree_are_numbered() {
    // Same project, same branch, same tab title: without a tie-break the two chips are
    // one chip painted twice. The band must agree with the chip that put it up.
    let (harness, _) = wall_harness(
        vec![
            row("helm", "claude", "Claude Code", AgentBadge::Idle),
            row("helm", "claude", "Claude Code", AgentBadge::Idle),
        ],
        Some(0),
        &[0],
    );
    harness.get_by_label("Claude · helm · main · Claude Code #1");
    harness.get_by_label("Claude · helm · main · Claude Code #2");
    harness.get_by_label("Claude in helm · main — Claude Code #1");
}

#[test]
fn the_strip_keeps_its_height_however_many_agents_run() {
    // The chips scroll sideways: a workspace full of agents must not push the wall down.
    let (_, lone) = wall_harness(
        vec![row("helm", "claude", "Tab 1", AgentBadge::Idle)],
        Some(0),
        &[0],
    );
    let crowd: Vec<Row> = ["a", "b", "c", "d", "e", "f", "g", "h", "i"]
        .into_iter()
        .map(|tab| Row {
            branch: Some("feature/a-fairly-long-branch-name"),
            ..row("helm", "claude", tab, AgentBadge::Idle)
        })
        .collect();
    let (_, many) = wall_harness(crowd, Some(0), &[0]);
    assert!(
        (lone.term_rect(0).top() - many.term_rect(0).top()).abs() < 1.0,
        "the wall starts at the same y, got {} vs {}",
        lone.term_rect(0).top(),
        many.term_rect(0).top()
    );
}

#[test]
fn clicking_a_chip_puts_that_agent_on_the_wall() {
    let (mut harness, cap) = wall_harness(
        vec![
            row("helm", "claude", "Tab 1", AgentBadge::Working),
            row("helm", "codex", "Tab 2", AgentBadge::Idle),
        ],
        Some(0),
        &[0],
    );
    harness.get_by_label("Codex · helm · main · Tab 2").click();
    harness.step();
    assert_eq!(cap.toggle.get(), Some(1));
    assert_eq!(
        cap.select.get(),
        None,
        "the chip toggles, it does not select"
    );
}

#[test]
fn clicking_the_chip_of_a_shown_agent_takes_it_off_the_wall() {
    let (mut harness, cap) = wall_harness(
        vec![
            row("helm", "claude", "Tab 1", AgentBadge::Working),
            row("helm", "codex", "Tab 2", AgentBadge::Idle),
        ],
        Some(0),
        &[0, 1],
    );
    harness.get_by_label("Claude · helm · main · Tab 1").click();
    harness.step();
    assert_eq!(cap.toggle.get(), Some(0));
}

#[test]
fn the_wall_mirrors_a_live_terminal_per_shown_agent() {
    let (harness, cap) = wall_harness(
        vec![
            row("helm", "claude", "Tab 1", AgentBadge::Working),
            row("helm", "codex", "Tab 2", AgentBadge::Idle),
            row("api", "aider", "Tab 1", AgentBadge::Done),
        ],
        Some(0),
        &[0, 2],
    );
    assert_eq!(cap.drawn_rows(), vec![0, 2], "only the shown agents mirror");
    harness.get_by_label("TERM-0");
    harness.get_by_label("TERM-2");
    assert!(
        harness.query_by_label("TERM-1").is_none(),
        "a hidden agent draws no terminal"
    );
    // Each tile is topped by its own status band.
    harness.get_by_label("Claude in helm · main — Tab 1");
    harness.get_by_label("Aider in api · main — Tab 1");
}

#[test]
fn two_tiles_split_the_wall_side_by_side() {
    // The wall is laid out by the terminal's split tree: two tiles on a wide wall are
    // two equal columns that together span it.
    let (_harness, cap) = wall_harness(
        vec![
            row("helm", "claude", "Tab 1", AgentBadge::Idle),
            row("helm", "codex", "Tab 2", AgentBadge::Idle),
        ],
        Some(0),
        &[0, 1],
    );
    let left = cap.term_rect(0);
    let right = cap.term_rect(1);
    assert!(
        (left.width() - right.width()).abs() < 2.0,
        "equal halves, got {} vs {}",
        left.width(),
        right.width()
    );
    assert!(
        left.right() <= right.left() + 2.0,
        "the second tile sits beside the first, got {left:?} then {right:?}"
    );
    assert!(
        right.right() > WINDOW.x - 20.0,
        "the pair spans the wall, right edge {}",
        right.right()
    );
}

#[test]
fn a_lone_tile_fills_the_wall() {
    let (_harness, cap) = wall_harness(
        vec![row("helm", "claude", "Tab 1", AgentBadge::Working)],
        Some(0),
        &[0],
    );
    let term = cap.term_rect(0);
    assert!(
        term.width() > WINDOW.x - 20.0 && term.height() > 900.0,
        "a single terminal fills the wall, got {term:?}"
    );
}

#[test]
fn a_tile_pane_sits_flush_under_its_band() {
    // The band is a strip on the tile, not a card around it: the pane starts straight
    // under it and spans the same width, so nothing frames the terminal.
    let (harness, cap) = wall_harness(
        vec![row("helm", "claude", "Tab 1", AgentBadge::Working)],
        Some(0),
        &[0],
    );
    let band = harness.get_by_label("Claude in helm · main — Tab 1").rect();
    let term = cap.term_rect(0);
    assert!(
        (term.top() - band.bottom()).abs() < 1.0,
        "the pane must sit flush under the band, got a {}px gap",
        term.top() - band.bottom()
    );
    assert!(
        (term.width() - band.width()).abs() < 1.0,
        "the pane must be as wide as the band, got {} vs {}",
        term.width(),
        band.width()
    );
}

#[test]
fn a_full_wall_leaves_the_remaining_chips_out_of_reach() {
    // Four terminals is the cap: the fifth agent's chip reads disabled and clicking it
    // emits nothing — hiding one is the way to make room.
    let (mut harness, cap) = wall_harness(
        vec![
            row("helm", "claude", "Tab 1", AgentBadge::Idle),
            row("helm", "codex", "Tab 2", AgentBadge::Idle),
            row("helm", "aider", "Tab 3", AgentBadge::Idle),
            row("helm", "amp", "Tab 4", AgentBadge::Idle),
            row("helm", "gemini", "Tab 5", AgentBadge::Idle),
        ],
        Some(0),
        &[0, 1, 2, 3],
    );
    assert_eq!(cap.drawn_rows(), vec![0, 1, 2, 3]);
    harness.get_by_label("Gemini · helm · main · Tab 5").click();
    harness.step();
    assert_eq!(cap.toggle.get(), None, "a blocked chip emits nothing");
    // A shown agent's chip still comes off, which is what frees the slot.
    harness.get_by_label("Amp · helm · main · Tab 4").click();
    harness.step();
    assert_eq!(cap.toggle.get(), Some(3));
}

#[test]
fn the_pager_offers_a_button_per_wall_page_and_reports_the_one_clicked() {
    let (mut harness, cap) = wall_harness(
        vec![row("helm", "claude", "Tab 1", AgentBadge::Idle)],
        Some(0),
        &[0],
    );
    harness.get_by_label("Wall page 1");
    harness.get_by_label("Wall page 3");
    harness.get_by_label("Wall page 4").click();
    harness.step();
    assert_eq!(cap.page.get(), Some(3));
    assert_eq!(
        cap.toggle.get(),
        None,
        "the pager flips pages, it shows no agent"
    );
}

#[test]
fn the_pager_steps_clear_of_the_window_controls_when_the_sidebar_is_hidden() {
    let (with_sidebar, _) = wall_harness(
        vec![row("helm", "claude", "Tab 1", AgentBadge::Idle)],
        Some(0),
        &[0],
    );
    let on_the_rail = with_sidebar.get_by_label("Wall page 1").rect().left();
    // Sidebar hidden: the central area reaches the window's left edge, where the macOS
    // traffic lights and the sidebar toggle float over the title row the pager rides.
    let (no_sidebar, _) = wall_harness_with(
        vec![row("helm", "claude", "Tab 1", AgentBadge::Idle)],
        Some(0),
        &[0],
        false,
    );
    let shifted = no_sidebar.get_by_label("Wall page 1").rect().left();
    assert!(
        shifted > on_the_rail + 78.0,
        "the pager clears the lights ({shifted} vs {on_the_rail})"
    );
}

#[test]
fn an_empty_wall_points_back_at_the_header() {
    let (harness, cap) = wall_harness(
        vec![row("helm", "claude", "Tab 1", AgentBadge::Working)],
        Some(0),
        &[],
    );
    harness.get_by_label("No terminal on the wall");
    // The chip is still there to pick from, and nothing mirrors.
    harness.get_by_label("Claude · helm · main · Tab 1");
    assert!(cap.drawn_rows().is_empty());
}

#[test]
fn clicking_a_tile_band_selects_it() {
    let (mut harness, cap) = wall_harness(
        vec![
            row("helm", "claude", "Tab 1", AgentBadge::Working),
            row("helm", "codex", "Tab 2", AgentBadge::Idle),
        ],
        Some(0),
        &[0, 1],
    );
    // `Node::click()` clicks the band center — well left of its jump icon.
    harness.get_by_label("Codex in helm · main — Tab 2").click();
    harness.step();
    assert_eq!(cap.select.get(), Some(1));
    assert_eq!(cap.jump.get(), None);
}

#[test]
fn clicking_a_tile_jump_icon_focuses_the_workspace() {
    let (mut harness, cap) = wall_harness(
        vec![row("helm", "claude", "Tab 1", AgentBadge::Working)],
        Some(0),
        &[0],
    );
    let band = harness.get_by_label("Claude in helm · main — Tab 1").rect();
    click_at(
        &mut harness,
        egui::pos2(band.right() - JUMP_INSET, band.center().y),
    );
    assert_eq!(cap.jump.get(), Some(0));
    assert_eq!(cap.select.get(), None);
}

#[test]
fn dragging_the_seam_between_two_tiles_resizes_them() {
    // The wall's seams are the split tree's own (terminal.md §5): dragging the one
    // between two tiles reports the ratio change for the app to apply.
    let (mut harness, cap) = wall_harness(
        vec![
            row("helm", "claude", "Tab 1", AgentBadge::Idle),
            row("helm", "codex", "Tab 2", AgentBadge::Idle),
        ],
        Some(0),
        &[0, 1],
    );
    let left = cap.term_rect(0);
    let seam = egui::pos2(left.right() + 1.0, left.center().y);
    drag(&mut harness, seam, seam + egui::vec2(90.0, 0.0));
    let drag = cap.resize.get().expect("the seam drag reports a resize");
    assert!(
        drag.delta > 0.0,
        "dragging right widens the first tile, got delta {}",
        drag.delta
    );
    assert_ne!(drag.first, drag.second, "the seam names both its tiles");
}

#[test]
fn dropping_a_tile_grip_on_another_tile_rearranges_the_wall() {
    // Same drag-and-drop reorg as a workspace tab: the grip the tree reveals at a tile's
    // top-right corner drags onto another tile — its center swaps the two, an edge
    // re-splits. The grip sits in the band's corner, so measure it off the band.
    let (mut harness, cap) = wall_harness(
        vec![
            row("helm", "claude", "Tab 1", AgentBadge::Idle),
            row("helm", "codex", "Tab 2", AgentBadge::Idle),
        ],
        Some(0),
        &[0, 1],
    );
    let band = harness.get_by_label("Claude in helm · main — Tab 1").rect();
    drag(&mut harness, grip_pos(band), cap.term_rect(1).center());
    let drop = cap.drop.get().expect("the grip drag reports a drop");
    assert_eq!(drop.zone, DropZone::Swap, "the target's center swaps");
    assert_ne!(drop.src, drop.target);

    // And an edge drop re-splits the target on that side instead.
    let (mut harness, cap) = wall_harness(
        vec![
            row("helm", "claude", "Tab 1", AgentBadge::Idle),
            row("helm", "codex", "Tab 2", AgentBadge::Idle),
        ],
        Some(0),
        &[0, 1],
    );
    let band = harness.get_by_label("Claude in helm · main — Tab 1").rect();
    let target = cap.term_rect(1);
    drag(
        &mut harness,
        grip_pos(band),
        egui::pos2(target.center().x, target.bottom() - 20.0),
    );
    let drop = cap.drop.get().expect("the grip drag reports a drop");
    assert_eq!(
        drop.zone,
        DropZone::Side(Dir::Down),
        "the bottom edge stacks"
    );
}

/// A turn that just landed gets one beat of motion, and only one: the page books
/// animation wakeups while the arrival ring runs and none once it is spent, so the
/// green that lingers afterwards still lets the app sleep (spinner.rs).
#[test]
fn a_just_finished_tile_flashes_then_lets_the_app_sleep() {
    let fresh = Row {
        done_ago_ms: Some(0),
        ..row("helm", "claude", "Tab 1", AgentBadge::Done)
    };
    let (mut harness, _) = wall_harness(vec![fresh], Some(0), &[0]);
    harness.step();
    let delay = harness.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(
        delay < std::time::Duration::from_millis(100),
        "a landing turn must book its animation wakeup (got {delay:?})"
    );

    let spent = Row {
        done_ago_ms: Some(helm::ui::spinner::DONE_FLASH_MS),
        ..row("helm", "claude", "Tab 1", AgentBadge::Done)
    };
    let (mut harness, _) = wall_harness(vec![spent], Some(0), &[0]);
    harness.step();
    let delay = harness.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(
        delay > std::time::Duration::from_millis(500),
        "a spent flash must not keep the app awake (got {delay:?})"
    );
}
