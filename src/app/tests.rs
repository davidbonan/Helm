use super::git_session::PaneKey;
use super::keys::{
    git_command, layout_command, open_agents_command, positional_key, select_repo_command,
    select_tab_command, tab_action, zoom_command, FocusZone, LayoutCommand, TabAction, ZoomCommand,
};
use super::render::{pr_review_view, sync_agents_wall};
use super::*;
use crate::persistence::Project;

fn cmd(extra: egui::Modifiers) -> egui::Modifiers {
    egui::Modifiers {
        command: true,
        mac_cmd: true,
        ..extra
    }
}

fn wheel(dy: f32, phase: egui::TouchPhase) -> egui::Event {
    egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        modifiers: egui::Modifiers::default(),
        phase,
    }
}

fn wheel_deltas(events: &[egui::Event]) -> Vec<(f32, egui::TouchPhase)> {
    events
        .iter()
        .filter_map(|e| match e {
            egui::Event::MouseWheel { delta, phase, .. } => Some((delta.y, *phase)),
            _ => None,
        })
        .collect()
}

#[test]
fn wheel_start_keeps_its_delta_as_a_following_move() {
    let mut events = vec![wheel(-9.0, egui::TouchPhase::Start)];
    let mut deferred = None;
    rewrite_wheel_phases(&mut events, &mut deferred);
    assert_eq!(
        wheel_deltas(&events),
        [
            (0.0, egui::TouchPhase::Start),
            (-9.0, egui::TouchPhase::Move)
        ],
        "egui drops a Start event's delta: it must arrive as a Move"
    );
    assert!(deferred.is_none());
}

#[test]
fn wheel_end_is_deferred_to_the_next_frames_front() {
    let mut events = vec![
        wheel(-5.0, egui::TouchPhase::Move),
        wheel(0.0, egui::TouchPhase::End),
    ];
    let mut deferred = None;
    rewrite_wheel_phases(&mut events, &mut deferred);
    // This frame keeps its motion; the End (which would wipe it) is withheld.
    assert_eq!(wheel_deltas(&events), [(-5.0, egui::TouchPhase::Move)]);
    assert!(deferred.is_some());

    let mut next = vec![egui::Event::PointerGone];
    rewrite_wheel_phases(&mut next, &mut deferred);
    assert_eq!(wheel_deltas(&next), [(0.0, egui::TouchPhase::End)]);
    assert_eq!(next[1], egui::Event::PointerGone, "End replayed first");
    assert!(deferred.is_none(), "replayed once");
}

#[test]
fn wheel_start_in_the_same_frame_cancels_the_withheld_end() {
    // Touch gesture ends and the momentum stream begins within one frame:
    // the reset must not fire mid-gesture on the next frame.
    let mut events = vec![
        wheel(0.0, egui::TouchPhase::End),
        wheel(-12.0, egui::TouchPhase::Start),
    ];
    let mut deferred = None;
    rewrite_wheel_phases(&mut events, &mut deferred);
    assert_eq!(
        wheel_deltas(&events),
        [
            (0.0, egui::TouchPhase::Start),
            (-12.0, egui::TouchPhase::Move)
        ]
    );
    assert!(deferred.is_none());
}

#[test]
fn wheel_moves_and_other_events_pass_through_untouched() {
    let mut events = vec![
        egui::Event::PointerGone,
        wheel(3.0, egui::TouchPhase::Move),
        wheel(4.0, egui::TouchPhase::Move),
    ];
    let mut deferred = None;
    rewrite_wheel_phases(&mut events, &mut deferred);
    assert_eq!(events.len(), 3);
    assert_eq!(events[0], egui::Event::PointerGone);
    assert_eq!(
        wheel_deltas(&events),
        [(3.0, egui::TouchPhase::Move), (4.0, egui::TouchPhase::Move)],
        "mouse-notch scrolling (no phases) keeps egui's smoothing path"
    );
}

#[test]
fn post_create_payload_runs_through_bash_not_the_interactive_shell() {
    // A real bash script (shebang + bash-isms) must not be typed line by
    // line into zsh, where `#!` triggers history expansion (worktrees.md §6).
    assert_eq!(
            post_create_payload("#!/usr/bin/env bash\nset -euo pipefail\necho hi"),
            "bash -s <<'HELM_POST_CREATE_EOF'\n#!/usr/bin/env bash\nset -euo pipefail\necho hi\nHELM_POST_CREATE_EOF\n"
        );
    // A trailing newline in the stored script must not push a blank line
    // before the closing delimiter.
    assert_eq!(
        post_create_payload("echo hi\n"),
        "bash -s <<'HELM_POST_CREATE_EOF'\necho hi\nHELM_POST_CREATE_EOF\n"
    );
}

#[test]
fn command_failures_name_the_action_before_the_git_message() {
    let err = git2::Error::from_str("nothing to stash");
    assert_eq!(
        command_failure_message(&GitCommand::Stash, &err),
        "Stash failed — nothing to stash"
    );

    let err = git2::Error::from_str("conflicts while applying — the stash was kept");
    assert_eq!(
        command_failure_message(&GitCommand::StashPop, &err),
        "Stash pop failed — conflicts while applying — the stash was kept"
    );

    let err = git2::Error::from_str("1 conflict prevents checkout");
    assert_eq!(
        command_failure_message(&GitCommand::Checkout("feat".into()), &err),
        "Checkout of 'feat' failed — 1 conflict prevents checkout"
    );

    let err = git2::Error::from_str("a branch named 'feat' already exists");
    assert_eq!(
        command_failure_message(&GitCommand::CreateBranch("feat".into()), &err),
        "Creating branch 'feat' failed — a branch named 'feat' already exists"
    );

    let err = git2::Error::from_str("could not write index");
    assert_eq!(
        command_failure_message(&GitCommand::Commit("msg".into()), &err),
        "Commit failed — could not write index"
    );
    assert_eq!(
        command_failure_message(&GitCommand::Discard("a.txt".into()), &err),
        "Discard failed — could not write index"
    );
    assert_eq!(
        command_failure_message(&GitCommand::StageAll, &err),
        "Stage failed — could not write index"
    );
    assert_eq!(
        command_failure_message(
            &GitCommand::UnstageHunk {
                path: "a.txt".into(),
                hunk: 0
            },
            &err
        ),
        "Unstage failed — could not write index"
    );
    assert_eq!(
        command_failure_message(
            &GitCommand::DiscardHunk {
                path: "a.txt".into(),
                hunk: 0
            },
            &err
        ),
        "Discard failed — could not write index"
    );
    assert_eq!(
        command_failure_message(&GitCommand::Status, &err),
        "Git status failed — could not write index"
    );
}

#[test]
fn diff_overlay_zone_blocks_terminal_shortcuts() {
    // Diff view open ⇒ DiffView zone: §2 (split/zoom) inactive, even if a pane kept
    // egui focus (keybindings §4).
    let zone = focus_zone(true, true);
    assert_eq!(zone, FocusZone::DiffView);
    assert!(
        !zone.terminal_shortcuts_active(),
        "terminal shortcuts must be inert while the diff overlay is open"
    );
}

#[test]
fn terminal_focus_enables_terminal_shortcuts() {
    let zone = focus_zone(false, true);
    assert_eq!(zone, FocusZone::Terminal);
    assert!(zone.terminal_shortcuts_active());
}

#[test]
fn no_terminal_focus_routes_to_other_zone() {
    // Sidebar / commit field / no focus ⇒ Other: §2 inactive.
    let zone = focus_zone(false, false);
    assert_eq!(zone, FocusZone::Other);
    assert!(!zone.terminal_shortcuts_active());
}

#[test]
fn cmd_d_splits_vertical_shift_d_splits_horizontal() {
    let keymap = Keymap::default();
    assert_eq!(
        layout_command(&keymap, egui::Key::D, cmd(egui::Modifiers::default())),
        Some(LayoutCommand::Split(Orient::Vertical))
    );
    assert_eq!(
        layout_command(
            &keymap,
            egui::Key::D,
            cmd(egui::Modifiers {
                shift: true,
                ..Default::default()
            })
        ),
        Some(LayoutCommand::Split(Orient::Horizontal))
    );
}

#[test]
fn cmd_w_closes() {
    let keymap = Keymap::default();
    assert_eq!(
        layout_command(&keymap, egui::Key::W, cmd(egui::Modifiers::default())),
        Some(LayoutCommand::Close)
    );
}

#[test]
fn cmd_alt_arrows_move_focus() {
    let keymap = Keymap::default();
    let alt = egui::Modifiers {
        alt: true,
        ..Default::default()
    };
    assert_eq!(
        layout_command(&keymap, egui::Key::ArrowLeft, cmd(alt)),
        Some(LayoutCommand::Focus(Dir::Left))
    );
    assert_eq!(
        layout_command(&keymap, egui::Key::ArrowRight, cmd(alt)),
        Some(LayoutCommand::Focus(Dir::Right))
    );
    assert_eq!(
        layout_command(&keymap, egui::Key::ArrowUp, cmd(alt)),
        Some(LayoutCommand::Focus(Dir::Up))
    );
    assert_eq!(
        layout_command(&keymap, egui::Key::ArrowDown, cmd(alt)),
        Some(LayoutCommand::Focus(Dir::Down))
    );
}

#[test]
fn cmd_ctrl_arrows_resize() {
    let keymap = Keymap::default();
    let ctrl = egui::Modifiers {
        ctrl: true,
        ..Default::default()
    };
    assert_eq!(
        layout_command(&keymap, egui::Key::ArrowLeft, cmd(ctrl)),
        Some(LayoutCommand::Resize(Dir::Left))
    );
    assert_eq!(
        layout_command(&keymap, egui::Key::ArrowDown, cmd(ctrl)),
        Some(LayoutCommand::Resize(Dir::Down))
    );
}

#[test]
fn without_command_modifier_nothing_routes() {
    let keymap = Keymap::default();
    assert_eq!(
        layout_command(&keymap, egui::Key::D, egui::Modifiers::default()),
        None
    );
    assert_eq!(
        layout_command(
            &keymap,
            egui::Key::ArrowLeft,
            egui::Modifiers {
                alt: true,
                ..Default::default()
            }
        ),
        None
    );
}

#[test]
fn rebound_combo_routes_and_its_default_goes_dead() {
    let mut keymap = Keymap::default();
    keymap.set(Action::SplitRight, Some(Shortcut::cmd_shift(egui::Key::X)));
    assert_eq!(
        layout_command(
            &keymap,
            egui::Key::X,
            cmd(egui::Modifiers {
                shift: true,
                ..Default::default()
            })
        ),
        Some(LayoutCommand::Split(Orient::Vertical))
    );
    assert_eq!(
        layout_command(&keymap, egui::Key::D, cmd(egui::Modifiers::default())),
        None,
        "the default Cmd+D goes dead once Split right is rebound"
    );
}

#[test]
fn unbound_action_is_inert() {
    let mut keymap = Keymap::default();
    keymap.set(Action::SplitRight, None);
    assert_eq!(
        layout_command(&keymap, egui::Key::D, cmd(egui::Modifiers::default())),
        None
    );
    assert_eq!(
        layout_command(&keymap, egui::Key::W, cmd(egui::Modifiers::default())),
        Some(LayoutCommand::Close),
        "unbinding one action leaves the others routed"
    );
}

#[test]
fn cmd_ctrl_digits_select_repos_one_through_nine() {
    let cmd_ctrl = cmd(egui::Modifiers {
        ctrl: true,
        ..Default::default()
    });
    assert_eq!(select_repo_command(egui::Key::Num1, cmd_ctrl), Some(0));
    assert_eq!(select_repo_command(egui::Key::Num9, cmd_ctrl), Some(8));
    assert_eq!(
        select_repo_command(egui::Key::Num0, cmd_ctrl),
        None,
        "there is no repo 0 selector"
    );
}

#[test]
fn cmd_ctrl_zero_opens_the_agents_dashboard() {
    let cmd_ctrl = cmd(egui::Modifiers {
        ctrl: true,
        ..Default::default()
    });
    assert!(open_agents_command(egui::Key::Num0, cmd_ctrl));
    // Shares the repo family's modifiers: Ctrl is required, Shift/Alt refused.
    assert!(!open_agents_command(
        egui::Key::Num0,
        cmd(egui::Modifiers::default())
    ));
    let cmd_ctrl_shift = cmd(egui::Modifiers {
        ctrl: true,
        shift: true,
        ..Default::default()
    });
    assert!(!open_agents_command(egui::Key::Num0, cmd_ctrl_shift));
    // Only the 0 slot; the digit selectors stay with the repos.
    assert!(!open_agents_command(egui::Key::Num1, cmd_ctrl));
}

#[test]
fn positional_key_prefers_the_physical_digit_over_a_punctuation_logical() {
    // AZERTY-FR: the physical Num4 emits `'` (logical Quote). The shortcut is
    // positional, so the physical slot wins and ⌃⌘4 still selects repo 4.
    assert_eq!(
        positional_key(egui::Key::Quote, Some(egui::Key::Num4)),
        egui::Key::Num4
    );
    // Non-digit physical (Cmd+T): keep the logical key, untouched.
    assert_eq!(
        positional_key(egui::Key::T, Some(egui::Key::T)),
        egui::Key::T
    );
    // No physical key (synthetic event): fall back to the logical key.
    assert_eq!(positional_key(egui::Key::Num4, None), egui::Key::Num4);
}

#[test]
fn select_repo_resolves_an_azerty_quote_to_repo_four() {
    let cmd_ctrl = cmd(egui::Modifiers {
        ctrl: true,
        ..Default::default()
    });
    let key = positional_key(egui::Key::Quote, Some(egui::Key::Num4));
    assert_eq!(select_repo_command(key, cmd_ctrl), Some(3));
}

#[test]
fn select_repo_requires_command_and_ctrl_only() {
    let cmd_ctrl = cmd(egui::Modifiers {
        ctrl: true,
        ..Default::default()
    });
    assert_eq!(select_repo_command(egui::Key::Num1, cmd_ctrl), Some(0));
    assert_eq!(
        select_repo_command(egui::Key::Num1, cmd(egui::Modifiers::default())),
        None,
        "Cmd+1 without Ctrl selects a tab, not a repo"
    );
    let cmd_ctrl_shift = cmd(egui::Modifiers {
        ctrl: true,
        shift: true,
        ..Default::default()
    });
    assert_eq!(select_repo_command(egui::Key::Num1, cmd_ctrl_shift), None);
    assert_eq!(
        select_repo_command(egui::Key::Num1, egui::Modifiers::default()),
        None
    );
}

#[test]
fn cmd_digits_select_tabs_one_through_nine() {
    let base = cmd(egui::Modifiers::default());
    assert_eq!(select_tab_command(egui::Key::Num1, base), Some(0));
    assert_eq!(select_tab_command(egui::Key::Num3, base), Some(2));
    assert_eq!(select_tab_command(egui::Key::Num9, base), Some(8));
    assert_eq!(
        select_tab_command(egui::Key::Num0, base),
        None,
        "Cmd+0 is reserved for the zoom reset, not a tab selector"
    );
}

#[test]
fn select_tab_requires_lone_command_modifier() {
    let cmd_ctrl = cmd(egui::Modifiers {
        ctrl: true,
        ..Default::default()
    });
    assert_eq!(
        select_tab_command(egui::Key::Num1, cmd_ctrl),
        None,
        "Cmd+Ctrl+1 selects a repo, not a tab"
    );
    let cmd_shift = cmd(egui::Modifiers {
        shift: true,
        ..Default::default()
    });
    assert_eq!(select_tab_command(egui::Key::Num1, cmd_shift), None);
    assert_eq!(
        select_tab_command(egui::Key::Num1, egui::Modifiers::default()),
        None
    );
}

#[test]
fn tab_action_maps_new_and_select() {
    let keymap = Keymap::default();
    assert_eq!(
        tab_action(&keymap, egui::Key::T, None, cmd(egui::Modifiers::default())),
        Some(TabAction::New)
    );
    assert_eq!(
        tab_action(
            &keymap,
            egui::Key::Num2,
            None,
            cmd(egui::Modifiers::default())
        ),
        Some(TabAction::Select(1))
    );
    let cmd_ctrl = cmd(egui::Modifiers {
        ctrl: true,
        ..Default::default()
    });
    assert_eq!(
        tab_action(&keymap, egui::Key::Num1, None, cmd_ctrl),
        None,
        "Cmd+Ctrl+1 (repo selector) is not a tab action"
    );
}

#[test]
fn rebinding_new_tab_leaves_the_positional_selectors_alone() {
    let mut keymap = Keymap::default();
    keymap.set(Action::NewTab, Some(Shortcut::cmd_alt(egui::Key::N)));
    let alt = egui::Modifiers {
        alt: true,
        ..Default::default()
    };
    assert_eq!(
        tab_action(&keymap, egui::Key::N, None, cmd(alt)),
        Some(TabAction::New)
    );
    assert_eq!(
        tab_action(&keymap, egui::Key::T, None, cmd(egui::Modifiers::default())),
        None,
        "the default Cmd+T goes dead once New tab is rebound"
    );
    assert_eq!(
        tab_action(
            &keymap,
            egui::Key::Num2,
            None,
            cmd(egui::Modifiers::default())
        ),
        Some(TabAction::Select(1)),
        "Cmd+1..9 is reserved, not affected by rebinding"
    );
}

#[test]
fn cmd_alt_d_does_not_split() {
    let keymap = Keymap::default();
    let alt = egui::Modifiers {
        alt: true,
        ..Default::default()
    };
    assert_eq!(layout_command(&keymap, egui::Key::D, cmd(alt)), None);
}

#[test]
fn cmd_equals_minus_zero_map_to_zoom_commands() {
    let keymap = Keymap::default();
    let base = cmd(egui::Modifiers::default());
    assert_eq!(
        zoom_command(&keymap, egui::Key::Equals, base),
        Some(ZoomCommand::In)
    );
    assert_eq!(
        zoom_command(&keymap, egui::Key::Plus, base),
        Some(ZoomCommand::In)
    );
    // Real-world ⌘+ arrives as ⌘⇧= on layouts where `+` is the shifted `=`:
    // the Plus event folds onto Equals with the shift stripped.
    assert_eq!(
        zoom_command(
            &keymap,
            egui::Key::Plus,
            cmd(egui::Modifiers {
                shift: true,
                ..Default::default()
            })
        ),
        Some(ZoomCommand::In)
    );
    assert_eq!(
        zoom_command(&keymap, egui::Key::Minus, base),
        Some(ZoomCommand::Out)
    );
    assert_eq!(
        zoom_command(&keymap, egui::Key::Num0, base),
        Some(ZoomCommand::Reset)
    );
}

#[test]
fn zoom_requires_command_and_rejects_alt_ctrl() {
    let keymap = Keymap::default();
    assert_eq!(
        zoom_command(&keymap, egui::Key::Equals, egui::Modifiers::default()),
        None
    );
    let cmd_alt = cmd(egui::Modifiers {
        alt: true,
        ..Default::default()
    });
    assert_eq!(zoom_command(&keymap, egui::Key::Equals, cmd_alt), None);
    let cmd_ctrl = cmd(egui::Modifiers {
        ctrl: true,
        ..Default::default()
    });
    assert_eq!(zoom_command(&keymap, egui::Key::Minus, cmd_ctrl), None);
}

#[test]
fn default_and_min_window_geometry() {
    let opts = window_options();
    assert_eq!(opts.viewport.inner_size, Some(egui::vec2(1280.0, 800.0)));
    assert_eq!(opts.viewport.min_inner_size, Some(egui::vec2(900.0, 600.0)));
}

#[test]
fn window_geometry_is_kept_in_the_support_dir() {
    let file = window_options()
        .geometry_file
        .expect("support dir resolved");
    assert_eq!(
        file,
        crate::persistence::prefs_path()
            .unwrap()
            .with_file_name("app.ron")
    );
}

#[test]
fn dock_icon_embedded_in_viewport() {
    let icon = window_options().viewport.icon.expect("icon missing");
    assert_eq!((icon.width, icon.height), (512, 512));
}

#[test]
fn native_window_stays_opaque_with_hidden_chrome() {
    let viewport = window_options().viewport;
    assert_eq!(viewport.fullsize_content_view, Some(true));
    assert_eq!(viewport.titlebar_shown, Some(false));
    assert_eq!(
        viewport.title_shown,
        Some(false),
        "the app name must not be drawn over the content"
    );
    assert_eq!(
        viewport.transparent, None,
        "opaque native window: the sidebar no longer shows through (D-2026-06-03)"
    );
}

fn workspace_with(names: &[&str]) -> Workspace {
    let mut ws = Workspace::new();
    for name in names {
        ws.add(Repo::new(PathBuf::from(format!("/tmp/{name}"))));
    }
    ws
}

fn tagged_panes(tag: &str) -> Panes {
    let mut panes = Panes::new();
    panes.insert(PaneId(0), TerminalState::Failed(tag.to_owned()));
    panes
}

fn tag_of<'a>(panes: &'a HashMap<PaneKey, Panes>, key: &PaneKey) -> Option<&'a str> {
    match panes.get(key)?.get(&PaneId(0)) {
        Some(TerminalState::Failed(msg)) => Some(msg.as_str()),
        _ => None,
    }
}

fn key_of(ws: &Workspace, repo: usize, tab: usize) -> PaneKey {
    (
        RepoKey::of(&ws.repo(repo).unwrap().path),
        ws.tab_id(repo, tab).unwrap(),
    )
}

#[test]
fn sync_drops_the_caches_of_a_removed_repo_and_leaves_survivors_untouched() {
    let mut ws = workspace_with(&["a", "b", "c"]);
    let mut caches = RepoCaches::default();
    caches.sync(&ws);
    let (a, b, c) = (key_of(&ws, 0, 0), key_of(&ws, 1, 0), key_of(&ws, 2, 0));
    caches.panes.insert(a.clone(), tagged_panes("a-t0"));
    caches.panes.insert(b.clone(), tagged_panes("b-t0"));
    caches.panes.insert(c.clone(), tagged_panes("c-t0"));
    caches.branch_labels.insert(b.0.clone(), "main".to_owned());
    caches.branch_labels.insert(c.0.clone(), "dev".to_owned());
    caches.graph_cache.insert(
        b.0.clone(),
        (
            Graph {
                commits: Vec::new(),
                has_more: false,
            },
            10,
        ),
    );

    ws.remove(1);
    caches.sync(&ws);

    assert_eq!(
        tag_of(&caches.panes, &a),
        Some("a-t0"),
        "survivor keys do not shift on removal"
    );
    assert_eq!(tag_of(&caches.panes, &c), Some("c-t0"));
    assert!(
        !caches.panes.contains_key(&b),
        "the removed repo's PTY set is dropped"
    );
    assert!(!caches.branch_labels.contains_key(&b.0));
    assert!(!caches.graph_cache.contains_key(&b.0));
    assert_eq!(
        caches.branch_labels.get(&c.0).map(String::as_str),
        Some("dev"),
        "the survivor keeps its label under the same key"
    );
}

#[test]
fn rekey_carries_a_renamed_worktree_caches_over_instead_of_dropping_them() {
    let mut ws = workspace_with(&["a", "b"]);
    let mut caches = RepoCaches::default();
    caches.sync(&ws);
    let (a, b) = (key_of(&ws, 0, 0), key_of(&ws, 1, 0));
    caches.panes.insert(a.clone(), tagged_panes("a-t0"));
    caches.panes.insert(b.clone(), tagged_panes("b-t0"));
    caches.branch_labels.insert(b.0.clone(), "dev".to_owned());

    assert!(ws.set_repo_path(1, PathBuf::from("/tmp/renamed")));
    let renamed = key_of(&ws, 1, 0);
    caches.rekey(&b.0, &renamed.0);
    caches.sync(&ws);

    assert_eq!(
        tag_of(&caches.panes, &renamed),
        Some("b-t0"),
        "the renamed worktree keeps its live panes under the new key"
    );
    assert!(
        !caches.panes.contains_key(&b),
        "nothing left on the old key"
    );
    assert_eq!(
        caches.branch_labels.get(&renamed.0).map(String::as_str),
        Some("dev")
    );
    assert_eq!(
        tag_of(&caches.panes, &a),
        Some("a-t0"),
        "the other repos are untouched"
    );
}

#[test]
fn apply_group_refresh_merges_by_key_clears_on_none_and_ignores_unknown() {
    let mut app = HelmApp::with_workspace(workspace_with(&["a", "b", "c"]));
    let key = |i: usize| RepoKey::of(&app.workspace.repo(i).unwrap().path);
    let (a, b, c) = (key(0), key(1), key(2));
    app.caches.branch_labels.insert(b.clone(), "old".to_owned());
    app.caches.dirty.insert(b.clone(), (3, 1));
    app.caches.dirty.insert(c.clone(), (5, 5));

    app.apply_group_refresh(vec![
        RepoRefresh {
            key: a.clone(),
            branch: Some("main".to_owned()),
            dirty: Some((2, 0)),
        },
        RepoRefresh {
            key: b.clone(),
            branch: Some("dev".to_owned()),
            dirty: None,
        },
        RepoRefresh {
            key: RepoKey::of(Path::new("/tmp/not-in-workspace")),
            branch: Some("ghost".to_owned()),
            dirty: Some((9, 9)),
        },
    ]);

    assert_eq!(
        app.caches.branch_labels.get(&a).map(String::as_str),
        Some("main")
    );
    assert_eq!(
        app.caches.branch_labels.get(&b).map(String::as_str),
        Some("dev"),
        "a present key is updated to the fresh label"
    );
    assert_eq!(app.caches.dirty.get(&a).copied(), Some((2, 0)));
    assert!(
        !app.caches.dirty.contains_key(&b),
        "a None dirty clears the entry (the repo went clean)"
    );
    assert_eq!(
        app.caches.dirty.get(&c).copied(),
        Some((5, 5)),
        "a repo absent from the refresh keeps its prior entry"
    );
    assert!(
        !app.caches.branch_labels.values().any(|v| v == "ghost"),
        "a key no longer in the workspace is ignored"
    );
}

#[test]
fn sync_keeps_the_caches_of_entries_moved_by_a_group_sync() {
    let mut ws = Workspace::new();
    ws.add_group(
        Repo::new(PathBuf::from("/tmp/proj")),
        vec![
            Repo::new(PathBuf::from("/tmp/wt-a")),
            Repo::new(PathBuf::from("/tmp/wt-b")),
        ],
    );
    let mut caches = RepoCaches::default();
    caches.sync(&ws);
    let wt_b = key_of(&ws, 2, 0);
    caches.panes.insert(wt_b.clone(), tagged_panes("b-t0"));

    // Purging wt-a shifts wt-b up one slot: positions shift, identities don't.
    ws.sync_group(
        Path::new("/tmp/proj"),
        vec![Repo::new(PathBuf::from("/tmp/wt-b"))],
    );
    caches.sync(&ws);

    assert_eq!(ws.repo(1).unwrap().path, PathBuf::from("/tmp/wt-b"));
    assert_eq!(
        tag_of(&caches.panes, &wt_b),
        Some("b-t0"),
        "the moved entry keeps its PTY set without any reindexing"
    );
}

#[test]
fn remove_on_a_group_root_removes_the_whole_group_and_kills_its_panes() {
    let mut ws = Workspace::new();
    ws.add_group(
        Repo::new(PathBuf::from("/tmp/proj")),
        vec![Repo::new(PathBuf::from("/tmp/wt-a"))],
    );
    ws.add(Repo::new(PathBuf::from("/tmp/solo")));
    let mut caches = RepoCaches::default();
    caches.sync(&ws);
    let (root, wt, solo) = (key_of(&ws, 0, 0), key_of(&ws, 1, 0), key_of(&ws, 2, 0));
    caches.panes.insert(root, tagged_panes("root-t0"));
    caches.panes.insert(wt, tagged_panes("wt-t0"));
    caches.panes.insert(solo.clone(), tagged_panes("solo-t0"));

    remove_repo_or_group(&mut ws, 0);
    caches.sync(&ws);

    assert_eq!(ws.len(), 1, "root and child are gone together");
    assert_eq!(ws.repo(0).unwrap().path, PathBuf::from("/tmp/solo"));
    assert_eq!(
        tag_of(&caches.panes, &solo),
        Some("solo-t0"),
        "the survivor keeps its set under its unchanged key"
    );
    assert_eq!(caches.panes.len(), 1, "the group's pane sets were killed");
}

#[test]
fn a_picked_file_is_refused_and_keeps_active() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("notes.md");
    std::fs::write(&file, "").unwrap();
    let mut ws = workspace_with(&["a", "b"]);
    ws.set_active(1);

    let outcome = add_picked_folders(&mut ws, vec![file.clone()]);

    assert_eq!(
        outcome.rejected,
        vec![RejectedFolder {
            path: file,
            reason: TargetError::NotAFolder
        }]
    );
    assert_eq!(ws.len(), 2);
    assert_eq!(ws.active(), Some(1), "a refused add does not steal focus");
}

#[test]
fn remove_active_repo_switches_to_neighbor_and_drops_all_its_tabs() {
    let mut ws = workspace_with(&["a", "b", "c"]);
    ws.set_active(1);
    ws.add_tab();
    let mut caches = RepoCaches::default();
    caches.sync(&ws);
    let (a, b0, b1, c) = (
        key_of(&ws, 0, 0),
        key_of(&ws, 1, 0),
        key_of(&ws, 1, 1),
        key_of(&ws, 2, 0),
    );
    caches.panes.insert(a.clone(), tagged_panes("a-t0"));
    caches.panes.insert(b0.clone(), tagged_panes("b-t0"));
    caches.panes.insert(b1.clone(), tagged_panes("b-t1"));
    caches.panes.insert(c.clone(), tagged_panes("c-t0"));

    remove_repo_or_group(&mut ws, 1);
    caches.sync(&ws);

    assert_eq!(
        ws.active(),
        Some(1),
        "removing the active middle repo falls back to its right neighbor"
    );
    assert_eq!(ws.active_repo().unwrap().name, "c");
    assert!(
        !caches.panes.contains_key(&b0) && !caches.panes.contains_key(&b1),
        "all tabs of the removed repo are gone, not just the first"
    );
    assert_eq!(
        tag_of(&caches.panes, &c),
        Some("c-t0"),
        "repo c keeps its panes under its unchanged key"
    );
    assert_eq!(tag_of(&caches.panes, &a), Some("a-t0"));
    assert_eq!(caches.panes.len(), 2);
}

#[test]
fn empty_workspace_has_no_panes() {
    let app = HelmApp::default();
    assert!(app.workspace.is_empty());
    assert_eq!(
        app.pane_count(),
        0,
        "with no repo there is no active layout, so no PTY is ever opened"
    );
}

fn app_with(names: &[&str]) -> HelmApp {
    HelmApp::with_workspace(workspace_with(names))
}

/// One agent entry as the agent watch rebuilds it each tick: pane `pane` of repo
/// `repo`'s first tab.
fn agent_entry(
    app: &HelmApp,
    repo: usize,
    pane: u32,
    (agent, badge): (&'static str, AgentBadge),
) -> crate::app::git_session::AgentEntry {
    let (repo_key, tab_id) = key_of(&app.workspace, repo, 0);
    crate::app::git_session::AgentEntry {
        repo_key,
        group_name: app.workspace.repo(repo).unwrap().name.clone(),
        branch: Some("main".to_owned()),
        tab_id,
        pane_name: format!("Tab {}", pane + 1),
        pane_id: PaneId(pane),
        agent,
        recap: format!("Task {}", pane + 1),
        last_prompt: None,
        host: None,
        badge,
        last_output_ms: 0,
        done_at_ms: (badge == AgentBadge::Done).then_some(0),
    }
}

/// Agents dashboard fixture: `agent` entries on the first repo's first tab, one per
/// pane id, in the order given.
fn app_with_agents(agents: &[(&'static str, AgentBadge)]) -> HelmApp {
    let mut app = app_with(&["a"]);
    app.caches.agents = agents
        .iter()
        .enumerate()
        .map(|(i, agent)| agent_entry(&app, 0, i as u32, *agent))
        .collect();
    app
}

/// A pane running [`fake_agent`], with `env` added to its environment.
fn fake_agent_pane(dir: &Path, env: &[(&str, &Path)]) -> Pane {
    let mut cmd = fake_agent(dir);
    for (key, value) in env {
        cmd.env(key, value);
    }
    Pane::from_command(cmd, 24, 80, || {}).unwrap()
}

/// A binary compiled in `dir` under a watchlist name (copying a platform binary does
/// not work: AMFI kills the copy).
fn fake_agent(dir: &Path) -> portable_pty::CommandBuilder {
    let src = dir.join("agent.c");
    std::fs::write(
        &src,
        "#include <unistd.h>\nint main(void){pause();return 0;}\n",
    )
    .unwrap();
    let bin = dir.join("claude");
    let built = std::process::Command::new("cc")
        .arg("-o")
        .arg(&bin)
        .arg(&src)
        .status()
        .unwrap();
    assert!(built.success(), "fake agent compilation failed");
    portable_pty::CommandBuilder::new(&bin)
}

#[test]
fn a_live_agent_reaches_the_sidebar_through_the_watcher() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = app_with(&["a"]);
    let key = key_of(&app.workspace, 0, 0);
    let mut panes = Panes::new();
    panes.insert(
        PaneId(0),
        TerminalState::Live(Box::new(fake_agent_pane(tmp.path(), &[]))),
    );
    app.caches.panes.insert(key.clone(), panes);
    let ctx = egui::Context::default();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.caches.agents.is_empty() && std::time::Instant::now() < deadline {
        app.last_agent_poll = f64::NEG_INFINITY;
        app.update_agent_watch(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    assert_eq!(
        app.caches.agent_badges.get(&key.0),
        Some(&AgentBadge::Idle),
        "the watcher's reading should light the worktree row"
    );
    assert_eq!(app.caches.agents.first().map(|e| e.agent), Some("claude"));
}

#[test]
fn a_claude_pane_carries_the_last_prompt_of_its_session() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("claude-config");
    let pane = fake_agent_pane(tmp.path(), &[("CLAUDE_CONFIG_DIR", &config)]);
    let pid = pane.shell_pid().unwrap();
    std::fs::create_dir_all(config.join("sessions")).unwrap();
    std::fs::write(
        config.join("sessions").join(format!("{pid}.json")),
        format!(r#"{{"pid":{pid},"sessionId":"s-1","cwd":"/tmp/repo.wt/feat"}}"#),
    )
    .unwrap();
    let transcript = config.join("projects/-tmp-repo-wt-feat");
    std::fs::create_dir_all(&transcript).unwrap();
    std::fs::write(
        transcript.join("s-1.jsonl"),
        "{\"type\":\"last-prompt\",\"lastPrompt\":\"fix the pager\"}\n",
    )
    .unwrap();

    let mut app = app_with(&["a"]);
    let key = key_of(&app.workspace, 0, 0);
    let mut panes = Panes::new();
    panes.insert(PaneId(0), TerminalState::Live(Box::new(pane)));
    app.caches.panes.insert(key, panes);
    let ctx = egui::Context::default();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let prompt = |app: &HelmApp| {
        app.caches
            .agents
            .first()
            .and_then(|e| e.last_prompt.clone())
    };
    while prompt(&app).is_none() && std::time::Instant::now() < deadline {
        app.last_agent_poll = f64::NEG_INFINITY;
        app.update_agent_watch(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    assert_eq!(prompt(&app).as_deref(), Some("fix the pager"));
}

fn columns(handle: &crate::terminal::pane::PaneHandle) -> usize {
    use alacritty_terminal::grid::Dimensions;
    handle.grid().lock().grid().columns()
}

fn click(harness: &egui_kittest::Harness<'_, HelmApp>, pos: egui::Pos2) {
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
}

/// A `cat` pane on screen in the full page, sized by a phone that claimed 50 columns;
/// also returns the width the Mac's widget gave it first.
fn phone_driven_page() -> (
    egui_kittest::Harness<'static, HelmApp>,
    crate::terminal::pane::PaneHandle,
    usize,
) {
    let mut app = app_with(&["a"]);
    let key = key_of(&app.workspace, 0, 0);
    let pane = Pane::from_command(portable_pty::CommandBuilder::new("cat"), 24, 80, || {}).unwrap();
    let phone = pane.handle();
    let mut panes = Panes::new();
    panes.insert(PaneId(0), TerminalState::Live(Box::new(pane)));
    app.caches.panes.insert(key, panes);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(900.0, 700.0))
        .build_ui_state(
            |ui, app: &mut HelmApp| {
                let ctx = ui.ctx().clone();
                app.render_page(ui, theme::Palette::dark(), TermPalette::dark(), &ctx, false);
            },
            app,
        );
    harness.run();
    let mac_columns = columns(&phone);
    phone
        .claim_phone(crate::terminal::sizing::GridSize { rows: 30, cols: 50 })
        .unwrap();
    harness.run();
    (harness, phone, mac_columns)
}

#[test]
fn clicking_the_mac_terminal_takes_the_size_back_from_the_phone() {
    let (mut harness, phone, mac_columns) = phone_driven_page();
    let while_phone_drives = columns(&phone);

    harness.hover_at(egui::pos2(450.0, 350.0));
    click(&harness, egui::pos2(450.0, 350.0));
    harness.run();

    assert_ne!(mac_columns, 50, "the widget sizes the grid to the window");
    assert_eq!(
        while_phone_drives, 50,
        "the Mac's widget leaves the phone's size alone"
    );
    assert_eq!(
        columns(&phone),
        mac_columns,
        "a click on the Mac takes it back"
    );
}

#[test]
fn the_phone_banner_shows_while_the_phone_sizes_the_pane_and_takes_it_back() {
    use crate::ui::terminal_view::PHONE_SIZED_BANNER;
    use egui_kittest::kittest::Queryable;
    let (mut harness, phone, mac_columns) = phone_driven_page();

    harness.get_by_label(PHONE_SIZED_BANNER).click();
    harness.run();

    assert_eq!(columns(&phone), mac_columns);
    assert!(
        harness.query_by_label(PHONE_SIZED_BANNER).is_none(),
        "the banner leaves with the phone's turn"
    );
}

#[test]
fn cmd_j_focuses_the_first_finished_agent_in_workspace_order() {
    let mut app = app_with(&["a", "b"]);
    app.caches.agents = vec![
        agent_entry(&app, 0, 0, ("codex", AgentBadge::Waiting)),
        agent_entry(&app, 1, 0, ("codex", AgentBadge::Done)),
        agent_entry(&app, 0, 1, ("claude", AgentBadge::Done)),
    ];
    app.central_mode = CentralMode::Agents;
    let ctx = egui::Context::default();

    app.focus_first_finished_agent(&ctx);

    assert_eq!(
        app.workspace.active(),
        Some(1),
        "the one that needs the user comes after those done: the first lives in repo b"
    );
    assert_eq!(app.central_mode, CentralMode::Terminal);
}

#[test]
fn cmd_j_reaches_the_agent_that_needs_the_user_once_none_is_done() {
    let mut app = app_with(&["a", "b"]);
    app.caches.agents = vec![
        agent_entry(&app, 0, 0, ("claude", AgentBadge::Idle)),
        agent_entry(&app, 1, 0, ("codex", AgentBadge::Waiting)),
    ];

    app.focus_first_finished_agent(&egui::Context::default());

    assert_eq!(app.workspace.active(), Some(1));
}

#[test]
fn cmd_j_is_a_no_op_without_a_finished_agent() {
    let mut app = app_with_agents(&[("claude", AgentBadge::Idle), ("codex", AgentBadge::Working)]);
    app.central_mode = CentralMode::Agents;
    let ctx = egui::Context::default();

    app.focus_first_finished_agent(&ctx);

    assert_eq!(
        app.central_mode,
        CentralMode::Agents,
        "nothing to jump to: the view stays"
    );
}

#[test]
fn only_the_focused_pane_of_a_split_tab_counts_as_seen() {
    let mut app = app_with(&["a"]);
    let layout = app.workspace.active_layout_mut().unwrap();
    let left = layout.focus();
    let right = layout.split(Orient::Vertical);
    let (left_pane, right_pane) = (cat_pane(), cat_pane());
    let (left_uid, right_uid) = (left_pane.uid(), right_pane.uid());
    let mut panes = Panes::new();
    panes.insert(left, TerminalState::Live(Box::new(left_pane)));
    panes.insert(right, TerminalState::Live(Box::new(right_pane)));
    let key = key_of(&app.workspace, 0, 0);
    app.caches.panes.insert(key, panes);
    let ctx = egui::Context::default();
    ctx.begin_pass(egui::RawInput::default());

    assert_eq!(app.seen_pane_uid(&ctx), Some(right_uid));

    app.workspace.active_layout_mut().unwrap().set_focus(left);

    assert_eq!(app.seen_pane_uid(&ctx), Some(left_uid));
}

fn agent_keys(app: &HelmApp) -> Vec<(RepoKey, TabId, PaneId)> {
    app.caches
        .agents
        .iter()
        .map(|e| (e.repo_key.clone(), e.tab_id, e.pane_id))
        .collect()
}

#[test]
fn opening_the_dashboard_seeds_the_wall_with_the_selected_agent() {
    let mut app = app_with_agents(&[("claude", AgentBadge::Idle), ("codex", AgentBadge::Working)]);
    let keys = agent_keys(&app);
    // The page resolves its selection first (most urgent = the Working one), then the
    // wall syncs: an empty wall opens on that agent, not on nothing.
    let selected = app.resolve_selected_agent();
    assert_eq!(selected.as_ref(), Some(&keys[1]));
    sync_agents_wall(
        &mut app.agents_wall,
        &mut app.agents_wall_seeded,
        &keys,
        selected.as_ref(),
        true,
    );
    assert_eq!(app.agents_wall.active().len(), 1);
    assert_eq!(app.agents_wall.active().focused(), Some(&keys[1]));
}

#[test]
fn a_wall_the_user_emptied_stays_empty_until_the_page_is_left() {
    let mut app = app_with_agents(&[("claude", AgentBadge::Working)]);
    let keys = agent_keys(&app);
    let selected = app.resolve_selected_agent();
    let sync = |app: &mut HelmApp, on_screen: bool| {
        sync_agents_wall(
            &mut app.agents_wall,
            &mut app.agents_wall_seeded,
            &keys,
            selected.as_ref(),
            on_screen,
        )
    };
    sync(&mut app, true);
    assert_eq!(app.agents_wall.active().len(), 1);
    // Hiding the last tile is an answer, not a gap: further frames leave it empty.
    app.agents_wall.active_mut().hide(&keys[0]);
    sync(&mut app, true);
    sync(&mut app, true);
    assert!(app.agents_wall.active().is_empty());
    // Leaving the dashboard rearms the seed, so the next visit opens populated again.
    sync(&mut app, false);
    sync(&mut app, true);
    assert_eq!(app.agents_wall.active().len(), 1);
}

#[test]
fn an_agent_that_stops_running_loses_its_tile() {
    let mut app = app_with_agents(&[("claude", AgentBadge::Working), ("codex", AgentBadge::Idle)]);
    let keys = agent_keys(&app);
    for key in &keys {
        app.agents_wall
            .active_mut()
            .show(key.clone(), rect(egui::Rect::ZERO));
    }
    assert_eq!(app.agents_wall.active().len(), 2);
    // Its pane closed (or the agent left the foreground): the watch drops the entry.
    app.caches.agents.remove(1);
    let live = agent_keys(&app);
    sync_agents_wall(
        &mut app.agents_wall,
        &mut app.agents_wall_seeded,
        &live,
        Some(&keys[0]),
        true,
    );
    assert_eq!(app.agents_wall.active().len(), 1);
    assert!(app.agents_wall.active().shows(&keys[0]));
    // Off screen the wall is left alone — `live` is empty then, and pruning against it
    // would wipe a wall the user set up.
    sync_agents_wall(
        &mut app.agents_wall,
        &mut app.agents_wall_seeded,
        &[],
        None,
        false,
    );
    assert_eq!(app.agents_wall.active().len(), 1);
}

#[test]
fn a_chip_toggles_its_terminal_onto_the_wall_and_off_again() {
    let mut app = app_with_agents(&[("claude", AgentBadge::Working), ("codex", AgentBadge::Idle)]);
    let keys = agent_keys(&app);
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 900.0));
    app.toggle_wall_agent(0, area);
    app.toggle_wall_agent(1, area);
    assert_eq!(app.agents_wall.active().len(), 2);
    // Showing an agent makes it the active tile — the keyboard follows it there.
    assert_eq!(app.selected_agent.as_ref(), Some(&keys[1]));
    // Hiding it hands the keyboard to the sibling that took its room.
    app.toggle_wall_agent(1, area);
    assert!(!app.agents_wall.active().shows(&keys[1]));
    assert_eq!(app.selected_agent.as_ref(), Some(&keys[0]));
    // An index no longer in the list (the watch rebuilt between click and apply) is a
    // no-op, not a panic.
    app.toggle_wall_agent(9, area);
    assert_eq!(app.agents_wall.active().len(), 1);
}

#[test]
fn each_wall_page_keeps_its_own_terminals() {
    let mut app = app_with_agents(&[("claude", AgentBadge::Working), ("codex", AgentBadge::Idle)]);
    let keys = agent_keys(&app);
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 900.0));
    app.toggle_wall_agent(0, area);
    // A page the user flips to opens on its own composition — here, nothing yet.
    app.open_wall_page(1);
    assert!(app.agents_wall.active().is_empty());
    app.toggle_wall_agent(1, area);
    assert!(app.agents_wall.active().shows(&keys[1]));
    // Back: the first page is as it was left, and the keyboard follows what it shows.
    app.open_wall_page(0);
    assert!(app.agents_wall.active().shows(&keys[0]));
    assert_eq!(app.selected_agent.as_ref(), Some(&keys[0]));
    assert_eq!(app.agents_wall.counts(), [1, 1, 0, 0]);
}

#[test]
fn an_agent_that_stops_running_loses_its_tile_on_a_parked_page_too() {
    let mut app = app_with_agents(&[("claude", AgentBadge::Working), ("codex", AgentBadge::Idle)]);
    let keys = agent_keys(&app);
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 900.0));
    app.open_wall_page(1);
    app.toggle_wall_agent(1, area);
    app.open_wall_page(0);
    app.toggle_wall_agent(0, area);
    // The second agent's pane closed: the page parked off screen mirrors it no longer.
    app.caches.agents.remove(1);
    let live = agent_keys(&app);
    sync_agents_wall(
        &mut app.agents_wall,
        &mut app.agents_wall_seeded,
        &live,
        Some(&keys[0]),
        true,
    );
    assert_eq!(app.agents_wall.counts(), [1, 0, 0, 0]);
}

#[test]
fn closing_a_tab_kills_only_its_panes_and_keeps_the_others_keys() {
    let mut app = app_with(&["a"]);
    app.workspace.add_tab();
    app.workspace.add_tab();
    let (t0, t1, t2) = (
        key_of(&app.workspace, 0, 0),
        key_of(&app.workspace, 0, 1),
        key_of(&app.workspace, 0, 2),
    );
    app.caches.panes.insert(t0.clone(), tagged_panes("t0"));
    app.caches.panes.insert(t1.clone(), tagged_panes("t1"));
    app.caches.panes.insert(t2.clone(), tagged_panes("t2"));
    app.workspace.set_active_tab(1);

    assert!(app.close_active_tab(1));

    assert_eq!(app.workspace.tab_count(), Some(2));
    assert!(
        !app.caches.panes.contains_key(&t1),
        "the closed tab's PTY set is dropped"
    );
    assert_eq!(
        tag_of(&app.caches.panes, &t0),
        Some("t0"),
        "the other tabs keep their PTY set under their unchanged key"
    );
    assert_eq!(
        tag_of(&app.caches.panes, &t2),
        Some("t2"),
        "the tab above the closed one keeps its live PTY — its id never shifts"
    );
    assert_eq!(
        key_of(&app.workspace, 0, 1),
        t2,
        "the surviving tab slid down positionally but kept its id"
    );
}

#[test]
fn closing_the_sole_tab_kills_its_panes_but_keeps_the_repo() {
    let mut app = app_with(&["a"]);
    let sole = key_of(&app.workspace, 0, 0);
    app.caches.panes.insert(sole.clone(), tagged_panes("only"));

    assert!(app.close_active_tab(0));

    assert_eq!(
        app.workspace.tab_count(),
        Some(1),
        "the repo never drops to zero tabs (terminal.md §11)"
    );
    assert!(
        !app.caches.panes.contains_key(&sole),
        "the sole tab's stale PTY set is killed; the fresh tab has a fresh id"
    );
    assert_ne!(
        key_of(&app.workspace, 0, 0),
        sole,
        "the replacement tab gets a fresh id, never reusing the closed one's"
    );
}

#[test]
fn close_active_tab_without_active_repo_is_a_no_op() {
    let mut app = HelmApp::default();
    assert!(!app.close_active_tab(0));
}

#[test]
fn switching_tab_leaves_the_other_tabs_pty_sets_untouched() {
    // The render only prunes (`retain`) the **active** tab's key; the other tabs'
    // sets survive the switch (terminal.md §10: no PTY killed).
    let mut app = app_with(&["a"]);
    app.workspace.add_tab();
    let (t0, t1) = (key_of(&app.workspace, 0, 0), key_of(&app.workspace, 0, 1));
    app.caches.panes.insert(t0, tagged_panes("t0"));
    app.caches.panes.insert(t1.clone(), tagged_panes("t1"));

    app.workspace.set_active_tab(0);
    let active = app.workspace.active().unwrap();
    let active_tab = app.workspace.active_tab().unwrap();
    let pane_key = app
        .caches
        .pane_key(&app.workspace, active, active_tab)
        .unwrap();
    let live: std::collections::HashSet<PaneId> = app
        .workspace
        .active_layout()
        .unwrap()
        .pane_ids()
        .into_iter()
        .collect();
    if let Some(panes) = app.caches.panes.get_mut(&pane_key) {
        panes.retain(|id, _| live.contains(id));
    }

    assert_eq!(
        tag_of(&app.caches.panes, &t1),
        Some("t1"),
        "the inactive tab's PTY set is not pruned by the active tab's retain"
    );
}

#[test]
fn switching_repo_keeps_every_tab_pty_set_of_the_repo_left_behind() {
    // Switch A→B→A: no PTY is killed on a repo switch (terminal.md §10). The render
    // only prunes the active tab's key of the **current** repo; the sets of all the
    // other repo's tabs stay intact, so A gets its set back.
    let mut app = app_with(&["a", "b"]);
    app.workspace.set_active(0);
    app.workspace.add_tab();
    app.workspace.set_active_tab(1);
    let (a0, a1) = (key_of(&app.workspace, 0, 0), key_of(&app.workspace, 0, 1));
    app.caches.panes.insert(a0.clone(), tagged_panes("a-t0"));
    app.caches.panes.insert(a1.clone(), tagged_panes("a-t1"));

    app.workspace.set_active(1);
    let active = app.workspace.active().unwrap();
    let active_tab = app.workspace.active_tab().unwrap();
    let pane_key = app
        .caches
        .pane_key(&app.workspace, active, active_tab)
        .unwrap();
    let live: std::collections::HashSet<PaneId> = app
        .workspace
        .active_layout()
        .unwrap()
        .pane_ids()
        .into_iter()
        .collect();
    app.caches
        .panes
        .entry(pane_key.clone())
        .or_default()
        .insert(PaneId(0), TerminalState::Failed("b-t0".to_owned()));
    if let Some(panes) = app.caches.panes.get_mut(&pane_key) {
        panes.retain(|id, _| live.contains(id));
    }

    assert!(app.workspace.set_active(0));
    assert_eq!(
        app.workspace.active_tab(),
        Some(1),
        "switching back restores a's active tab"
    );
    assert_eq!(
        tag_of(&app.caches.panes, &a0),
        Some("a-t0"),
        "a's first tab keeps its live PTY across the round trip"
    );
    assert_eq!(
        tag_of(&app.caches.panes, &a1),
        Some("a-t1"),
        "a's second tab keeps its live PTY across the round trip"
    );
}

#[test]
fn restart_gives_each_repo_exactly_one_fresh_tab() {
    // Cross-session persistence: the repo list is restored, but neither the PTYs nor
    // the tab count/order (terminal.md §10). On restart each repo restarts with a
    // fresh tab, and no terminal session is resurrected.
    let prefs = Prefs {
        projects: vec![
            Project {
                root: PathBuf::from("/tmp/helm-restart-a"),
                worktrees: Vec::new(),
                collapsed: false,
                hidden: false,
                agents_open: Vec::new(),
            },
            Project {
                root: PathBuf::from("/tmp/helm-restart-b"),
                worktrees: Vec::new(),
                collapsed: false,
                hidden: false,
                agents_open: Vec::new(),
            },
        ],
        active: Some(PathBuf::from("/tmp/helm-restart-b")),
        ..Prefs::default()
    };

    let mut app = HelmApp::from_prefs(prefs);

    assert!(
        app.caches.panes.is_empty(),
        "no terminal session is restored from prefs"
    );
    for repo in 0..app.workspace.len() {
        assert!(app.workspace.set_active(repo));
        assert_eq!(
            app.workspace.tab_count(),
            Some(1),
            "each restored repo starts with a single tab"
        );
        assert_eq!(app.workspace.active_tab(), Some(0));
        assert_eq!(
            app.workspace.active_layout().unwrap().pane_ids().len(),
            1,
            "the fresh tab is a single-pane tree"
        );
    }
}

fn init_repo_with_commit(dir: &Path) {
    let repo = git2::Repository::init(dir).unwrap();
    let sig = git2::Signature::now("Test", "test@example.com").unwrap();
    let tree_id = repo.index().unwrap().write_tree().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .unwrap();
}

/// Adds an empty commit (same tree) on HEAD.
fn add_empty_commit(dir: &Path, message: &str) {
    let repo = git2::Repository::open(dir).unwrap();
    let sig = git2::Signature::now("Test", "test@example.com").unwrap();
    let tree_id = repo.index().unwrap().write_tree().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[&parent])
        .unwrap();
}

#[test]
fn a_superseded_graph_reply_is_discarded() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    add_empty_commit(tmp.path(), "c2");
    add_empty_commit(tmp.path(), "c3");
    let ctx = egui::Context::default();
    let mut session = GitSession::spawn(
        RepoKey::of(tmp.path()),
        &Repo::new(tmp.path().to_path_buf()),
        &ctx,
        AiRunner::new(tmp.path(), || {}),
        MutationLock::new(),
    );

    // FIFO worker: a graph request superseded by a fresher one (reset on
    // entering Graph mode, **Load more**) precedes it — the staleness gate
    // (M17-13) must drop its reply (page truncated to 2 commits): never
    // adopted, never realigning `graph_limit`.
    session.worker.send(GitCommand::Graph { limit: 2 });
    session.worker.send(GitCommand::Graph {
        limit: session.graph_limit,
    });

    let mut diff = None;
    let mut editor = BranchEditor::default();
    let mut panel = GitPanelState::default();
    let mut toasts = Toasts::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        assert!(
            std::time::Instant::now() < deadline,
            "the fresh graph never arrived"
        );
        session.drain(
            &mut diff,
            &mut None,
            &mut editor,
            &mut panel,
            &mut None,
            &mut None,
            &mut None,
            &mut toasts,
            0.0,
        );
        if let Some(graph) = &session.graph {
            assert_eq!(
                graph.commits.len(),
                3,
                "the stale reply (limit 2) was adopted"
            );
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(session.graph_limit, graph::PAGE_SIZE);
}

#[test]
fn a_checkout_that_auto_stashed_says_where_the_changes_went() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let repo = git2::Repository::open(tmp.path()).unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("feature", &head, false).unwrap();
    std::fs::write(tmp.path().join("wip.txt"), "x\n").unwrap();
    let ctx = egui::Context::default();
    let mut session = GitSession::spawn(
        RepoKey::of(tmp.path()),
        &Repo::new(tmp.path().to_path_buf()),
        &ctx,
        AiRunner::new(tmp.path(), || {}),
        MutationLock::new(),
    );

    session.worker.send(GitCommand::Checkout("feature".into()));

    let mut editor = BranchEditor::default();
    let mut panel = GitPanelState::default();
    let mut toasts = Toasts::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        assert!(
            std::time::Instant::now() < deadline,
            "the checkout never reported back"
        );
        session.drain(
            &mut None,
            &mut None,
            &mut editor,
            &mut panel,
            &mut None,
            &mut None,
            &mut None,
            &mut toasts,
            0.0,
        );
        if session.branch.label() == "feature" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let messages: Vec<&str> = toasts.items().iter().map(|t| t.message.as_str()).collect();
    assert_eq!(
        messages,
        ["Checked out feature — your changes were stashed"],
        "the working tree left with the auto-stash: the toast must say so"
    );
}

#[test]
fn a_superseded_status_reply_still_runs_its_command_side_effects() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let repo = git2::Repository::open(tmp.path()).unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("feature", &head, false).unwrap();
    let mut config = repo.config().unwrap();
    config.set_str("user.name", "Test").unwrap();
    config.set_str("user.email", "test@example.com").unwrap();
    std::fs::write(tmp.path().join("b.txt"), "one\n").unwrap();
    let ctx = egui::Context::default();
    let mut session = GitSession::spawn(
        RepoKey::of(tmp.path()),
        &Repo::new(tmp.path().to_path_buf()),
        &ctx,
        AiRunner::new(tmp.path(), || {}),
        MutationLock::new(),
    );

    // Every mutation replies with a status snapshot: queued back to back, each
    // reply but the last is superseded. Their snapshots are droppable (the
    // fresher one is in flight), but the commit that emptied the composer and
    // the checkout that moved HEAD are reported by those replies and no other.
    // The fresh reply here fails, so nothing can paper over the loss.
    session.worker.send(GitCommand::StageAll);
    session
        .worker
        .send(GitCommand::Commit("wip\n\nbody".into()));
    session.worker.send(GitCommand::Checkout("feature".into()));
    session.worker.send(GitCommand::Checkout("nope".into()));

    let mut editor = BranchEditor::default();
    let mut panel = GitPanelState {
        subject: "wip".to_owned(),
        description: "body".to_owned(),
        ..GitPanelState::default()
    };
    let mut toasts = Toasts::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while session.worker.has_pending(ResultKind::Status) {
        assert!(
            std::time::Instant::now() < deadline,
            "the checkouts never reported back"
        );
        session.drain(
            &mut None,
            &mut None,
            &mut editor,
            &mut panel,
            &mut None,
            &mut None,
            &mut None,
            &mut toasts,
            0.0,
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert!(
        panel.subject.is_empty() && panel.description.is_empty(),
        "the committed message stayed in the composer"
    );
    let messages: Vec<&str> = toasts.items().iter().map(|t| t.message.as_str()).collect();
    assert!(
        messages.contains(&"Checked out feature"),
        "the superseded reply took the checkout toast with it: {messages:?}"
    );
    assert!(
        !session.status_loaded,
        "the superseded snapshot was adopted"
    );
}

/// Spawns a session the way `sync_git_session` does: the lock comes from the
/// caches, not from the session.
fn spawn_session(caches: &mut RepoCaches, path: &Path, ctx: &egui::Context) -> GitSession {
    let key = RepoKey::of(path);
    let lock = caches.mutation_lock(&key);
    GitSession::spawn(
        key,
        &Repo::new(path.to_path_buf()),
        ctx,
        AiRunner::new(path, || {}),
        lock,
    )
}

#[test]
fn a_session_respawned_on_the_same_repo_inherits_the_running_op_s_lock() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let other = tempfile::tempdir().unwrap();
    init_repo_with_commit(other.path());
    let ctx = egui::Context::default();
    let mut caches = RepoCaches::default();

    // A long op takes the repo's lock, then the user switches away: the session
    // goes, its op does not (`SyncRunner` never joins its thread).
    let first = spawn_session(&mut caches, tmp.path(), &ctx);
    let guard = first
        .mutation_lock
        .try_acquire()
        .expect("lock free at spawn");
    drop(first);

    let session = spawn_session(&mut caches, tmp.path(), &ctx);
    assert!(
        session.lock_busy(),
        "the sidebar would offer mutations the op left running still refuses"
    );
    std::fs::write(tmp.path().join("a.txt"), "one\n").unwrap();
    session.worker.send(GitCommand::StageAll);
    let (_, result) = session.worker.recv().expect("the worker replied");
    let GitResult::Status { result, .. } = result else {
        panic!("StageAll replies with a status snapshot");
    };
    assert_eq!(
        result.err().map(|err| err.message().to_owned()),
        Some("another Git operation is in progress".to_owned()),
        "the running op no longer holds a lock the new session can bypass"
    );

    // Another repo has its own lock: it is not collateral damage.
    let elsewhere = spawn_session(&mut caches, other.path(), &ctx);
    assert!(!elsewhere.lock_busy());

    drop(guard);
    assert!(!session.lock_busy(), "the lock is released with the op");
}

#[test]
fn graph_poll_does_not_supersede_an_in_flight_graph() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let ctx = egui::Context::default();
    let mut session = GitSession::spawn(
        RepoKey::of(tmp.path()),
        &Repo::new(tmp.path().to_path_buf()),
        &ctx,
        AiRunner::new(tmp.path(), || {}),
        MutationLock::new(),
    );

    session.worker.send(GitCommand::Graph {
        limit: graph::PAGE_SIZE,
    });
    session.last_poll = 0.0;

    session.poll(GIT_POLL_INTERVAL.as_secs_f64(), None, true);

    assert!(
        !session.worker.superseded(1, ResultKind::Graph),
        "the poll must not replace a graph request that is still awaiting adoption"
    );
}

#[test]
fn a_reload_that_changes_the_diff_disarms_the_discard_hunk_confirmation() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let file = tmp.path().join("a.txt");
    std::fs::write(&file, "one\n").unwrap();
    let ctx = egui::Context::default();
    let mut session = GitSession::spawn(
        RepoKey::of(tmp.path()),
        &Repo::new(tmp.path().to_path_buf()),
        &ctx,
        AiRunner::new(tmp.path(), || {}),
        MutationLock::new(),
    );

    let mut diff = Some(open_diff("a.txt", false));
    let mut modal = None;
    let mut toasts = Toasts::default();
    let mut load =
        |session: &mut GitSession, diff: &mut Option<DiffState>, modal: &mut Option<Modal>| {
            session.worker.send(GitCommand::Diff {
                path: "a.txt".to_owned(),
                staged: false,
            });
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while session.worker.has_pending(ResultKind::Diff) {
                assert!(
                    std::time::Instant::now() < deadline,
                    "the diff never arrived"
                );
                std::thread::sleep(std::time::Duration::from_millis(10));
                session.drain(
                    diff,
                    &mut None,
                    &mut BranchEditor::default(),
                    &mut GitPanelState::default(),
                    &mut None,
                    &mut None,
                    modal,
                    &mut toasts,
                    0.0,
                );
            }
        };

    load(&mut session, &mut diff, &mut modal);
    assert!(diff.as_ref().unwrap().loaded.is_some());

    // Confirmation armed on the content displayed…
    modal = Some(Modal::DiscardHunk {
        path: "a.txt".to_owned(),
        hunk: 0,
    });
    // …and the 1 s poll reloads the same file, unchanged: nothing addressed by the
    // confirmation moved, it stays armed (otherwise the modal would never survive a
    // second on screen).
    load(&mut session, &mut diff, &mut modal);
    assert!(
        matches!(modal, Some(Modal::DiscardHunk { hunk: 0, .. })),
        "an unchanged reload must not disarm the confirmation"
    );

    // The file changes on disk (editor, terminal `git` command): hunk 0 of the
    // reloaded diff is no longer the one the user pointed at.
    std::fs::write(&file, "zero\none\ntwo\n").unwrap();
    load(&mut session, &mut diff, &mut modal);
    assert!(
        modal.is_none(),
        "a reload that replaces the displayed diff must disarm the discard-hunk confirmation"
    );

    // A confirmation aimed at another file is not this reload's business.
    modal = Some(Modal::DiscardHunk {
        path: "b.txt".to_owned(),
        hunk: 0,
    });
    std::fs::write(&file, "one\n").unwrap();
    load(&mut session, &mut diff, &mut modal);
    assert!(matches!(
        modal,
        Some(Modal::DiscardHunk { ref path, .. }) if path == "b.txt"
    ));
}

#[test]
fn an_edit_reply_toasts_where_it_landed_and_re_requests_the_status() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let file = tmp.path().join("a.txt");
    std::fs::write(&file, "one\ntwo\n").unwrap();
    let repo = git2::Repository::open(tmp.path()).unwrap();
    crate::git::stage::stage(&repo, "a.txt").unwrap();
    // The Staged section's precondition is gone by the time the buffer flushes.
    std::fs::write(&file, "one\ntwo\nthree\n").unwrap();

    let ctx = egui::Context::default();
    let mut session = GitSession::spawn(
        RepoKey::of(tmp.path()),
        &Repo::new(tmp.path().to_path_buf()),
        &ctx,
        AiRunner::new(tmp.path(), || {}),
        MutationLock::new(),
    );
    let mut toasts = Toasts::default();
    session.worker.send(GitCommand::EditFile(EditRequest {
        path: "a.txt".to_owned(),
        range: 1..2,
        original: vec!["two".to_owned()],
        replacement: "TWO".to_owned(),
        stage_after: true,
        whole_file: false,
        force: false,
    }));

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while session.worker.has_pending(ResultKind::Edit) {
        assert!(
            std::time::Instant::now() < deadline,
            "the edit reply never arrived"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
        session.drain(
            &mut None,
            &mut None,
            &mut BranchEditor::default(),
            &mut GitPanelState::default(),
            &mut None,
            &mut None,
            &mut None,
            &mut toasts,
            0.0,
        );
    }

    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "one\nTWO\nthree\n",
        "the write must land even when its stage is skipped"
    );
    assert!(
        toasts
            .items()
            .iter()
            .any(|toast| toast.message == "Saved — the file also has unstaged changes"),
        "got {:?}",
        toasts.items()
    );
    // The reply carries no snapshot: the panel is refreshed behind it, without
    // waiting for the 1 s poll.
    assert!(session.worker.has_pending(ResultKind::Status));
}

#[test]
fn an_open_inline_editor_freezes_the_diff_under_it() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    std::fs::write(tmp.path().join("a.txt"), "one\ntwo\n").unwrap();
    let ctx = egui::Context::default();
    let mut session = GitSession::spawn(
        RepoKey::of(tmp.path()),
        &Repo::new(tmp.path().to_path_buf()),
        &ctx,
        AiRunner::new(tmp.path(), || {}),
        MutationLock::new(),
    );
    let mut diff = open_diff("a.txt", false);
    diff.view
        .open_editor_for_test("a.txt", 0, 0..2, &["one", "two"]);

    session.poll(10.0, Some(&diff), false);

    assert!(
        session.worker.has_pending(ResultKind::Status),
        "the status keeps polling — only the diff is frozen (git.md §7)"
    );
    assert!(
        !session.worker.has_pending(ResultKind::Diff),
        "nothing may reflow under the caret while the editor is open"
    );

    diff.view.clear();
    session.poll(20.0, Some(&diff), false);

    assert!(
        session.worker.has_pending(ResultKind::Diff),
        "the diff recomposes once the editor is gone"
    );
}

#[test]
fn a_repo_switch_writes_the_open_buffer_before_it_parks_the_session() {
    // The switch drops the whole overlay: the editor never gets another frame to blur
    // on, and the write has to reach the **leaving** repo's worker (git.md §4).
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    init_repo_with_commit(a.path());
    init_repo_with_commit(b.path());
    let file = a.path().join("a.txt");
    std::fs::write(&file, "one\ntwo\n").unwrap();

    let mut workspace = Workspace::new();
    workspace.add(Repo::new(a.path().to_path_buf()));
    workspace.add(Repo::new(b.path().to_path_buf()));
    let mut app = HelmApp::with_workspace(workspace);
    let ctx = egui::Context::default();
    app.sync_git_session(&ctx);

    let mut diff = open_diff("a.txt", false);
    diff.adopt(loaded_file("a.txt"));
    diff.view
        .open_editor_for_test("a.txt", 0, 0..2, &["one", "two"]);
    diff.view.type_for_test("one\nTWO");
    app.diff = Some(diff);

    app.workspace.set_active(1);
    app.sync_git_session(&ctx);

    // `GitWorker::drop` joins on a queued mutation, so the write has landed by now.
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "one\nTWO\n",
        "the buffer must reach the repo it was typed in, not the one being opened"
    );
    assert!(app.diff.is_none(), "the switch drops the overlay");
}

#[test]
fn a_refused_write_raises_the_notice_and_keeps_the_buffer() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let file = tmp.path().join("a.txt");
    std::fs::write(&file, "one\ntwo\n").unwrap();

    let ctx = egui::Context::default();
    let mut session = GitSession::spawn(
        RepoKey::of(tmp.path()),
        &Repo::new(tmp.path().to_path_buf()),
        &ctx,
        AiRunner::new(tmp.path(), || {}),
        MutationLock::new(),
    );
    let mut diff = Some(open_diff("a.txt", false));
    let open = diff.as_mut().unwrap();
    open.adopt(loaded_file("a.txt"));
    open.view.open_editor_for_test("a.txt", 0, 1..2, &["two"]);
    let mut toasts = Toasts::default();
    // The anchor the caret was opened on is not what the file holds any more.
    session.worker.send(GitCommand::EditFile(EditRequest {
        path: "a.txt".to_owned(),
        range: 1..2,
        original: vec!["gone".to_owned()],
        replacement: "TWO".to_owned(),
        stage_after: false,
        whole_file: false,
        force: false,
    }));

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while session.worker.has_pending(ResultKind::Edit) {
        assert!(
            std::time::Instant::now() < deadline,
            "the edit reply never arrived"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
        session.drain(
            &mut diff,
            &mut None,
            &mut BranchEditor::default(),
            &mut GitPanelState::default(),
            &mut None,
            &mut None,
            &mut None,
            &mut toasts,
            0.0,
        );
    }

    let open = diff.as_ref().unwrap();
    assert_eq!(
        open.view.edit_divergence().map(|r| r.replacement.clone()),
        Some("TWO".to_owned()),
        "the notice carries the very buffer that was refused"
    );
    assert!(
        open.view.inline_edit().is_some(),
        "the editor stays open on its buffer — the user arbitrates"
    );
    assert!(
        toasts.items().is_empty(),
        "the notice replaces the toast, got {:?}",
        toasts.items()
    );
    assert!(
        !session.worker.has_pending(ResultKind::Diff),
        "the diff stays frozen: the editor is still open"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\ntwo\n");
}

#[test]
fn cached_graph_defers_the_head_autoscroll_to_the_fresh_one() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    init_repo_with_commit(a.path());
    init_repo_with_commit(b.path());
    let mut ws = Workspace::new();
    ws.add(Repo::new(a.path().to_path_buf()));
    ws.add(Repo::new(b.path().to_path_buf()));
    let mut app = HelmApp::with_workspace(ws);
    app.central_mode = CentralMode::Graph;
    let ctx = egui::Context::default();

    let wait_graph = |app: &mut HelmApp, ctx: &egui::Context, what: &str| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.git.as_ref().is_none_or(|g| g.graph.is_none()) {
            assert!(std::time::Instant::now() < deadline, "{what} never arrived");
            std::thread::sleep(std::time::Duration::from_millis(10));
            app.sync_git_session(ctx);
        }
    };
    app.sync_git_session(&ctx);
    wait_graph(&mut app, &ctx, "A's graph");

    // Switch A → B → A: on return, the graph served from cache may date from a HEAD
    // moved in the meantime — not fresh, the scroll-to-head one-shot must not be
    // consumed on it.
    app.workspace.set_active(1);
    app.sync_git_session(&ctx);
    app.workspace.set_active(0);
    app.sync_git_session(&ctx);
    {
        let git = app.git.as_ref().unwrap();
        assert!(git.graph.is_some(), "graph served from the cache");
        assert!(!git.graph_fresh, "the cached graph is not fresh");
        assert!(git.scroll_to_head, "the scroll-to-head stays armed");
    }

    // The worker's fresh graph arrives: the session becomes fresh again, consuming
    // the one-shot is honored once more.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !app.git.as_ref().unwrap().graph_fresh {
        assert!(
            std::time::Instant::now() < deadline,
            "the fresh graph never replaced the cache"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
        app.sync_git_session(&ctx);
    }
    assert!(app.git.as_ref().unwrap().scroll_to_head);
}

#[test]
fn repo_switch_in_graph_mode_serves_the_cached_graph_instantly() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    init_repo_with_commit(a.path());
    init_repo_with_commit(b.path());
    let mut ws = Workspace::new();
    ws.add(Repo::new(a.path().to_path_buf()));
    ws.add(Repo::new(b.path().to_path_buf()));
    let mut app = HelmApp::with_workspace(ws);
    app.central_mode = CentralMode::Graph;
    let ctx = egui::Context::default();

    // First pass on A: the graph arrives from the worker (bounded wait).
    app.sync_git_session(&ctx);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.git.as_ref().is_none_or(|g| g.graph.is_none()) {
        assert!(
            std::time::Instant::now() < deadline,
            "repo A's graph never arrived"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
        app.sync_git_session(&ctx);
    }

    // Switch A → B: A's graph goes into the cache.
    app.workspace.set_active(1);
    app.sync_git_session(&ctx);
    assert!(app.caches.graph_cache.contains_key(&RepoKey::of(a.path())));

    // Switch-back: the graph is served from the cache, without a loader nor a worker
    // wait (the fresh reload will replace it).
    app.workspace.set_active(0);
    app.sync_git_session(&ctx);
    let git = app.git.as_ref().unwrap();
    assert_eq!(git.key, RepoKey::of(a.path()));
    let graph = git.graph.as_ref().expect("graph served from the cache");
    assert_eq!(graph.commits.len(), 1);
}

/// Fake provider binary: ignores its args and prints `reply` (an AI
/// commit-message reply) on stdout.
fn fake_commit_provider(dir: &Path, reply: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("fake-ai");
    std::fs::write(&path, format!("#!/bin/sh\nprintf '%s' '{reply}'\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Stages a new file so AI generation has a staged diff to describe.
fn stage_a_file(dir: &Path) {
    let repo = git2::Repository::open(dir).unwrap();
    std::fs::write(dir.join("staged.rs"), "fn added() {}\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("staged.rs")).unwrap();
    index.write().unwrap();
}

#[test]
fn a_commit_draft_stays_with_its_repo_across_a_switch() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    init_repo_with_commit(a.path());
    init_repo_with_commit(b.path());
    let mut ws = Workspace::new();
    ws.add(Repo::new(a.path().to_path_buf()));
    ws.add(Repo::new(b.path().to_path_buf()));
    let mut app = HelmApp::with_workspace(ws);
    let ctx = egui::Context::default();
    app.sync_git_session(&ctx);

    // A draft typed on A.
    app.git_panel_state.subject = "Add login form".to_owned();
    app.git_panel_state.description = "Wire the auth flow.".to_owned();

    // Switch A → B: the draft must not follow into B's sidebar.
    app.workspace.set_active(1);
    app.sync_git_session(&ctx);
    assert_eq!(app.git_panel_state.subject, "");
    assert_eq!(app.git_panel_state.description, "");

    // Switch-back B → A: A's draft is restored.
    app.workspace.set_active(0);
    app.sync_git_session(&ctx);
    assert_eq!(app.git_panel_state.subject, "Add login form");
    assert_eq!(app.git_panel_state.description, "Wire the auth flow.");
}

#[test]
fn a_repo_switch_disarms_the_panel_confirmations_and_selection() {
    use crate::ui::git_panel::{DiscardTarget, GitFileSelection};

    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    init_repo_with_commit(a.path());
    init_repo_with_commit(b.path());
    let mut ws = Workspace::new();
    ws.add(Repo::new(a.path().to_path_buf()));
    ws.add(Repo::new(b.path().to_path_buf()));
    let mut app = HelmApp::with_workspace(ws);
    let ctx = egui::Context::default();
    app.sync_git_session(&ctx);

    // Confirmations armed on A's files, plus its selection.
    let selection = GitFileSelection {
        path: "a.txt".to_owned(),
        staged: false,
    };
    app.git_panel_state.pending_discard = Some(DiscardTarget::All);
    app.git_panel_state.pending_stash = Some(vec!["a.txt".to_owned()]);
    app.git_panel_state.selected_file = Some(selection.clone());
    app.git_panel_state.marked_files = vec![selection.clone()];
    app.git_panel_state.selection_anchor = Some(selection);

    // Switch A → B: nothing armed against A may re-render over B's session.
    app.workspace.set_active(1);
    app.sync_git_session(&ctx);
    assert!(app.git_panel_state.pending_discard.is_none());
    assert!(app.git_panel_state.pending_stash.is_none());
    assert!(app.git_panel_state.selected_file.is_none());
    assert!(app.git_panel_state.marked_files.is_empty());
    assert!(app.git_panel_state.selection_anchor.is_none());
}

#[test]
fn a_repo_switch_drops_the_confirmation_armed_on_the_previous_repo() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    init_repo_with_commit(a.path());
    init_repo_with_commit(b.path());
    let mut ws = Workspace::new();
    ws.add(Repo::new(a.path().to_path_buf()));
    ws.add(Repo::new(b.path().to_path_buf()));
    let mut app = HelmApp::with_workspace(ws);
    let ctx = egui::Context::default();
    app.sync_git_session(&ctx);

    // Force push confirmed on A: its branch and lease describe A's remote, so
    // confirmed over B's session it would resolve the push against B.
    app.modal = Some(Modal::ForcePush {
        branch: "main".to_owned(),
        remote: "origin".to_owned(),
        lease: git2::Oid::ZERO_SHA1,
    });
    app.workspace.set_active(1);
    app.sync_git_session(&ctx);
    assert!(app.modal.is_none());
    assert!(app.modal_repo.is_none());

    // Same for a confirmation that acts by name — B may well have a `main` too.
    app.modal = Some(Modal::DeleteBranch(DeleteBranchTarget::Local(
        "main".to_owned(),
    )));
    app.workspace.set_active(0);
    app.sync_git_session(&ctx);
    assert!(app.modal.is_none());

    // A modal that addresses no repo is not the switch's business.
    app.modal = Some(Modal::WhatsNew);
    app.workspace.set_active(1);
    app.sync_git_session(&ctx);
    assert!(matches!(app.modal, Some(Modal::WhatsNew)));
}

#[test]
fn an_index_shift_on_the_same_repo_keeps_the_armed_confirmation() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    init_repo_with_commit(a.path());
    init_repo_with_commit(b.path());
    let mut ws = Workspace::new();
    ws.add(Repo::new(a.path().to_path_buf()));
    ws.add(Repo::new(b.path().to_path_buf()));
    ws.set_active(0);
    let mut app = HelmApp::with_workspace(ws);
    let ctx = egui::Context::default();
    app.sync_git_session(&ctx);

    app.modal = Some(Modal::AbortOp);
    // Index shift (sidebar reorder, worktree discovery): the active repo keeps its
    // identity, the confirmation stays armed on it.
    assert!(app.workspace.reorder(0, 1, true));
    app.caches.sync(&app.workspace);
    assert_eq!(app.workspace.active(), Some(1));
    app.sync_git_session(&ctx);
    assert!(matches!(app.modal, Some(Modal::AbortOp)));
}

#[test]
fn removing_the_active_repo_moves_the_session_to_the_repo_taking_its_place() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    init_repo_with_commit(a.path());
    init_repo_with_commit(b.path());
    let mut ws = Workspace::new();
    ws.add(Repo::new(a.path().to_path_buf()));
    ws.add(Repo::new(b.path().to_path_buf()));
    ws.set_active(0);
    let mut app = HelmApp::with_workspace(ws);
    let ctx = egui::Context::default();
    app.sync_git_session(&ctx);
    assert_eq!(app.git.as_ref().unwrap().key, RepoKey::of(a.path()));

    // Remove-from-sidebar on the active repo: `active` stays index 0, which now
    // holds B. A session keyed by index would keep reading — and writing — the
    // removed repo.
    remove_repo_or_group(&mut app.workspace, 0);
    app.caches.sync(&app.workspace);
    assert_eq!(app.workspace.active(), Some(0));
    app.sync_git_session(&ctx);
    assert_eq!(app.git.as_ref().unwrap().key, RepoKey::of(b.path()));
}

#[test]
fn an_index_shift_on_the_same_repo_does_not_respawn_the_session() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    init_repo_with_commit(a.path());
    init_repo_with_commit(b.path());
    let mut ws = Workspace::new();
    ws.add(Repo::new(a.path().to_path_buf()));
    ws.add(Repo::new(b.path().to_path_buf()));
    ws.set_active(0);
    let mut app = HelmApp::with_workspace(ws);
    let ctx = egui::Context::default();
    app.sync_git_session(&ctx);

    app.diff = Some(open_diff("a.txt", false));
    app.branch_editor.open = true;
    app.rebase_page = Some(RebasePage {
        current: "main".to_owned(),
        onto: "origin/main".to_owned(),
        loading: true,
        error: None,
        entries: Vec::new(),
    });
    app.conflict_editor = Some(ConflictEditorState::new(Vec::new()));

    // Sidebar reorder: the active repo only shifts index, so nothing is a switch —
    // the open diff, branch editor, rebase plan and conflict editor all survive.
    assert!(app.workspace.reorder(0, 1, true));
    app.caches.sync(&app.workspace);
    assert_eq!(app.workspace.active(), Some(1));
    app.sync_git_session(&ctx);

    assert_eq!(app.git.as_ref().unwrap().key, RepoKey::of(a.path()));
    assert!(app.diff.is_some(), "the open diff was closed by a respawn");
    assert!(app.branch_editor.open);
    assert!(app.rebase_page.is_some());
    assert!(app.conflict_editor.is_some());
}

#[test]
fn a_refused_continue_leaves_the_conflict_editor_open() {
    let dir = tempfile::tempdir().unwrap();
    init_repo_with_commit(dir.path());
    let mut ws = Workspace::new();
    ws.add(Repo::new(dir.path().to_path_buf()));
    let mut app = HelmApp::with_workspace(ws);
    let ctx = egui::Context::default();
    app.sync_git_session(&ctx);
    app.conflict_editor = Some(ConflictEditorState::new(Vec::new()));

    // Runner busy ⇒ the `ContinueOp` request is refused (toast, nothing queued):
    // closing the editor here would drop the composition for an op never started.
    assert!(app
        .git
        .as_mut()
        .unwrap()
        .sync
        .request(SyncCommand::FetchAll));
    app.continue_op(0.0);
    assert!(
        app.conflict_editor.is_some(),
        "a refused Continue must not close the editor"
    );

    // Runner free again: the same Continue is accepted and closes the editor.
    while app.git.as_mut().unwrap().sync.try_recv().is_none() {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    app.continue_op(0.0);
    assert!(app.conflict_editor.is_none());
}

#[test]
fn an_ai_generation_survives_a_repo_switch() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    init_repo_with_commit(a.path());
    init_repo_with_commit(b.path());
    stage_a_file(a.path());
    let bin = tempfile::tempdir().unwrap();
    let provider = fake_commit_provider(bin.path(), "Generated subject\n\nGenerated body.");
    let mut ws = Workspace::new();
    ws.add(Repo::new(a.path().to_path_buf()));
    ws.add(Repo::new(b.path().to_path_buf()));
    let mut app = HelmApp::with_workspace(ws);
    let ctx = egui::Context::default();
    app.sync_git_session(&ctx);

    // Launch generation on A, then switch away before it finishes: the runner is
    // parked, not dropped with the session.
    let request =
        CommitMessageSettings::default().request_running(&format!("'{}'", provider.display()));
    assert!(app
        .git
        .as_mut()
        .unwrap()
        .ai
        .request_in_shell(PathBuf::from("/bin/sh"), request));
    app.workspace.set_active(1);
    app.sync_git_session(&ctx);

    // Back on A: the queued suggestion lands in the commit inputs (bounded wait).
    app.workspace.set_active(0);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.git_panel_state.subject.is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "the AI suggestion never landed after the switch-back"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
        app.sync_git_session(&ctx);
    }
    assert_eq!(app.git_panel_state.subject, "Generated subject");
    assert_eq!(app.git_panel_state.description, "Generated body.");
}

#[test]
fn prefs_do_not_carry_tab_state() {
    // Non-regression guardrail: if a tab field were added to `Prefs`, this
    // round-trip would break — tabs must never transit through the TOML.
    let prefs = prefs_from_workspace(Prefs::default(), &workspace_with(&["a"]));
    let restored = Prefs::from_toml(&prefs.to_toml().unwrap()).unwrap();
    assert_eq!(restored, prefs);
}

#[test]
fn prefs_rewritten_from_workspace_keep_order_and_active() {
    let mut ws = workspace_with(&["a", "b", "c"]);
    ws.set_active(2);
    ws.remove(0);

    let prefs = prefs_from_workspace(Prefs::default(), &ws);

    let roots: Vec<&str> = prefs
        .projects
        .iter()
        .map(|p| p.root.to_str().unwrap())
        .collect();
    assert_eq!(roots, vec!["/tmp/b", "/tmp/c"]);
    assert_eq!(prefs.active, Some(PathBuf::from("/tmp/c")));
}

#[test]
fn from_prefs_restores_groups_and_activates_the_saved_path() {
    let prefs = Prefs {
        projects: vec![
            Project {
                root: PathBuf::from("/tmp/proj"),
                worktrees: vec![PathBuf::from("/tmp/feat"), PathBuf::from("/tmp/alpha")],
                collapsed: false,
                hidden: false,
                agents_open: Vec::new(),
            },
            Project {
                root: PathBuf::from("/tmp/solo"),
                worktrees: Vec::new(),
                collapsed: false,
                hidden: false,
                agents_open: Vec::new(),
            },
        ],
        active: Some(PathBuf::from("/tmp/feat")),
        ..Prefs::default()
    };

    let app = HelmApp::from_prefs(prefs);

    let names: Vec<&str> = app.workspace.repos().map(|r| r.name.as_str()).collect();
    assert_eq!(
            names,
            vec!["proj", "feat", "alpha", "solo"],
            "flattened order: root then children in their persisted (manual) order, then the next project"
        );
    assert_eq!(
        app.workspace.parent_root(1),
        Some(Path::new("/tmp/proj")),
        "feat is restored as a worktree of proj"
    );
    assert_eq!(app.workspace.active_repo().unwrap().name, "feat");
}

#[test]
fn from_prefs_restores_a_collapsed_group_and_round_trips_the_flag() {
    let prefs = Prefs {
        projects: vec![
            Project {
                root: PathBuf::from("/tmp/proj"),
                worktrees: vec![PathBuf::from("/tmp/feat")],
                collapsed: true,
                hidden: false,
                agents_open: Vec::new(),
            },
            Project {
                root: PathBuf::from("/tmp/solo"),
                worktrees: Vec::new(),
                collapsed: false,
                hidden: false,
                agents_open: Vec::new(),
            },
        ],
        active: Some(PathBuf::from("/tmp/proj")),
        ..Prefs::default()
    };

    let app = HelmApp::from_prefs(prefs);

    assert!(
        app.workspace.is_collapsed(0),
        "the saved fold state is restored on the group root"
    );
    assert!(
        app.workspace.is_hidden(0) && app.workspace.is_hidden(1),
        "a collapsed group hides its main and worktree rows — only the header shows"
    );

    let saved = prefs_from_workspace(Prefs::default(), &app.workspace);
    assert!(
        saved.projects[0].collapsed,
        "the fold state survives back into prefs"
    );
    assert!(
        !saved.projects[1].collapsed,
        "the standalone project stays expanded"
    );
}

#[test]
fn from_prefs_restores_unfolded_agent_lists_and_round_trips_them() {
    let prefs = Prefs {
        projects: vec![Project {
            root: PathBuf::from("/tmp/proj"),
            worktrees: vec![PathBuf::from("/tmp/feat"), PathBuf::from("/tmp/other")],
            collapsed: false,
            hidden: false,
            agents_open: vec![PathBuf::from("/tmp/feat")],
        }],
        ..Prefs::default()
    };

    let mut app = HelmApp::from_prefs(prefs);
    assert!(!app.workspace.is_agents_open(0));
    assert!(
        app.workspace.is_agents_open(1),
        "the saved unfolded list is restored"
    );
    assert!(!app.workspace.is_agents_open(2));

    app.workspace.toggle_agents_open(0);
    let saved = prefs_from_workspace(Prefs::default(), &app.workspace);
    assert_eq!(
        saved.projects[0].agents_open,
        vec![PathBuf::from("/tmp/proj"), PathBuf::from("/tmp/feat")]
    );
}

#[test]
fn prefs_from_workspace_nests_worktrees_under_their_root() {
    let mut ws = Workspace::new();
    ws.add_group(
        Repo::new(PathBuf::from("/tmp/proj")),
        vec![Repo::new(PathBuf::from("/tmp/feat"))],
    );
    ws.add(Repo::new(PathBuf::from("/tmp/solo")));
    ws.set_active(1);

    let prefs = prefs_from_workspace(Prefs::default(), &ws);

    assert_eq!(
        prefs.projects,
        vec![
            Project {
                root: PathBuf::from("/tmp/proj"),
                worktrees: vec![PathBuf::from("/tmp/feat")],
                collapsed: false,
                hidden: false,
                agents_open: Vec::new(),
            },
            Project {
                root: PathBuf::from("/tmp/solo"),
                worktrees: Vec::new(),
                collapsed: false,
                hidden: false,
                agents_open: Vec::new(),
            },
        ]
    );
    assert_eq!(prefs.active, Some(PathBuf::from("/tmp/feat")));
}

// Regression: a test exercising `remove_repo` rewrote the user's real prefs.toml
// (their open repos were replaced by /tmp/a, /tmp/c).
#[test]
fn persist_is_a_no_op_without_an_injected_prefs_path_and_targets_it_otherwise() {
    let mut app = app_with(&["a"]);
    assert_eq!(
        app.prefs_path, None,
        "test/headless apps must stay ephemeral"
    );

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prefs.toml");
    app.prefs_path = Some(path.clone());
    let next = prefs_from_workspace(app.prefs.clone(), &app.workspace);
    app.persist(move |_| next);
    app.flush_prefs();

    let saved = Prefs::load_from(&path);
    assert_eq!(
        saved.projects,
        vec![Project {
            root: PathBuf::from("/tmp/a"),
            worktrees: Vec::new(),
            collapsed: false,
            hidden: false,
            agents_open: Vec::new(),
        }]
    );
    assert_eq!(saved.active, Some(PathBuf::from("/tmp/a")));
}

#[test]
fn persist_buffers_in_memory_and_flush_writes_once() {
    let mut app = app_with(&["a"]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prefs.toml");
    app.prefs_path = Some(path.clone());

    app.persist(|prefs| Prefs {
        left_sidebar_width: 300.0,
        ..prefs
    });
    assert!(!path.exists(), "no disk write inside the frame");
    app.persist(|prefs| Prefs {
        right_sidebar_width: 400.0,
        ..prefs
    });

    app.flush_prefs();
    let saved = Prefs::load_from(&path);
    assert_eq!(saved.left_sidebar_width, 300.0, "burst coalesced");
    assert_eq!(saved.right_sidebar_width, 400.0);

    std::fs::remove_file(&path).unwrap();
    app.flush_prefs();
    assert!(!path.exists(), "flush without a pending change is a no-op");
}

#[test]
fn prefs_flush_waits_for_the_debounce_then_is_due() {
    let dirty_at = Instant::now();
    let wait = prefs_flush_wait(dirty_at, dirty_at).unwrap();
    assert_eq!(wait, PREFS_DEBOUNCE);

    let almost = dirty_at + PREFS_DEBOUNCE - Duration::from_millis(1);
    assert_eq!(
        prefs_flush_wait(dirty_at, almost),
        Some(Duration::from_millis(1))
    );

    assert_eq!(prefs_flush_wait(dirty_at, dirty_at + PREFS_DEBOUNCE), None);
}

#[test]
fn sidebar_visibility_is_persisted_only_when_a_toggle_changed_it() {
    let mut app = app_with(&["a"]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prefs.toml");
    app.prefs_path = Some(path.clone());

    app.persist_sidebar_visibility_if_changed(app.sidebars);
    app.flush_prefs();
    assert!(!path.exists(), "no write when nothing changed");

    let was = app.sidebars;
    app.sidebars.workspace = false;
    app.sidebars.git = true;
    app.persist_sidebar_visibility_if_changed(was);
    app.flush_prefs();

    let saved = Prefs::load_from(&path);
    assert!(!saved.show_workspace);
    assert!(saved.show_git);
}

#[test]
fn the_git_section_split_is_persisted_only_when_a_drag_changed_it() {
    let mut app = app_with(&["a"]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prefs.toml");
    app.prefs_path = Some(path.clone());

    app.persist_git_section_split_if_changed();
    app.flush_prefs();
    assert!(!path.exists(), "no write when nothing changed");

    app.git_panel_state.unstaged_share = Some(0.75);
    app.persist_git_section_split_if_changed();
    app.flush_prefs();

    assert_eq!(Prefs::load_from(&path).git_unstaged_share, Some(0.75));
}

#[test]
fn the_preferences_route_toggles_between_the_two_pages() {
    assert_eq!(Page::Main.toggled(), Page::Preferences);
    assert_eq!(Page::Preferences.toggled(), Page::Main);
}

fn open_diff(path: &str, staged: bool) -> DiffState {
    DiffState {
        source: DiffSource::WorkingTree { staged },
        path: path.to_owned(),
        loaded: None,
        inherited: false,
        view: DiffViewState::default(),
    }
}

fn loaded_file(path: &str) -> FileDiff {
    FileDiff {
        path: path.to_owned(),
        binary: false,
        oversize: false,
        hunks: Vec::new(),
        source_lines: Vec::new(),
        image: None,
        editable: false,
    }
}

#[test]
fn open_inherits_loaded_content_within_the_same_source_kind() {
    let mut slot = Some(open_diff("a.rs", false));
    slot.as_mut().unwrap().adopt(loaded_file("a.rs"));

    DiffState::open(
        &mut slot,
        DiffSource::WorkingTree { staged: true },
        "b.rs".into(),
    );

    let open = slot.unwrap();
    assert_eq!(open.path, "b.rs");
    assert!(open.inherited, "previous content stays frozen on screen");
    assert!(open.loaded.is_some());
}

#[test]
fn open_across_source_kinds_starts_fresh() {
    let mut slot = Some(open_diff("a.rs", false));
    slot.as_mut().unwrap().adopt(loaded_file("a.rs"));

    DiffState::open(
        &mut slot,
        DiffSource::Commit(git2::Oid::ZERO_SHA1),
        "a.rs".into(),
    );

    let open = slot.unwrap();
    assert!(
        !open.inherited && open.loaded.is_none(),
        "a commit diff must not inherit working-tree content (wrong chrome)"
    );
}

#[test]
fn adopt_resets_the_inherited_flag_and_takes_the_new_content() {
    let mut slot = Some(open_diff("a.rs", false));
    slot.as_mut().unwrap().adopt(loaded_file("a.rs"));
    DiffState::open(
        &mut slot,
        DiffSource::WorkingTree { staged: false },
        "b.rs".into(),
    );

    let open = slot.as_mut().unwrap();
    open.adopt(loaded_file("b.rs"));

    assert!(!open.inherited);
    assert_eq!(open.loaded.as_ref().unwrap().path, "b.rs");
}

#[test]
fn granular_staging_intents_are_dropped_on_a_commit_diff() {
    let open = DiffState {
        source: DiffSource::Commit(git2::Oid::ZERO_SHA1),
        path: "src/main.rs".to_owned(),
        loaded: None,
        inherited: false,
        view: DiffViewState::default(),
    };
    assert_eq!(
        overlay_or_command(GitIntent::StageHunk(0), Some(&open)),
        None
    );
    assert_eq!(
        overlay_or_command(
            GitIntent::StageLines {
                hunk: 0,
                lines: vec![1],
            },
            Some(&open),
        ),
        None
    );
}

#[test]
fn granular_staging_intents_join_the_open_diff_path() {
    let open = open_diff("src/main.rs", false);
    assert_eq!(
        overlay_or_command(GitIntent::StageHunk(2), Some(&open)),
        Some(GitCommand::StageHunk {
            path: "src/main.rs".into(),
            hunk: 2,
        })
    );
    assert_eq!(
        overlay_or_command(GitIntent::UnstageHunk(0), Some(&open)),
        Some(GitCommand::UnstageHunk {
            path: "src/main.rs".into(),
            hunk: 0,
        })
    );
    assert_eq!(
        overlay_or_command(
            GitIntent::StageLines {
                hunk: 1,
                lines: vec![3, 4],
            },
            Some(&open),
        ),
        Some(GitCommand::StageLines {
            path: "src/main.rs".into(),
            hunk: 1,
            lines: vec![3, 4],
        })
    );
    assert_eq!(
        overlay_or_command(
            GitIntent::UnstageLines {
                hunk: 1,
                lines: vec![3, 4],
            },
            Some(&open),
        ),
        Some(GitCommand::UnstageLines {
            path: "src/main.rs".into(),
            hunk: 1,
            lines: vec![3, 4],
        })
    );
}

#[test]
fn discard_hunk_is_never_routed_straight_to_the_worker() {
    // It arms a confirmation modal in the intent loop instead; the command
    // path must not produce a worker command for it.
    let open = open_diff("src/main.rs", false);
    assert_eq!(
        overlay_or_command(GitIntent::DiscardHunk(0), Some(&open)),
        None
    );
    assert_eq!(overlay_or_command(GitIntent::DiscardHunk(0), None), None);
}

#[test]
fn granular_staging_intents_are_dropped_while_the_diff_is_inherited() {
    // The overlay still shows `a.rs` frozen while `b.rs` loads: joining a hunk
    // index to `b.rs` would stage a hunk of the file on screen into another file.
    let mut slot = Some(open_diff("a.rs", false));
    slot.as_mut().unwrap().adopt(loaded_file("a.rs"));
    DiffState::open(
        &mut slot,
        DiffSource::WorkingTree { staged: false },
        "b.rs".into(),
    );
    let open = slot.as_ref().unwrap();
    assert!(open.inherited);

    assert_eq!(
        overlay_or_command(GitIntent::StageHunk(0), Some(open)),
        None
    );
    assert_eq!(
        overlay_or_command(GitIntent::UnstageHunk(0), Some(open)),
        None
    );
    assert_eq!(
        overlay_or_command(
            GitIntent::StageLines {
                hunk: 0,
                lines: vec![1],
            },
            Some(open),
        ),
        None
    );
    assert_eq!(
        overlay_or_command(
            GitIntent::UnstageLines {
                hunk: 0,
                lines: vec![1],
            },
            Some(open),
        ),
        None
    );

    // File-level intents keep flowing: they carry their own path.
    assert_eq!(
        overlay_or_command(GitIntent::Stage("c.rs".into()), Some(open)),
        Some(GitCommand::Stage("c.rs".into()))
    );

    // The requested diff arrives ⇒ the granular path reopens on `b.rs`.
    slot.as_mut().unwrap().adopt(loaded_file("b.rs"));
    assert_eq!(
        overlay_or_command(GitIntent::StageHunk(0), slot.as_ref()),
        Some(GitCommand::StageHunk {
            path: "b.rs".into(),
            hunk: 0,
        })
    );
}

#[test]
fn granular_staging_intents_are_dropped_without_an_open_diff() {
    assert_eq!(overlay_or_command(GitIntent::StageHunk(0), None), None);
    assert_eq!(overlay_or_command(GitIntent::UnstageHunk(0), None), None);
    assert_eq!(
        overlay_or_command(
            GitIntent::StageLines {
                hunk: 0,
                lines: vec![1],
            },
            None,
        ),
        None
    );
    assert_eq!(
        overlay_or_command(
            GitIntent::UnstageLines {
                hunk: 0,
                lines: vec![1],
            },
            None,
        ),
        None
    );
}

#[test]
fn from_prefs_restores_repos_active_theme_and_sidebar_state() {
    let prefs = Prefs {
        projects: vec![
            Project {
                root: PathBuf::from("/tmp/helm-from-prefs-a"),
                worktrees: Vec::new(),
                collapsed: false,
                hidden: false,
                agents_open: Vec::new(),
            },
            Project {
                root: PathBuf::from("/tmp/helm-from-prefs-b"),
                worktrees: Vec::new(),
                collapsed: false,
                hidden: false,
                agents_open: Vec::new(),
            },
        ],
        active: Some(PathBuf::from("/tmp/helm-from-prefs-b")),
        theme: ThemeMode::Dark,
        light_theme: "github".to_owned(),
        dark_theme: "tokyo".to_owned(),
        left_sidebar_width: 240.0,
        right_sidebar_width: 360.0,
        browser_sidebar_width: 520.0,
        files_sidebar_width: 300.0,
        show_workspace: false,
        show_git: true,
        browser_worktrees: std::collections::BTreeSet::from([PathBuf::from(
            "/tmp/helm-from-prefs-b",
        )]),
        browser_pips: std::collections::BTreeMap::new(),
        pull_default: PullDefault::Rebase,
        editor: Editor::default(),
        notify_on_agent_completion: true,
        open_claude_in_chat: false,
        hooked_claude_configs: Vec::new(),
        phone_access_at_launch: false,
        git_file_view: crate::ui::file_list::FileViewMode::default(),
        diff_layout: crate::ui::diff_view::DiffLayout::default(),
        run_panel_height: 200.0,
        run_panel_collapsed: false,
        git_unstaged_share: None,
        workspace_opener: WorkspaceOpener::default(),
        last_seen_version: String::new(),
        commit_message: CommitMessageSettings {
            agent: "Codex".to_owned(),
            prompt: "Use conventional commits.\n{changes}".to_owned(),
        },
        review: ReviewSettings::default(),
        minor_changes: MinorChangesSettings::default(),
        agents: Vec::new(),
        workflows: Vec::new(),
        bitbucket_email: String::new(),
        pr_detail_width: 460.0,
        pr_rail_collapsed: false,
        pr_inbox_hidden: Default::default(),
        keybindings: std::collections::BTreeMap::new(),
        command_usage: Default::default(),
        hosts: Vec::new(),
        files_sidebars: std::collections::BTreeMap::new(),
        project_settings: Vec::new(),
    };

    let app = HelmApp::from_prefs(prefs);

    let names: Vec<&str> = app.workspace.repos().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["helm-from-prefs-a", "helm-from-prefs-b"],
        "the persisted repo order is restored"
    );
    assert_eq!(
        app.workspace.active(),
        Some(1),
        "the persisted active repo is restored"
    );
    assert_eq!(app.theme_mode, ThemeMode::Dark);
    assert_eq!(app.light_theme, "github");
    assert_eq!(app.dark_theme, "tokyo");
    assert_eq!(app.left_sidebar_width, 240.0);
    assert_eq!(app.right_sidebar_width, 360.0);
    assert!(
        !app.sidebars.workspace,
        "persisted closed state is restored"
    );
    assert!(app.sidebars.git, "persisted open state is restored");
    assert!(app.shows_browser(), "the active worktree's browser shows");
    assert_eq!(app.browser_sidebar_width, 520.0);
    assert_eq!(app.files_sidebar_width, 300.0);
    assert_eq!(app.pull_default, PullDefault::Rebase);
    assert_eq!(app.commit_message.agent, "Codex");
    assert_eq!(
        app.commit_message.prompt,
        "Use conventional commits.\n{changes}"
    );
}

#[test]
fn from_prefs_ignores_unknown_active_path_and_keeps_the_first_repo() {
    let prefs = Prefs {
        projects: vec![Project {
            root: PathBuf::from("/tmp/helm-from-prefs-only"),
            worktrees: Vec::new(),
            collapsed: false,
            hidden: false,
            agents_open: Vec::new(),
        }],
        active: Some(PathBuf::from("/tmp/helm-not-in-the-list")),
        ..Prefs::default()
    };

    let app = HelmApp::from_prefs(prefs);

    assert_eq!(app.workspace.len(), 1);
    assert_eq!(
        app.workspace.active(),
        Some(0),
        "an unknown persisted active path falls back to the first added repo"
    );
}

#[test]
fn default_app_carries_default_sidebar_widths() {
    let app = HelmApp::default();
    let defaults = Prefs::default();
    assert_eq!(app.left_sidebar_width, defaults.left_sidebar_width);
    assert_eq!(app.right_sidebar_width, defaults.right_sidebar_width);
}

#[test]
fn open_diff_intent_is_not_a_worker_command() {
    // Opening is handled by the app (overlay state), not sent as is.
    assert_eq!(
        git_command(GitIntent::OpenDiff {
            path: "a.txt".into(),
            staged: false,
        }),
        None
    );
}

#[cfg(target_os = "macos")]
#[test]
fn bundle_launch_is_distinguished_from_a_dev_binary() {
    assert!(exe_in_app_bundle(Path::new(
        "/Applications/Helm.app/Contents/MacOS/helm"
    )));
    assert!(!exe_in_app_bundle(Path::new(
        "/Users/me/dev/helm/target/debug/helm"
    )));
}

#[test]
fn send_to_agent_opens_a_new_tab_with_a_prebuilt_agent_pane() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new();
    ws.add(Repo::new(tmp.path().to_path_buf()));
    let mut app = HelmApp::with_workspace(ws);
    // The agent runs as a job of an interactive login shell (so the terminal
    // survives the agent exiting): the pane is the shell, and the configured
    // command is fed into it rather than exec'd as the pane's root process.
    app.agents = vec![Agent {
        prompt_command: "/bin/echo \"$HELM_PROMPT\"".to_owned(),
        ..Agent::new("Echo", "/bin/echo")
    }];
    app.review_agent = ReviewSettings {
        agent: "Echo".to_owned(),
        ..ReviewSettings::default()
    };
    app.central_mode = CentralMode::Graph;

    let key = RepoKey::of(tmp.path());
    let mut store = crate::review::FileComments::new();
    crate::review::add_comment(
        &mut store,
        "src/a.rs",
        crate::review::LineComment {
            old_lineno: None,
            new_lineno: Some(2),
            code: "    work();".into(),
            note: "rename".into(),
        },
    );
    app.review.insert(key.clone(), store);

    let tabs_before = app.workspace.tab_count().unwrap();
    let ctx = egui::Context::default();
    app.send_review_to_agent(&ctx);

    assert!(
        !app.review.contains_key(&key),
        "the repo's comments are cleared once handed off to the agent"
    );
    assert_eq!(app.workspace.tab_count().unwrap(), tabs_before + 1);
    let active_tab = app.workspace.active_tab().unwrap();
    assert_eq!(
        active_tab, tabs_before,
        "the agent tab is appended and active"
    );
    let tab_id = app.workspace.tab_id(0, active_tab).unwrap();
    let pane = app
        .caches
        .panes
        .get(&(key, tab_id))
        .and_then(|p| p.get(&PaneId(0)));
    assert!(
        matches!(pane, Some(TerminalState::Live(_))),
        "the new tab must carry a live agent pane (the login shell running the CLI)"
    );
    assert_eq!(app.central_mode, CentralMode::Terminal);
    assert!(app.diff.is_none());
    assert_eq!(
        app.workspace.tab_titles().unwrap()[active_tab],
        "Echo",
        "the agent tab is named after the configured agent"
    );
}

// --- PR review cache (M-PR3 T1) ---------------------------------------------

fn github_pr(repo: &str, number: u64) -> crate::pull_requests::model::PullRequest {
    use crate::pull_requests::model::{Checks, ForgeKind, PrRole, PrState, Review};
    crate::pull_requests::model::PullRequest {
        forge_kind: ForgeKind::GitHub,
        repo_label: repo.to_owned(),
        number,
        title: "Test PR".to_owned(),
        role: PrRole::Mine,
        state: PrState::Open,
        author: "octocat".to_owned(),
        source_branch: "feature".to_owned(),
        dest_branch: "main".to_owned(),
        source_commit: String::new(),
        dest_commit: String::new(),
        url: format!("https://example.test/{repo}/pull/{number}"),
        updated_at: "today".to_owned(),
        checks: Checks::Passing,
        review: Review::Pending,
        my_review: Review::None,
        reviewers: Vec::new(),
        labels: Vec::new(),
        diffstat: None,
        comment_count: None,
    }
}

fn seed_review(
    key: &crate::pull_requests::runner::PrReviewKey,
    pr: &crate::pull_requests::model::PullRequest,
    root: &std::path::Path,
) -> PrReview {
    PrReview {
        key: key.clone(),
        pr: pr.clone(),
        root: root.to_path_buf(),
        fetched_at: 0.0,
        detail: None,
        detail_error: None,
        comments_loading: false,
        files: Vec::new(),
        base: None,
        head: None,
        all_base: None,
        all_head: None,
        selected_commit: None,
        files_loading: false,
        files_error: None,
        selected_file: None,
        minor_changes: MinorChanges::default(),
        diffs: std::collections::HashMap::new(),
        diff_requests: std::collections::HashSet::new(),
        diff_errors: std::collections::HashMap::new(),
        scroll_to_file: None,
        file_views: std::collections::HashMap::new(),
        diff_view: crate::ui::diff_view::DiffViewState::default(),
        existing: crate::review::ForgeThreads::new(),
        draft: crate::review::FileComments::new(),
        agent_notes: crate::review::FileComments::new(),
        verdict: crate::pull_requests::model::ReviewVerdict::default(),
        summary: String::new(),
        posting: false,
        post_error: None,
    }
}

#[test]
fn review_open_builds_when_absent_adopts_when_fresh_refetches_when_stale() {
    assert_eq!(review_open(false, 0.0, 60.0), ReviewOpen::Build);
    assert_eq!(review_open(true, 0.0, 60.0), ReviewOpen::Adopt);
    assert_eq!(review_open(true, 59.9, 60.0), ReviewOpen::Adopt);
    assert_eq!(review_open(true, 60.0, 60.0), ReviewOpen::AdoptAndRefetch);
    assert_eq!(review_open(true, 120.0, 60.0), ReviewOpen::AdoptAndRefetch);
}

#[test]
fn should_refresh_pr_throttles_focus_regain_but_not_cold_or_repo_change() {
    // Cold or a workspace change always refreshes, regardless of age/focus.
    assert!(should_refresh_pr(true, false, false, 0.0, 30.0));
    assert!(should_refresh_pr(false, true, false, 0.0, 30.0));
    // A focus regain refreshes only once the cache is at least `min_age` old.
    assert!(!should_refresh_pr(false, false, true, 29.9, 30.0));
    assert!(should_refresh_pr(false, false, true, 30.0, 30.0));
    // No trigger at all: never refresh, however old the cache.
    assert!(!should_refresh_pr(false, false, false, 120.0, 30.0));
}

#[test]
fn group_probe_due_spaces_the_tick_but_not_focus_regain_or_membership_change() {
    let fresh = GROUP_PROBE_INTERVAL.as_secs_f64() - 0.1;
    assert!(!group_probe_due(false, false, fresh));
    assert!(group_probe_due(
        false,
        false,
        GROUP_PROBE_INTERVAL.as_secs_f64()
    ));
    assert!(group_probe_due(true, false, 0.0));
    assert!(group_probe_due(false, true, 0.0));
}

#[test]
fn reopening_a_fresh_cached_pr_review_adopts_without_refetching() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("web");
    std::fs::create_dir_all(&root).unwrap();
    let repo = git2::Repository::init(&root).unwrap();
    repo.remote("origin", "git@github.com:acme/web.git")
        .unwrap();

    let mut ws = Workspace::new();
    ws.add(Repo::new(root.clone()));
    let mut app = HelmApp::with_workspace(ws);

    let pr = github_pr("acme/web", 7);
    app.pr_cache.pull_requests = vec![pr.clone()];
    let key = crate::pull_requests::runner::PrReviewKey {
        forge_kind: pr.forge_kind,
        repo_label: pr.repo_label.clone(),
        number: pr.number,
    };

    // A fully-loaded, fresh (fetched_at == ctx time 0.0) cached surface with a draft.
    let mut review = seed_review(&key, &pr, &root);
    crate::review::add_comment(
        &mut review.draft,
        "src/a.rs",
        crate::review::LineComment {
            old_lineno: None,
            new_lineno: Some(3),
            code: "let x = 1;".to_owned(),
            note: "keep".to_owned(),
        },
    );
    app.pr_reviews.insert(key.clone(), review);
    app.pr_active = Some(key.clone());
    app.pr_review_lru.touch(key.clone());

    let ctx = egui::Context::default();
    app.open_pr_review(0, &ctx);

    assert!(
        app.pr_review_runner.is_none() && app.pr_detail_runner.is_none(),
        "a fresh cached surface is adopted without re-running the fetch runners"
    );
    let active = app.active_review().expect("surface still active");
    assert!(
        !active.files_loading,
        "no loading spinner on a cached reopen"
    );
    assert_eq!(
        crate::review::count(&active.draft),
        1,
        "the draft survives the reopen"
    );
}

/// Two-commit repo whose `base..head` changes both `a.txt` and `b.txt`, with a GitHub
/// `origin` — the fixture for the per-PR diff cache (T2). Returns the `(base, head)` oids.
fn repo_with_two_file_diff(root: &std::path::Path) -> (git2::Oid, git2::Oid) {
    std::fs::create_dir_all(root).unwrap();
    let repo = git2::Repository::init(root).unwrap();
    repo.remote("origin", "git@github.com:acme/web.git")
        .unwrap();
    let sig = git2::Signature::now("Test", "test@example.com").unwrap();

    let commit = |tag: &str, parents: &[git2::Oid]| -> git2::Oid {
        std::fs::write(root.join("a.txt"), format!("a{tag}\n")).unwrap();
        std::fs::write(root.join("b.txt"), format!("b{tag}\n")).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("a.txt")).unwrap();
        index.add_path(Path::new("b.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let parent_commits: Vec<git2::Commit> = parents
            .iter()
            .map(|oid| repo.find_commit(*oid).unwrap())
            .collect();
        let parent_refs: Vec<&git2::Commit> = parent_commits.iter().collect();
        repo.commit(Some("HEAD"), &sig, &sig, "c", &tree, &parent_refs)
            .unwrap()
    };

    let base = commit("1", &[]);
    let head = commit("2", &[base]);
    (base, head)
}

/// Builds an app whose active review for `acme/web#7` has `base..head` loaded with the
/// two changed files; seeds `diffs` with the files at `cached_indices`. Returns the app
/// and the two changed files (in `pr_changed_files` order).
fn app_with_diff_cache(
    root: &std::path::Path,
    base: git2::Oid,
    head: git2::Oid,
    cached_indices: &[usize],
) -> (HelmApp, Vec<crate::git::commit_detail::CommitFile>) {
    let repo = git2::Repository::open(root).unwrap();
    let files = crate::git::diff::pr_changed_files(&repo, base, head).unwrap();
    assert_eq!(files.len(), 2, "fixture changes exactly two files");

    let mut ws = Workspace::new();
    ws.add(Repo::new(root.to_path_buf()));
    let mut app = HelmApp::with_workspace(ws);

    let pr = github_pr("acme/web", 7);
    app.pr_cache.pull_requests = vec![pr.clone()];
    let key = crate::pull_requests::runner::PrReviewKey {
        forge_kind: pr.forge_kind,
        repo_label: pr.repo_label.clone(),
        number: pr.number,
    };
    let mut review = seed_review(&key, &pr, root);
    review.base = Some(base);
    review.head = Some(head);
    review.files = files.clone();
    review.selected_file = Some(0);
    for &i in cached_indices {
        let diff = crate::git::diff::pr_file_diff(&repo, base, head, &files[i].path).unwrap();
        review
            .diffs
            .insert((base, head, files[i].path.clone()), diff);
    }
    app.pr_reviews.insert(key.clone(), review);
    app.pr_active = Some(key.clone());
    app.pr_review_lru.touch(key);
    (app, files)
}

#[test]
fn navigating_a_fully_cached_column_never_refetches() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("web");
    let (base, head) = repo_with_two_file_diff(&root);
    // Both files already cached.
    let (mut app, _files) = app_with_diff_cache(&root, base, head, &[0, 1]);

    let ctx = egui::Context::default();
    app.select_pr_file(0, &ctx);
    app.select_pr_file(1, &ctx);
    app.select_pr_file(0, &ctx);

    assert!(
        app.pr_review_runner.is_none(),
        "jumping between cached bands never fires a fetch"
    );
}

/// The column diffs **every** changed file, so the missing ones are fetched
/// whatever the selection — once each (pull-requests.md §11).
#[test]
fn the_files_column_fetches_every_missing_diff_once() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("web");
    let (base, head) = repo_with_two_file_diff(&root);
    // Only the first file is cached.
    let (mut app, files) = app_with_diff_cache(&root, base, head, &[0]);

    let ctx = egui::Context::default();
    app.select_pr_file(0, &ctx);
    let requested = app.active_review().unwrap().diff_requests.clone();
    assert_eq!(
        requested,
        std::collections::HashSet::from([(base, head, files[1].path.clone())]),
        "only the uncached file is fetched"
    );
    assert!(app.pr_review_runner.is_some(), "the fetch was fired");

    app.select_pr_file(1, &ctx);
    assert_eq!(
        app.active_review().unwrap().diff_requests,
        requested,
        "a second pass asks for nothing new"
    );
}

/// An app whose open review has loaded `base..head` and awaits its minor changes.
fn app_sorting_minor_changes(
    root: &std::path::Path,
) -> (
    HelmApp,
    crate::pull_requests::runner::PrReviewKey,
    (git2::Oid, git2::Oid),
) {
    let (base, head) = repo_with_two_file_diff(root);
    let (mut app, _) = app_with_diff_cache(root, base, head, &[0, 1]);
    let review = app.active_review_mut().unwrap();
    review.adopt_anchors(base, head);
    review.minor_changes = MinorChanges::Sorting;
    let key = review.key.clone();
    (app, key, (base, head))
}

fn minor_b_and_first_hunk_of_a() -> JudgedMinor {
    JudgedMinor {
        files: HashSet::from(["b.txt".to_owned()]),
        hunks: HashMap::from([("a.txt".to_owned(), std::collections::BTreeSet::from([0]))]),
        shortfall: None,
    }
}

#[test]
fn minor_hunks_are_shown_as_such_only_over_the_whole_pull_request() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut app, key, range) = app_sorting_minor_changes(&tmp.path().join("web"));
    app.adopt_minor_changes(&key, range, Ok(minor_b_and_first_hunk_of_a()), 0.0);
    let review = app.active_review_mut().unwrap();
    let count_minor = |review: &mut PrReview| {
        let layout = crate::ui::diff_view::DiffLayout::Unified;
        let view = pr_review_view(review, "claude", None, layout);
        view.minor_hunks.iter().flatten().count()
    };
    assert_eq!(count_minor(review), 1);

    // One commit of the pull request: its first hunk is another one.
    review.base = Some(range.1);
    assert_eq!(count_minor(review), 0);
}

#[test]
fn found_minor_changes_are_hidden_until_the_next_click() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut app, key, range) = app_sorting_minor_changes(&tmp.path().join("web"));

    app.adopt_minor_changes(&key, range, Ok(minor_b_and_first_hunk_of_a()), 0.0);
    assert!(app.active_review().unwrap().minor_changes.is_hiding());

    app.toggle_minor_changes(&egui::Context::default());
    assert!(!app.active_review().unwrap().minor_changes.is_hiding());
    assert!(
        app.pr_review_runner.is_none(),
        "the agent is not asked twice"
    );
}

#[test]
fn new_commits_void_the_minor_changes_found_before_them() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut app, key, (base, head)) = app_sorting_minor_changes(&tmp.path().join("web"));
    let minor = || Ok(minor_b_and_first_hunk_of_a());
    app.adopt_minor_changes(&key, (base, head), minor(), 0.0);

    let review = app.active_review_mut().unwrap();
    review.adopt_anchors(base, head);
    assert!(
        review.minor_changes.is_hiding(),
        "same commits, same answer"
    );
    review.adopt_anchors(head, base);
    assert_eq!(review.minor_changes, MinorChanges::Unsorted);

    review.minor_changes = MinorChanges::Sorting;
    app.adopt_minor_changes(&key, (base, head), minor(), 0.0);
    assert_eq!(
        app.active_review().unwrap().minor_changes,
        MinorChanges::Sorting,
        "an answer about the former commits is dropped"
    );
}

#[test]
fn a_failed_search_for_minor_changes_hides_nothing_and_can_be_retried() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut app, key, range) = app_sorting_minor_changes(&tmp.path().join("web"));

    app.adopt_minor_changes(&key, range, Err("quota exceeded".to_owned()), 0.0);

    assert_eq!(
        app.active_review().unwrap().minor_changes,
        MinorChanges::Unsorted
    );
    assert!(!app.toasts.is_empty());
}

fn init_repo_with_identity(dir: &Path) -> git2::Repository {
    std::fs::create_dir_all(dir).unwrap();
    let repo = git2::Repository::init(dir).unwrap();
    let mut cfg = repo.config().unwrap();
    cfg.set_str("user.name", "Test").unwrap();
    cfg.set_str("user.email", "test@example.com").unwrap();
    repo
}

fn commit_file(repo: &git2::Repository, name: &str, body: &str) {
    let dir = repo.workdir().unwrap();
    std::fs::write(dir.join(name), body).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new(name)).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = repo.signature().unwrap();
    let parents: Vec<git2::Commit> = repo
        .head()
        .ok()
        .and_then(|h| h.peel_to_commit().ok())
        .into_iter()
        .collect();
    let parent_refs: Vec<&git2::Commit> = parents.iter().collect();
    repo.commit(Some("HEAD"), &sig, &sig, "c", &tree, &parent_refs)
        .unwrap();
}

/// What one off-thread pass reads for the whole workspace, in workspace order.
fn probed(ws: &Workspace) -> Vec<RepoRefresh> {
    workspace_probes(ws).iter().map(probe_repo).collect()
}

fn probed_branches(ws: &Workspace) -> Vec<Option<String>> {
    probed(ws).into_iter().map(|r| r.branch).collect()
}

#[test]
fn probed_branches_reflect_each_repo_head_and_skip_unversioned_projects() {
    let tmp = tempfile::tempdir().unwrap();
    let repo_dir = tmp.path().join("repo");
    let repo = init_repo_with_identity(&repo_dir);
    commit_file(&repo, "a.txt", "x\n");
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("feat/sidebar", &head, false).unwrap();
    repo.set_head("refs/heads/feat/sidebar").unwrap();
    let plain_dir = tmp.path().join("notes");
    std::fs::create_dir_all(&plain_dir).unwrap();

    let mut ws = Workspace::new();
    add_picked_folders(&mut ws, vec![repo_dir, plain_dir]);

    assert_eq!(
        probed_branches(&ws),
        vec![Some("feat/sidebar".to_owned()), None]
    );
}

#[test]
fn probed_branches_of_a_worktree_group_follow_each_working_tree() {
    let tmp = tempfile::tempdir().unwrap();
    let root_dir = tmp.path().join("main");
    let repo = init_repo_with_identity(&root_dir);
    commit_file(&repo, "a.txt", "x\n");
    let wt_path = tmp.path().join("feature-x");
    repo.worktree("feature-x", &wt_path, None).unwrap();

    let mut ws = Workspace::new();
    add_picked_folders(&mut ws, vec![root_dir]);

    let head = repo.head().unwrap().shorthand().unwrap().to_owned();
    assert_eq!(
        probed_branches(&ws),
        vec![Some(head), Some("feature-x".to_owned())]
    );
}

#[test]
fn a_bare_root_and_a_gone_path_have_no_probed_branch() {
    let tmp = tempfile::tempdir().unwrap();
    let bare_dir = tmp.path().join("proj.git");
    let repo = git2::Repository::init_bare(&bare_dir).unwrap();
    let sig = git2::Signature::now("Test", "test@example.com").unwrap();
    let tree_id = repo.treebuilder(None).unwrap().write().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .unwrap();
    let wt_path = tmp.path().join("checkout");
    repo.worktree("checkout", &wt_path, None).unwrap();

    let mut ws = Workspace::new();
    add_picked_folders(&mut ws, vec![wt_path]);
    ws.add(Repo::new(PathBuf::from("/no/such/repo")));

    assert_eq!(
        probed_branches(&ws),
        vec![None, Some("checkout".to_owned()), None],
        "bare root and unreadable path stay single-line"
    );
}

#[test]
fn a_probe_reports_line_stats_only_for_the_dirty_repos() {
    let tmp = tempfile::tempdir().unwrap();
    let dirty_dir = tmp.path().join("dirty");
    let clean_dir = tmp.path().join("clean");
    let dirty = init_repo_with_identity(&dirty_dir);
    commit_file(&dirty, "a.txt", "one\ntwo\n");
    let clean = init_repo_with_identity(&clean_dir);
    commit_file(&clean, "a.txt", "one\n");
    std::fs::write(dirty_dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();

    let mut ws = Workspace::new();
    add_picked_folders(&mut ws, vec![dirty_dir, clean_dir]);

    let stats: Vec<Option<(usize, usize)>> = probed(&ws).into_iter().map(|r| r.dirty).collect();
    assert_eq!(
        stats,
        vec![Some((1, 0)), None],
        "the clean repo pays only the `is_dirty` probe and shows no `+N −M`"
    );
}

#[test]
fn the_headless_seam_seeds_the_sidebar_caches_from_the_probe_pass() {
    let tmp = tempfile::tempdir().unwrap();
    let repo_dir = tmp.path().join("repo");
    let repo = init_repo_with_identity(&repo_dir);
    commit_file(&repo, "a.txt", "one\n");
    std::fs::write(repo_dir.join("a.txt"), "one\ntwo\n").unwrap();
    let mut ws = Workspace::new();
    add_picked_folders(&mut ws, vec![repo_dir.clone()]);

    let app = HelmApp::with_workspace(ws);

    let key = RepoKey::of(&repo_dir);
    assert_eq!(
        app.caches.branch_labels.get(&key),
        Some(&repo.head().unwrap().shorthand().unwrap().to_owned()),
        "the headless seam has its labels on frame 1, with no context to spawn on"
    );
    assert_eq!(app.caches.dirty.get(&key).copied(), Some((1, 0)));
}

fn recv_group_refresh(runner: &mut GroupRefreshRunner) -> Vec<RepoRefresh> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if let Some(reply) = runner.try_recv() {
            return reply;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the group refresh never landed"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn a_group_refresh_requested_mid_pass_is_re_issued_once_that_pass_lands() {
    let tmp = tempfile::tempdir().unwrap();
    let first_dir = tmp.path().join("first");
    let second_dir = tmp.path().join("second");
    commit_file(&init_repo_with_identity(&first_dir), "a.txt", "x\n");
    commit_file(&init_repo_with_identity(&second_dir), "a.txt", "x\n");
    let mut ws = Workspace::new();
    add_picked_folders(&mut ws, vec![first_dir.clone()]);
    let before_import = workspace_probes(&ws);
    add_picked_folders(&mut ws, vec![second_dir.clone()]);
    let after_import = workspace_probes(&ws);

    let mut runner = GroupRefreshRunner::new(|| {});
    runner.request(before_import);
    // The import lands while the previous pass is in flight: dropping its request
    // would leave the new repo unlabelled until the next sync trigger.
    runner.request(after_import);

    assert_eq!(recv_group_refresh(&mut runner).len(), 1);
    let second = recv_group_refresh(&mut runner);
    assert_eq!(
        second.iter().map(|r| r.key.clone()).collect::<Vec<_>>(),
        vec![RepoKey::of(&first_dir), RepoKey::of(&second_dir)],
        "the queued request runs after the in-flight pass"
    );
    assert!(
        runner.try_recv().is_none(),
        "the requests coalesce into a single re-run"
    );
}

/// The lease the confirmation carries is the remote tip the session is showing,
/// captured when the modal is armed. Read at push time instead, it would be the
/// ref the background fetch had just refreshed — a lease that can never refuse.
#[test]
fn the_force_push_confirmation_pins_the_lease_to_the_displayed_tip() {
    let dir = tempfile::tempdir().unwrap();
    init_repo_with_commit(dir.path());
    let mut ws = Workspace::new();
    ws.add(Repo::new(dir.path().to_path_buf()));
    let mut app = HelmApp::with_workspace(ws);
    let ctx = egui::Context::default();
    app.sync_git_session(&ctx);

    let displayed = git2::Oid::from_str(&"1".repeat(40)).unwrap();
    {
        let git = app.git.as_mut().expect("a session for the active repo");
        git.branch = Branch::Named("main".to_owned());
        git.upstream_remote = Some("origin".to_owned());
        git.upstream_oid = Some(displayed);
    }

    match crate::app::render::armed_force_push(app.git.as_ref()) {
        Some(Modal::ForcePush {
            branch,
            remote,
            lease,
        }) => {
            assert_eq!(branch, "main");
            assert_eq!(remote, "origin");
            assert_eq!(lease, displayed, "the lease is not the tip that was shown");
        }
        _ => panic!("expected an armed force push confirmation"),
    }
}

#[test]
fn without_an_upstream_tip_there_is_no_force_push_to_arm() {
    let dir = tempfile::tempdir().unwrap();
    init_repo_with_commit(dir.path());
    let mut ws = Workspace::new();
    ws.add(Repo::new(dir.path().to_path_buf()));
    let mut app = HelmApp::with_workspace(ws);
    let ctx = egui::Context::default();
    app.sync_git_session(&ctx);
    {
        let git = app.git.as_mut().expect("a session for the active repo");
        git.branch = Branch::Named("main".to_owned());
        git.upstream_remote = Some("origin".to_owned());
        git.upstream_oid = None;
    }

    assert!(crate::app::render::armed_force_push(app.git.as_ref()).is_none());
}

#[test]
fn a_cli_target_leaves_preferences_and_lands_on_the_terminal() {
    let tmp = tempfile::tempdir().unwrap();
    let other = tmp.path().join("other");
    let target = tmp.path().join("target");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::create_dir_all(&target).unwrap();
    init_repo_with_commit(&other);
    init_repo_with_commit(&target);
    let mut ws = Workspace::new();
    ws.add(Repo::new(other.clone()));
    let mut app = HelmApp::with_workspace(ws);
    app.page = Page::Preferences;
    app.central_mode = CentralMode::Agents;
    let ctx = egui::Context::default();

    app.open_projects(Opening::Target(target.clone()), &ctx);
    assert_eq!(app.workspace.len(), 1, "a new repository waits for trust");
    let Some(Modal::TrustProjects(asked)) = app.modal.take() else {
        panic!("the user is asked about the repository");
    };
    assert_eq!(
        asked.repositories,
        [std::fs::canonicalize(&target).unwrap()]
    );
    app.open_trusted_projects(asked.opening, &ctx);

    assert_eq!(app.page, Page::Main, "the Preferences page is left");
    assert_eq!(app.central_mode, CentralMode::Terminal);
    assert_eq!(
        app.workspace.active_repo().map(|r| r.path.clone()),
        Some(std::fs::canonicalize(&target).unwrap()),
        "the target is the active row, the previously open repo is not"
    );
    assert_eq!(app.workspace.len(), 2, "the unknown project was imported");
    assert!(
        !app.caches.keys.is_empty(),
        "the per-repo caches follow the new membership"
    );
}

#[test]
fn only_a_repository_new_to_the_workspace_is_asked_about() {
    let tmp = tempfile::tempdir().unwrap();
    let (known, new, plain) = (
        tmp.path().join("known"),
        tmp.path().join("new"),
        tmp.path().join("plain"),
    );
    for dir in [&known, &new, &plain] {
        std::fs::create_dir_all(dir.join("sub")).unwrap();
    }
    init_repo_with_commit(&known);
    init_repo_with_commit(&new);
    let mut ws = Workspace::new();
    ws.add(Repo::new(known.clone()));

    let asked = unknown_repositories(
        &ws,
        &[known.join("sub"), new.join("sub"), new.clone(), plain],
    );

    assert_eq!(asked, [std::fs::canonicalize(&new).unwrap()]);
}

#[test]
fn a_refused_cli_target_changes_nothing_but_the_toasts() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    init_repo_with_commit(&repo);
    let mut ws = Workspace::new();
    ws.add(Repo::new(repo.clone()));
    let mut app = HelmApp::with_workspace(ws);
    app.page = Page::Preferences;
    let ctx = egui::Context::default();

    app.open_projects(Opening::Target(tmp.path().join("gone")), &ctx);

    assert_eq!(app.page, Page::Preferences, "a refusal moves nothing");
    assert_eq!(app.workspace.len(), 1);
    assert_eq!(
        app.workspace.active_repo().map(|r| r.path.clone()),
        Some(repo)
    );
}

#[test]
fn ipc_list_reports_every_worktree_with_its_resolved_command() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("api");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(repo.join("Cargo.toml"), "[package]\n").unwrap();
    let mut ws = Workspace::new();
    ws.add(Repo::new(repo.clone()));
    let mut app = HelmApp::with_workspace(ws);
    let ctx = egui::Context::default();

    let crate::ipc::Response::Runs { runs } = app.handle_ipc(crate::ipc::Request::List, &ctx)
    else {
        panic!("list answers with entries");
    };

    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].worktree, repo);
    assert_eq!(runs[0].project, "api");
    assert_eq!(runs[0].state, crate::ipc::RunState::Stopped);
    assert_eq!(
        runs[0].command, "cargo run",
        "the manifest is what resolves the command when none is configured"
    );
    assert_eq!(runs[0].port, None, "a command without $PORT claims no port");
}

#[test]
fn ipc_is_answered_without_the_ui_running() {
    let mut app = HelmApp::with_workspace(Workspace::new());
    let answer = crate::ipc::server::enqueue(crate::ipc::Request::List).unwrap();

    helm_window::App::logic(
        &mut app,
        &egui::Context::default(),
        &helm_window::Frame::headless(),
    );

    assert!(
        answer.recv_timeout(Duration::from_secs(5)).is_ok(),
        "a hidden window only gets `logic`"
    );
}

#[test]
fn ipc_start_then_stop_drives_the_worktrees_run_process() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("api");
    std::fs::create_dir_all(&repo).unwrap();
    let mut ws = Workspace::new();
    ws.add(Repo::new(repo.clone()));
    let mut app = HelmApp::with_workspace(ws);
    app.prefs
        .set_project_settings(repo.clone(), None, String::new(), "sleep 30".to_owned());
    let ctx = egui::Context::default();
    let key = RepoKey::of(&repo);

    let started = app.handle_ipc(crate::ipc::Request::Start { path: repo.clone() }, &ctx);
    let crate::ipc::Response::Runs { runs } = started else {
        panic!("start answers with the entry");
    };
    assert_eq!(runs[0].state, crate::ipc::RunState::Running);
    assert!(app.caches.run_panes.contains_key(&key), "the pane is live");

    let stopped = app.handle_ipc(crate::ipc::Request::Stop { path: repo.clone() }, &ctx);
    let crate::ipc::Response::Runs { runs } = stopped else {
        panic!("stop answers with the entry");
    };
    assert_eq!(runs[0].state, crate::ipc::RunState::Stopped);
    assert!(
        !app.caches.run_panes.contains_key(&key),
        "stop drops the pane, killing its process tree"
    );
}

#[test]
fn ipc_start_leaves_a_running_process_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("api");
    std::fs::create_dir_all(&repo).unwrap();
    let mut ws = Workspace::new();
    ws.add(Repo::new(repo.clone()));
    let mut app = HelmApp::with_workspace(ws);
    app.prefs
        .set_project_settings(repo.clone(), None, String::new(), "sleep 30".to_owned());
    let ctx = egui::Context::default();
    let key = RepoKey::of(&repo);

    app.handle_ipc(crate::ipc::Request::Start { path: repo.clone() }, &ctx);
    let first = match app.caches.run_panes.get(&key) {
        Some(TerminalState::Live(pane)) => pane.shell_pid(),
        _ => panic!("the first start spawned a pane"),
    };

    app.handle_ipc(crate::ipc::Request::Start { path: repo.clone() }, &ctx);
    let second = match app.caches.run_panes.get(&key) {
        Some(TerminalState::Live(pane)) => pane.shell_pid(),
        _ => panic!("the pane is still live"),
    };

    assert_eq!(
        first, second,
        "start on a running server is a no-op — relaunch is the restart"
    );
}

#[test]
fn ipc_refuses_an_unknown_worktree_and_a_missing_command() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("api");
    let outside = tmp.path().join("elsewhere");
    git2::Repository::init(&repo).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let mut ws = Workspace::new();
    ws.add(Repo::new(repo.clone()));
    let mut app = HelmApp::with_workspace(ws);
    let ctx = egui::Context::default();

    let unknown = app.handle_ipc(crate::ipc::Request::Status { path: outside }, &ctx);
    assert!(
        matches!(&unknown, crate::ipc::Response::Error { message } if message.contains("not open in helm")),
        "{unknown:?}"
    );

    // No manifest in the folder and no configured command ⇒ nothing to spawn.
    let no_command = app.handle_ipc(crate::ipc::Request::Start { path: repo }, &ctx);
    assert!(
        matches!(&no_command, crate::ipc::Response::Error { message } if message.contains("no run command")),
        "{no_command:?}"
    );
}

#[test]
fn ipc_logs_tail_what_the_run_process_printed() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("api");
    std::fs::create_dir_all(&repo).unwrap();
    let mut ws = Workspace::new();
    ws.add(Repo::new(repo.clone()));
    let mut app = HelmApp::with_workspace(ws);
    app.prefs.set_project_settings(
        repo.clone(),
        None,
        String::new(),
        "echo helm-logs-marker; sleep 30".to_owned(),
    );
    let ctx = egui::Context::default();
    let logs = crate::ipc::Request::Logs {
        path: repo.clone(),
        lines: 40,
    };

    app.handle_ipc(crate::ipc::Request::Start { path: repo.clone() }, &ctx);
    // The PTY reader fills the grid on its own thread; poll rather than sleep once.
    let mut captured = Vec::new();
    for _ in 0..200 {
        if let crate::ipc::Response::Logs { lines, .. } = app.handle_ipc(logs.clone(), &ctx) {
            if lines.iter().any(|line| line.contains("helm-logs-marker")) {
                captured = lines;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        !captured.is_empty(),
        "the strip's output is readable over the socket"
    );

    app.handle_ipc(crate::ipc::Request::Stop { path: repo }, &ctx);
    let crate::ipc::Response::Logs { entry, lines } = app.handle_ipc(logs, &ctx) else {
        panic!("logs answers even on a stopped strip");
    };
    assert_eq!(entry.state, crate::ipc::RunState::Stopped);
    assert!(
        lines.is_empty(),
        "stop drops the pane, and with it the buffer"
    );
}

#[test]
fn ipc_reports_the_code_a_run_command_died_with() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("api");
    std::fs::create_dir_all(&repo).unwrap();
    let mut ws = Workspace::new();
    ws.add(Repo::new(repo.clone()));
    let mut app = HelmApp::with_workspace(ws);
    app.prefs
        .set_project_settings(repo.clone(), None, String::new(), "exit 3".to_owned());
    let ctx = egui::Context::default();
    let status = crate::ipc::Request::Status { path: repo.clone() };

    app.handle_ipc(crate::ipc::Request::Start { path: repo }, &ctx);
    let mut entry = None;
    for _ in 0..200 {
        if let crate::ipc::Response::Runs { runs } = app.handle_ipc(status.clone(), &ctx) {
            if runs[0].state == crate::ipc::RunState::Exited {
                entry = Some(runs[0].clone());
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let entry = entry.expect("the command returns on its own");
    assert_eq!(
        entry.exit_code,
        Some(3),
        "a dead server says with what code, not just that it is gone"
    );
}

#[test]
fn ipc_adopts_a_worktree_created_outside_helm_before_refusing() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("api");
    std::fs::create_dir_all(&root).unwrap();
    init_repo_with_commit(&root);
    let mut ws = Workspace::new();
    ws.add(Repo::new(root.clone()));
    let mut app = HelmApp::with_workspace(ws);
    let ctx = egui::Context::default();

    // Created behind helm's back: without a sync it is in no workspace, and the
    // periodic one only ticks while the window is focused.
    let worktree = tmp.path().join("api.worktrees/feat-x");
    std::fs::create_dir_all(worktree.parent().unwrap()).unwrap();
    git2::Repository::open(&root)
        .unwrap()
        .worktree("feat-x", &worktree, None)
        .unwrap();

    let answer = app.handle_ipc(
        crate::ipc::Request::Status {
            path: worktree.clone(),
        },
        &ctx,
    );

    let crate::ipc::Response::Runs { runs } = answer else {
        panic!("the worktree is adopted, not refused: {answer:?}");
    };
    assert_eq!(
        runs[0].worktree.canonicalize().unwrap(),
        worktree.canonicalize().unwrap()
    );
}

/// Two worktrees `api` and `web` with a run command, only `api` started.
fn app_with_one_running_server(tmp: &Path) -> (HelmApp, RepoKey) {
    let mut ws = Workspace::new();
    for name in ["api", "web"] {
        let repo = tmp.join(name);
        std::fs::create_dir_all(&repo).unwrap();
        ws.add(Repo::new(repo));
    }
    let mut app = HelmApp::with_workspace(ws);
    for name in ["api", "web"] {
        app.prefs
            .set_project_settings(tmp.join(name), None, String::new(), "sleep 30".to_owned());
    }
    let ctx = egui::Context::default();
    app.handle_ipc(
        crate::ipc::Request::Start {
            path: tmp.join("api"),
        },
        &ctx,
    );
    app.workspace.set_active(1);
    (app, RepoKey::of(&tmp.join("api")))
}

/// The sidebar once `api`'s server, launched with `command`, reads as `label`.
fn assert_server_reads_as(command: &str, label: &str) {
    use egui_kittest::kittest::Queryable;
    let (mut harness, tmp) = run_strip_harness(900.0, command, 200.0);
    let name = tmp
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();

    launch(&mut harness);
    let row = format!("{name}{label}");
    let deadline = Instant::now() + Duration::from_secs(10);
    while harness.query_all_by_label(&row).next().is_none() {
        assert!(Instant::now() < deadline, "no row reads {row:?}");
        std::thread::sleep(Duration::from_millis(20));
        harness.step();
    }
}

#[test]
fn a_worktree_row_marks_its_running_server() {
    assert_server_reads_as("sleep 30", " · server running");
}

#[test]
fn a_worktree_row_marks_a_server_that_crashed() {
    assert_server_reads_as("exit 3", " · server failed");
}

#[test]
fn a_folded_project_carries_its_worktrees_server() {
    use egui_kittest::kittest::Queryable;
    let (mut harness, tmp) = run_strip_harness(900.0, "sleep 30", 200.0);
    let name = tmp
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    launch(&mut harness);
    let marked = format!("{name} · server running");
    assert_eq!(harness.query_all_by_label(&marked).count(), 1, "the row");

    harness.state_mut().workspace.set_collapsed(0, true);
    harness.step();

    assert_eq!(harness.query_all_by_label(&marked).count(), 1, "the header");
}

fn palette_harness(
    app: HelmApp,
    screen: crate::command_palette::Screen,
) -> egui_kittest::Harness<'static, HelmApp> {
    let mut palette = crate::command_palette::CommandPalette::default();
    if screen != crate::command_palette::Screen::Commands {
        palette.enter(screen);
    }
    let mut app = app;
    app.modal = Some(Modal::CommandPalette(palette));
    egui_kittest::Harness::builder()
        .with_size(egui::vec2(900.0, 700.0))
        .build_ui_state(
            |ui, app: &mut HelmApp| {
                let ctx = ui.ctx().clone();
                app.render_modals(ui, theme::Palette::dark(), &ctx);
            },
            app,
        )
}

#[test]
fn the_palette_lists_live_servers_and_stops_one_from_its_cross() {
    use egui_kittest::kittest::Queryable;
    let tmp = tempfile::tempdir().unwrap();
    let (app, api) = app_with_one_running_server(tmp.path());
    let mut harness = palette_harness(app, crate::command_palette::Screen::RunningServers);
    harness.run();

    harness.get_by_label("api");
    assert!(
        harness.query_by_label("web").is_none(),
        "a stopped server is not listed"
    );

    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Stop server")
        .click();
    harness.run();

    assert!(
        !harness.state().caches.run_panes.contains_key(&api),
        "stopping drops the pane, killing its process tree"
    );
    harness.get_by_label("No server is running.");
}

fn run_strip_harness(
    window_h: f32,
    run_command: &str,
    run_panel_height: f32,
) -> (egui_kittest::Harness<'static, HelmApp>, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let mut prefs = Prefs {
        projects: vec![Project {
            root: tmp.path().to_path_buf(),
            worktrees: Vec::new(),
            collapsed: false,
            hidden: false,
            agents_open: Vec::new(),
        }],
        active: Some(tmp.path().to_path_buf()),
        show_git: true,
        run_panel_height,
        ..Prefs::default()
    };
    prefs.set_project_settings(
        tmp.path().to_path_buf(),
        None,
        String::new(),
        run_command.to_owned(),
    );
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(900.0, window_h))
        .build_ui_state(
            |ui, app: &mut HelmApp| {
                let ctx = ui.ctx().clone();
                app.render_page(ui, theme::Palette::dark(), TermPalette::dark(), &ctx, false);
                app.persist_sidebar_widths_if_changed(&ctx);
            },
            HelmApp::from_prefs(prefs),
        );
    for _ in 0..4 {
        harness.step();
    }
    (harness, tmp)
}

fn launch(harness: &mut egui_kittest::Harness<'static, HelmApp>) {
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::R);
    for _ in 0..4 {
        harness.step();
    }
}

#[test]
fn the_run_strip_opens_once_its_command_is_launched() {
    use egui_kittest::kittest::Queryable;
    let (mut harness, _tmp) = run_strip_harness(900.0, "sleep 30", 200.0);
    let folded = harness.get_by_label("Edit run command").rect().top();

    launch(&mut harness);

    let open = harness.get_by_label("Edit run command").rect().top();
    assert!(open < folded - 100.0, "from {folded} to {open}");
}

#[test]
fn a_project_without_a_command_folds_its_run_strip_until_cmd_r() {
    use egui_kittest::kittest::Queryable;
    let (mut harness, _tmp) = run_strip_harness(700.0, "", 280.0);
    let folded = harness.get_by_label("Run").rect().top();
    assert!(folded > 640.0, "only the strip's header shows, at {folded}");
    assert!(!harness.state().prefs.run_panel_collapsed);

    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::R);
    for _ in 0..4 {
        harness.step();
    }

    harness.get_by_label("Save command");
    assert!(harness.get_by_label("Run").rect().top() < folded - 80.0);
}

#[test]
fn a_run_strip_restored_too_tall_leaves_the_commit_button_in_view() {
    use egui_kittest::kittest::Queryable;
    let (mut harness, _tmp) = run_strip_harness(600.0, "sleep 30", 900.0);
    launch(&mut harness);
    let commit = harness.get_by_label("Commit").rect();
    let subject = harness.get_by_label("Commit message").rect();
    let run = harness.get_by_label("Edit run command").rect();
    assert!(
        subject.top() > 0.0 && commit.bottom() + 16.0 <= run.top(),
        "the commit card keeps its place and margin above Run, got {subject} {commit} {run}"
    );
    assert_eq!(
        harness.state().prefs.run_panel_height,
        900.0,
        "a short window leaves the chosen height alone"
    );
}

#[test]
fn dragging_the_run_strip_remembers_its_height() {
    use egui_kittest::kittest::Queryable;
    let (mut harness, _tmp) = run_strip_harness(900.0, "sleep 30", 200.0);
    launch(&mut harness);
    let header = harness.get_by_label("Edit run command").rect();
    let edge = egui::pos2(header.center().x, header.center().y - 26.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    harness.event(egui::Event::PointerMoved(edge));
    harness.event(button(edge, true));
    harness.step();
    for step in 1..=3 {
        let pos = edge - egui::vec2(0.0, 20.0 * step as f32);
        harness.event(egui::Event::PointerMoved(pos));
        harness.step();
    }
    harness.event(button(edge - egui::vec2(0.0, 60.0), false));
    harness.step();

    let height = harness.state().prefs.run_panel_height;
    assert!((height - 260.0).abs() < 4.0, "got {height}");
}

#[test]
fn picking_a_server_selects_its_worktree_with_the_run_strip_open() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut app, api) = app_with_one_running_server(tmp.path());
    app.run_collapsed.insert(api.clone(), true);
    let mut harness = palette_harness(app, crate::command_palette::Screen::RunningServers);
    harness.run();

    harness.key_press(egui::Key::Enter);
    harness.run();

    let app = harness.state();
    assert!(app.modal.is_none());
    assert_eq!(app.workspace.active(), Some(0));
    assert!(app.sidebars.git);
    assert!(!app.is_run_collapsed(&api));
}

#[test]
fn stop_phone_access_is_offered_while_on_and_ends_it() {
    use egui_kittest::kittest::Queryable;
    let mut harness = palette_harness(app_with(&["a"]), crate::command_palette::Screen::Commands);
    harness.run();
    harness.get_by_label("Open on phone");
    assert!(harness.query_by_label("Stop phone access").is_none());

    let registry = crate::remote::registry::Registry::default();
    let (launcher, launches) = crate::remote::launch::Launcher::channel(|| {});
    let server = crate::remote::server::PhoneServer::start_on_address(
        [127, 0, 0, 1].into(),
        crate::remote::server::PhoneServices::unpersisted(registry.clone(), launcher),
    )
    .unwrap();
    let app = harness.state_mut();
    app.adopt_phone_server(server, registry, launches);
    app.modal = Some(Modal::CommandPalette(Default::default()));
    harness.run();
    harness.get_by_label("Stop phone access").click();
    harness.run();

    assert!(!harness.state().is_phone_access_on());
}

/// Phone access on, with the UI end of the launch channel in the test's hands.
fn phone_on(
    app: &mut HelmApp,
) -> (
    crate::remote::registry::Registry,
    crossbeam_channel::Sender<crate::remote::launch::LaunchedPane>,
) {
    let registry = crate::remote::registry::Registry::default();
    let (launcher, _) = crate::remote::launch::Launcher::channel(|| {});
    let server = crate::remote::server::PhoneServer::start_on_address(
        [127, 0, 0, 1].into(),
        crate::remote::server::PhoneServices::unpersisted(registry.clone(), launcher),
    )
    .unwrap();
    let (adopt, launches) = crossbeam_channel::unbounded();
    app.adopt_phone_server(server, registry.clone(), launches);
    (registry, adopt)
}

#[test]
fn the_pairing_modal_offers_a_fresh_code_once_the_shown_one_is_used() {
    use egui_kittest::kittest::Queryable;
    let mut app = app_with(&["a"]);
    phone_on(&mut app);
    app.modal = Some(Modal::PhoneAccess);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(900.0, 700.0))
        .build_ui_state(
            |ui, app: &mut HelmApp| {
                let ctx = ui.ctx().clone();
                app.render_modals(ui, theme::Palette::dark(), &ctx);
            },
            app,
        );
    harness.run();
    let shown = |harness: &egui_kittest::Harness<'_, HelmApp>| {
        harness
            .get_by_label_contains("/pair?t=")
            .value()
            .unwrap_or_default()
    };
    let first = shown(&harness);

    let answer = std::process::Command::new("curl")
        .args(["-ski", &first])
        .output()
        .unwrap();
    let response = String::from_utf8_lossy(&answer.stdout);
    harness.run();

    assert!(response.starts_with("HTTP/1.1 303"), "{response}");
    assert_ne!(shown(&harness), first, "a spent code is replaced");
}

#[test]
fn revoke_in_preferences_drops_that_device_from_the_book() {
    use egui_kittest::kittest::Queryable;
    let mut app = app_with(&["a"]);
    let now = crate::remote::devices::wall_ms();
    let (iphone, ipad) = app.phone_devices.edit(|book| {
        (
            book.pair("iPhone", now).as_str().to_owned(),
            book.pair("iPad", now).as_str().to_owned(),
        )
    });
    app.preferences_section = PreferencesSection::Phone;
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1100.0, 800.0))
        .build_ui_state(
            |ui, app: &mut HelmApp| {
                let ctx = ui.ctx().clone();
                app.render_preferences(ui, theme::Palette::dark(), &ctx);
            },
            app,
        );
    harness.run_steps(2);
    let today = crate::ui::format_date((now / 1000) as i64);
    let detail = format!("Paired {today} · Last seen just now");
    assert_eq!(harness.get_all_by_label(&detail).count(), 2);

    harness.get_all_by_label("Revoke").nth(1).unwrap().click();
    harness.run_steps(2);

    let book = |token: &str| {
        harness
            .state()
            .phone_devices
            .read(|book| book.device(token, now).is_some())
    };
    assert!(book(&iphone), "the other device stays");
    assert!(!book(&ipad), "the iPad's row was revoked");
}

const HOME_GATEWAY: &str = "38:06:e6:45:5e:10";

fn loopback_server(
    services: crate::remote::server::PhoneServices,
) -> std::io::Result<crate::remote::server::PhoneServer> {
    crate::remote::server::PhoneServer::start_on_address([127, 0, 0, 1].into(), services)
}

/// *Start at launch* on, a network recorded, the server bound on the loopback.
fn app_starting_at_launch() -> HelmApp {
    let mut app = app_with(&["a"]);
    app.phone_access_at_launch = true;
    app.phone_devices
        .edit(|book| book.record_network(HOME_GATEWAY));
    app.phone_starter = phone_access::PhoneStarter::seamed(
        |services| loopback_server(services).map_err(crate::remote::server::StartError::Bind),
        loopback_server,
    );
    app
}

#[test]
fn start_at_launch_turns_access_on_without_the_modal() {
    let mut app = app_starting_at_launch();

    app.sync_phone_access(&egui::Context::default());

    assert!(app.is_phone_access_on());
    assert!(app.modal.is_none(), "silent: no pairing modal");
}

#[test]
fn start_at_launch_waits_for_a_first_pairing() {
    let mut app = app_starting_at_launch();
    app.phone_devices.edit(|book| book.networks.clear());

    app.sync_phone_access(&egui::Context::default());

    assert!(!app.is_phone_access_on());
}

#[test]
fn a_manual_stop_holds_start_at_launch_off() {
    let mut app = app_starting_at_launch();
    let ctx = egui::Context::default();
    app.sync_phone_access(&ctx);

    app.stop_phone_access();
    app.sync_phone_access(&ctx);

    assert!(!app.is_phone_access_on());
}

#[test]
fn open_on_phone_binds_an_access_waiting_for_its_network() {
    let mut app = app_starting_at_launch();
    let registry = crate::remote::registry::Registry::default();
    let (launcher, launches) = crate::remote::launch::Launcher::channel(|| {});
    let services = crate::remote::server::PhoneServices::unpersisted(registry.clone(), launcher);
    let waiting = crate::remote::server::PhoneServer::start_following(
        [127, 0, 0, 1].into(),
        |_| None,
        services,
    )
    .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while waiting.origin().is_some() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(waiting.origin().is_none(), "the network offers no address");
    app.adopt_phone_server(waiting, registry, launches);

    app.open_on_phone(&egui::Context::default(), 0.0);

    let bound = app.phone.as_ref().is_some_and(|phone| phone.is_bound());
    assert!(bound, "the user's command binds where the Mac is now");
    assert!(matches!(app.modal, Some(Modal::PhoneAccess)));
}

fn cat_pane() -> Pane {
    Pane::from_command(portable_pty::CommandBuilder::new("cat"), 24, 80, || {}).unwrap()
}

#[test]
fn a_phone_launched_pane_lands_as_a_background_tab_of_its_entry() {
    let mut app = app_with(&["a", "b"]);
    let (_registry, adopt) = phone_on(&mut app);
    let pane = cat_pane();
    let uid = pane.uid();
    adopt
        .send(crate::remote::launch::LaunchedPane {
            entry: PathBuf::from("/tmp/b"),
            pane,
        })
        .unwrap();

    app.adopt_launched_panes();

    assert_eq!(
        app.workspace.active(),
        Some(0),
        "the Mac stays where it was"
    );
    app.workspace.set_active(1);
    assert_eq!(app.workspace.tab_count(), Some(2));
    assert_eq!(
        app.workspace.active_tab(),
        Some(0),
        "the new tab is not activated"
    );
    let tab_id = app.workspace.tab_id(1, 1).unwrap();
    let adopted = app.caches.panes[&(app.caches.keys[1].clone(), tab_id)]
        .values()
        .any(|state| matches!(state, TerminalState::Live(pane) if pane.uid() == uid));
    assert!(adopted);
}

#[test]
fn a_phone_pane_carries_its_entry_line_stats() {
    let mut app = app_with(&["a"]);
    let key = key_of(&app.workspace, 0, 0);
    let pane = cat_pane();
    let id = pane.uid().get();
    let mut panes = Panes::new();
    panes.insert(PaneId(0), TerminalState::Live(Box::new(pane)));
    app.caches.panes.insert(key.clone(), panes);
    app.caches.dirty.insert(key.0, (48, 12));

    let (registry, _adopt) = phone_on(&mut app);

    assert_eq!(
        registry.pane(id).map(|pane| pane.line_stats),
        Some((48, 12))
    );
}

#[test]
fn a_phone_launched_pane_whose_entry_left_is_dropped_and_forgotten() {
    let mut app = app_with(&["a"]);
    let (registry, adopt) = phone_on(&mut app);
    let pane = cat_pane();
    let id = pane.uid().get();
    registry.add_launched(
        crate::remote::registry::ExposedPane {
            uid: pane.uid(),
            project: "gone".to_owned(),
            branch: None,
            tab: "Claude Code".to_owned(),
            line_stats: (0, 0),
            worktree: PathBuf::from("/tmp/gone"),
            handle: pane.handle(),
        },
        crate::agent_watch::watcher::WatchedPane::of(&pane, Default::default()),
    );
    adopt
        .send(crate::remote::launch::LaunchedPane {
            entry: PathBuf::from("/tmp/gone"),
            pane,
        })
        .unwrap();

    app.adopt_launched_panes();

    assert!(registry.pane(id).is_none());
    assert_eq!(app.workspace.tab_count(), Some(1));
}

#[test]
fn a_pane_the_phone_closes_leaves_its_tab_on_the_mac() {
    let mut app = app_with(&["a", "b"]);
    let (registry, adopt) = phone_on(&mut app);
    let pane = cat_pane();
    let uid = pane.uid();
    adopt
        .send(crate::remote::launch::LaunchedPane {
            entry: PathBuf::from("/tmp/b"),
            pane,
        })
        .unwrap();
    app.adopt_launched_panes();

    registry.request_close(uid);
    app.close_panes_closed_on_phone();

    app.workspace.set_active(1);
    assert_eq!(app.workspace.tab_count(), Some(1), "its tab is gone");
    let alive = app.caches.panes.values().flat_map(|panes| panes.values());
    let alive = alive
        .filter(|state| matches!(state, TerminalState::Live(pane) if pane.uid() == uid))
        .count();
    assert_eq!(alive, 0, "its PTY is dropped");
}

#[test]
fn a_project_the_phone_hides_is_hidden_and_persisted_on_the_mac() {
    let mut app = app_with(&["a", "b"]);
    let (registry, _adopt) = phone_on(&mut app);
    let project = crate::remote::protocol::path_id(Path::new("/tmp/b"));

    registry.set_project_hidden(project, true);
    app.apply_phone_visibility_requests();

    assert!(app.workspace.is_user_hidden(1));
    assert!(
        app.prefs.projects[1].hidden,
        "persisted like the sidebar's eye"
    );
}

#[test]
fn cmd_p_never_replaces_another_modal() {
    let mut app = app_with(&["a"]);
    app.modal = Some(Modal::AbortOp);

    app.toggle_command_palette();

    assert!(matches!(app.modal, Some(Modal::AbortOp)));
}

#[test]
fn deleting_a_worktree_is_offered_on_a_linked_worktree_only() {
    use egui_kittest::kittest::Queryable;
    let mut ws = Workspace::new();
    ws.add_group(
        Repo::new(PathBuf::from("/tmp/api")),
        vec![Repo::new(PathBuf::from("/tmp/api.worktrees/feat"))],
    );
    let mut app = HelmApp::with_workspace(ws);
    app.workspace.set_active(0);
    let mut harness = palette_harness(app, crate::command_palette::Screen::Commands);
    harness.run();
    assert!(harness
        .query_by_label("Delete worktree from disk")
        .is_none());

    harness.state_mut().workspace.set_active(1);
    harness.run();
    harness.get_by_label("Delete worktree from disk");
}

#[test]
fn switching_selects_the_picked_worktree() {
    let mut app = app_with(&["a", "b"]);
    app.workspace.set_active(0);
    let mut harness = palette_harness(app, crate::command_palette::Screen::SwitchTo);
    harness.run();

    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().workspace.active(), Some(1));
    assert!(harness.state().modal.is_none());
}

#[test]
fn the_command_last_run_from_the_palette_leads_it_next_time() {
    use crate::command_palette::Screen;
    use egui_kittest::kittest::Queryable;
    let mut harness = palette_harness(app_with(&["a"]), Screen::Commands);
    harness.run();
    harness.get_by_label("Running servers").click();
    harness.run();

    harness.state_mut().modal = None;
    harness.state_mut().toggle_command_palette();
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    let Some(Modal::CommandPalette(palette)) = &harness.state().modal else {
        panic!("the palette stays open on its screen");
    };
    assert_eq!(palette.screen(), Screen::RunningServers);
}

/// The full page with the git sidebar open and the keys routed as `update` does;
/// every repo's pane is stubbed so no shell spawns.
fn sidebar_page(names: &[&str]) -> egui_kittest::Harness<'static, HelmApp> {
    let mut app = app_with(names);
    for repo in 0..names.len() {
        let key = key_of(&app.workspace, repo, 0);
        app.caches.panes.insert(key, tagged_panes("stub"));
    }
    app.sidebars.git = true;
    egui_kittest::Harness::builder()
        .with_size(egui::vec2(1200.0, 700.0))
        .build_ui_state(
            |ui, app: &mut HelmApp| {
                let ctx = ui.ctx().clone();
                app.handle_keys(&ctx);
                app.render_page(ui, theme::Palette::dark(), TermPalette::dark(), &ctx, false);
            },
            app,
        )
}

fn files_sidebar_shown(harness: &egui_kittest::Harness<'_, HelmApp>) -> bool {
    use egui_kittest::kittest::Queryable;
    harness.query_by_label("Collapse all").is_some()
}

const CMD_SHIFT: egui::Modifiers = egui::Modifiers {
    command: true,
    mac_cmd: true,
    shift: true,
    ..egui::Modifiers::NONE
};

#[test]
fn each_worktree_brings_back_its_own_files_sidebar() {
    use egui_kittest::kittest::Queryable;
    let mut harness = sidebar_page(&["a", "b"]);
    harness.run();

    harness.get_by_label("Toggle files sidebar").click();
    harness.run();
    assert!(files_sidebar_shown(&harness));
    harness.state_mut().workspace.set_active(1);
    harness.run();
    assert!(!files_sidebar_shown(&harness), "b starts hidden");
    harness.state_mut().workspace.set_active(0);
    harness.run();

    assert!(files_sidebar_shown(&harness));
    assert!(harness.state().prefs.shows_files(Path::new("/tmp/a")));
}

#[test]
fn cmd_shift_e_toggles_the_files_sidebar_beside_the_hidden_git_one_and_keeps_the_diff() {
    let mut harness = sidebar_page(&["a"]);
    harness.state_mut().sidebars.git = false;
    let source = DiffSource::WorkingTree { staged: false };
    DiffState::open(
        &mut harness.state_mut().diff,
        source,
        "README.md".to_owned(),
    );
    harness.run();

    harness.key_press_modifiers(CMD_SHIFT, egui::Key::E);
    harness.run();

    let app = harness.state();
    assert!(app.prefs.shows_files(Path::new("/tmp/a")));
    assert!(!app.sidebars.git, "the git sidebar is left as it was");
    assert!(app.diff.is_some(), "toggling never closes the diff");
    harness.key_press_modifiers(CMD_SHIFT, egui::Key::E);
    harness.run();
    assert!(!harness.state().prefs.shows_files(Path::new("/tmp/a")));
}

#[test]
fn the_files_sidebar_shows_in_graph_mode_and_hides_in_the_agents_mode() {
    let mut harness = sidebar_page(&["a"]);
    harness.state_mut().central_mode = CentralMode::Graph;
    harness.run_steps(2);

    harness.key_press_modifiers(CMD_SHIFT, egui::Key::E);
    harness.run_steps(10);
    assert!(files_sidebar_shown(&harness));
    harness.state_mut().central_mode = CentralMode::Agents;
    harness.run_steps(10);

    assert!(!files_sidebar_shown(&harness));
}

#[test]
fn cmd_shift_e_without_a_repo_shows_nothing() {
    let mut app = HelmApp::default();

    app.toggle_files();

    assert!(app.prefs.files_sidebars.is_empty());
}

/// `src/main.rs` and `src/old/x.rs` in a fresh repo.
fn files_repo() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    std::fs::create_dir_all(tmp.path().join("src/old")).unwrap();
    std::fs::write(tmp.path().join("src/main.rs"), "").unwrap();
    std::fs::write(tmp.path().join("src/old/x.rs"), "").unwrap();
    tmp
}

/// The repo at `dir` with its files sidebar shown on that tree.
fn app_on_files(dir: &Path, unfolded: &[&str], selected: &str) -> HelmApp {
    let mut workspace = Workspace::new();
    workspace.add(Repo::new(dir.to_path_buf()));
    let mut app = HelmApp::with_workspace(workspace);
    app.prefs.edit_files_sidebar(dir, |sidebar| {
        sidebar.shown = true;
        sidebar.unfolded = unfolded.iter().map(|folder| (*folder).to_owned()).collect();
        sidebar.selected = Some(selected.to_owned());
    });
    app
}

/// Runs the git session and the tree at `now` until no listing is in the worker.
fn settle_tree(app: &mut HelmApp, ctx: &egui::Context, now: f64) {
    for _ in 0..1_000 {
        app.sync_git_session(ctx);
        app.sync_file_tree(now);
        let idle = app.git.as_ref().is_some_and(|git| {
            !git.worker
                .has_pending(crate::git::worker::ResultKind::Folders)
        });
        if idle && app.file_tree.rows.is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the tree never settled");
}

fn tree_paths(app: &HelmApp) -> Vec<String> {
    let rows = app.file_tree.rows.as_deref().unwrap_or_default();
    rows.iter()
        .filter_map(|row| row.entry())
        .map(|entry| entry.path.clone())
        .collect()
}

#[test]
fn the_tree_relists_on_the_poll_and_forgets_the_paths_gone_from_disk() {
    let tmp = files_repo();
    let mut app = app_on_files(tmp.path(), &["src", "src/old"], "src/old/x.rs");
    let ctx = egui::Context::default();
    settle_tree(&mut app, &ctx, 0.0);
    assert_eq!(
        tree_paths(&app),
        ["src", "src/old", "src/old/x.rs", "src/main.rs"]
    );

    std::fs::remove_dir_all(tmp.path().join("src/old")).unwrap();
    std::fs::write(tmp.path().join("src/new.rs"), "").unwrap();
    settle_tree(&mut app, &ctx, 0.5);
    assert!(
        tree_paths(&app).contains(&"src/old/x.rs".to_owned()),
        "no re-list before the poll interval"
    );
    settle_tree(&mut app, &ctx, 5.0);

    assert_eq!(tree_paths(&app), ["src", "src/main.rs", "src/new.rs"]);
    let state = app.prefs.files_sidebar(tmp.path());
    assert_eq!(
        state.unfolded,
        std::collections::BTreeSet::from(["src".to_owned()])
    );
    assert_eq!(state.selected.as_deref(), Some("src"));
}

#[test]
fn a_query_indexes_the_worktree_and_a_cleared_one_drops_the_index() {
    use crate::ui::file_tree::SearchResults;
    let tmp = files_repo();
    let mut app = app_on_files(tmp.path(), &[], "src");
    let ctx = egui::Context::default();
    app.file_tree.query = "x".to_owned();

    for _ in 0..1_000 {
        app.sync_git_session(&ctx);
        app.sync_file_search(&ctx);
        if matches!(app.file_tree.search, Some(SearchResults::Ranked(_))) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let Some(SearchResults::Ranked(ranked)) = &app.file_tree.search else {
        panic!("the search never ranked");
    };
    let paths: Vec<&str> = ranked.hits.iter().map(|hit| hit.path.as_str()).collect();
    assert_eq!(paths, ["src/old/x.rs"]);

    app.file_tree.query.clear();
    app.sync_file_search(&ctx);
    assert_eq!(app.file_tree.search, None);
    assert!(app.git.as_ref().unwrap().file_search.is_none());
}

#[test]
fn the_tree_is_listed_only_while_the_files_sidebar_shows() {
    let tmp = files_repo();
    let mut app = app_on_files(tmp.path(), &[], "src");
    app.prefs.toggle_files(tmp.path());
    let ctx = egui::Context::default();

    app.sync_git_session(&ctx);
    app.sync_file_tree(5.0);

    let git = app.git.as_ref().unwrap();
    assert!(!git
        .worker
        .has_pending(crate::git::worker::ResultKind::Folders));
    assert!(app.file_tree.rows.is_none());
}

#[test]
fn a_worktree_reopens_its_tree_as_left_and_a_click_folds_it_in_the_prefs() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let tmp = files_repo();
    let mut app = app_on_files(tmp.path(), &["src"], "src/main.rs");
    let key = key_of(&app.workspace, 0, 0);
    app.caches.panes.insert(key, tagged_panes("stub"));
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1200.0, 700.0))
        .build_ui_state(
            |ui, app: &mut HelmApp| {
                let ctx = ui.ctx().clone();
                app.poll_workers(&ctx);
                app.render_page(ui, theme::Palette::dark(), TermPalette::dark(), &ctx, false);
            },
            app,
        );
    for _ in 0..400 {
        harness.step();
        if harness.query_by_label("src/main.rs").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    let restored = harness
        .get_by_label("src/main.rs")
        .accesskit_node()
        .toggled();
    assert_eq!(format!("{restored:?}"), "Some(True)");
    harness.get_by_label("src").click();
    harness.step();
    harness.step();

    let state = harness.state().prefs.files_sidebar(tmp.path());
    assert!(state.unfolded.is_empty());
    assert_eq!(state.selected.as_deref(), Some("src"));
    assert!(harness.query_by_label("src/main.rs").is_none());
}

#[test]
fn reveal_in_files_shows_the_hidden_tree_unfolded_and_scrolled_down_to_the_file() {
    let tmp = files_repo();
    let mut app = app_on_files(tmp.path(), &[], "src");
    app.prefs.toggle_files(tmp.path());
    let key = key_of(&app.workspace, 0, 0);
    app.caches.panes.insert(key, tagged_panes("stub"));
    let mut harness = files_page(app);
    harness.step();

    harness
        .state_mut()
        .apply_tree_edits(vec![TreeEdit::Reveal("src/old/x.rs".to_owned())]);
    step_until(&mut harness, |h| h.state().file_tree.reveal.is_none());

    let state = harness.state().prefs.files_sidebar(tmp.path());
    assert!(state.shown);
    assert_eq!(
        state.unfolded,
        std::collections::BTreeSet::from(["src".to_owned(), "src/old".to_owned()])
    );
    assert_eq!(state.selected.as_deref(), Some("src/old/x.rs"));
    assert!(shows("src/old/x.rs")(&harness));
}

/// `app` rendered with its workers polled and its keys handled each frame.
fn files_page(app: HelmApp) -> egui_kittest::Harness<'static, HelmApp> {
    egui_kittest::Harness::builder()
        .with_size(egui::vec2(1200.0, 700.0))
        .build_ui_state(
            |ui, app: &mut HelmApp| {
                let ctx = ui.ctx().clone();
                app.poll_workers(&ctx);
                app.handle_keys(&ctx);
                app.render_page(ui, theme::Palette::dark(), TermPalette::dark(), &ctx, false);
                app.render_modals(ui, theme::Palette::dark(), &ctx);
            },
            app,
        )
}

fn step_until(
    harness: &mut egui_kittest::Harness<'_, HelmApp>,
    reached: impl Fn(&egui_kittest::Harness<'_, HelmApp>) -> bool,
) {
    for _ in 0..400 {
        harness.step();
        if reached(harness) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("never reached");
}

fn shows(label: &'static str) -> impl Fn(&egui_kittest::Harness<'_, HelmApp>) -> bool {
    use egui_kittest::kittest::Queryable;
    move |harness| harness.query_by_label(label).is_some()
}

/// `files_repo` with `src/main.rs` reading `fn main() {}`, its files sidebar
/// shown with `src` unfolded and the tree's `src/main.rs` row on screen.
fn viewer_page(tmp: &tempfile::TempDir) -> egui_kittest::Harness<'static, HelmApp> {
    std::fs::write(tmp.path().join("src/main.rs"), "fn main() {}\n").unwrap();
    let mut app = app_on_files(tmp.path(), &["src"], "src");
    let key = key_of(&app.workspace, 0, 0);
    app.caches.panes.insert(key, tagged_panes("stub"));
    let mut harness = files_page(app);
    step_until(&mut harness, shows("src/main.rs"));
    harness
}

fn open_from_tree(harness: &mut egui_kittest::Harness<'_, HelmApp>) {
    use egui_kittest::kittest::Queryable;
    harness.get_by_label("src/main.rs").click();
    step_until(harness, shows("1 fn main() {}"));
}

#[test]
fn a_tree_file_opens_in_the_viewer_and_esc_returns_to_the_terminal() {
    let tmp = files_repo();
    let mut harness = viewer_page(&tmp);
    harness.state_mut().diff = Some(DiffState {
        source: DiffSource::WorkingTree { staged: false },
        path: "src/old/x.rs".to_owned(),
        loaded: None,
        inherited: false,
        view: DiffViewState::default(),
    });

    open_from_tree(&mut harness);

    assert!(
        harness.state().diff.is_none(),
        "the viewer replaced the diff"
    );
    harness.key_press(egui::Key::Escape);
    harness.step();
    assert!(harness.state().viewer.is_none());
    assert!(!shows("1 fn main() {}")(&harness));
}

#[test]
fn the_viewer_follows_its_file_on_disk_until_it_is_gone() {
    let tmp = files_repo();
    let mut harness = viewer_page(&tmp);
    open_from_tree(&mut harness);

    std::fs::write(tmp.path().join("src/main.rs"), "fn main() { run(); }\n").unwrap();
    step_until(&mut harness, shows("1 fn main() { run(); }"));
    std::fs::remove_file(tmp.path().join("src/main.rs")).unwrap();
    step_until(&mut harness, shows("File no longer exists"));
}

/// An unversioned project holding `main.rs`, next to the versioned `files_repo`, the
/// unversioned one active with its files sidebar shown.
fn unversioned_page(
    plain: &tempfile::TempDir,
    repo: &tempfile::TempDir,
) -> egui_kittest::Harness<'static, HelmApp> {
    std::fs::write(plain.path().join("main.rs"), "fn main() {}\n").unwrap();
    let mut workspace = Workspace::new();
    let picked = vec![repo.path().to_path_buf(), plain.path().to_path_buf()];
    add_picked_folders(&mut workspace, picked);
    let mut app = HelmApp::with_workspace(workspace);
    for index in 0..2 {
        let key = key_of(&app.workspace, index, 0);
        app.caches.panes.insert(key, tagged_panes("stub"));
    }
    let root = app.workspace.repo(1).unwrap().path.clone();
    app.prefs
        .edit_files_sidebar(&root, |sidebar| sidebar.shown = true);
    app.sidebars.git = true;
    let mut harness = files_page(app);
    step_until(&mut harness, shows("main.rs"));
    harness
}

#[test]
fn the_empty_workspace_keeps_the_git_sidebar_preference() {
    let mut app = HelmApp::default();
    let is_git_shown = app.sidebars.git;
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        events: vec![egui::Event::Key {
            key: egui::Key::G,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }],
        ..Default::default()
    };
    let _ = ctx.run_ui(input, |ui| {
        app.handle_keys(ui.ctx());
    });
    assert_eq!(app.sidebars.git, is_git_shown);
}

#[test]
fn an_unversioned_project_shows_its_files_and_no_git_surface() {
    let (plain, repo) = (tempfile::tempdir().unwrap(), files_repo());
    let mut harness = unversioned_page(&plain, &repo);
    let git_surfaces = ["Toggle git sidebar", "Git", "Terminal"];
    for label in git_surfaces {
        assert!(!shows(label)(&harness), "{label} is hidden");
    }

    harness.key_press_modifiers(CMD_SHIFT, egui::Key::G);
    harness.step();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::G);
    harness.step();

    let app = harness.state();
    assert!(app.central_mode == CentralMode::Terminal);
    assert!(app.sidebars.git, "the preference of the git projects holds");
    assert!(
        app.toasts.is_empty(),
        "no git command fails in the background"
    );

    harness.state_mut().workspace.set_active(0);
    step_until(&mut harness, shows("Toggle git sidebar"));
}

#[test]
fn leaving_the_graph_for_an_unversioned_project_lands_on_its_terminal() {
    let (plain, repo) = (tempfile::tempdir().unwrap(), files_repo());
    let mut harness = unversioned_page(&plain, &repo);
    harness.state_mut().workspace.set_active(0);
    harness.state_mut().central_mode = CentralMode::Graph;
    harness.step();
    assert!(harness.state().central_mode == CentralMode::Graph);

    harness.state_mut().workspace.set_active(1);
    harness.step();

    assert!(harness.state().central_mode == CentralMode::Terminal);
}

#[test]
fn git_init_in_an_unversioned_project_brings_its_git_surfaces() {
    let (plain, repo) = (tempfile::tempdir().unwrap(), files_repo());
    let mut harness = unversioned_page(&plain, &repo);

    git2::Repository::init(plain.path()).unwrap();
    harness.state_mut().sync_groups_with_disk();

    step_until(&mut harness, |harness| {
        harness
            .state()
            .git
            .as_ref()
            .is_some_and(|git| git.status.changed_file_count() == 1)
    });
    assert!(shows("Toggle git sidebar")(&harness));
}

#[test]
fn an_unversioned_project_has_no_run_strip_to_start() {
    let plain = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::new();
    add_picked_folders(&mut workspace, vec![plain.path().to_path_buf()]);
    let root = workspace.repo(0).unwrap().path.clone();
    let mut app = HelmApp::with_workspace(workspace);
    app.prefs
        .set_project_settings(root.clone(), None, String::new(), "sleep 30".to_owned());

    let answer = app.handle_ipc(
        crate::ipc::Request::Start { path: root },
        &egui::Context::default(),
    );

    let crate::ipc::Response::Error { message } = answer else {
        panic!("started without a strip to stop it from");
    };
    assert!(message.contains("no Run strip"), "{message}");
    assert!(app.caches.run_panes.is_empty());
}

#[test]
fn opening_a_diff_closes_the_viewer() {
    let tmp = files_repo();
    let mut harness = viewer_page(&tmp);
    open_from_tree(&mut harness);
    let dir = tmp.path().to_path_buf();
    let app = harness.state_mut();
    app.prefs.toggle_files(&dir);
    app.sidebars.git = true;
    app.git_panel_state.selected_file = Some(crate::ui::git_panel::GitFileSelection {
        path: "src/main.rs".to_owned(),
        staged: false,
    });
    app.git_panel_state.file_nav_active = true;
    step_until(&mut harness, shows("src/old/x.rs"));

    harness.key_press(egui::Key::ArrowDown);
    step_until(&mut harness, |harness| harness.state().diff.is_some());

    assert!(harness.state().viewer.is_none());
}

/// Whether the tree has a row for `path`, the viewer's header aside.
fn lists(path: &'static str) -> impl Fn(&egui_kittest::Harness<'_, HelmApp>) -> bool {
    use egui_kittest::kittest::Queryable;
    move |harness| {
        harness
            .query_by_role_and_label(egui::accesskit::Role::Button, path)
            .is_some()
    }
}

/// Picks `entry` in the right-click menu of the tree's row `path`, up to its modal.
fn name_from_tree_menu(
    harness: &mut egui_kittest::Harness<'_, HelmApp>,
    path: &str,
    entry: &'static str,
) {
    use egui_kittest::kittest::Queryable;
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, path)
        .click_secondary();
    step_until(harness, shows(entry));
    // The menu's first frame only measures it.
    harness.step();
    harness.get_by_label(entry).click();
    step_until(harness, |harness| harness.state().modal.is_some());
    harness.step();
}

fn type_text(harness: &mut egui_kittest::Harness<'_, HelmApp>, text: &str) {
    harness.event(egui::Event::Text(text.to_owned()));
    harness.step();
}

#[test]
fn a_new_file_named_in_the_modal_opens_in_the_viewer_selected_in_the_tree() {
    let tmp = files_repo();
    let mut harness = viewer_page(&tmp);

    name_from_tree_menu(&mut harness, "src/old", "New file…");
    type_text(&mut harness, "new.rs");
    harness.key_press(egui::Key::Enter);
    step_until(&mut harness, lists("src/old/new.rs"));

    assert!(tmp.path().join("src/old/new.rs").is_file());
    let app = harness.state();
    assert!(app.modal.is_none());
    assert_eq!(app.viewer.as_ref().unwrap().path, "src/old/new.rs");
    let sidebar = app.prefs.files_sidebar(tmp.path());
    assert_eq!(sidebar.selected.as_deref(), Some("src/old/new.rs"));
}

#[test]
fn a_rename_replaces_the_stem_and_the_viewer_and_its_notes_follow() {
    let tmp = files_repo();
    let mut harness = viewer_page(&tmp);
    open_from_tree(&mut harness);
    let key = harness.state().active_repo_key().unwrap();
    let note = crate::review::LineComment {
        old_lineno: None,
        new_lineno: Some(1),
        code: "fn main() {}".to_owned(),
        note: "why?".to_owned(),
    };
    let notes = harness.state_mut().review.entry(key.clone()).or_default();
    crate::review::add_comment(notes, "src/main.rs", note);

    name_from_tree_menu(&mut harness, "src/main.rs", "Rename…");
    type_text(&mut harness, "app");
    harness.key_press(egui::Key::Enter);
    step_until(&mut harness, lists("src/app.rs"));

    assert!(!tmp.path().join("src/main.rs").exists());
    let app = harness.state();
    assert_eq!(app.viewer.as_ref().unwrap().path, "src/app.rs");
    assert!(app.review[&key].contains_key("src/app.rs"));
    let sidebar = app.prefs.files_sidebar(tmp.path());
    assert_eq!(sidebar.selected.as_deref(), Some("src/app.rs"));
}

#[test]
fn a_buffer_open_on_a_renamed_file_is_written_before_it_moves() {
    let tmp = files_repo();
    let mut harness = viewer_page(&tmp);
    harness.state_mut().viewer = Some(viewer_editing(
        "src/main.rs",
        &["fn main() {}"],
        "fn main() { run() }",
    ));

    harness
        .state_mut()
        .request_entry_change(EntryChange::Rename {
            from: "src/main.rs".to_owned(),
            to: "src/app.rs".to_owned(),
        });
    step_until(&mut harness, lists("src/app.rs"));

    let moved = std::fs::read_to_string(tmp.path().join("src/app.rs")).unwrap();
    assert!(moved.contains("run()"), "{moved:?}");
}

#[test]
fn esc_in_the_name_modal_leaves_the_viewer_open() {
    let tmp = files_repo();
    let mut harness = viewer_page(&tmp);
    open_from_tree(&mut harness);
    name_from_tree_menu(&mut harness, "src/main.rs", "Rename…");

    harness.key_press(egui::Key::Escape);
    harness.step();
    harness.step();

    assert!(harness.state().modal.is_none());
    assert!(harness.state().viewer.is_some());
}

/// A viewer on `path`, its whole-file editor open on `lines` with `typed` in it.
fn viewer_editing(path: &str, lines: &[&str], typed: &str) -> FileViewer {
    let mut view = FileViewerState::default();
    view.open_editor_for_test(path, lines);
    view.type_for_test(typed);
    FileViewer {
        path: path.to_owned(),
        loaded: None,
        view,
    }
}

fn session_on(dir: &Path) -> GitSession {
    GitSession::spawn(
        RepoKey::of(dir),
        &Repo::new(dir.to_path_buf()),
        &egui::Context::default(),
        AiRunner::new(dir, || {}),
        MutationLock::new(),
    )
}

/// Drains `session` into `viewer` until the worker answered every edit.
fn drain_edits(session: &mut GitSession, viewer: &mut Option<FileViewer>, toasts: &mut Toasts) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while session.worker.has_pending(ResultKind::Edit) {
        assert!(
            std::time::Instant::now() < deadline,
            "the edit reply never arrived"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
        session.drain(
            &mut None,
            viewer,
            &mut BranchEditor::default(),
            &mut GitPanelState::default(),
            &mut None,
            &mut None,
            &mut None,
            toasts,
            0.0,
        );
    }
}

#[test]
fn the_viewer_s_live_re_read_waits_for_its_editor_to_close() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let mut session = session_on(tmp.path());
    let mut viewer = viewer_editing("a.txt", &["one"], "ONE");

    session.poll_viewer(10.0, &viewer);
    assert!(
        !session.worker.has_pending(ResultKind::File),
        "nothing may reflow under the caret while the editor is open"
    );

    viewer.view.hand_off_editor();
    session.poll_viewer(20.0, &viewer);
    assert!(
        session.worker.has_pending(ResultKind::File),
        "the re-read resumes"
    );
}

#[test]
fn tearing_the_viewer_down_writes_its_open_buffer() {
    // Opening another file, a diff, switching repo and sending a review all flush
    // through here before the viewer goes (files.md §4.1).
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let file = tmp.path().join("a.txt");
    std::fs::write(&file, "one\ntwo\n").unwrap();
    let mut session = session_on(tmp.path());
    let mut viewer = Some(viewer_editing("a.txt", &["one", "two"], "one\nTWO"));

    session.flush_open_edit(&None, &viewer);
    FileViewer::open(&mut viewer, "b.txt".to_owned());
    drain_edits(&mut session, &mut viewer, &mut Toasts::default());

    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\nTWO\n");
    let open = viewer.as_ref().unwrap();
    assert!(
        !open.view.is_editing(),
        "the flushed editor does not follow the viewer to another file"
    );
    assert!(open.view.pending_write().is_none(), "nothing is owed twice");
}

#[test]
fn a_repo_switch_writes_the_viewer_s_open_buffer() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    init_repo_with_commit(a.path());
    init_repo_with_commit(b.path());
    let file = a.path().join("a.txt");
    std::fs::write(&file, "one\ntwo\n").unwrap();
    let mut workspace = Workspace::new();
    workspace.add(Repo::new(a.path().to_path_buf()));
    workspace.add(Repo::new(b.path().to_path_buf()));
    let mut app = HelmApp::with_workspace(workspace);
    let ctx = egui::Context::default();
    app.sync_git_session(&ctx);
    app.viewer = Some(viewer_editing("a.txt", &["one", "two"], "one\nTWO"));

    app.workspace.set_active(1);
    app.sync_git_session(&ctx);

    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "one\nTWO\n",
        "the buffer must reach the repo it was typed in"
    );
    assert!(app.viewer.is_none(), "the switch closes the viewer");
}

#[test]
fn a_refused_viewer_write_raises_its_notice_instead_of_a_toast() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let file = tmp.path().join("a.txt");
    std::fs::write(&file, "one\ntwo\n").unwrap();
    let mut session = session_on(tmp.path());
    let mut viewer = Some(viewer_editing("a.txt", &["one", "two"], "one\nTWO"));
    let write = viewer.as_ref().unwrap().view.pending_write().unwrap();
    std::fs::write(&file, "one\ntwo\nthree\n").unwrap();
    let mut toasts = Toasts::default();

    session.worker.send(GitCommand::EditFile(write));
    drain_edits(&mut session, &mut viewer, &mut toasts);

    let view = &viewer.as_ref().unwrap().view;
    assert_eq!(
        view.edit_divergence()
            .map(|request| request.replacement.as_str()),
        Some("one\nTWO"),
        "the notice carries the very buffer that was refused"
    );
    assert!(toasts.items().is_empty(), "got {:?}", toasts.items());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\ntwo\nthree\n");
}

#[test]
fn a_viewer_edit_lands_on_disk_and_the_viewer_shows_it() {
    use egui_kittest::kittest::Queryable;
    let tmp = files_repo();
    let mut harness = viewer_page(&tmp);
    open_from_tree(&mut harness);
    let row = harness.get_by_label("1 fn main() {}").rect();
    let char_w = harness.ctx.fonts_mut(|fonts| {
        fonts
            .glyph_width(&egui::FontId::monospace(12.0), ' ')
            .max(1.0)
    });
    let at = egui::pos2(
        row.left() + crate::ui::diff_view::GUTTER_SLOT_W + 3.0 * char_w + 20.0 + 0.5 * char_w,
        row.center().y,
    );
    let away = harness.get_by_label("13 B").rect().center();
    for pos in [at, away] {
        harness.event(egui::Event::PointerMoved(pos));
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            });
            harness.step();
        }
        if pos == at {
            harness.step();
            harness.event(egui::Event::Text("pub ".to_owned()));
            harness.step();
        }
    }

    step_until(&mut harness, |_| {
        std::fs::read_to_string(tmp.path().join("src/main.rs")).unwrap() == "pub fn main() {}\n"
    });
    step_until(&mut harness, shows("1 pub fn main() {}"));
    assert!(
        harness.state().toasts.items().is_empty(),
        "got {:?}",
        harness.state().toasts.items()
    );
}

/// Types `note` into the note editor once it holds the input, and saves it with a bare
/// Enter.
fn write_note(harness: &mut egui_kittest::Harness<'_, HelmApp>, note: &str) {
    step_until(harness, |harness| {
        harness.state().git_panel_state.inline_editing
    });
    harness.step();
    harness.event(egui::Event::Text(note.to_owned()));
    harness.step();
    harness.key_press(egui::Key::Enter);
    harness.step();
}

#[test]
fn a_viewer_note_editor_disarms_the_commit_shortcut() {
    use egui_kittest::kittest::Queryable;
    let tmp = files_repo();
    let mut harness = viewer_page(&tmp);
    open_from_tree(&mut harness);
    assert!(!harness.state().git_panel_state.inline_editing);

    harness.get_by_label("Comment line").click();
    step_until(&mut harness, |harness| {
        harness.state().git_panel_state.inline_editing
    });
}

#[test]
fn viewer_and_diff_notes_share_one_batch_that_send_hands_over_and_clears() {
    use egui_kittest::kittest::Queryable;
    let tmp = files_repo();
    std::fs::write(tmp.path().join("src/old/x.rs"), "keep();\nfix();\n").unwrap();
    let mut harness = viewer_page(&tmp);
    let app = harness.state_mut();
    app.agents = vec![Agent {
        prompt_command: "/bin/echo \"$HELM_PROMPT\"".to_owned(),
        ..Agent::new("Echo", "/bin/echo")
    }];
    app.review_agent = ReviewSettings {
        agent: "Echo".to_owned(),
        ..ReviewSettings::default()
    };
    open_from_tree(&mut harness);
    harness.get_by_label("Comment line").click();
    write_note(&mut harness, "viewer note");

    let dir = tmp.path().to_path_buf();
    let app = harness.state_mut();
    app.prefs.toggle_files(&dir);
    app.sidebars.git = true;
    app.git_panel_state.selected_file = Some(crate::ui::git_panel::GitFileSelection {
        path: "src/main.rs".to_owned(),
        staged: false,
    });
    app.git_panel_state.file_nav_active = true;
    step_until(&mut harness, shows("src/old/x.rs"));
    harness.key_press(egui::Key::ArrowDown);
    step_until(&mut harness, shows(" 2 +fix();"));
    harness
        .get_all_by_label("Comment line")
        .last()
        .unwrap()
        .click();
    write_note(&mut harness, "diff note");

    let key = harness.state().active_repo_key().unwrap();
    let batch = crate::review::render_comments(&harness.state().review[&key]);
    for part in [
        "## src/main.rs",
        "- L1 `fn main() {}`\n  viewer note",
        "## src/old/x.rs",
        "- L2 `fix();`\n  diff note",
    ] {
        assert!(batch.contains(part), "{part:?} missing from {batch}");
    }

    harness.get_by_label("Review notes").click();
    harness.step();
    harness.step();
    harness.get_by_label("Send to Echo").click();
    harness.step();

    let app = harness.state();
    assert!(!app.review.contains_key(&key), "sent, the batch is cleared");
    assert_eq!(app.central_mode, CentralMode::Terminal);
    assert!(app.diff.is_none() && app.viewer.is_none());
}

/// The browser sidebar (browser.md §3, §4, §6).
mod browser_sidebar {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// Frames run like the app's: keys, render, views. Driven with `run_ok`: `run` panics
    /// when the pane's shell keeps printing.
    fn harness(app: HelmApp) -> egui_kittest::Harness<'static, HelmApp> {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1200.0, 700.0))
            .build_ui_state(
                |ui, app: &mut HelmApp| {
                    let ctx = ui.ctx().clone();
                    app.handle_keys(&ctx);
                    app.render_page(ui, theme::Palette::dark(), TermPalette::dark(), &ctx, false);
                    app.sync_browser_views(&ctx);
                },
                app,
            );
        harness.run_ok();
        harness
    }

    fn app_in_repo(dir: &Path) -> HelmApp {
        let mut workspace = Workspace::default();
        workspace.add(Repo::new(dir.to_path_buf()));
        HelmApp::with_workspace(workspace)
    }

    fn with_dev_server(dir: &Path) -> HelmApp {
        let mut app = app_in_repo(dir);
        app.prefs.set_project_settings(
            dir.to_path_buf(),
            None,
            String::new(),
            "npm run dev -- --port $PORT".to_owned(),
        );
        app
    }

    fn open_browser(harness: &mut egui_kittest::Harness<'static, HelmApp>) {
        harness.get_by_label("Toggle browser sidebar").click();
        harness.run_ok();
        harness.run_ok();
    }

    fn browser_tabs(harness: &egui_kittest::Harness<'_, HelmApp>) -> usize {
        let key = harness.state().active_repo_key().unwrap();
        harness.state().caches.browsers[&key].tab_count()
    }

    #[test]
    fn the_browser_shows_only_on_the_worktree_that_opened_it() {
        let (opened, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut workspace = Workspace::default();
        workspace.add(Repo::new(opened.path().to_path_buf()));
        workspace.add(Repo::new(other.path().to_path_buf()));
        workspace.set_active(0);
        let mut harness = harness(HelmApp::with_workspace(workspace));
        open_browser(&mut harness);

        harness.state_mut().workspace.set_active(1);
        harness.run_ok();
        assert!(!harness.state().shows_browser());
        harness.state_mut().workspace.set_active(0);
        harness.run_ok();
        assert!(harness.state().shows_browser());
    }

    #[test]
    fn the_toggle_opens_the_browser_on_the_worktree_server() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(with_dev_server(dir.path()));
        open_browser(&mut harness);
        assert!(harness.state().shows_browser());
        harness.get(
            egui_kittest::kittest::By::new()
                .role(egui::accesskit::Role::TextInput)
                .value("http://localhost:3000/"),
        );
    }

    fn url_click(url: &str, agent: Option<usize>) -> LinkClick {
        LinkClick {
            action: LinkAction::Url(url.to_owned()),
            agent,
        }
    }

    #[test]
    fn a_cmd_clicked_url_opens_in_a_new_shown_tab_of_the_browser() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(with_dev_server(dir.path()));
        open_browser(&mut harness);

        let ctx = harness.ctx.clone();
        harness
            .state_mut()
            .open_link(url_click("https://example.com/a", None), &ctx);
        harness.run_ok();

        assert_eq!(browser_tabs(&harness), 2);
        harness.get(
            egui_kittest::kittest::By::new()
                .role(egui::accesskit::Role::TextInput)
                .value("https://example.com/a"),
        );
    }

    #[test]
    fn a_url_cmd_clicked_on_an_agent_card_opens_in_its_worktree_browser() {
        let mut app = app_with(&["a", "b"]);
        app.caches.agents = vec![agent_entry(&app, 1, 0, ("claude", AgentBadge::Working))];
        app.central_mode = CentralMode::Agents;

        app.open_link(
            url_click("https://example.com/a", Some(0)),
            &egui::Context::default(),
        );

        assert_eq!(app.workspace.active(), Some(1));
        assert_eq!(app.central_mode, CentralMode::Terminal);
        assert!(app.shows_browser());
        let key = app.active_repo_key().unwrap();
        assert_eq!(app.caches.browsers[&key].tab_count(), 1);
    }

    #[test]
    fn the_star_keeps_a_local_page_in_its_project() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(with_dev_server(dir.path()));
        open_browser(&mut harness);
        harness.get_by_label("Add to favorites").click();
        harness.run_ok();
        let app = harness.state();
        let project = app
            .project_root_for_index(0)
            .map(|root| root.display().to_string());
        assert_eq!(
            app.browser_library.library.favorites,
            vec![crate::browser::library::Favorite {
                title: "localhost:3000".to_owned(),
                url: "http://localhost:3000/".to_owned(),
                project,
                ..crate::browser::library::Favorite::default()
            }]
        );
    }

    #[test]
    fn the_home_button_shows_the_start_page_then_the_page_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(with_dev_server(dir.path()));
        open_browser(&mut harness);
        assert!(harness.query_by_label("Import from Chrome").is_none());
        harness.get_by_label("Home").click();
        harness.run_ok();
        harness.get_by_label("Import from Chrome");
        harness.get_by_label("Home").click();
        harness.run_ok();
        assert!(harness.query_by_label("Import from Chrome").is_none());
    }

    #[test]
    fn an_address_entered_on_the_start_page_over_a_page_opens_a_new_tab() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(with_dev_server(dir.path()));
        open_browser(&mut harness);
        harness.get_by_label("Home").click();
        harness.run_ok();
        let search = || egui_kittest::kittest::By::new().role(egui::accesskit::Role::TextInput);
        harness.get_all(search()).next().unwrap().click();
        harness.run_ok();
        harness
            .get_all(search())
            .next()
            .unwrap()
            .type_text("localhost:6006");
        harness.run_ok();
        harness.key_press(egui::Key::Enter);
        harness.run_ok();
        assert_eq!(browser_tabs(&harness), 2);
        assert!(harness.query_by_label("Import from Chrome").is_none());
    }

    #[test]
    fn a_click_on_the_shown_tab_leaves_the_start_page() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(with_dev_server(dir.path()));
        open_browser(&mut harness);
        harness.get_by_label("Home").click();
        harness.run_ok();
        harness.get_by_label("localhost:3000").click();
        harness.run_ok();
        assert!(harness.query_by_label("Import from Chrome").is_none());
        assert_eq!(browser_tabs(&harness), 1);
    }

    #[test]
    fn a_finished_import_lands_in_the_library_and_reports_its_counts() {
        use crate::browser::import::{ImportReport, ImportSource, ImportStatus, Imported};
        use crate::browser::library::{Favorite, Visit};

        let mut app = HelmApp::default();
        let imported = || Imported {
            favorites: vec![Favorite {
                title: "Docs".to_owned(),
                url: "https://docs.rs/".to_owned(),
                folder: Some("Bookmarks Bar".to_owned()),
                ..Favorite::default()
            }],
            history: vec![Visit {
                url: "https://docs.rs/".to_owned(),
                title: "Docs".to_owned(),
                count: 4,
                last: 1,
            }],
            cookies: Vec::new(),
            cookies_skipped: Some("Keychain access refused".to_owned()),
            icons: Vec::new(),
        };
        app.browser_import
            .start_with(ImportSource::Chrome, &egui::Context::default(), move || {
                Ok(imported())
            });
        let deadline = Instant::now() + Duration::from_secs(5);
        while matches!(app.browser_import.status, ImportStatus::Running(_)) {
            assert!(Instant::now() < deadline, "import never finished");
            app.finish_browser_import(&egui::Context::default());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(app.browser_library.library.favorites.len(), 1);
        assert_eq!(app.browser_library.library.history.len(), 1);
        assert_eq!(
            app.browser_import.status,
            ImportStatus::Done(ImportReport {
                source: ImportSource::Chrome,
                favorites: 1,
                history: 1,
                cookies: 0,
                cookies_skipped: Some("Keychain access refused".to_owned()),
            })
        );
    }

    /// `⌘⇧B` on a worktree without a server: the start page, its URL field
    /// holding the keyboard.
    fn browser_with_keyboard(dir: &Path) -> egui_kittest::Harness<'static, HelmApp> {
        let mut harness = harness(app_in_repo(dir));
        harness.key_press_modifiers(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::B,
        );
        harness.run_ok();
        harness.run_ok();
        harness
    }

    #[test]
    fn cmd_t_in_the_browser_opens_a_tab_there_not_a_helm_tab() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = browser_on(&FakePage::default(), dir.path());
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::T);
        harness.run_ok();
        assert_eq!(browser_tabs(&harness), 2);
        assert_eq!(harness.state().workspace.tab_titles().unwrap().len(), 1);
    }

    #[test]
    fn a_new_tab_from_home_stays_home() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = browser_with_keyboard(dir.path());
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::T);
        harness.run_ok();
        assert_eq!(browser_tabs(&harness), 1);
        assert_eq!(harness.state().workspace.tab_titles().unwrap().len(), 1);
    }

    #[test]
    fn closing_the_last_tab_drops_its_page_for_the_start_page() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(with_dev_server(dir.path()));
        let toggle = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        harness.key_press_modifiers(toggle, egui::Key::B);
        harness.run_ok();
        harness.get_by_label("Close localhost:3000").click();
        harness.run_ok();
        harness.key_press_modifiers(toggle, egui::Key::B);
        harness.run_ok();
        harness.get_by_label("Import from Chrome");
        assert!(harness.query_by_label("Close New tab").is_none());
    }

    #[test]
    fn cmd_r_in_the_browser_reloads_the_page_not_the_server() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = browser_with_keyboard(dir.path());
        harness.state_mut().sidebars.git = false;
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::R);
        harness.run_ok();
        assert!(!harness.state().sidebars.git);
    }

    /// A page whose native focus the test moves itself, as a click on it does:
    /// no egui frame runs in between.
    #[derive(Clone, Default)]
    struct FakePage {
        url: Option<&'static str>,
        focused: Rc<Cell<bool>>,
        reloads: Rc<Cell<usize>>,
        /// Popups the page opened, not yet taken.
        popups: Rc<RefCell<Vec<FakePage>>>,
        /// Links `Cmd`-clicked into a background tab, not yet taken.
        background_links: Rc<RefCell<Vec<FakePage>>>,
        /// The page called `window.close()`.
        closed: Rc<Cell<bool>>,
        dialog: Rc<RefCell<Option<crate::browser::dialog::PageDialog>>>,
        answers: Rc<RefCell<Vec<crate::browser::dialog::DialogAnswer>>>,
        title: &'static str,
        /// Where the view was last placed.
        placed: Rc<Cell<Option<crate::browser::ViewRect>>>,
    }

    impl crate::browser::WebEngine for FakePage {
        fn refresh_sites(&self) {}
        fn stored_sites(&self) -> Option<Rc<Vec<String>>> {
            None
        }
        fn clear_site(&self, _: &str) {}
        fn open(&self) -> Box<dyn crate::browser::WebView> {
            Box::new(self.clone())
        }
        fn import_cookies(&self, _: &[crate::browser::Cookie]) -> usize {
            0
        }
    }

    impl crate::browser::WebView for FakePage {
        fn place(&mut self, rect: Option<crate::browser::ViewRect>) {
            self.placed.set(rect);
        }
        fn load(&mut self, _: &str) {}
        fn navigate(&mut self, navigation: crate::browser::Navigation) {
            if navigation == crate::browser::Navigation::Reload {
                self.reloads.set(self.reloads.get() + 1);
            }
        }
        fn page(&self) -> crate::browser::PageState {
            crate::browser::PageState {
                url: self.url.unwrap_or("http://localhost:3000/").to_owned(),
                title: self.title.to_owned(),
                closed: self.closed.get(),
                dialog: self.dialog.borrow().clone(),
                ..crate::browser::PageState::default()
            }
        }
        fn focus(&mut self) {
            self.focused.set(true);
        }
        fn blur(&mut self) {
            self.focused.set(false);
        }
        fn cancel_download(&mut self, _: u64) {}
        fn resume_download(&mut self, _: u64) {}
        fn is_focused(&self) -> bool {
            self.focused.get()
        }
        fn show_inspector(&mut self) {}
        fn request_snapshot(&mut self) {}
        fn take_snapshot(&mut self) -> Option<crate::browser::PageSnapshot> {
            None
        }
        fn set_zoom(&mut self, _: f64) {}
        fn find(&mut self, _: &str, _: bool) {}
        fn take_find_result(&mut self) -> Option<bool> {
            None
        }
        fn answer_dialog(&mut self, answer: crate::browser::dialog::DialogAnswer) {
            self.dialog.replace(None);
            self.answers.borrow_mut().push(answer);
        }
        fn take_opened(&mut self) -> Option<crate::browser::OpenedPage> {
            let (page, shown) = match self.popups.borrow_mut().pop() {
                Some(popup) => (popup, true),
                None => (self.background_links.borrow_mut().pop()?, false),
            };
            Some(crate::browser::OpenedPage {
                view: Box::new(page),
                shown,
            })
        }
    }

    fn browser_on(page: &FakePage, dir: &Path) -> egui_kittest::Harness<'static, HelmApp> {
        let mut app = with_dev_server(dir);
        app.web_engine = Some(Box::new(page.clone()));
        let mut harness = harness(app);
        open_browser(&mut harness);
        harness
    }

    #[test]
    fn cmd_shift_enter_grows_the_hidden_browser_over_the_window_and_exit_brings_it_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(with_dev_server(dir.path()));
        let full = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        harness.key_press_modifiers(full, egui::Key::Enter);
        harness.run_ok();
        assert!(harness.state().shows_browser());
        harness
            .get_all_by_label(crate::ui::browser_full_window::EXIT_LABEL)
            .next()
            .expect("exit button")
            .click();
        harness.run_ok();
        assert!(harness
            .query_by_label(crate::ui::browser_full_window::EXIT_LABEL)
            .is_none());
        assert!(harness.state().shows_browser(), "back into its sidebar");
    }

    #[test]
    fn a_tab_split_with_the_shown_one_shows_on_its_right_until_closed() {
        let dir = tempfile::tempdir().unwrap();
        let page = FakePage {
            title: "Admin",
            ..FakePage::default()
        };
        let mut harness = browser_on(&page, dir.path());
        let docs = FakePage {
            title: "Docs",
            ..FakePage::default()
        };
        page.popups.borrow_mut().push(docs.clone());
        harness.run_ok();
        page.focused.set(false);
        let full = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        harness.key_press_modifiers(full, egui::Key::Enter);
        harness.run_ok();
        harness.get_by_label("Admin").click_secondary();
        // The open menu freezes the pages: their snapshot never comes here.
        harness.run_steps(2);
        harness
            .get_by_label(crate::ui::browser_panel::SPLIT_WITH_CURRENT_LABEL)
            .click();
        harness.run_ok();
        let (shown, partner) = (docs.placed.get().unwrap(), page.placed.get().unwrap());
        assert!(
            shown.x + shown.width < partner.x,
            "{shown:?} then {partner:?}"
        );
        assert!(partner.rounds_top && partner.radius > 0.0, "a rounded card");
        harness.get_by_label("Admin").click_secondary();
        // The open menu freezes the pages: their snapshot never comes here.
        harness.run_steps(2);
        harness
            .get_by_label(crate::ui::browser_panel::CLOSE_TAB_LABEL)
            .click();
        harness.run_ok();
        assert_eq!(browser_tabs(&harness), 1);
        assert!(!docs.placed.get().unwrap().rounds_top, "alone again");
    }

    #[test]
    fn a_click_on_the_partner_s_page_makes_it_the_shown_tab() {
        let dir = tempfile::tempdir().unwrap();
        let page = FakePage {
            title: "Admin",
            ..FakePage::default()
        };
        let mut harness = browser_on(&page, dir.path());
        let docs = FakePage {
            title: "Docs",
            ..FakePage::default()
        };
        page.popups.borrow_mut().push(docs.clone());
        let full = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        harness.key_press_modifiers(full, egui::Key::Enter);
        harness.run_ok();
        harness.get_by_label("Admin").click_secondary();
        // The open menu freezes the pages: their snapshot never comes here.
        harness.run_steps(2);
        harness
            .get_by_label(crate::ui::browser_panel::SPLIT_WITH_CURRENT_LABEL)
            .click();
        harness.run_ok();
        docs.focused.set(false);
        page.focused.set(true);
        harness.run_ok();
        let key = harness.state().active_repo_key().unwrap();
        assert_eq!(harness.state().caches.browsers[&key].shown_title(), "Admin");
    }

    #[test]
    fn escape_cancels_the_page_s_confirm() {
        use crate::browser::dialog::{DialogAnswer, DialogKind, PageDialog};
        let dir = tempfile::tempdir().unwrap();
        let page = FakePage::default();
        let mut harness = browser_on(&page, dir.path());
        page.dialog.replace(Some(PageDialog {
            kind: DialogKind::Confirm,
            message: "Leave this page?".to_owned(),
            site: "localhost:3000".to_owned(),
        }));
        harness.run_ok();
        harness.get_by_label("Leave this page?");
        harness.key_press(egui::Key::Escape);
        harness.run_ok();
        assert_eq!(*page.answers.borrow(), vec![DialogAnswer::Cancel]);
        assert!(harness.query_by_label("Leave this page?").is_none());
    }

    #[test]
    fn a_popup_the_page_opens_shows_in_a_tab_that_closes_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let page = FakePage::default();
        let mut harness = browser_on(&page, dir.path());
        let popup = FakePage::default();
        page.popups.borrow_mut().push(popup.clone());
        harness.run_ok();
        assert_eq!(browser_tabs(&harness), 2);
        popup.closed.set(true);
        harness.run_ok();
        assert_eq!(browser_tabs(&harness), 1);
        assert!(harness.state().shows_browser());
    }

    #[test]
    fn a_cmd_clicked_link_opens_a_tab_behind_the_shown_one() {
        let dir = tempfile::tempdir().unwrap();
        let page = FakePage {
            title: "Admin",
            ..FakePage::default()
        };
        let mut harness = browser_on(&page, dir.path());
        let docs = FakePage {
            title: "Docs",
            ..FakePage::default()
        };
        page.background_links.borrow_mut().push(docs.clone());
        harness.run_ok();
        assert_eq!(browser_tabs(&harness), 2);
        let key = harness.state().active_repo_key().unwrap();
        assert_eq!(harness.state().caches.browsers[&key].shown_title(), "Admin");
        assert!(
            docs.placed.get().is_none(),
            "the new tab's page stays hidden"
        );
    }

    #[test]
    fn clicking_a_file_address_replaces_the_whole_url_while_the_page_has_focus() {
        let dir = tempfile::tempdir().unwrap();
        let url = "file:///Users/test/My%20Page.html";
        let page = FakePage {
            url: Some(url),
            ..Default::default()
        };
        let mut harness = browser_on(&page, dir.path());
        assert!(page.focused.get());
        let address = egui_kittest::kittest::By::new().role(egui::accesskit::Role::TextInput);
        harness.get(address.clone().value(url)).click();
        harness.run_ok();
        assert!(!page.focused.get());
        harness.event(egui::Event::Text("localhost:5000".into()));
        harness.run_ok();
        harness.get(address.value("localhost:5000"));
    }

    #[test]
    fn tab_menu_duplicates_the_target_and_closes_its_neighbors() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(with_dev_server(dir.path()));
        open_browser(&mut harness);
        for (command, count) in [("Duplicate Tab", 2), ("Close Other Tabs", 1)] {
            harness
                .get_all_by_label("localhost:3000")
                .next()
                .unwrap()
                .click_secondary();
            harness.run_ok();
            harness.get_by_label(command).click();
            harness.run_ok();
            assert_eq!(browser_tabs(&harness), count);
        }
    }

    #[test]
    fn cmd_shift_bracket_switches_back_to_the_server_from_a_new_tab() {
        let dir = tempfile::tempdir().unwrap();
        let page = FakePage {
            title: "Server page",
            ..Default::default()
        };
        let mut harness = browser_on(&page, dir.path());
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::T);
        harness.run_ok();
        harness.get_by_label("Close New tab");
        harness.key_press_modifiers(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::OpenBracket,
        );
        harness.run_ok();
        harness.get_by_label("Close Server page");
    }

    #[test]
    fn cmd_shift_t_restores_the_last_page_after_closing_the_sidebar() {
        let dir = tempfile::tempdir().unwrap();
        let page = FakePage::default();
        let mut harness = browser_on(&page, dir.path());
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
        harness.run_ok();
        assert!(!harness.state().shows_browser());
        harness.key_press_modifiers(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::T,
        );
        harness.run_ok();
        assert!(harness.state().shows_browser());
        assert_eq!(browser_tabs(&harness), 1);
        harness.get(
            egui_kittest::kittest::By::new()
                .role(egui::accesskit::Role::TextInput)
                .value("http://localhost:3000/"),
        );
    }

    #[test]
    fn cmd_l_moves_the_keyboard_from_the_page_to_the_address() {
        let dir = tempfile::tempdir().unwrap();
        let page = FakePage::default();
        let mut harness = browser_on(&page, dir.path());
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
        harness.run_ok();
        harness.event(egui::Event::Text("example.org".into()));
        harness.run_ok();
        harness.get(
            egui_kittest::kittest::By::new()
                .role(egui::accesskit::Role::TextInput)
                .value("example.org"),
        );
    }

    #[test]
    fn cmd_r_right_after_clicking_the_page_reloads_it_not_the_server() {
        let dir = tempfile::tempdir().unwrap();
        let page = FakePage::default();
        let mut app = with_dev_server(dir.path());
        app.web_engine = Some(Box::new(page.clone()));
        let mut harness = harness(app);
        open_browser(&mut harness);
        page.focused.set(false);
        harness.run_ok();
        harness.state_mut().sidebars.git = false;
        page.focused.set(true);
        // Cmd and R in one frame: no frame saw the click before the chord.
        harness.input_mut().modifiers = egui::Modifiers::COMMAND;
        harness.input_mut().events.push(egui::Event::Key {
            key: egui::Key::R,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        });
        harness.run_ok();
        assert_eq!(page.reloads.get(), 1);
        assert!(!harness.state().sidebars.git, "the server must not run");
    }

    #[test]
    fn cmd_w_closes_the_shown_tab_then_the_sidebar_never_the_shell() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = browser_on(&FakePage::default(), dir.path());
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::T);
        harness.run_ok();
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
        harness.run_ok();
        assert_eq!(browser_tabs(&harness), 1);
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
        harness.run_ok();
        assert!(!harness.state().shows_browser());
        assert_eq!(harness.state().pane_count(), 1);
    }

    #[test]
    fn dragging_a_tab_past_another_moves_it_the_shown_one_kept() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(with_dev_server(dir.path()));
        open_browser(&mut harness);
        // The terminals' tab bar has its own New tab, left of the browser's.
        harness
            .get_all_by_label("New tab")
            .max_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
            .unwrap()
            .click();
        harness.run_ok();
        let server_tab = |harness: &egui_kittest::Harness<'_, HelmApp>| {
            harness
                .get_by_role_and_label(egui::accesskit::Role::Button, "localhost:3000")
                .rect()
        };
        let grab = server_tab(&harness).center();
        let past = harness.get_by_label("Close New tab").rect().right_center();
        harness.hover_at(grab);
        harness.drag_at(grab);
        harness.run_ok();
        harness.hover_at(past);
        harness.run_ok();
        harness.drop_at(past);
        harness.run_ok();
        assert!(
            harness.get_by_label("Close New tab").rect().left() < server_tab(&harness).left(),
            "the server's tab now sits after the new one, which stays shown"
        );
    }

    #[test]
    fn the_git_toggle_acts_in_the_graph_until_a_row_is_picked() {
        let dir = tempfile::tempdir().unwrap();
        init_repo_with_commit(dir.path());
        std::fs::write(dir.path().join("new.txt"), "new").unwrap();
        let mut harness = harness(app_in_repo(dir.path()));
        harness.get_by_label("Git Graph").click();
        harness.run_ok();
        assert!(
            harness.state().sidebars.git,
            "entering the graph reveals it"
        );

        harness.get_by_label("Toggle git sidebar").click();
        harness.run_ok();
        assert!(!harness.state().sidebars.git);

        for _ in 0..200 {
            if harness.query_by_label_contains("// WIP").is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            let ctx = harness.ctx.clone();
            harness.state_mut().poll_workers(&ctx);
            harness.step();
        }
        harness.get_by_label_contains("// WIP").click();
        harness.run_ok();
        assert!(
            harness.state().sidebars.git,
            "a picked row shows its detail"
        );
    }

    #[test]
    fn every_sidebar_leaves_the_same_ground_under_it() {
        let dir = tempfile::tempdir().unwrap();
        git2::Repository::init(dir.path()).unwrap();
        let mut app = app_in_repo(dir.path());
        app.sidebars.git = true;
        let mut harness = harness(app);
        open_browser(&mut harness);
        harness.get_by_label("Toggle files sidebar").click();
        harness.run_ok();
        harness.run_ok();

        let bottom = |id: &str| {
            egui::containers::panel::PanelState::load(&harness.ctx, egui::Id::new(id))
                .unwrap_or_else(|| panic!("the {id} sidebar is shown"))
                .rect
                .bottom()
        };
        let window_bottom = bottom("repos");
        for island in ["files", crate::ui::BROWSER_SIDEBAR_ID, "git"] {
            assert_eq!(window_bottom - bottom(island), 10.0, "under {island}");
        }
    }

    #[test]
    fn the_ground_beside_the_browser_grabs_its_resize() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(app_in_repo(dir.path()));
        open_browser(&mut harness);
        let panel_id = egui::Id::new(crate::ui::BROWSER_SIDEBAR_ID);
        let panel = |harness: &egui_kittest::Harness<'_, HelmApp>| {
            egui::containers::panel::PanelState::load(&harness.ctx, panel_id)
                .unwrap()
                .rect
        };
        let before = panel(&harness);
        let grab = egui::pos2(before.left() + 4.0, before.center().y);
        let to = grab - egui::vec2(40.0, 0.0);
        harness.hover_at(grab);
        harness.drag_at(grab);
        harness.run_ok();
        harness.hover_at(to);
        harness.run_ok();
        harness.drop_at(to);
        harness.run_ok();
        let edge = panel(&harness).left();
        assert!(
            (edge - to.x).abs() < 1.0,
            "edge at {edge}, pointer at {}",
            to.x
        );
    }

    // run_ok: the dev server's PTY output keeps requesting repaints on slow runners.
    fn float_browser(harness: &mut egui_kittest::Harness<'static, HelmApp>) {
        harness.get_by_label("More").click();
        harness.run_ok();
        harness.get_by_label("Picture in Picture").click();
        harness.run_ok();
        harness.run_ok();
    }

    fn browser_pip(
        harness: &egui_kittest::Harness<'_, HelmApp>,
    ) -> crate::browser::pip::BrowserPip {
        let app = harness.state();
        app.prefs
            .browser_pip(&app.workspace.active_repo().unwrap().path)
    }

    /// Pressed at `from`, released `by` further, a frame each.
    fn drag_by(
        harness: &mut egui_kittest::Harness<'static, HelmApp>,
        from: egui::Pos2,
        by: egui::Vec2,
    ) {
        harness.hover_at(from);
        harness.drag_at(from);
        harness.run_ok();
        harness.hover_at(from + by);
        harness.run_ok();
        harness.drop_at(from + by);
        harness.run_ok();
    }

    #[test]
    fn picture_in_picture_floats_the_browser_out_of_the_sidebar() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(with_dev_server(dir.path()));
        open_browser(&mut harness);
        float_browser(&mut harness);
        assert!(browser_pip(&harness).floating);
        assert!(harness.state().shows_browser());
        assert!(
            harness.query_by_label("More").is_none(),
            "no sidebar toolbar"
        );
    }

    #[test]
    fn the_panel_bar_docks_the_browser_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(with_dev_server(dir.path()));
        open_browser(&mut harness);
        float_browser(&mut harness);
        harness.get_by_label("Dock").click();
        harness.run_ok();
        harness.run_ok();
        assert!(!browser_pip(&harness).floating);
        harness.get_by_label("More");
    }

    #[test]
    fn dragging_the_bar_moves_the_panel() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(with_dev_server(dir.path()));
        open_browser(&mut harness);
        float_browser(&mut harness);
        let before = browser_pip(&harness).frame.unwrap();
        let grab = egui::pos2(before.x + 40.0, before.y - 13.0);
        drag_by(&mut harness, grab, egui::vec2(-100.0, -50.0));
        let after = browser_pip(&harness).frame.unwrap();
        assert_eq!((after.x, after.y), (before.x - 100.0, before.y - 50.0));
    }

    #[test]
    fn the_top_edge_above_the_bar_resizes_the_panel() {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(with_dev_server(dir.path()));
        open_browser(&mut harness);
        float_browser(&mut harness);
        let before = browser_pip(&harness).frame.unwrap();
        let top_edge = egui::pos2(before.x + before.width / 2.0, before.y - 26.0 + 1.0);
        drag_by(&mut harness, top_edge, egui::vec2(0.0, -40.0));
        let after = browser_pip(&harness).frame.unwrap();
        assert_eq!(
            (after.y, after.height, after.x),
            (before.y - 40.0, before.height + 40.0, before.x)
        );
    }
}

fn ticket_workflow() -> crate::workflow::definition::Workflow {
    use crate::workflow::definition::{Input, InputKind, Step, StepKind, Workflow};
    Workflow {
        name: "Ticket".to_owned(),
        inputs: vec![Input {
            key: "ticket".to_owned(),
            label: "Ticket number".to_owned(),
            default: String::new(),
            kind: InputKind::Text,
        }],
        steps: vec![Step {
            title: "Dev".to_owned(),
            kind: StepKind::Prompt {
                text: "Fix {ticket} on {repo}".to_owned(),
            },
        }],
    }
}

/// One real worktree `api`, workflows `Ticket` (launchable) and `Broken` (no step),
/// and a runner whose `claude` is `script`, logging its argv to `argv.log`.
fn app_with_workflows(tmp: &Path, script: &str) -> HelmApp {
    use std::os::unix::fs::PermissionsExt;
    let repo = tmp.join("api");
    std::fs::create_dir_all(&repo).unwrap();
    let mut ws = Workspace::new();
    ws.add(Repo::new(repo));
    let mut app = HelmApp::with_workspace(ws);
    let broken = crate::workflow::definition::Workflow {
        name: "Broken".to_owned(),
        ..Default::default()
    };
    app.prefs.workflows = vec![ticket_workflow(), broken];
    let claude = tmp.join("claude");
    let log = tmp.join("argv.log");
    let body = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n{script}\n",
        log.display()
    );
    std::fs::write(&claude, body).unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    app.workflows = crate::workflow::runner::WorkflowRunner::new(
        crate::workflow::runner::RunnerConfig {
            claude: claude.display().to_string(),
        },
        || {},
    );
    app
}

fn eventually(mut predicate: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if predicate() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    false
}

#[test]
fn the_palette_offers_only_launchable_workflows() {
    use crate::command_palette::Screen;
    use egui_kittest::kittest::Queryable;
    let tmp = tempfile::tempdir().unwrap();
    let mut harness = palette_harness(app_with_workflows(tmp.path(), "exec cat"), Screen::Commands);
    harness.run();
    harness.get_by_label("Launch workflow").click();
    harness.run();
    harness.get_by_label("Ticket");
    assert!(
        harness.query_by_label("Broken").is_none(),
        "an invalid workflow waits in Preferences"
    );

    let mut harness = palette_harness(app_with(&["a"]), Screen::Commands);
    harness.run();
    assert!(
        harness.query_by_label("Launch workflow").is_none(),
        "no workflow, no command"
    );
}

#[test]
fn launching_opens_a_named_tab_running_claude_on_the_rendered_first_step() {
    use crate::command_palette::Screen;
    use egui_kittest::kittest::Queryable;
    let tmp = tempfile::tempdir().unwrap();
    let mut harness = palette_harness(
        app_with_workflows(tmp.path(), "exec cat"),
        Screen::Workflows,
    );
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert!(matches!(
        harness.state().modal,
        Some(Modal::LaunchWorkflow(_))
    ));
    harness.run();
    harness
        .get_by(|n| format!("{:?}", n.role()) == "TextInput")
        .type_text("BAPS-1");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    let app = harness.state();
    assert!(app.modal.is_none());
    assert_eq!(
        app.workspace.tab_titles(),
        Some(vec!["Tab 1".to_owned(), "Ticket".to_owned()])
    );
    assert_eq!(app.workflow_tabs.len(), 1);
    let log = tmp.path().join("argv.log");
    assert!(eventually(|| std::fs::read_to_string(&log)
        .unwrap_or_default()
        .contains("Fix BAPS-1 on api")));
}

/// The full page over a live `cat` pane, with `workflow`'s inputs modal open.
fn launch_modal_page(
    tmp: &Path,
    workflow: crate::workflow::definition::Workflow,
) -> egui_kittest::Harness<'static, HelmApp> {
    let mut app = app_with_workflows(tmp, "exec cat");
    let key = key_of(&app.workspace, 0, 0);
    let pane = Pane::from_command(portable_pty::CommandBuilder::new("cat"), 24, 80, || {}).unwrap();
    let mut panes = Panes::new();
    panes.insert(PaneId(0), TerminalState::Live(Box::new(pane)));
    app.caches.panes.insert(key, panes);
    app.modal = Some(Modal::LaunchWorkflow(LaunchForm::new(workflow)));
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(900.0, 700.0))
        .build_ui_state(
            |ui, app: &mut HelmApp| {
                let ctx = ui.ctx().clone();
                app.render_page(ui, theme::Palette::dark(), TermPalette::dark(), &ctx, false);
                app.render_modals(ui, theme::Palette::dark(), &ctx);
            },
            app,
        );
    harness.run();
    harness.run();
    harness
}

fn type_into_focus(harness: &mut egui_kittest::Harness<'_, HelmApp>, text: &str) {
    harness.event(egui::Event::Text(text.to_owned()));
    harness.run();
}

/// `step`, not `run`: once launched, the strip's pinwheel repaints for ever.
fn press(harness: &mut egui_kittest::Harness<'_, HelmApp>, key: egui::Key) {
    harness.key_press(key);
    harness.step();
    harness.step();
}

fn launched_with(tmp: &Path, prompt: &str) -> bool {
    let log = tmp.join("argv.log");
    eventually(|| {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .contains(prompt)
    })
}

#[test]
fn the_launch_modal_completes_from_the_keyboard_over_a_live_terminal() {
    use crate::workflow::definition::{Input, InputKind, Step, StepKind, Workflow};
    let tmp = tempfile::tempdir().unwrap();
    let input = |key: &str, kind| Input {
        key: key.to_owned(),
        label: key.to_owned(),
        default: String::new(),
        kind,
    };
    let workflow = Workflow {
        name: "Ship".to_owned(),
        inputs: vec![
            input("ticket", InputKind::Text),
            input("note", InputKind::Text),
            input(
                "env",
                InputKind::Select {
                    options: vec!["dev".to_owned(), "prod".to_owned()],
                },
            ),
        ],
        steps: vec![Step {
            title: "Dev".to_owned(),
            kind: StepKind::Prompt {
                text: "{ticket} {note} {env}".to_owned(),
            },
        }],
    };
    let mut harness = launch_modal_page(tmp.path(), workflow);
    type_into_focus(&mut harness, "BAPS-1");
    press(&mut harness, egui::Key::Enter);
    type_into_focus(&mut harness, "urgent");
    press(&mut harness, egui::Key::Tab);
    press(&mut harness, egui::Key::Enter);
    press(&mut harness, egui::Key::ArrowDown);
    press(&mut harness, egui::Key::Enter);
    press(&mut harness, egui::Key::Tab);
    press(&mut harness, egui::Key::Tab);
    press(&mut harness, egui::Key::Enter);

    assert!(harness.state().modal.is_none(), "launched");
    assert!(launched_with(tmp.path(), "BAPS-1 urgent prod"));
}

#[test]
fn a_field_letting_go_of_the_focus_leaves_the_terminal_behind_the_modal() {
    let tmp = tempfile::tempdir().unwrap();
    let mut harness = launch_modal_page(tmp.path(), ticket_workflow());
    press(&mut harness, egui::Key::Enter);
    press(&mut harness, egui::Key::Tab);
    type_into_focus(&mut harness, "BAPS-1");
    press(&mut harness, egui::Key::Enter);

    assert!(harness.state().modal.is_none(), "launched");
    assert!(launched_with(tmp.path(), "Fix BAPS-1 on api"));
}

#[test]
fn an_exited_claude_stops_its_run_and_closing_the_tab_forgets_it() {
    use crate::workflow::run::RunState;
    let tmp = tempfile::tempdir().unwrap();
    let mut app = app_with_workflows(tmp.path(), "exit 0");
    let ctx = egui::Context::default();
    let values = std::collections::BTreeMap::from([("ticket".to_owned(), "BAPS-1".to_owned())]);
    app.launch_workflow(&ticket_workflow(), &values, &ctx);
    let run = app.workflow_tabs.values().next().unwrap().run.clone();

    assert!(eventually(|| {
        app.reconcile_workflow_runs();
        app.workflows.snapshot(&run).unwrap().state() == RunState::Stopped
    }));
    assert!(app.close_active_tab(1));
    app.reconcile_workflow_runs();
    assert!(app.workflow_tabs.is_empty());
    assert!(app.workflows.snapshot(&run).is_none());
}

/// A launched `Ticket` run (one prompt step) on `api`, its id returned.
fn launched_ticket(tmp: &Path) -> (HelmApp, String) {
    let mut app = app_with_workflows(tmp, "exec cat");
    let values = std::collections::BTreeMap::from([("ticket".to_owned(), "BAPS-1".to_owned())]);
    app.launch_workflow(&ticket_workflow(), &values, &egui::Context::default());
    let run = app.workflow_tabs.values().next().unwrap().run.clone();
    (app, run)
}

#[test]
fn the_palette_offers_the_workflow_command_the_run_state_allows() {
    use crate::command_palette::Screen;
    use crate::workflow::hooks::Hook;
    use crate::workflow::run::RunState;
    use egui_kittest::kittest::Queryable;
    let tmp = tempfile::tempdir().unwrap();
    let (app, run) = launched_ticket(tmp.path());
    let mut harness = palette_harness(app, Screen::Commands);
    let offered = |harness: &egui_kittest::Harness<'static, HelmApp>| {
        ["Continue workflow", "Next workflow step", "Stop workflow"]
            .into_iter()
            .filter(|label| harness.query_by_label(label).is_some())
            .collect::<Vec<_>>()
    };
    harness.run();
    assert_eq!(offered(&harness), vec!["Stop workflow"]);

    let unmarked = Hook::Stop {
        turn: "t1".to_owned(),
        last_message: Some("Which ticket?".to_owned()),
    };
    harness.state().workflows.deliver(&run, unmarked);
    harness.run();
    assert_eq!(
        offered(&harness),
        vec!["Next workflow step", "Stop workflow"]
    );

    harness.get_by_label("Next workflow step").click();
    harness.run();
    let app = harness.state();
    assert_eq!(
        app.workflows.snapshot(&run).unwrap().state(),
        RunState::Done
    );
}

#[test]
fn dismissing_a_finished_run_drops_its_strip_but_keeps_the_tab() {
    use crate::ui::workflow_strip::StripAction;
    let tmp = tempfile::tempdir().unwrap();
    let (mut app, run) = launched_ticket(tmp.path());
    let key = app.active_pane_key().unwrap();
    app.apply_workflow_strip(&key, StripAction::Stop);
    assert!(
        super::workflow::workflow_strip_view(&app.workflow_tabs, &app.workflows, &key).is_some()
    );

    app.apply_workflow_strip(&key, StripAction::Dismiss);
    assert!(
        super::workflow::workflow_strip_view(&app.workflow_tabs, &app.workflows, &key).is_none()
    );
    assert!(app.workflows.snapshot(&run).is_none());
    assert!(
        app.caches.panes.contains_key(&key),
        "Claude stays open in its tab"
    );
}

#[test]
fn a_workflow_made_in_preferences_lands_in_the_prefs_the_palette_reads() {
    use egui_kittest::kittest::Queryable;
    let mut app = app_with(&["a"]);
    app.preferences_section = PreferencesSection::Workflows;
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1100.0, 800.0))
        .build_ui_state(
            |ui, app: &mut HelmApp| {
                let ctx = ui.ctx().clone();
                app.render_preferences(ui, theme::Palette::dark(), &ctx);
            },
            app,
        );
    harness.run_steps(2);
    harness
        .get_by_label(crate::ui::workflow_editor::NEW_WORKFLOW_LABEL)
        .click();
    harness.run_steps(2);

    let names: Vec<&str> = harness
        .state()
        .prefs
        .workflows
        .iter()
        .map(|w| w.name.as_str())
        .collect();
    assert_eq!(names, ["New workflow"]);
}

/// A `cat` pane whose Claude Code sent its `SessionStart`, on screen in the full page.
fn claude_pane_page(open_claude_in_chat: bool) -> egui_kittest::Harness<'static, HelmApp> {
    claude_pane_page_with(open_claude_in_chat, |_, _| {}).0
}

/// `hooks` delivers more of the session's hooks to its pane, by uid.
fn claude_pane_page_with(
    open_claude_in_chat: bool,
    hooks: impl FnOnce(&crate::conversation::store::Conversations, u64),
) -> (
    egui_kittest::Harness<'static, HelmApp>,
    crate::terminal::pane::PaneHandle,
) {
    agent_pane_page("claude", |app, uid| {
        app.open_claude_in_chat = open_claude_in_chat;
        app.conversations.deliver(
            uid.get(),
            &serde_json::json!({
                "hook_event_name": "SessionStart",
                "session_id": "session",
                "cwd": "/tmp",
                "source": "startup",
            }),
        );
        hooks(&app.conversations, uid.get());
    })
}

/// A `cat` pane the agent watcher sees running `agent`, on screen in the full
/// page; `setup` gives the app what else that agent told.
fn agent_pane_page(
    agent: &'static str,
    setup: impl FnOnce(&mut HelmApp, crate::terminal::pane::PaneUid),
) -> (
    egui_kittest::Harness<'static, HelmApp>,
    crate::terminal::pane::PaneHandle,
) {
    let pane = Pane::from_command(portable_pty::CommandBuilder::new("cat"), 24, 80, || {}).unwrap();
    page_on(pane, agent, setup)
}

/// The same around another `pane`.
fn page_on(
    pane: Pane,
    agent: &'static str,
    setup: impl FnOnce(&mut HelmApp, crate::terminal::pane::PaneUid),
) -> (
    egui_kittest::Harness<'static, HelmApp>,
    crate::terminal::pane::PaneHandle,
) {
    let mut app = app_with(&["a"]);
    let key = key_of(&app.workspace, 0, 0);
    setup(&mut app, pane.uid());
    app.agent_readings.panes.insert(
        pane.uid(),
        crate::agent_watch::watcher::PaneReading {
            agent: Some(agent),
            badge: crate::agent_watch::AgentBadge::Idle,
            turn: None,
            agent_started: Some(std::time::UNIX_EPOCH),
        },
    );
    let handle = pane.handle();
    let mut panes = Panes::new();
    panes.insert(PaneId(0), TerminalState::Live(Box::new(pane)));
    app.caches.panes.insert(key, panes);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(900.0, 700.0))
        .build_ui_state(
            |ui, app: &mut HelmApp| {
                let ctx = ui.ctx().clone();
                app.handle_keys(&ctx);
                app.render_page(ui, theme::Palette::dark(), TermPalette::dark(), &ctx, false);
                app.render_modals(ui, theme::Palette::dark(), &ctx);
            },
            app,
        );
    let _ = harness.run_ok();
    (harness, handle)
}

fn shows_empty_claude_chat(harness: &egui_kittest::Harness<'static, HelmApp>) -> bool {
    use egui_kittest::kittest::Queryable;
    harness.query_by_label("Claude Code").is_some()
}

#[test]
fn an_empty_chat_names_the_project_and_branch_it_works_in() {
    use egui_kittest::kittest::Queryable;
    let mut harness = claude_pane_page(true);
    let app = harness.state_mut();
    let key = app.caches.keys[0].clone();
    app.caches.branch_labels.insert(key, "main".to_owned());
    harness.run();

    assert!(harness.query_by_label("a · main").is_some());
}

#[test]
fn open_claude_in_chat_shows_a_new_session_as_its_chat() {
    let mut harness = claude_pane_page(true);
    assert!(shows_empty_claude_chat(&harness));

    harness.hover_at(egui::pos2(450.0, 350.0));
    harness.run();
    other_view_segment(&harness, "Terminal").click();
    harness.run();

    assert!(!shows_empty_claude_chat(&harness));
}

/// The Chat ⇄ Terminal switch's segment for the view not shown, apart from a tab
/// of that name.
fn other_view_segment<'h>(
    harness: &'h egui_kittest::Harness<'static, HelmApp>,
    label: &'h str,
) -> egui_kittest::Node<'h> {
    use egui_kittest::kittest::{NodeT, Queryable};
    harness
        .query_all_by_label(label)
        .find(|node| node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::False))
        .expect("the switch's segment")
}

/// The pane's switch, hovered: its Chat segment, named after why it is disabled.
fn disabled_chat_segment(
    harness: &mut egui_kittest::Harness<'static, HelmApp>,
    reason: &str,
) -> bool {
    use egui_kittest::kittest::{NodeT, Queryable};
    harness.hover_at(egui::pos2(450.0, 350.0));
    harness.run();
    harness
        .query_by_label(reason)
        .is_some_and(|segment| segment.accesskit_node().is_disabled())
}

#[test]
fn a_codex_bound_to_no_thread_disables_chat_and_says_why() {
    let (mut harness, _) = agent_pane_page("codex", |_, _| {});

    assert!(disabled_chat_segment(
        &mut harness,
        "This Codex session has no chat — start `codex` in this pane, outside tmux, screen or ssh"
    ));
}

/// A Codex pane's chat in the middle of a turn, its terminal silent.
fn codex_chat_in_a_turn(dialog: bool) -> egui_kittest::Harness<'static, HelmApp> {
    use crate::conversation::capabilities::Capabilities;
    agent_pane_page("codex", |app, uid| {
        app.open_claude_in_chat = true;
        app.conversations.open_session(
            uid.get(),
            crate::conversation::store::Opened {
                agent: crate::conversation::agent::Agent::Codex,
                capabilities: Capabilities::CODEX_OFF_DAEMON,
                session_id: "s-1".to_owned(),
                cwd: "/repo".into(),
                history: Some(Vec::new()),
                running: true,
                link: std::sync::Arc::new(crate::conversation::link::TerminalOnly),
            },
        );
        if dialog {
            app.agent_readings.dialogs.insert(uid);
        }
    })
    .0
}

#[test]
fn a_codex_silent_in_its_turn_still_works() {
    use egui_kittest::kittest::Queryable;
    let harness = codex_chat_in_a_turn(false);

    assert!(harness
        .query_by_label_contains("Codex is working")
        .is_some());
}

#[test]
fn a_codex_that_asks_in_its_terminal_sends_the_chat_there() {
    use egui_kittest::kittest::Queryable;
    let harness = codex_chat_in_a_turn(true);

    assert!(harness
        .query_by_label_contains("Codex is working")
        .is_none());
    assert!(harness.query_by_label("Codex is waiting for you").is_some());
}

#[test]
fn a_codex_running_its_thread_itself_says_when_its_chat_opens() {
    let chat_of = |rollouts: &[&str]| {
        let rollouts = rollouts.iter().map(PathBuf::from).collect();
        agent_pane_page("codex", |app, uid| {
            let codex = crate::conversation::codex::client::CodexPane {
                processes: Vec::new(),
                started: None,
                reported: None,
                launched_in_process: true,
                rollouts,
            };
            app.agent_readings.codex_panes.insert(uid, codex);
        })
        .0
    };

    assert!(disabled_chat_segment(
        &mut chat_of(&[]),
        "This Codex session opens its chat at its first message"
    ));
    assert!(disabled_chat_segment(
        &mut chat_of(&["rollout-of-an-older-codex.jsonl"]),
        "This Codex session has no chat — start `codex` without `-c` or `--profile`"
    ));
}

#[test]
fn an_agent_still_starting_says_nothing_yet_of_its_chat() {
    let (mut harness, _) = agent_pane_page("codex", |_, _| {});
    for reading in harness.state_mut().agent_readings.panes.values_mut() {
        reading.agent_started = Some(std::time::SystemTime::now());
    }

    assert!(!disabled_chat_segment(
        &mut harness,
        "This Codex session has no chat — start `codex` in this pane, outside tmux, screen or ssh"
    ));
}

#[test]
fn a_claude_chat_left_in_a_pane_now_running_codex_gives_way_to_codex() {
    let (mut harness, _) = agent_pane_page("codex", |app, uid| {
        app.conversations.deliver(
            uid.get(),
            &serde_json::json!({
                "hook_event_name": "SessionStart",
                "session_id": "claude-session",
                "cwd": "/tmp",
                "transcript_path": "/nowhere/session.jsonl",
                "source": "startup",
            }),
        );
    });

    assert!(disabled_chat_segment(
        &mut harness,
        "This Codex session has no chat — start `codex` in this pane, outside tmux, screen or ssh"
    ));
    assert!(!shows_empty_claude_chat(&harness));
}

#[test]
fn a_disabled_chat_segment_keeps_the_terminal() {
    use egui_kittest::kittest::Queryable;
    let reason = "This opencode has no chat — update opencode";
    let (mut harness, _) = agent_pane_page("opencode", |app, uid| {
        app.conversations.mark_no_chat(
            uid.get(),
            crate::conversation::agent::NoChat::OpencodeOutdated,
        );
    });
    assert!(disabled_chat_segment(&mut harness, reason));

    harness.get_by_label(reason).click();
    harness.run();

    assert!(harness.query_by_label("opencode").is_none());
}

#[test]
fn a_pane_without_an_agent_has_no_view_switch() {
    let (mut harness, _) = agent_pane_page("codex", |_, _| {});
    harness.state_mut().agent_readings.panes.clear();

    assert!(!disabled_chat_segment(
        &mut harness,
        "This Codex session has no chat — start `codex` in this pane, outside tmux, screen or ssh"
    ));
}

#[test]
fn the_view_switch_stays_put_from_chat_to_terminal() {
    let mut harness = claude_pane_page(true);
    harness.hover_at(egui::pos2(450.0, 350.0));
    harness.run();
    let terminal_on_chat = other_view_segment(&harness, "Terminal").rect();

    other_view_segment(&harness, "Terminal").click();
    harness.run();
    harness.hover_at(egui::pos2(450.0, 350.0));
    harness.run();

    assert!(!shows_empty_claude_chat(&harness));
    let chat_on_terminal = other_view_segment(&harness, "Chat").rect();
    assert_eq!(chat_on_terminal.right(), terminal_on_chat.left());
    assert_eq!(chat_on_terminal.top(), terminal_on_chat.top());
}

#[test]
fn a_split_tab_titles_its_panes_and_holds_their_view_switch_in_the_title() {
    use crate::ui::pane_header::PANE_HEADER_H;
    use egui_kittest::kittest::Queryable;
    let mut harness = claude_pane_page(true);
    let app = harness.state_mut();
    let (repo, tab) = key_of(&app.workspace, 0, 0);
    let entry = agent_entry(app, 0, 0, ("claude", AgentBadge::Working));
    app.caches.agents = vec![entry];
    app.workspace
        .refresh_auto_names(tab, [(PaneId(0), "Fix the login redirect".to_owned())]);
    let title = "Fix the login redirect · agent working";
    harness.run_steps(2);
    assert_eq!(
        harness.query_all_by_label(title).count(),
        1,
        "only its tab names a lone pane"
    );

    let layout = harness.state_mut().workspace.active_layout_mut().unwrap();
    let added = layout.split(Orient::Vertical);
    let panes = harness.state_mut().caches.panes.get_mut(&(repo, tab));
    panes
        .unwrap()
        .insert(added, TerminalState::Failed("stub".to_owned()));
    harness.run_steps(2);

    let header = harness.get_by_label(title).rect();
    assert_eq!(header.height(), PANE_HEADER_H);
    harness.hover_at(header.center() + egui::vec2(0.0, 200.0));
    harness.run_steps(2);
    let switch = other_view_segment(&harness, "Terminal").rect();
    assert!(
        header.contains_rect(switch),
        "the switch sits in the title line, got {switch} in {header}"
    );
}

#[test]
fn the_model_and_effort_can_be_switched_before_the_first_answer() {
    use egui_kittest::kittest::Queryable;
    let harness = claude_pane_page(true);

    assert!(harness.query_by_label("Model").is_some());
}

#[test]
fn the_chat_names_the_model_and_effort_before_the_first_message() {
    use egui_kittest::kittest::Queryable;
    let (harness, _) = claude_pane_page_with(true, |conversations, pane| {
        conversations.deliver(
            pane,
            &serde_json::json!({
                "hook_event_name": "SessionStart",
                "session_id": "session",
                "cwd": "/tmp",
                "transcript_path": "/nowhere/.claude/projects/-tmp/session.jsonl",
                "source": "startup",
                "model": "claude-opus-5-5",
                "effort": {"level": "xhigh"},
            }),
        );
    });

    assert!(harness.query_by_label("Opus 5.5, xhigh").is_some());
}

#[test]
fn a_pane_on_its_chat_shows_its_chat_on_the_agents_wall() {
    let mut harness = claude_pane_page(true);
    let app = harness.state_mut();
    app.caches.agents = vec![agent_entry(app, 0, 0, ("claude", AgentBadge::Idle))];
    app.central_mode = CentralMode::Agents;
    harness.run();

    assert!(shows_empty_claude_chat(&harness));
}

#[test]
fn cmd_shift_c_on_the_agents_wall_toggles_the_selected_agent_not_the_active_tab() {
    let mut harness = claude_pane_page(true);
    let app = harness.state_mut();
    app.caches.agents = vec![agent_entry(app, 0, 0, ("claude", AgentBadge::Idle))];
    app.central_mode = CentralMode::Agents;
    app.workspace.add_tab();
    harness.run();

    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::C,
    );
    harness.run();

    assert!(!shows_empty_claude_chat(&harness));
}

#[test]
fn without_open_claude_in_chat_the_pane_keeps_its_terminal_until_toggled() {
    let mut harness = claude_pane_page(false);
    assert!(!shows_empty_claude_chat(&harness));

    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::C,
    );
    harness.run();

    assert!(shows_empty_claude_chat(&harness));
}

#[test]
fn a_hovered_terminal_with_a_chat_switches_to_it() {
    use egui_kittest::kittest::Queryable;
    let mut harness = claude_pane_page(false);
    assert!(harness.query_by_label("Chat").is_none());

    harness.hover_at(egui::pos2(450.0, 350.0));
    harness.run();
    harness.get_by_label("Chat").click();
    harness.run();

    assert!(shows_empty_claude_chat(&harness));
}

fn deliver_hook(harness: &mut egui_kittest::Harness<'static, HelmApp>, hook: serde_json::Value) {
    let pane = harness.state().focused_pane_uid().unwrap().get();
    harness.state().conversations.deliver(pane, &hook);
    harness.run();
}

fn session_end(session_id: &str, reason: &str) -> serde_json::Value {
    serde_json::json!({
        "hook_event_name": "SessionEnd",
        "session_id": session_id,
        "cwd": "/tmp",
        "reason": reason,
    })
}

fn session_start(session_id: &str, source: &str) -> serde_json::Value {
    serde_json::json!({
        "hook_event_name": "SessionStart",
        "session_id": session_id,
        "cwd": "/tmp",
        "source": source,
    })
}

#[test]
fn claude_exiting_brings_the_terminal_back_and_its_next_run_opens_in_chat() {
    let mut harness = claude_pane_page(true);

    deliver_hook(&mut harness, session_end("session", "prompt_input_exit"));
    assert!(!shows_empty_claude_chat(&harness));

    deliver_hook(&mut harness, session_start("next", "startup"));
    harness.run();
    assert!(shows_empty_claude_chat(&harness));
}

#[test]
fn a_clear_keeps_the_pane_on_its_chat() {
    let mut harness = claude_pane_page(true);

    deliver_hook(&mut harness, session_end("session", "clear"));
    deliver_hook(&mut harness, session_start("cleared", "clear"));

    assert!(shows_empty_claude_chat(&harness));
}

#[test]
fn allow_in_the_chat_releases_the_waiting_hook_with_its_decision() {
    use crate::conversation::store::Delivery;
    use egui_kittest::kittest::Queryable;
    let mut decision = None;
    let (mut harness, _) = claude_pane_page_with(true, |conversations, pane| {
        let delivery = conversations.deliver(
            pane,
            &serde_json::json!({
                "hook_event_name": "PermissionRequest",
                "session_id": "session",
                "cwd": "/tmp",
                "tool_name": "Bash",
                "tool_input": {"command": "ls"},
            }),
        );
        if let Delivery::Wait {
            decision: receiver, ..
        } = delivery
        {
            decision = Some(receiver);
        }
    });

    harness.get_by_label("Allow").click();
    harness.run();

    let decision = decision
        .expect("the hook waits")
        .try_recv()
        .unwrap()
        .unwrap();
    assert_eq!(
        decision["hookSpecificOutput"]["decision"]["behavior"],
        "allow"
    );
}

#[test]
fn a_message_sent_from_the_chat_is_typed_into_the_pane() {
    let (mut harness, pane) = claude_pane_page_with(true, |_, _| {});
    harness.event(egui::Event::Text("hello from the chat".to_owned()));
    harness.run();

    harness.key_press(egui::Key::Enter);
    harness.run();

    assert!(eventually(|| {
        let term = pane.grid();
        let term = term.lock();
        crate::terminal::emu::tail_text(&term, 24)
            .iter()
            .any(|line| line.contains("hello from the chat"))
    }));
}

#[test]
fn esc_in_the_chat_interrupts_a_turn_whose_terminal_is_silent() {
    use crate::agent_watch::claude_session::TurnStatus;
    let (mut harness, pane) = claude_pane_page_with(true, |conversations, pane| {
        conversations.deliver(
            pane,
            &serde_json::json!({
                "hook_event_name": "UserPromptSubmit",
                "session_id": "session",
                "cwd": "/tmp",
                "prompt": "go",
            }),
        );
    });
    for reading in harness.state_mut().agent_readings.panes.values_mut() {
        reading.turn = Some(TurnStatus::Running);
    }
    harness.run_steps(2);

    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);

    assert!(eventually(|| {
        let term = pane.grid();
        let term = term.lock();
        crate::terminal::emu::tail_text(&term, 24)
            .iter()
            .any(|line| line.contains("^["))
    }));
}

#[test]
fn a_shell_command_sent_from_the_chat_is_typed_and_shows_in_the_feed() {
    use egui_kittest::kittest::Queryable;
    let (mut harness, pane) = claude_pane_page_with(true, |_, _| {});
    harness.event(egui::Event::Text("!echo shell-42".to_owned()));
    harness.run();

    harness.key_press(egui::Key::Enter);
    harness.run();
    harness.run();

    assert!(eventually(|| {
        let term = pane.grid();
        let term = term.lock();
        crate::terminal::emu::tail_text(&term, 24)
            .iter()
            .any(|line| line.contains("!echo shell-42"))
    }));
    assert!(harness.query_by_label_contains("! echo shell-42").is_some());
}

#[test]
fn an_at_word_in_the_chat_completes_a_file_of_the_session_s_folder() {
    use egui_kittest::kittest::Queryable;
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    std::fs::create_dir_all(tmp.path().join("src")).unwrap();
    std::fs::write(tmp.path().join("src/main.rs"), "fn main() {}").unwrap();
    let cwd = tmp.path().to_owned();
    let (mut harness, pane) = claude_pane_page_with(true, |conversations, pane| {
        conversations.deliver(
            pane,
            &serde_json::json!({
                "hook_event_name": "SessionStart",
                "session_id": "in-repo",
                "cwd": cwd,
                "source": "startup",
            }),
        );
    });
    harness.event(egui::Event::Text("explain @m".to_owned()));
    let listed = eventually(|| {
        harness.run();
        harness.query_by_label("main.rs").is_some()
    });

    let mut steady = true;
    for letter in ["a", "i"] {
        harness.event(egui::Event::Text(letter.to_owned()));
        for _ in 0..3 {
            harness.step();
            steady &= harness.query_by_label("main.rs").is_some();
        }
    }
    harness.key_press(egui::Key::Enter);
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert!(listed, "the folder's file is listed");
    assert!(steady, "the list holds through each letter typed");
    assert!(eventually(|| {
        let term = pane.grid();
        let term = term.lock();
        crate::terminal::emu::tail_text(&term, 24)
            .iter()
            .any(|line| line.contains("explain @src/main.rs"))
    }));
}

// --- Agent actions in the PR cockpit (M-PRActions) ---------------------------

/// The cockpit on one GitHub PR (`feature` → `main`) whose project sits in the
/// workspace, checked out on the PR's branch, with an agent that takes a prompt.
fn app_on_a_checked_out_pr(tmp: &Path) -> HelmApp {
    let root = tmp.join("web");
    std::fs::create_dir_all(&root).unwrap();
    init_repo_with_commit(&root);
    git2::Repository::open(&root)
        .unwrap()
        .remote("origin", "git@github.com:acme/web.git")
        .unwrap();
    let mut ws = Workspace::new();
    ws.add(Repo::new(root.clone()));
    let mut app = HelmApp::with_workspace(ws);
    app.agents = vec![Agent {
        prompt_command: "/bin/echo \"$HELM_PROMPT\"".to_owned(),
        ..Agent::new("Echo", "/bin/echo")
    }];
    app.review_agent = ReviewSettings {
        agent: "Echo".to_owned(),
        ..ReviewSettings::default()
    };
    app.caches
        .branch_labels
        .insert(RepoKey::of(&root), "feature".to_owned());
    app.pr_cache.pull_requests = vec![github_pr("acme/web", 7)];
    app.pr_forge_roots = app.forge_roots();
    app.central_mode = CentralMode::PullRequests;
    app
}

fn launch_on_row(
    task: crate::ui::pull_requests_view::AgentTask,
) -> crate::ui::pull_requests_view::AgentAction {
    use crate::ui::pull_requests_view::{AgentAction, AgentLaunch, PrTarget};
    AgentAction::Launch(AgentLaunch {
        target: PrTarget::Row(0),
        task,
        agent: None,
    })
}

fn comment_on(path: &str, resolved: bool) -> crate::pull_requests::model::PrComment {
    crate::pull_requests::model::PrComment {
        author: "reviewer".to_owned(),
        body: "rework this".to_owned(),
        path: Some(path.to_owned()),
        old_lineno: None,
        new_lineno: Some(3),
        id: Some(1),
        parent_id: None,
        context: None,
        created_at: String::new(),
        resolved,
        thread_id: None,
    }
}

/// Caches the row PR's review surface, its detail carrying `comments` once loaded.
fn cache_review_of_the_row_pr(
    app: &mut HelmApp,
    comments: Option<Vec<crate::pull_requests::model::PrComment>>,
) -> crate::pull_requests::runner::PrReviewKey {
    let pr = app.pr_cache.pull_requests[0].clone();
    let key = crate::pull_requests::runner::PrReviewKey::of(&pr);
    let root = app.workspace.repo(0).unwrap().path.clone();
    let mut review = seed_review(&key, &pr, &root);
    review.comments_loading = comments.is_none();
    review.detail = comments.map(detail_with);
    app.pr_reviews.insert(key.clone(), review);
    app.pr_review_lru.touch(key.clone());
    key
}

fn detail_with(
    comments: Vec<crate::pull_requests::model::PrComment>,
) -> crate::pull_requests::model::PrDetail {
    crate::pull_requests::model::PrDetail {
        body: String::new(),
        comments,
        check_runs: Vec::new(),
        commits: Vec::new(),
        created_at: String::new(),
    }
}

#[test]
fn a_row_review_starts_the_agent_in_a_tab_behind_the_cockpit() {
    use crate::ui::pull_requests_view::AgentTask;
    let tmp = tempfile::tempdir().unwrap();
    let mut app = app_on_a_checked_out_pr(tmp.path());
    let ctx = egui::Context::default();

    app.apply_pr_agent_action(launch_on_row(AgentTask::Review), &ctx);

    assert_eq!(app.central_mode, CentralMode::PullRequests);
    assert_eq!(app.workspace.active_tab(), Some(0));
    assert_eq!(app.workspace.tab_titles().unwrap(), ["Tab 1", "Echo"]);
    let agent_tab = key_of(&app.workspace, 0, 1);
    assert!(matches!(
        app.caches
            .panes
            .get(&agent_tab)
            .and_then(|panes| panes.values().next()),
        Some(TerminalState::Live(_))
    ));
    assert!(app.pending_pr_asks.is_empty());
}

#[test]
fn send_to_agent_from_the_surface_leaves_the_cockpit_for_the_agent_tab() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = app_on_a_checked_out_pr(tmp.path());
    app.pr_active = Some(cache_review_of_the_row_pr(&mut app, Some(Vec::new())));
    let ctx = egui::Context::default();

    app.ask_review_agent_on_pr(&ctx);

    assert_eq!(app.central_mode, CentralMode::Terminal);
    assert_eq!(app.workspace.active_tab(), Some(1));
}

#[test]
fn address_comments_waits_for_the_pr_comments_before_starting_the_agent() {
    use crate::ui::pull_requests_view::AgentTask;
    let tmp = tempfile::tempdir().unwrap();
    let mut app = app_on_a_checked_out_pr(tmp.path());
    let key = cache_review_of_the_row_pr(&mut app, None);
    let ctx = egui::Context::default();

    app.apply_pr_agent_action(launch_on_row(AgentTask::AddressComments), &ctx);
    assert_eq!(app.workspace.tab_count(), Some(1));

    let review = app.pr_reviews.get_mut(&key).unwrap();
    review.detail = Some(detail_with(vec![comment_on("src/a.rs", false)]));
    review.comments_loading = false;
    app.resume_pending_pr_asks(&ctx);

    assert_eq!(app.workspace.tab_count(), Some(2));
    assert!(app.pending_pr_asks.is_empty());
}

#[test]
fn address_comments_with_no_open_thread_says_so_and_starts_nothing() {
    use crate::ui::pull_requests_view::AgentTask;
    let tmp = tempfile::tempdir().unwrap();
    let mut app = app_on_a_checked_out_pr(tmp.path());
    cache_review_of_the_row_pr(&mut app, Some(vec![comment_on("src/a.rs", true)]));
    let ctx = egui::Context::default();

    app.apply_pr_agent_action(launch_on_row(AgentTask::AddressComments), &ctx);

    assert_eq!(app.workspace.tab_count(), Some(1));
    assert!(app.pending_pr_asks.is_empty());
    let messages: Vec<&str> = app
        .toasts
        .items()
        .iter()
        .map(|toast| toast.message.as_str())
        .collect();
    assert_eq!(messages, ["No open comment to address"]);
}

#[test]
fn a_pr_reads_its_local_state_off_the_worktree_on_its_branch() {
    use crate::pull_requests::model::{LocalState, PullRequest};
    let tmp = tempfile::tempdir().unwrap();
    let mut app = app_on_a_checked_out_pr(tmp.path());
    let worktree = RepoKey::of(&app.workspace.repo(0).unwrap().path);
    app.caches
        .agent_badges
        .insert(worktree, AgentBadge::Working);
    let checked_out = github_pr("acme/web", 7);
    let elsewhere = PullRequest {
        source_branch: "other".to_owned(),
        ..github_pr("acme/web", 8)
    };

    assert_eq!(
        app.pr_local_states(&[checked_out, elsewhere]),
        [
            LocalState {
                checked_out: true,
                agent: AgentBadge::Working,
            },
            LocalState::default(),
        ]
    );
}

#[test]
fn open_agent_jumps_to_the_agent_of_the_pr_worktree() {
    use crate::ui::pull_requests_view::{AgentAction, PrTarget};
    let tmp = tempfile::tempdir().unwrap();
    let mut app = app_on_a_checked_out_pr(tmp.path());
    let (_, pane_id) = app.workspace.append_tab(0).unwrap();
    let mut reviewing = agent_entry(&app, 0, pane_id.0, ("claude", AgentBadge::Done));
    reviewing.tab_id = app.workspace.tab_id(0, 1).unwrap();
    app.caches.agents = vec![reviewing];
    let ctx = egui::Context::default();

    app.apply_pr_agent_action(AgentAction::Open(PrTarget::Row(0)), &ctx);

    assert_eq!(app.central_mode, CentralMode::Terminal);
    assert_eq!(app.workspace.active_tab(), Some(1));
}

#[test]
fn a_worktree_made_for_a_background_ask_stays_behind_the_cockpit() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = app_on_a_checked_out_pr(tmp.path());
    let root = app.workspace.repo(0).unwrap().path.clone();
    let repo = git2::Repository::open(&root).unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("pr-branch", &head, false).unwrap();
    app.pending_pr_asks.push(PendingPrAsk {
        root: root.clone(),
        branch: "pr-branch".to_owned(),
        ask: PrAsk {
            prompt: AskPrompt::Ready("review".to_owned()),
            command: "/bin/echo \"$HELM_PROMPT\"".to_owned(),
            agent: "Echo".to_owned(),
            foreground: false,
        },
        worktree_path: None,
    });
    let ctx = egui::Context::default();

    let source = crate::git::worktree::CreateSource::Existing("pr-branch".to_owned());
    app.request_create_worktree(root, source, None, None, &ctx);
    for _ in 0..500 {
        app.drain_worktree_create(&ctx);
        if app.workspace.len() == 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    app.resume_pending_pr_asks(&ctx);

    assert_eq!(app.workspace.active(), Some(0));
    assert_eq!(app.central_mode, CentralMode::PullRequests);
    assert!(
        app.workspace.tab_id(1, 1).is_some(),
        "the agent got its own tab in the new worktree"
    );
    assert!(app.pending_pr_asks.is_empty());
}

/// Repo `a` with tab 0 split in two panes and tab 1 holding a lone pane tagged
/// `lone`; tab 1 active. Returns the lone pane's agent key.
fn app_with_a_lone_second_tab() -> (HelmApp, (RepoKey, TabId, PaneId)) {
    let mut app = app_with(&["a"]);
    app.workspace
        .active_layout_mut()
        .unwrap()
        .split(Orient::Vertical);
    app.workspace.add_tab();
    app.caches.sync(&app.workspace);
    let (repo, tab) = key_of(&app.workspace, 0, 1);
    app.caches
        .panes
        .insert((repo.clone(), tab), tagged_panes("lone"));
    (app, (repo, tab, PaneId(0)))
}

#[test]
fn a_lone_pane_moved_to_another_tab_keeps_its_terminal_and_its_wall_slot() {
    let (mut app, lone) = app_with_a_lone_second_tab();
    let area = Rect {
        x: 0.0,
        y: 0.0,
        w: 800.0,
        h: 600.0,
    };
    app.agents_wall.active_mut().show(lone.clone(), area);
    app.selected_agent = Some(lone.clone());

    assert!(app.move_pane_to_tab(lone.2, PaneDestination::Tab(0), 0.0));

    let (repo, tab) = key_of(&app.workspace, 0, 0);
    let pane = app.workspace.active_layout().unwrap().focus();
    assert_eq!(app.workspace.tab_count(), Some(1), "the emptied tab closed");
    assert!(
        matches!(
            app.caches.panes.get(&(repo.clone(), tab)).and_then(|p| p.get(&pane)),
            Some(TerminalState::Failed(tag)) if tag == "lone"
        ),
        "the moved pane's terminal survives the close of its old tab"
    );
    let moved = (repo, tab, pane);
    assert!(app.agents_wall.active().shows(&moved));
    assert_eq!(app.selected_agent, Some(moved));
}

#[test]
fn a_workflow_pane_stays_in_its_tab() {
    let (mut app, (repo, tab, pane)) = app_with_a_lone_second_tab();
    app.workflow_tabs.insert(
        (repo, tab),
        workflow::WorkflowTab {
            run: "run".to_owned(),
            pane,
            name: "Ship".to_owned(),
        },
    );

    assert!(!app.move_pane_to_tab(pane, PaneDestination::Tab(0), 0.0));

    assert_eq!(app.workspace.tab_count(), Some(2));
}

fn spawn_from(pane: u64) -> crate::ipc::Request {
    crate::ipc::Request::Spawn(crate::child_session::Spawn {
        pane,
        agent: crate::child_session::ChildAgent::Claude {
            parent: "Parent [a1b2c3]".to_owned(),
            config_dir: None,
        },
        task: "Run the tests".to_owned(),
    })
}

#[test]
fn a_child_session_opens_behind_in_its_parents_worktree() {
    let mut app = app_with(&["a", "b"]);
    let parent = cat_pane();
    let uid = parent.uid().get();
    let mut panes = Panes::new();
    panes.insert(PaneId(0), TerminalState::Live(Box::new(parent)));
    app.caches.panes.insert(key_of(&app.workspace, 1, 0), panes);

    let answer = app.handle_ipc(spawn_from(uid), &egui::Context::default());

    assert_eq!(answer, crate::ipc::Response::Accepted);
    assert_eq!(
        app.workspace.active(),
        Some(0),
        "the Mac stays where it was"
    );
    app.workspace.set_active(1);
    assert_eq!(
        app.workspace.active_tab(),
        Some(0),
        "the child tab is not activated"
    );
    assert_eq!(
        app.workspace.tab_titles().unwrap()[1],
        crate::child_session::TAB_NAME
    );
    let child_tab = app.workspace.tab_id(1, 1).unwrap();
    assert!(app
        .caches
        .panes
        .contains_key(&(app.caches.keys[1].clone(), child_tab)));
}

#[test]
fn a_child_session_needs_a_live_parent_pane() {
    let mut app = app_with(&["a"]);

    let answer = app.handle_ipc(spawn_from(424_242), &egui::Context::default());

    assert!(matches!(answer, crate::ipc::Response::Error { .. }));
    assert_eq!(app.workspace.tab_count(), Some(1));
}

/// An app whose pane `cat` runs a child of pane 7, its session told `events`.
fn app_with_child(
    events: &[crate::conversation::event::FeedEvent],
) -> (
    HelmApp,
    crate::child_session::ChildRef,
    std::sync::mpsc::Receiver<serde_json::Value>,
) {
    use crate::conversation::{agent::Agent, capabilities::Capabilities, link::fake::FakeLink};
    let mut app = app_with(&["a"]);
    let pane = cat_pane();
    let child = crate::child_session::ChildRef {
        pane: 7,
        child: pane.uid().get(),
    };
    let mut panes = Panes::new();
    panes.insert(PaneId(0), TerminalState::Live(Box::new(pane)));
    app.caches.panes.insert(key_of(&app.workspace, 0, 0), panes);
    app.children.add(child);
    let (link, sent) = std::sync::mpsc::channel();
    app.conversations.open_session(
        child.child,
        crate::conversation::store::Opened {
            agent: Agent::Codex,
            capabilities: Capabilities::CODEX,
            session_id: "s-1".to_owned(),
            cwd: "/tmp/a".into(),
            history: Some(Vec::new()),
            running: false,
            link: std::sync::Arc::new(FakeLink(link)),
        },
    );
    for event in events {
        app.conversations.apply(child.child, "s-1", event);
    }
    (app, child, sent)
}

fn send_to(
    app: &mut HelmApp,
    child: crate::child_session::ChildRef,
    message: &str,
) -> crate::ipc::Response {
    let message = message.to_owned();
    let follow_up = crate::child_session::FollowUp { child, message };
    app.handle_ipc(
        crate::ipc::Request::Send(follow_up),
        &egui::Context::default(),
    )
}

fn task_prompt() -> crate::conversation::event::FeedEvent {
    crate::conversation::event::FeedEvent::UserPrompt {
        prompt: "Run the tests".to_owned(),
        images: Vec::new(),
    }
}

#[test]
fn a_child_at_rest_takes_its_parents_next_prompt_once() {
    let events = [task_prompt(), crate::conversation::event::FeedEvent::Stop];
    let (mut app, child, sent) = app_with_child(&events);

    let answer = send_to(&mut app, child, "Now lint");

    assert_eq!(answer, crate::ipc::Response::Accepted);
    assert_eq!(sent.try_recv().unwrap()["send"], "Now lint");
    assert_eq!(app.children.prompts_of(child), Some(2));
    let again = send_to(&mut app, child, "Now format");
    assert!(
        matches!(again, crate::ipc::Response::Error { .. }),
        "the first is not in its chat yet"
    );
}

#[test]
fn a_child_refuses_what_is_not_a_prompt_of_its_parent_at_rest() {
    let events = [task_prompt(), crate::conversation::event::FeedEvent::Stop];
    let (mut app, child, sent) = app_with_child(&events);
    let stranger = crate::child_session::ChildRef { pane: 8, ..child };
    let is_refused = |answer| matches!(answer, crate::ipc::Response::Error { .. });

    assert!(is_refused(send_to(&mut app, stranger, "Now lint")));
    assert!(is_refused(send_to(&mut app, child, "!rm -rf target")));
    app.conversations.tell_dialog(child.child, "s-1", true);
    assert!(
        is_refused(send_to(&mut app, child, "Now lint")),
        "a dialog of its terminal would take it"
    );
    app.conversations.tell_dialog(child.child, "s-1", false);
    app.conversations.apply(child.child, "s-1", &task_prompt());
    assert!(is_refused(send_to(&mut app, child, "Now lint")));

    assert!(sent.try_recv().is_err(), "nothing reached the agent");
}

#[test]
fn a_child_whose_tab_closed_is_forgotten() {
    let (mut app, child, _sent) = app_with_child(&[]);
    assert_eq!(app.children.prompts_of(child), Some(1));

    app.caches.panes.clear();
    app.update_agent_watch(&egui::Context::default());

    assert_eq!(app.children.prompts_of(child), None);
}

/// A session and the hosts it can go to, in the app (specs/hosts.md §2, §9.1).
mod hosts {
    use super::*;
    use crate::agent_watch::claude_session::TurnStatus;
    use crate::app::hosts::HostsPage;
    use crate::host::hosted::HostNews;
    use crate::host::kept::{KeptSession, KeptSessions};
    use crate::host::ssh::Ssh;
    use crate::host::switches::{Leave, Outcome, Position, Switches};
    use crate::host::wire::HostedAgent;
    use crate::host::{Host, RemoteHost};
    use crate::terminal::pane::PaneHandle;
    use crate::ui::host_switch::HostChoice;
    use crate::ui::hosts_preferences::HostsAction;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;

    const ADDRESS: &str = "me@m1.invalid";

    fn m1() -> RemoteHost {
        RemoteHost {
            name: "M1".to_owned(),
            address: ADDRESS.to_owned(),
            ..RemoteHost::default()
        }
    }

    fn deliver(app: &HelmApp, uid: PaneUid, hook: serde_json::Value) {
        app.conversations.deliver(uid.get(), &hook);
    }

    fn session_start(session: &str) -> serde_json::Value {
        json!({
            "hook_event_name": "SessionStart",
            "session_id": session,
            "cwd": "/tmp",
            "source": "startup",
        })
    }

    /// Claude Code just started in a git project, a host known.
    fn new_session(tmp: &Path) -> (Harness<'static, HelmApp>, PaneHandle) {
        let root = tmp.join("web");
        std::fs::create_dir_all(&root).unwrap();
        init_repo_with_commit(&root);
        let mut claude = fake_agent(tmp);
        claude.cwd(&root);
        let pane = Pane::from_command(claude, 24, 80, || {}).unwrap();
        page_on(pane, "claude", |app, uid| {
            app.open_claude_in_chat = true;
            app.prefs.hosts = vec![m1()];
            deliver(app, uid, session_start("first"));
        })
    }

    fn uid_of(app: &HelmApp) -> PaneUid {
        *app.agent_readings.panes.keys().next().unwrap()
    }

    fn uid_in(harness: &Harness<'static, HelmApp>) -> PaneUid {
        uid_of(harness.state())
    }

    fn unanswering_host(tmp: &Path) -> Host {
        let ssh = tmp.join("ssh");
        std::fs::write(&ssh, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
        Host {
            name: "M1".to_owned(),
            ssh: Ssh::through(ssh, "m1"),
            home: tmp.to_owned(),
            folder: tmp.join("host"),
            program: "/usr/bin/true".into(),
        }
    }

    /// The session on its way to a host that takes its time to answer.
    fn on_its_way(tmp: &Path) -> (Harness<'static, HelmApp>, PaneHandle) {
        let (mut harness, pane) = new_session(tmp);
        let leave = Leave {
            host: unanswering_host(tmp),
            entry: tmp.join("web"),
            root: tmp.join("web"),
            large: Vec::new(),
            extra_paths: Vec::new(),
            post_create: None,
        };
        let app = harness.state_mut();
        let panes = app.caches.panes.values().flat_map(HashMap::values);
        for state in panes {
            if let TerminalState::Live(pane) = state {
                app.switches.leave(pane, leave, || {});
                break;
            }
        }
        harness.run_steps(3);
        (harness, pane)
    }

    fn says(harness: &mut Harness<'static, HelmApp>, text: &str) {
        harness.event(egui::Event::Text(text.to_owned()));
        harness.run_steps(3);
        harness.key_press(egui::Key::Enter);
        harness.run_steps(3);
    }

    fn is_typed(pane: &PaneHandle, text: &str) -> bool {
        let term = pane.grid().lock();
        let lines = crate::terminal::emu::tail_text(&term, 24);
        lines.iter().any(|line| line.contains(text))
    }

    fn hook(event: &str) -> serde_json::Value {
        json!({
            "hook_event_name": event,
            "session_id": "first",
            "cwd": "/tmp",
            "prompt": "go",
        })
    }

    fn starts_a_turn(harness: &mut Harness<'static, HelmApp>) {
        let uid = uid_in(harness);
        let app = harness.state_mut();
        deliver(app, uid, hook("UserPromptSubmit"));
        let reading = app.agent_readings.panes.get_mut(&uid).unwrap();
        reading.turn = Some(TurnStatus::Running);
        // The fake agent tells nothing of its turn: what was just read stays.
        (app.agent_watcher, app.last_agent_poll) = (None, f64::INFINITY);
        harness.run_steps(3);
    }

    #[test]
    fn quitting_asks_over_the_preferences_too() {
        let mut app = app_with(&["a"]);
        app.page = Page::Preferences;
        helm_window::App::ask_to_close(&mut app);

        let mut harness = Harness::builder()
            .with_size(egui::vec2(900.0, 700.0))
            .build_ui_state(
                |ui, app: &mut HelmApp| {
                    helm_window::App::ui(app, ui, &helm_window::Frame::headless());
                },
                app,
            );
        harness.run_steps(3);

        harness.get_by_label("Leave them working");
    }

    #[test]
    fn a_session_in_a_turn_says_how_it_moves_first() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut harness, _) = new_session(tmp.path());
        let (uid, ctx) = (uid_in(&harness), harness.ctx.clone());
        starts_a_turn(&mut harness);

        harness
            .state_mut()
            .choose_host(uid, HostChoice::Host(0), &ctx);
        harness.run_steps(3);
        harness.get_by_label("Move this session to M1?");
        harness.get_by_label("When this turn ends").click();
        harness.step();

        // Then what goes along, as for any project.
        assert!(matches!(harness.state().modal, Some(Modal::FirstMove(_))));
    }

    #[test]
    fn a_session_at_rest_with_nothing_in_the_background_moves_at_once() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut harness, _) = new_session(tmp.path());
        let (uid, ctx) = (uid_in(&harness), harness.ctx.clone());
        // What is read of the agent says so a little later.
        starts_a_turn(&mut harness);
        deliver(harness.state(), uid, hook("Stop"));

        let app = harness.state_mut();
        app.choose_host(uid, HostChoice::Host(0), &ctx);

        assert!(matches!(app.modal, Some(Modal::FirstMove(_))));
    }

    #[test]
    fn what_is_sent_to_a_session_that_leaves_after_its_turn_still_reaches_it() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut harness, pane) = on_its_way(tmp.path());
        starts_a_turn(&mut harness);

        says(&mut harness, "one more thing");

        assert!(eventually(|| is_typed(&pane, "one more thing")));
    }

    #[test]
    fn each_new_session_of_a_project_set_to_run_there_goes_once() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut harness, _) = new_session(tmp.path());
        let uid = uid_in(&harness);
        let ctx = harness.ctx.clone();
        let app = harness.state_mut();
        let project = app.project_root_for_index(0).unwrap();
        app.prefs.set_starts_on(&project, Some(ADDRESS.to_owned()));
        // What goes along was never shown for this project: its sheet opens first.
        let goes = |app: &mut HelmApp| {
            app.start_on_hosts(&ctx);
            matches!(app.modal.take(), Some(Modal::FirstMove(_)))
        };

        assert!(goes(app));
        assert!(!goes(app), "it stays once the user kept it here");
        deliver(app, uid, session_start("second"));
        assert!(goes(app));
    }

    #[test]
    fn a_message_sent_on_the_way_waits_and_comes_back_when_the_session_stays() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut harness, pane) = on_its_way(tmp.path());

        says(&mut harness, "hello from the way");
        harness.get_by_label("Next:");
        harness.get_by_label("Reaching M1…").click();
        harness.run_steps(3);

        let position = harness.state().switches.position(uid_in(&harness));
        assert_eq!(position, Position::Here);
        assert!(harness.query_by_label("Next:").is_none());
        assert!(!is_typed(&pane, "hello from the way"));
        harness.key_press(egui::Key::Enter);
        harness.run_steps(3);
        assert!(eventually(|| is_typed(&pane, "hello from the way")));
    }

    /// The app that starts after one that left the session `s1` at work in `entry`.
    fn relaunched(tmp: &Path, entry: PathBuf) -> HelmApp {
        let mut app = app_with(&["web", "api"]);
        let file = tmp.join("sessions.json");
        KeptSessions::in_file(file.clone()).keep(KeptSession {
            host: unanswering_host(tmp),
            name: "mac-1".to_owned(),
            entry,
            root: tmp.to_owned(),
            cwd: tmp.to_owned(),
            config: tmp.join(".claude"),
            argv: vec!["claude".to_owned()],
            claude: Some("s1".to_owned()),
            ending: None,
        });
        app.switches = Switches::new(app.hosted.clone(), KeptSessions::in_file(file));
        app.find_hosted_sessions(&egui::Context::default());
        app
    }

    #[test]
    fn a_session_left_at_work_on_a_host_has_its_tab_and_its_chat_again() {
        let tmp = tempfile::tempdir().unwrap();
        let app = relaunched(tmp.path(), PathBuf::from("/tmp/api"));

        let panes = &app.caches.panes[&key_of(&app.workspace, 1, 1)];
        let Some(TerminalState::Live(pane)) = panes.values().next() else {
            panic!("its terminal failed");
        };
        let shown = app.conversations.read(pane.uid().get(), |conversation| {
            conversation.session_id.clone()
        });
        assert_eq!(shown.as_deref(), Some("s1"));
        let position = app.switches.position(pane.uid());
        assert!(matches!(position, Position::There { .. }));
        assert_eq!(app.hosts_at_work(), ["M1"]);
        assert_eq!(app.workspace.active(), Some(0), "it opens behind the rest");
    }

    #[test]
    fn a_tab_is_named_after_the_agent_a_host_runs_for_it() {
        let mut link = portable_pty::CommandBuilder::new("/bin/sleep");
        link.arg("30");
        let pane = Pane::from_command(link, 24, 80, || {}).unwrap();
        let (mut harness, _) = page_on(pane, "claude", |app, uid| {
            let agent = HostedAgent {
                program: "claude".to_owned(),
                started: None,
                config: PathBuf::new(),
                session: None,
                compact_window: None,
                is_signing_in: true,
            };
            app.hosted.hear(uid.get(), HostNews::Agent { agent });
        });
        let app = harness.state_mut();

        app.auto_name_tabs();

        let (_, tab) = key_of(&app.workspace, 0, 0);
        assert_eq!(app.workspace.tab_label(tab).as_deref(), Some("claude"));
    }

    #[test]
    fn a_host_that_failed_a_session_is_checked_from_what_tells_it() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut harness, _) = new_session(tmp.path());
        let (uid, ctx) = (uid_in(&harness), harness.ctx.clone());
        let app = harness.state_mut();
        app.hosts_page = HostsPage::of(&app.prefs.hosts);
        let stayed = Outcome::Stayed {
            host: "M1".to_owned(),
            why: "git is not installed there".to_owned(),
        };

        app.hear_outcome(uid, stayed, &ctx);
        let action = app.toasts.items()[0].action.clone().unwrap();
        app.run_toast_action(action, &ctx);

        assert_eq!(app.page, Page::Preferences);
        assert_eq!(app.preferences_section, PreferencesSection::Hosts);
        assert!(app.hosts_page.view().hosts[0].is_checking);
    }

    #[test]
    fn a_new_host_is_offered_to_sessions_once_connected_to() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut harness, _) = new_session(tmp.path());
        let ctx = harness.ctx.clone();
        let app = harness.state_mut();
        app.hosts_page = HostsPage::of(&app.prefs.hosts);

        app.apply_hosts_action(HostsAction::Add(String::new()), &ctx);
        app.hosts_page.view().hosts[1].fields.address = "me@vps.invalid".to_owned();
        app.apply_hosts_action(HostsAction::Changed, &ctx);
        assert_eq!(app.prefs.hosts, [m1()]);

        app.apply_hosts_action(HostsAction::Check(1), &ctx);
        assert_eq!(app.prefs.hosts[1].address, "me@vps.invalid");
        assert!(app.hosts_page.view().hosts[1].is_checking);
    }

    #[test]
    fn a_host_that_changes_address_keeps_what_the_projects_say_of_it() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut harness, _) = new_session(tmp.path());
        let ctx = harness.ctx.clone();
        let app = harness.state_mut();
        let project = app.project_root_for_index(0).unwrap();
        app.prefs.set_starts_on(&project, Some(ADDRESS.to_owned()));
        app.prefs
            .set_large_on_host(&project, ADDRESS.to_owned(), vec!["renders".into()]);
        app.hosts_page = HostsPage::of(&app.prefs.hosts);

        for typed in ["me@m1", "", "me@10.0.0.7"] {
            app.hosts_page.view().hosts[0].fields.address = typed.to_owned();
            app.apply_hosts_action(HostsAction::Readdressed(0), &ctx);
        }

        let settings = app.prefs.project_settings(&project).unwrap();
        assert_eq!(settings.starts_on.as_deref(), Some("me@10.0.0.7"));
        let large: Vec<_> = settings.large_on_hosts.keys().collect();
        assert_eq!(large, ["me@10.0.0.7"]);
    }

    #[test]
    fn sessions_opened_together_each_have_their_turn_to_go() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut harness, _) = new_session(tmp.path());
        let ctx = harness.ctx.clone();
        let app = harness.state_mut();
        let project = app.project_root_for_index(0).unwrap();
        app.prefs.set_starts_on(&project, Some(ADDRESS.to_owned()));
        let first = uid_of(app);
        let mut claude = portable_pty::CommandBuilder::new(tmp.path().join("claude"));
        claude.cwd(tmp.path().join("web"));
        let pane = Pane::from_command(claude, 24, 80, || {}).unwrap();
        let second = pane.uid();
        deliver(app, second, session_start("beside"));
        let reading = app.agent_readings.panes[&first];
        app.agent_readings.panes.insert(second, reading);
        let panes = app.caches.panes.values_mut().next().unwrap();
        panes.insert(PaneId(1), TerminalState::Live(Box::new(pane)));
        assert!(eventually(|| app.agent_cwd(second).is_some()));

        let mut asked = 0;
        for _ in 0..3 {
            app.start_on_hosts(&ctx);
            asked += usize::from(matches!(app.modal.take(), Some(Modal::FirstMove(_))));
        }

        assert_eq!(asked, 2);
    }

    #[test]
    fn hosts_are_checked_by_themselves_when_the_user_comes_to_their_page() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut harness, _) = new_session(tmp.path());
        let ctx = harness.ctx.clone();
        let app = harness.state_mut();
        app.hosts_page = HostsPage::of(&app.prefs.hosts);
        app.watch_hosts_page(&ctx);
        assert!(!app.hosts_page.view().hosts[0].is_checking);

        app.choose_host(uid_of(app), HostChoice::ManageHosts, &ctx);
        app.watch_hosts_page(&ctx);

        assert!(app.hosts_page.view().hosts[0].is_checking);
    }

    #[test]
    fn a_message_sent_on_the_way_is_typed_once_the_session_is_up() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut harness, pane) = on_its_way(tmp.path());
        let uid = uid_in(&harness);
        let ctx = harness.ctx.clone();
        says(&mut harness, "hello from the way");

        let up = Outcome::Settled { is_ready: true };
        harness.state_mut().hear_outcome(uid, up, &ctx);

        assert!(eventually(|| is_typed(&pane, "hello from the way")));
    }
}
