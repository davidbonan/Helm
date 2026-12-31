//! Per-frame rendering: the `helm_window::App::ui` body delegates here for the
//! Preferences page, key routing, worker polling, the 3-zone page, modals
//! and persistence flush (M17-12). Free `render_pane` draws one split leaf.

use super::browser_sidebar::{
    render_browser_full_window, render_browser_pip, render_browser_sidebar, server_url_from,
    FullWindowDraw, WorktreeBrowser,
};
use super::chat_panes::PaneChats;
use super::*;
use crate::ui::browser_full_window::FullWindowStage;
use crate::ui::browser_pip::PipPlacement;
use crate::ui::host_switch::{host_switch, HostChoice, HostSwitch};
use crate::ui::preferences::ProjectHosting;

/// How long the browser takes to grow over the window, or back (browser.md §15).
const BROWSER_FULL_WINDOW_MOTION: f32 = 0.24;

/// Borrow an open PR review (pull-requests.md §11) as the view struct the cockpit
/// renders. Built in both `root_layout` arms (active repo / none), so it lives
/// here rather than being inlined twice.
pub(super) fn pr_review_view<'a>(
    r: &'a mut PrReview,
    agent: &'a str,
    current_user: Option<&'a str>,
    diff_layout: crate::ui::diff_view::DiffLayout,
) -> crate::ui::pull_requests_view::PrReviewView<'a> {
    // One slot per changed file, in list order: the Files tab stacks every diff in
    // one column, so it reads them by index rather than through a single open file.
    let (diffs, diff_errors): (Vec<Option<&crate::git::diff::FileDiff>>, Vec<Option<&str>>) =
        match (r.base, r.head) {
            (Some(base), Some(head)) => r
                .files
                .iter()
                .map(|file| {
                    let key = (base, head, file.path.clone());
                    (
                        r.diffs.get(&key),
                        r.diff_errors.get(&key).map(String::as_str),
                    )
                })
                .unzip(),
            _ => (Vec::new(), Vec::new()),
        };
    let comment_diffs: Vec<&crate::git::diff::FileDiff> = match (r.base, r.head) {
        (Some(base), Some(head)) => r
            .diffs
            .iter()
            .filter_map(|((b, h, _), d)| (*b == base && *h == head).then_some(d))
            .collect(),
        _ => Vec::new(),
    };
    // Judged over the whole pull request: a single commit numbers its hunks otherwise.
    let is_judged_range = (r.base, r.head) == (r.all_base, r.all_head);
    let minor_hunks = r
        .files
        .iter()
        .filter(|_| is_judged_range)
        .map(|file| r.minor_changes.hunks_of(&file.path))
        .collect();
    let commits = r
        .detail
        .as_ref()
        .map(|d| d.commits.as_slice())
        .unwrap_or(&[]);
    crate::ui::pull_requests_view::PrReviewView {
        pr: &r.pr,
        detail: r.detail.as_ref(),
        // Loading until the forge detail lands or fails — mirrors `files_loading`.
        detail_loading: r.detail.is_none() && r.detail_error.is_none(),
        comments_loading: r.comments_loading,
        detail_error: r.detail_error.as_deref(),
        files: &r.files,
        files_loading: r.files_loading,
        files_error: r.files_error.as_deref(),
        selected_file: r.selected_file,
        minor_changes: &r.minor_changes,
        commits,
        selected_commit: r.selected_commit.as_deref(),
        diffs,
        minor_hunks,
        diff_errors,
        comment_diffs,
        scroll_to_file: &mut r.scroll_to_file,
        file_views: &mut r.file_views,
        diff_view: &mut r.diff_view,
        existing: &r.existing,
        draft: &r.draft,
        agent_notes: &r.agent_notes,
        agent,
        local: crate::pull_requests::model::LocalState::default(),
        verdict: &mut r.verdict,
        summary: &mut r.summary,
        posting: r.posting,
        post_error: r.post_error.as_deref(),
        current_user,
        diff_layout,
    }
}

/// `ui()` phases (M17-12), in call order. The order is part of the behavior:
/// the update runner is polled before the Preferences gate (its events are
/// drained in all modes), and the git session syncs **after** key routing so a
/// keyboard repo switch swaps the session within the same frame.
impl HelmApp {
    pub(super) fn poll_update_runner(&mut self, ctx: &egui::Context) {
        // Updater worker (update.md §4/§7): silent boot check on the first frame.
        let first_frame = self.update_runner.is_none();
        let update_runner = self.update_runner.get_or_insert_with(|| {
            std::thread::spawn(update::purge_previous_installs);
            let mut runner = UpdateRunner::new(repainter(ctx));
            runner.check_at_boot();
            runner
        });
        match update_runner.poll() {
            Some(UpdateOutcome::Available {
                version,
                at_boot: true,
            }) => {
                let now = ctx.input(|i| i.time);
                self.toasts.info_with_action(
                    format!("Update available v{version}"),
                    ToastAction::InstallUpdate,
                    now,
                );
            }
            Some(UpdateOutcome::Installed { bundle }) => {
                // The new bundle is in place: hand over to a fresh process and
                // close this one (update.md §5). It would find this one's lock held while
                // the last files of the hosted sessions come: they do before.
                self.leave_hosts();
                if update::relaunch(&bundle).is_ok() {
                    self.quitting = Some(QuitChoice::LeaveThemWorking);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                } else {
                    let now = ctx.input(|i| i.time);
                    self.toasts
                        .error("Update installed — relaunch Helm manually", now);
                }
            }
            _ => {}
        }
        if first_frame {
            self.maybe_show_whats_new();
        }
    }

    /// Boot trigger for the What's new modal (update.md §9.3): the first frame
    /// compares the compiled version with the persisted watermark and either shows
    /// the bundled notes (a bump inside a bundle) or silently records a baseline
    /// (first install). Both cases advance `last_seen_version`; out of a bundle, or
    /// when the version is already seen, nothing happens.
    fn maybe_show_whats_new(&mut self) {
        let current = update::current_version();
        let action = update::whats_new_on_boot(
            crate::support_dir::bundle_path().is_some(),
            current,
            &self.prefs.last_seen_version,
        );
        if action == update::WhatsNew::Show {
            self.modal = Some(Modal::WhatsNew);
        }
        if action != update::WhatsNew::Skip {
            let version = current.to_string();
            self.persist(move |prefs| Prefs {
                last_seen_version: version,
                ..prefs
            });
        }
    }

    pub(super) fn render_preferences(
        &mut self,
        ui: &mut egui::Ui,
        palette: theme::Palette,
        ctx: &egui::Context,
    ) {
        // While recording, `Esc` cancels the capture (in the page) instead of
        // closing (preferences.md §4).
        if self.keyboard_prefs.recording.is_none()
            && ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.page = Page::Main;
        }
        self.sync_git_session(ctx);
        let can_set_up = self.can_set_up();
        let updates = UpdatesView {
            version: update::current_version().to_string(),
            state: self
                .update_runner
                .as_ref()
                .map(|runner| runner.state().clone())
                .unwrap_or_default(),
            bundled: crate::support_dir::bundle_path().is_some(),
        };
        // Read from disk on the page's frames only, like `bundled` above: the link
        // can be removed from a terminal while the app runs.
        let shell_command = crate::cli::shell_command_state();
        // Project section (worktrees.md §6): a picker over the workspace's projects,
        // seeded to the active project on open (`toggle_preferences_page`). The edit
        // buffers are (re)synced from prefs when the picked project changes.
        let project_roots = self.workspace_project_roots();
        let selected_root = self
            .selected_project
            .clone()
            .filter(|root| project_roots.contains(root))
            .or_else(|| project_roots.first().cloned());
        self.ensure_project_edit(selected_root.as_deref());
        let project_labels: Vec<String> = project_roots
            .iter()
            .map(|r| project_root_label(r))
            .collect();
        let selected_index = selected_root
            .as_ref()
            .and_then(|root| project_roots.iter().position(|r| r == root))
            .unwrap_or(0);
        let base_hint = selected_root
            .as_ref()
            .and_then(|r| crate::git::worktree::default_base(r).ok())
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let hosts = self.prefs.hosts.iter();
        let hosts: Vec<_> = hosts.map(|host| host.label().to_owned()).collect();
        let edited = self.project_settings_edit.as_ref();
        let mut starts_on = edited
            .and_then(|edit| edit.starts_on.as_ref())
            .and_then(|address| {
                let mut hosts = self.prefs.hosts.iter();
                hosts.position(|host| host.address == *address)
            });
        let was_asked = selected_root
            .as_deref()
            .and_then(|root| self.prefs.project_settings(root))
            .is_some_and(|settings| !settings.large_on_hosts.is_empty());
        let project_view =
            self.project_settings_edit
                .as_mut()
                .map(|e| crate::ui::preferences::ProjectView {
                    projects: &project_labels,
                    selected: selected_index,
                    worktree_base: &mut e.worktree_base,
                    post_create: &mut e.post_create,
                    run_command: &mut e.run_command,
                    base_port: &mut e.base_port,
                    base_hint: &base_hint,
                    hosting: (!hosts.is_empty()).then_some(ProjectHosting {
                        hosts: &hosts,
                        starts_on: &mut starts_on,
                        was_asked,
                    }),
                });
        let pr_sources = crate::ui::preferences::PrSourcesView {
            github: self.pr_cache.github.clone(),
            bitbucket: self.pr_cache.bitbucket.clone(),
            loaded: self.pr_cache.loaded,
        };
        let now_ms = crate::remote::devices::wall_ms();
        let (device_ids, device_rows): (Vec<String>, Vec<PhoneDeviceRow>) =
            self.phone_devices.read(|book| {
                book.devices
                    .iter()
                    .map(|device| (device.id.clone(), phone_device_row(device, now_ms)))
                    .unzip()
            });
        let action = preferences_page(
            ui,
            &palette,
            &mut self.preferences_section,
            &mut self.theme_mode,
            &mut self.light_theme,
            &mut self.dark_theme,
            &mut self.pull_default,
            &mut self.editor,
            &mut self.bitbucket_email,
            &mut self.bitbucket_token_input,
            &pr_sources,
            &mut self.notify_on_agent_completion,
            AgentsView {
                agents: &mut self.agents,
                commit_message: &mut self.commit_message,
                minor_changes: &mut self.minor_changes,
                review: &mut self.review_agent,
                aliases: &self.shell_aliases,
                open_claude_in_chat: &mut self.open_claude_in_chat,
                can_set_up,
            },
            &mut self.workflow_definitions,
            PhoneView {
                start_at_launch: &mut self.phone_access_at_launch,
                devices: &device_rows,
            },
            self.hosts_page.view(),
            &mut self.keymap,
            &mut self.keyboard_prefs,
            &updates,
            &shell_command,
            &mut self.commonmark_cache,
            project_view,
        );
        if action.back {
            self.page = Page::Main;
        }
        if let Some(hosts_action) = action.hosts {
            self.apply_hosts_action(hosts_action, ctx);
        }
        if let Some(root) = selected_root
            .clone()
            .filter(|_| action.ask_first_move_again)
        {
            self.persist(move |mut prefs| {
                prefs.forget_large_on_hosts(&root);
                prefs
            });
        }
        if action.theme_changed {
            let (theme, light_theme, dark_theme) = (
                self.theme_mode,
                self.light_theme.clone(),
                self.dark_theme.clone(),
            );
            self.persist(move |prefs| Prefs {
                theme,
                light_theme,
                dark_theme,
                ..prefs
            });
        }
        // Same field as the toolbar's radio menu (M12-7): both surfaces
        // read/write `pull_default`, a change on one side is reflected on the
        // other on the next frame.
        if action.pull_changed {
            let pull_default = self.pull_default;
            self.persist(move |prefs| Prefs {
                pull_default,
                ..prefs
            });
        }
        if action.editor_changed {
            let editor = self.editor;
            self.persist(move |prefs| Prefs { editor, ..prefs });
        }
        if action.agent_notify_changed {
            let notify_on_agent_completion = self.notify_on_agent_completion;
            self.persist(move |prefs| Prefs {
                notify_on_agent_completion,
                ..prefs
            });
        }
        if action.open_in_chat_changed {
            let open_claude_in_chat = self.open_claude_in_chat;
            self.persist(move |prefs| Prefs {
                open_claude_in_chat,
                ..prefs
            });
        }
        if action.set_up_with_agent {
            self.open_onboarding(ctx);
        }
        if action.agents_changed {
            self.shell_aliases.reload_in_background();
            let (agents, commit_message, minor_changes, review) = (
                self.agents.clone(),
                self.commit_message.clone(),
                self.minor_changes.clone(),
                self.review_agent.clone(),
            );
            self.persist(move |prefs| Prefs {
                agents,
                commit_message,
                minor_changes,
                review,
                ..prefs
            });
        }
        if action.workflows_changed {
            let workflows = self.workflow_definitions.clone();
            self.persist(move |prefs| Prefs { workflows, ..prefs });
        }
        if action.phone_at_launch_changed {
            let phone_access_at_launch = self.phone_access_at_launch;
            self.persist(move |prefs| Prefs {
                phone_access_at_launch,
                ..prefs
            });
        }
        if let Some(id) = action.revoke_device.and_then(|index| device_ids.get(index)) {
            self.phone_devices.edit(|book| book.revoke(id));
        }
        if action.revoke_all_devices {
            self.phone_devices.edit(|book| book.revoke_all());
        }
        // Bitbucket email persists like any scalar; the token never touches prefs
        // — "Save" stores it in the Keychain and re-fetches (pull-requests.md §3).
        if action.bitbucket_email_changed {
            let bitbucket_email = self.bitbucket_email.clone();
            self.persist(move |prefs| Prefs {
                bitbucket_email,
                ..prefs
            });
        }
        if action.save_bitbucket_token {
            self.save_bitbucket_token(ctx);
        }
        if action.install_shell_command {
            let now = ctx.input(|i| i.time);
            match crate::cli::install_shell_command() {
                Ok(link) => self
                    .toasts
                    .success(format!("Installed {}", link.display()), now),
                Err(message) => self.toasts.error(message, now),
            }
        }
        // Per-project settings (worktrees.md §6): the edit buffers are written
        // back to prefs (an emptied entry is dropped by `set_project_settings`).
        if action.project_changed {
            let starts_on = starts_on.and_then(|host| self.prefs.hosts.get(host));
            let starts_on = starts_on.map(|host| host.address.clone());
            if let Some(edit) = self.project_settings_edit.as_mut() {
                edit.starts_on = starts_on.clone();
                let root = edit.root.clone();
                let base = base_from_field(&edit.worktree_base);
                let post_create = edit.post_create.clone();
                let run_command = edit.run_command.clone();
                let base_port = edit.base_port.trim().parse::<u16>().ok();
                self.persist(move |mut prefs| {
                    prefs.set_project_settings(root.clone(), base, post_create, run_command);
                    prefs.set_base_port(&root, base_port);
                    prefs.set_starts_on(&root, starts_on);
                    prefs
                });
            }
        }
        if action.pick_worktree_base {
            self.pick_worktree_base();
        }
        // The picker rescopes the section to another project; the edit buffers
        // re-sync next frame (`ensure_project_edit` keys on the root).
        if let Some(index) = action.project_selected {
            if let Some(root) = project_roots.get(index) {
                self.selected_project = Some(root.clone());
                ctx.request_repaint();
            }
        }
        // The mutated keymap is already live for routing and badges — only the
        // deviations remain to persist (keybindings.md §6, preferences.md §5).
        if action.keymap_changed {
            let keymap = self.keymap.clone();
            self.persist(move |mut prefs| {
                prefs.set_keybindings(&keymap);
                prefs
            });
        }
        // Updater intents (update.md §6): routed to the runner, which
        // ignores them while busy.
        if action.check_updates {
            if let Some(runner) = self.update_runner.as_mut() {
                runner.request_check();
            }
        }
        if action.install_update {
            if let Some(runner) = self.update_runner.as_mut() {
                runner.request_install();
            }
        }
        if self.page == Page::Main {
            ctx.request_repaint();
        }
        // Toasts above everything, in all modes (git.md §10).
        if let Some(action) = toast_overlay(ctx, &palette, &mut self.toasts) {
            self.run_toast_action(action, ctx);
        }
    }

    /// Carries out a toast's action button: the updater's Install (update.md §6).
    pub(super) fn run_toast_action(&mut self, action: ToastAction, ctx: &egui::Context) {
        match action {
            ToastAction::InstallUpdate => {
                if let Some(runner) = self.update_runner.as_mut() {
                    runner.request_install();
                }
            }
            ToastAction::BringFiles { host, root, files } => {
                self.switches.bring(host, root, files);
            }
            ToastAction::CheckHost { name } => self.show_what_it_lacks(&name, ctx),
        }
    }

    /// Activates an agent's repo/tab/pane from the dashboard and returns to the
    /// terminal — the stable `AgentEntry` identity survives reorders, so resolve
    /// the live positions here (`set_active`/`set_active_tab` are index-based).
    pub(super) fn focus_agent(&mut self, index: usize, ctx: &egui::Context) {
        let Some(entry) = self.caches.agents.get(index).cloned() else {
            return;
        };
        if let Some(repo_pos) = self.caches.keys.iter().position(|k| k == &entry.repo_key) {
            self.workspace.set_active(repo_pos);
            if let Some(tab_pos) = self.workspace.tab_index(repo_pos, entry.tab_id) {
                self.workspace.set_active_tab(tab_pos);
            }
            if let Some(layout) = self.workspace.active_layout_mut() {
                layout.set_focus(entry.pane_id);
            }
        }
        self.central_mode = CentralMode::Terminal;
        ctx.request_repaint();
    }

    /// `Cmd+J` (keybindings §1): jumps to the top child row under the sidebar's Agents
    /// entry. Focusing acknowledges a green, so repeated presses walk the finished
    /// agents one by one, then reach the one that needs the user. No-op without a row.
    pub(super) fn focus_first_finished_agent(&mut self, ctx: &egui::Context) {
        let first = agent_children(&self.caches.agents).next();
        if let Some((index, _)) = first {
            self.focus_agent(index, ctx);
        }
    }

    /// Validates `selected_agent` against the freshly-rebuilt agent list and, when
    /// unset or stale (its tab/pane closed), auto-selects the most urgent agent
    /// (Waiting > Working > Done > Idle, ties by workspace order) so the dashboard opens on
    /// a populated panel. Returns the triple to mirror, or `None` when none runs.
    pub(super) fn resolve_selected_agent(&mut self) -> Option<(RepoKey, TabId, PaneId)> {
        let valid = self.selected_agent.as_ref().is_some_and(|(rk, tid, pid)| {
            self.caches
                .agents
                .iter()
                .any(|e| &e.repo_key == rk && e.tab_id == *tid && e.pane_id == *pid)
        });
        if !valid {
            self.selected_agent = self
                .caches
                .agents
                .iter()
                .enumerate()
                .max_by_key(|(i, e)| (e.badge, std::cmp::Reverse(*i)))
                .map(|(_, e)| (e.repo_key.clone(), e.tab_id, e.pane_id));
        }
        self.selected_agent.clone()
    }

    /// Applies a header-chip click (specs/agents.md §5): puts that agent's terminal on
    /// the wall, or takes it off when it is already there. Showing one makes it the
    /// active tile — the keyboard follows it there; hiding one hands the keyboard to the
    /// sibling that took its room. A full wall refuses, and the chip that would overflow
    /// it is drawn disabled, so this is only reached with a slot free.
    pub(super) fn toggle_wall_agent(&mut self, index: usize, area: egui::Rect) {
        let Some(entry) = self.caches.agents.get(index) else {
            return;
        };
        let key = (entry.repo_key.clone(), entry.tab_id, entry.pane_id);
        let wall = self.agents_wall.active_mut();
        if wall.shows(&key) {
            wall.hide(&key);
            if let Some(next) = wall.focused().cloned() {
                self.selected_agent = Some(next);
            }
        } else if wall.show(key.clone(), rect(area)).is_some() {
            self.selected_agent = Some(key);
        }
    }

    /// Applies a header pager click (specs/agents.md §5): flips the wall to that page.
    /// The keyboard follows what the new page shows — the tile it left focused — so the
    /// selection never points at an agent that is no longer on screen; an empty page
    /// keeps the current selection, which is what the next chip click will move.
    pub(super) fn open_wall_page(&mut self, page: usize) {
        self.agents_wall.open(page);
        if let Some(key) = self.agents_wall.active().focused().cloned() {
            self.selected_agent = Some(key);
        }
    }

    /// Opens the active worktree (and the file of the open diff) with `opener`,
    /// remembered as the one the header button uses next.
    pub(super) fn open_active_in(&mut self, opener: WorkspaceOpener) {
        if let Some(repo) = self.workspace.active_repo() {
            // Both diff sources travel to the IDE: a commit preview opens the
            // file's current on-disk content, not the historical snapshot.
            let file = self.diff.as_ref().map(|diff| repo.path.join(&diff.path));
            let _ = launch_workspace(opener, &repo.path, file.as_deref());
        }
        if self.workspace_opener != opener {
            self.workspace_opener = opener;
            self.persist(move |prefs| Prefs {
                workspace_opener: opener,
                ..prefs
            });
        }
    }

    fn reveal_entry_in(&self, opener: WorkspaceOpener, rel_path: &str) {
        if let Some(repo) = self.workspace.active_repo() {
            let _ = reveal_entry(opener, &repo.path, &repo.path.join(rel_path));
        }
    }

    pub(super) fn handle_keys(&mut self, ctx: &egui::Context) -> FrameKeys {
        if action_pressed(ctx, &self.keymap, Action::ToggleWorkspaceSidebar) {
            self.sidebars.workspace = !self.sidebars.workspace;
        }
        if action_pressed(ctx, &self.keymap, Action::ToggleGitSidebar) {
            // In the PR cockpit the git sidebar is suppressed; ⌘G acts on the
            // changed-files rail instead — the same key hides the same slot.
            if self.central_mode == CentralMode::PullRequests {
                let collapsed = !self.pr_rail_collapsed;
                self.pr_rail_collapsed = collapsed;
                self.persist(move |prefs| Prefs {
                    pr_rail_collapsed: collapsed,
                    ..prefs
                });
            } else if self.workspace.is_active_versioned() {
                self.sidebars.git = !self.sidebars.git;
            }
        }
        if action_pressed(ctx, &self.keymap, Action::ToggleBrowserSidebar) {
            self.toggle_browser();
        }
        if action_pressed(ctx, &self.keymap, Action::ToggleBrowserFullWindow) {
            self.toggle_browser_full_window();
        }
        // ⌘⇧G (keybindings §1): keyboard equivalent of the header switch — consumed
        // by `render_page` with `switch_request` to share the enter/exit logic.
        let toggle_graph = action_pressed(ctx, &self.keymap, Action::ToggleGraph)
            && !self.workspace.is_active_unversioned();
        let open_dialog = action_pressed(ctx, &self.keymap, Action::OpenFolder);
        if command_palette_pressed(ctx) {
            self.toggle_command_palette();
        }
        // Cmd+Ctrl+0 opens the Agents dashboard — slot 0 of the positional repo
        // family (keybindings §1). No-op on the empty workspace, where the
        // dashboard and its sidebar entry do not exist (agents.md §5).
        if !self.workspace.is_empty() && open_agents_pressed(ctx) {
            self.central_mode = CentralMode::Agents;
        }
        if action_pressed(ctx, &self.keymap, Action::FocusFinishedAgent) {
            self.focus_first_finished_agent(ctx);
        }
        if action_pressed(ctx, &self.keymap, Action::ToggleFilesSidebar) {
            self.toggle_files();
        }
        if action_pressed(ctx, &self.keymap, Action::ToggleChat) {
            self.toggle_focused_chat();
        }
        route_select_repo_keys(ctx, &mut self.workspace);
        route_cycle_repo_keys(ctx, &self.keymap, &mut self.workspace);
        self.route_browser_tab_keys(ctx);
        route_tab_keys(ctx, &self.keymap, &mut self.workspace);
        FrameKeys {
            toggle_graph,
            open_dialog,
        }
    }

    pub(super) fn poll_workers(&mut self, ctx: &egui::Context) {
        self.sync_git_session(ctx);
        self.sync_file_tree(ctx.input(|i| i.time));
        self.sync_file_search(ctx);
        self.update_agent_watch(ctx);
        self.drain_worktree_sources();
        self.drain_worktree_create(ctx);
        self.drain_worktree_checkout(ctx);
        self.resume_pending_pr_asks(ctx);
        self.drain_worktree_delete(ctx);
        self.poll_pr_runner();
        self.poll_pr_review(ctx);
        self.poll_pr_post(ctx);
        self.git_panel_state.ai_busy = self.git.as_ref().is_some_and(|g| g.ai.busy());
        self.git_panel_state.commit_busy = self
            .git
            .as_ref()
            .is_some_and(|g| g.worker.has_pending_commit());
        self.git_panel_state.status_loading = self.git.as_ref().is_some_and(|g| !g.status_loaded);
        self.git_panel_state.mutation_busy = self
            .git
            .as_ref()
            .is_some_and(|g| g.worker.pending_mutation().is_some());
        self.git_panel_state.lock_busy = self.git.as_ref().is_some_and(|g| g.lock_busy());
        // An open inline editor — or a review note editor — takes the text input
        // (keybindings.md §4): the sidebar's ↑/↓ file navigation and `Cmd+Enter` would
        // land in the buffer, so they disarm until it closes. The sidebar renders
        // before the diff, so without this the `Cmd+Enter` that sends the review batch
        // would also commit.
        self.git_panel_state.inline_editing = self
            .diff
            .as_ref()
            .is_some_and(|d| d.view.inline_edit().is_some() || d.view.note_editing())
            || self
                .viewer
                .as_ref()
                .is_some_and(|v| v.view.is_editing() || v.view.note_editing());
    }

    pub(super) fn render_page(
        &mut self,
        ui: &mut egui::Ui,
        palette: theme::Palette,
        term_palette: TermPalette,
        ctx: &egui::Context,
        toggle_graph: bool,
    ) -> PageActions {
        let mut sets_up = (self.workspace.is_empty() && self.can_set_up()).then_some(false);
        let active = self.workspace.active();
        let active_project_root = active.and_then(|index| {
            self.workspace
                .parent_root(index)
                .map(Path::to_path_buf)
                .or_else(|| self.workspace.repo(index).map(|repo| repo.path.clone()))
        });
        // Reminder shown left of the central switch: the project (group root) name
        // and, when the active entry is a linked worktree, the worktree name.
        let project_reminder = active.map(|index| match self.workspace.parent_root(index) {
            Some(root) => (
                root.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                self.workspace.repo(index).map(|r| r.name.clone()),
            ),
            None => (
                self.workspace
                    .repo(index)
                    .map(|r| r.name.clone())
                    .unwrap_or_default(),
                None,
            ),
        });
        let font_size = self.font_zoom.point_size();
        // The active row follows the git session's live snapshot (checkout from the
        // terminal or the graph, edits, commits) without waiting for a sync trigger.
        if let Some(g) = &self.git {
            let label = g.branch.label();
            if !label.is_empty()
                && self.caches.branch_labels.get(&g.key).map(String::as_str) != Some(label)
            {
                self.caches
                    .branch_labels
                    .insert(g.key.clone(), label.to_owned());
            }
            if g.status_loaded {
                if g.status.changed_file_count() > 0 {
                    self.caches
                        .dirty
                        .insert(g.key.clone(), g.status.total_line_stats());
                } else {
                    self.caches.dirty.remove(&g.key);
                }
            }
        }
        let pane_places = self.pane_places();
        let host_switches = self.host_switches();
        let host_choice;
        let repo_paths: Vec<String> = self
            .workspace
            .repos()
            .map(|r| r.path.to_string_lossy().into_owned())
            .collect();
        // Several worktrees delete at once (worktrees.md §6): the spinner state is per
        // row, in entry order like `badges` and `stats`.
        let deleting: Vec<bool> = self
            .workspace
            .repos()
            .map(|r| {
                self.worktree_delete
                    .as_ref()
                    .is_some_and(|runner| runner.is_deleting(&r.path))
            })
            .collect();
        // Field-path access (not a RepoCaches method): the badges are read by both
        // the rows and the per-project aggregate below, borrowing `agent_badges` only.
        let badges: Vec<AgentBadge> = (0..repo_paths.len())
            .map(|i| {
                self.caches
                    .keys
                    .get(i)
                    .and_then(|key| self.caches.agent_badges.get(key))
                    .copied()
                    .unwrap_or_default()
            })
            .collect();
        let servers: Vec<ServerBadge> = self
            .caches
            .keys
            .iter()
            .map(|key| server_badge_of(self.caches.run_panes.get_mut(key)))
            .collect();
        // Uncommitted line stats per row (sidebar right-edge `+N −M`), aligned on entry
        // order like `badges`; the active repo's entry is kept live above.
        let stats: Vec<Option<(usize, usize)>> = (0..repo_paths.len())
            .map(|i| {
                self.caches
                    .keys
                    .get(i)
                    .and_then(|key| self.caches.dirty.get(key).copied())
            })
            .collect();
        // `resolve_reorder` reads the full entry layout (folded rows included), so the
        // child-flag mirrors the entry order, not the visible items (worktrees.md §3).
        let child_flags: Vec<bool> = (0..repo_paths.len())
            .map(|i| self.workspace.parent_root(i).is_some())
            .collect();
        // Each root project wears the hue of its name, worktrees inheriting their
        // root's (they follow it in entry order). Shared with the Agents view so a
        // project reads with one color across both surfaces.
        let lane_of_repo: Vec<usize> = {
            let mut lane = 0usize;
            self.workspace
                .repos()
                .enumerate()
                .map(|(i, r)| {
                    if !child_flags[i] {
                        lane = crate::theme::project_lane(&r.name);
                    }
                    lane
                })
                .collect()
        };
        let hue_of_repo: Vec<crate::theme::WorktreeHue> = {
            let names: Vec<&str> = self
                .workspace
                .repos()
                .map(|repo| repo.name.as_str())
                .collect();
            let linked = child_flags.iter().copied();
            let mut group_starts: Vec<usize> = linked
                .enumerate()
                .filter_map(|(i, is_linked)| (!is_linked).then_some(i))
                .collect();
            group_starts.push(names.len());
            group_starts
                .windows(2)
                .flat_map(|group| {
                    crate::theme::worktree_hues(names[group[0]..group[1]].iter().copied())
                })
                .collect()
        };
        // The project header surfaces the max over its worktrees so a folded group still
        // shows the agent or the server running under it (worktrees.md §1).
        let project_members: Vec<Vec<usize>> = self
            .workspace
            .repos()
            .enumerate()
            .map(|(i, r)| {
                if child_flags[i] {
                    return Vec::new();
                }
                let root = r.path.as_path();
                (0..child_flags.len())
                    .filter(|&j| j == i || self.workspace.parent_root(j) == Some(root))
                    .collect()
            })
            .collect();
        let agents_active = self.central_mode == CentralMode::Agents;
        let pr_active = self.central_mode == CentralMode::PullRequests;
        // Resolve the dashboard selection here, before `items` borrows the workspace
        // for the rest of the frame: validates the stored triple against the freshly
        // rebuilt agent list and auto-picks the most urgent agent (panel opens populated).
        let selected_agent = agents_active
            .then(|| self.resolve_selected_agent())
            .flatten();
        let selected_index = selected_agent.as_ref().and_then(|(rk, tid, pid)| {
            self.caches
                .agents
                .iter()
                .position(|e| &e.repo_key == rk && e.tab_id == *tid && e.pane_id == *pid)
        });
        let items: Vec<SidebarItem> = self
            .workspace
            .repos()
            .zip(repo_paths.iter())
            .enumerate()
            .flat_map(|(i, (r, path))| {
                let missing = repo_path_missing(&r.path);
                let is_root = !child_flags[i];
                // A user-hidden project drops out entirely — header and every row;
                // only the eye dropdown still lists it (built separately below).
                let hidden_project = self.workspace.is_in_hidden_project(i);
                let branch = self
                    .caches
                    .keys
                    .get(i)
                    .and_then(|key| self.caches.branch_labels.get(key))
                    .map(String::as_str);
                let header = (is_root && !hidden_project).then(|| {
                    SidebarItem::Header(ProjectHeader {
                        root: i,
                        name: r.name.as_str(),
                        path: path.as_str(),
                        collapsed: self.workspace.is_collapsed(i),
                        lane: lane_of_repo[i],
                        can_create_worktree: !missing && r.versioned,
                        agent: crate::agent_watch::aggregate(
                            project_members[i].iter().map(|&j| badges[j]),
                        ),
                        server: project_members[i]
                            .iter()
                            .filter_map(|&j| servers.get(j).copied())
                            .max()
                            .unwrap_or_default(),
                    })
                });
                // A bare root owns only a header; a folded group hides its main and
                // linked rows (worktrees.md §3, §8) — same filter as `nth_visible`.
                let row = (!(hidden_project || self.workspace.is_hidden(i) || (is_root && r.bare)))
                    .then(|| {
                        SidebarItem::Row(RepoRow {
                            index: i,
                            name: r.name.as_str(),
                            path: path.as_str(),
                            missing,
                            lane: lane_of_repo[i],
                            main: is_root,
                            branch,
                            deleting: deleting[i],
                            agent: badges[i],
                            server: servers.get(i).copied().unwrap_or_default(),
                            stats: stats[i],
                            agents: super::git_session::row_agents(
                                &self.caches.agents,
                                self.caches.keys.get(i),
                            ),
                            agents_open: self.workspace.is_agents_open(i),
                        })
                    });
                header.into_iter().chain(row)
            })
            .collect();
        // Every project (group root) for the eye dropdown — hidden ones included,
        // so a hidden project can be unhidden from the only surface that lists it.
        let project_visibility: Vec<ProjectVisibility> = self
            .workspace
            .repos()
            .enumerate()
            .filter(|(i, _)| !child_flags[*i])
            .map(|(i, r)| ProjectVisibility {
                root: i,
                name: r.name.as_str(),
                hidden: self.workspace.is_user_hidden(i),
            })
            .collect();
        let empty_status = RepoStatus::default();
        let status = self.git.as_ref().map_or(&empty_status, |g| &g.status);
        let graph = self.git.as_ref().and_then(|g| g.graph.as_ref());
        let selected_commit = self.git.as_ref().and_then(|g| g.selected_commit);
        let scroll_to_head = self.git.as_ref().is_some_and(|g| g.scroll_to_head);
        let can_pull_request = self.git.as_ref().is_some_and(|g| g.pr_remote.is_some());
        let commit_detail = self.git.as_ref().and_then(|g| g.detail.as_ref());
        let graph_mode = self.central_mode == CentralMode::Graph;
        // WIP row (M10-7): dirty working tree ⇒ head row of the graph. It is the
        // implicit selection whenever no commit is selected — the right sidebar
        // then keeps the status sections (instead of the commit detail).
        let wip = self.git.as_ref().and_then(|g| {
            let files = g.status.changed_file_count();
            (files > 0).then_some(WipRow {
                files,
                selected: g.selected_commit.is_none(),
            })
        });
        // File whose fullscreen commit diff is open (M9-7): the detail (sidebar)
        // highlights its row and ↑/↓ navigate among the commit's files.
        let commit_diff_file = self.diff.as_ref().and_then(|open| match open.source {
            DiffSource::Commit(oid) => Some((oid, open.path.clone())),
            DiffSource::WorkingTree { .. } => None,
        });
        // ↑/↓ in the graph (keybindings §3): a single consumer of the arrows per frame
        // — an open commit diff (the arrows walk its files) or the status sidebar's
        // armed file nav (status sections shown, i.e. no commit selected) take
        // precedence over the graph.
        let graph_keyboard_nav = commit_diff_file.is_none()
            && !(selected_commit.is_none()
                && self.git_panel_state.file_nav_active
                && self.git_panel_state.selected_file.is_some());
        let branch_label = self
            .git
            .as_ref()
            .map(|g| g.branch.label().to_owned())
            .unwrap_or_default();
        // Graph actions toolbar (M12-6, git.md §10): state computed from the git
        // session (no git logic in the rendering). No session ⇒ no toolbar (non-git,
        // §8).
        let toolbar_state = self.git.as_ref().map(|g| ToolbarState {
            pull_default: self.pull_default,
            busy: g.busy_action(),
            has_remote: g.has_remote,
            has_upstream: g.upstream_oid.is_some(),
            detached: matches!(g.branch, Branch::Detached(_)),
            unborn: matches!(g.branch, Branch::Unborn(_)),
            dirty: g.status.changed_file_count() > 0,
            stash_count: g.stash_count,
            git_missing: g.git_missing,
        });
        // M12-8 status banner (sidebar): merge/rebase in progress. Op outcomes
        // (failures, network successes) go through the toasts (git.md §10).
        let op_in_progress = self.git.as_ref().is_some_and(|g| g.op_in_progress);
        let op = self.git.as_ref().and_then(|g| g.op.as_ref());
        // The selected commit is HEAD ⇒ its message can be amended in place (git.md
        // §5). HEAD carries an `is_head` ref in the graph; a merge/rebase in progress
        // blocks the reword, so no affordance mid-op.
        let can_amend_head = graph_mode
            && !op_in_progress
            && graph.is_some_and(|g| {
                g.commits
                    .iter()
                    .any(|c| Some(c.oid) == selected_commit && c.refs.iter().any(|r| r.is_head))
            });
        // The conflict editor only exists while an op is in progress; the op ending
        // (Continue/Abort succeeded, or it was finished from the terminal) closes it.
        if !op_in_progress {
            self.conflict_editor = None;
        }
        // Branch editor opening detected after the render (rising edge): it arms the
        // auto-scroll to the HEAD row, which carries the field.
        let branch_editor_was_open = self.branch_editor.open;
        let (pr_local, pr_review_agents) = if pr_active {
            (
                self.pr_local_states(&self.pr_cache.pull_requests),
                self.review_agent_names(),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        let pr_review_local_state = self
            .active_review()
            .and_then(|r| self.pr_local_states(std::slice::from_ref(&r.pr)).pop())
            .unwrap_or_default();
        let pane_titles = self.split_pane_titles();
        let tab_items = self.tab_items();
        let branch_editor = &mut self.branch_editor;
        let graph_search = &mut self.graph_search;
        let show_workspace = &mut self.sidebars.workspace;
        let unversioned = self.workspace.is_active_unversioned();
        let show_git = self
            .workspace
            .is_active_versioned()
            .then_some(&mut self.sidebars.git);
        let default_workspace_opener = self.workspace_opener;
        let installed_openers = self.installed_openers.clone();
        let phone_indicator = self.phone.as_ref().map(|phone| crate::ui::PhoneIndicator {
            devices: phone.connected_devices(),
        });
        let git_state = &mut self.git_panel_state;
        let diff = &mut self.diff;
        let viewed_change = self
            .viewer
            .as_ref()
            .and_then(|open| open.loaded.as_ref())
            .zip(self.git.as_ref())
            .and_then(|(snapshot, git)| git.status.change_of(&snapshot.path));
        let viewer_root = self.git.as_ref().map(|git| git.key.path().to_owned());
        let viewer = &mut self.viewer;
        // Any git command running greys the page's Start button out — same
        // rule as the toolbar (computed from the same `busy` state).
        let sync_busy = toolbar_state.as_ref().is_some_and(|s| s.busy.is_some());
        let rebase_page = &mut self.rebase_page;
        let conflict_editor = &mut self.conflict_editor;
        let lane_cache = &mut self.caches.lane_cache;
        let left_sidebar_width = self.left_sidebar_width;
        let right_sidebar_width = self.right_sidebar_width;
        let browser_sidebar_width = self.browser_sidebar_width;
        let files_sidebar_width = self.files_sidebar_width;
        let keymap = &self.keymap;
        let clear_shortcut = self.keymap.shortcut_for(Action::ClearTerminal);

        let mut intents = Vec::new();
        let mut diff_intents = Vec::new();
        let mut review_intents: Vec<crate::review::ReviewIntent> = Vec::new();
        let mut sidebar = SidebarAction::default();
        let mut open_workspace_request = None;
        let mut toggle_preferences_request = false;
        let agents_badge =
            crate::agent_watch::aggregate(self.caches.agents.iter().map(|e| e.badge));
        // Sidebar badge = PRs awaiting my review (the actionable role); authored PRs
        // stay informational (pull-requests.md §2).
        let pr_to_review = self
            .pr_cache
            .pull_requests
            .iter()
            .filter(|pr| pr.role == crate::pull_requests::model::PrRole::ToReview)
            .count();
        // Finished and waiting agents shown as indented child rows under the Agents entry
        // (specs/agents.md §5): `index` is the position in `caches.agents` consumed by
        // `focus_agent` when a row is clicked.
        let agent_children: Vec<crate::ui::repo_sidebar::AgentChildRow> =
            agent_children(&self.caches.agents)
                .map(|(index, entry)| crate::ui::repo_sidebar::AgentChildRow {
                    index,
                    badge: entry.badge,
                    recap: entry.recap.clone(),
                })
                .collect();
        // Dashboard rows borrow `self.caches.agents` (disjoint from `panes`, mutably
        // borrowed in the central closure), so they're built up-front — but only when
        // the dashboard is on screen, to skip the per-frame allocation otherwise.
        let mut agents_select = None;
        let mut agents_focus = None;
        let mut agents_toggle = None;
        let mut agents_page_switch = None;
        let mut agents_wall_rect = None;
        let mut agents_resize = None;
        let mut agents_drop = None;
        // Set by the dashboard's mirrored terminal when it holds egui focus: gates
        // `Esc` (it must reach the agent as interrupt, not close the dashboard).
        let mut agents_terminal_focused = false;
        // `agent_keys` is index-aligned with `agent_rows`: both views mirror an agent's
        // live pane via `caches.panes[(repo, tab)][pane]`.
        let (agent_rows, agent_keys): (
            Vec<crate::ui::agents_view::AgentRow>,
            Vec<(RepoKey, TabId, PaneId)>,
        ) = if agents_active {
            let now_ms = crate::terminal::activity::now_ms();
            self.caches
                .agents
                .iter()
                .map(|e| {
                    // Index of this entry's repo in the workspace: the key into the
                    // per-repo lane (its project's hue).
                    let repo_index = self
                        .caches
                        .keys
                        .iter()
                        .position(|k| k == &e.repo_key)
                        .unwrap_or(usize::MAX);
                    (
                        crate::ui::agents_view::AgentRow {
                            repo: &e.group_name,
                            branch: e.branch.as_deref(),
                            tab: &e.pane_name,
                            agent: e.agent,
                            badge: e.badge,
                            detail: agent_detail(e, now_ms),
                            done_ago_ms: e.done_at_ms.map(|at| now_ms.saturating_sub(at)),
                            lane: lane_of_repo.get(repo_index).copied().unwrap_or(0),
                        },
                        (e.repo_key.clone(), e.tab_id, e.pane_id),
                    )
                })
                .unzip()
        } else {
            (Vec::new(), Vec::new())
        };
        // Field-by-field (not through `&mut self`): `agent_rows` borrows
        // `self.caches.agents` for the whole frame.
        sync_agents_wall(
            &mut self.agents_wall,
            &mut self.agents_wall_seeded,
            &agent_keys,
            selected_agent.as_ref(),
            agents_active,
        );
        // Slot → row for the frame: the wall keys agents by their stable triple, the
        // view addresses them by their row. The tree is cloned (a handful of nodes) so
        // the render closure holds no borrow on the app.
        let wall_slots: Vec<(PaneId, usize)> = self
            .agents_wall
            .active()
            .slots()
            .iter()
            .filter_map(|(slot, key)| {
                agent_keys
                    .iter()
                    .position(|k| k == key)
                    .map(|row| (*slot, row))
            })
            .collect();
        let wall_layout = self.agents_wall.active().layout().cloned();
        let wall_full = self.agents_wall.active().full();
        let wall_pages = WallPages {
            shown: self.agents_wall.page(),
            counts: self.agents_wall.counts(),
        };
        let mut open_feedback_request = false;
        let mut open_phone_request = false;
        let mut open_link: Option<LinkClick> = None;
        let mut file_menu = crate::ui::file_list::FileMenuOutput::default();
        let mut close_diff = false;
        let mut close_viewer = false;
        let mut open_commit_file_request = None;
        let mut pull_default_to_persist = None;
        let mut create_worktree_request = None;
        let mut run_intent: Option<RunIntent> = None;
        // PR cockpit snapshot: the list is cloned only when the cockpit is on
        // screen (mirrors the agents dashboard's gated build above).
        let pr_list: Vec<crate::pull_requests::model::PullRequest> = if pr_active {
            self.pr_cache.pull_requests.clone()
        } else {
            Vec::new()
        };
        let (pr_github_hint, pr_bitbucket_hint, pr_no_repos) = if pr_active {
            use crate::pull_requests::runner::SourceStatus;
            let hint = |status: &SourceStatus| match status {
                SourceStatus::Unavailable(message) => Some(message.clone()),
                _ => None,
            };
            (
                hint(&self.pr_cache.github),
                hint(&self.pr_cache.bitbucket),
                matches!(self.pr_cache.github, SourceStatus::Absent)
                    && matches!(self.pr_cache.bitbucket, SourceStatus::Absent),
            )
        } else {
            (None, None, false)
        };
        // A fetch is in flight, or the cache has never been filled — the browse list
        // shows a loader instead of the cold cache's misleading "no PRs" empty state.
        let pr_loading = pr_active
            && (!self.pr_cache.loaded
                || self
                    .pr_runner
                    .as_ref()
                    .is_some_and(crate::pull_requests::runner::PrRunner::busy));
        let pr_refreshed_at = self.pr_cache.refreshed_at;
        let pr_selected = self.pr_selected;
        let pr_detail_width = self.pr_detail_width;
        let pr_rail_collapsed = self.pr_rail_collapsed;
        let diff_layout = self.diff_layout;
        // The active review surface is taken out of the cache for the frame so it can
        // be borrowed `&mut` inside the central closure; reinserted before the actions
        // that open / close / mutate it run.
        let mut pr_review_local = self
            .pr_active
            .clone()
            .and_then(|key| self.pr_reviews.remove(&key));
        // The review surface runs its own `Esc` cascade (composer → file → list), so the
        // cockpit only leaves on `Esc` from the browse list.
        let pr_review_open = pr_review_local.is_some();
        let mut pr_select = None;
        let mut pr_open_url: Option<String> = None;
        let mut pr_checkout = false;
        let mut pr_set_detail_width = None;
        let mut pr_toggle_inbox_hidden: Option<crate::pull_requests::model::PullRequest> = None;
        let mut pr_back = false;
        let mut pr_close_file = false;
        let mut pr_select_file: Option<usize> = None;
        let mut pr_toggle_minor_changes = false;
        let mut pr_select_commit: Option<crate::ui::pull_requests_view::CommitSelection> = None;
        let mut pr_open_inline: Option<(usize, Option<u32>)> = None;
        let mut pr_review_intents: Vec<crate::review::ReviewIntent> = Vec::new();
        let mut pr_submit_review = false;
        let mut pr_refresh = false;
        let mut pr_merge: Option<crate::pull_requests::model::PullRequest> = None;
        let mut pr_agent_action: Option<crate::ui::pull_requests_view::AgentAction> = None;
        let mut pr_open_worktree: Option<crate::pull_requests::model::PullRequest> = None;
        // The open PR, for the review header's Merge (the list rows resolve by index).
        let review_pr = pr_review_local.as_ref().map(|r| r.pr.clone());
        let pr_agent = self.review_agent.label().to_owned();
        // The composer avatar shows the current user of the open PR's forge (§11).
        let pr_current_user = pr_review_local
            .as_ref()
            .and_then(|r| match r.pr.forge_kind {
                crate::pull_requests::model::ForgeKind::GitHub => self.pr_user_github.clone(),
                crate::pull_requests::model::ForgeKind::Bitbucket => self.pr_user_bitbucket.clone(),
            });
        let mut set_file_view = None;
        let mut set_diff_layout = None;

        // A stale active index makes these accessors return None; degrade to the
        // empty state below instead of panicking mid-frame (M17-4).
        let active_view = active.and_then(|index| {
            let tab = self.workspace.active_tab()?;
            // Inlined `pane_key` (field paths): borrowing all of `caches` here
            // would collide with the `lane_cache` loan above.
            let pane_key = (
                self.caches.keys.get(index)?.clone(),
                self.workspace.tab_id(index, tab)?,
            );
            Some((
                index,
                tab,
                tab_items?,
                self.workspace.active_layout()?,
                pane_key,
            ))
        });
        match active_view {
            Some((active, active_tab, tabs, layout, pane_key)) => {
                let cwd = self
                    .workspace
                    .repo(active)
                    .map(|r| r.path.clone())
                    .unwrap_or_else(fallback_cwd);
                // A post-create script armed for THIS worktree is consumed as its
                // first pane spawns: the env is set on the pane, the script typed in
                // (worktrees.md §6). A fresh worktree has a single pane.
                let agents_mode = self.central_mode == CentralMode::Agents;
                let take_pc = !agents_mode
                    && matches!(
                        &self.pending_post_create,
                        Some(pc) if pc.worktree_path == canonical_path(&cwd)
                    );
                let post_create = take_pc.then(|| self.pending_post_create.take()).flatten();
                // Run terminal (git.md §3): one process per worktree under `run_key`,
                // the command shared at the project (group root) level. The resolved
                // command and live status are computed here, before the `caches.panes`
                // borrows below take over `self`.
                let run_key = pane_key.0.clone();
                let workflow_strip_view = super::workflow::workflow_strip_view(
                    &self.workflow_tabs,
                    &self.workflows,
                    &pane_key,
                );
                let mut workflow_strip_action = None;
                let run_root = active_project_root.clone().unwrap_or_else(|| cwd.clone());
                let run_command_resolved =
                    HelmApp::resolved_run_command(&self.prefs, &run_root, &cwd);
                let run_offset = self.workspace.group_offset(&run_root, &cwd);
                let run_port = HelmApp::resolved_run_port(
                    &self.prefs,
                    &run_root,
                    &cwd,
                    run_offset,
                    &run_command_resolved,
                );
                let run_launch_command = match run_port {
                    Some(port) => crate::run::apply_port(&run_command_resolved, port),
                    None => run_command_resolved.clone(),
                };
                let run_status = run_status_of(self.caches.run_panes.get_mut(&run_key));
                let run_collapsed =
                    self.run_collapsed
                        .get(&run_key)
                        .copied()
                        .unwrap_or_else(|| {
                            HelmApp::folds_run_by_default(
                                &self.prefs,
                                &self.caches.run_panes,
                                &run_key,
                            )
                        });
                let run_panel_height = self.run_panel_height;
                // In-diff review (M-RC): the active repo's stored comments feed the
                // diff view; the actions it raises are drained into `review_intents`
                // and applied after the layout closure.
                let empty_comments = crate::review::FileComments::new();
                let review_comments = self.review.get(&run_key).unwrap_or(&empty_comments);
                // Working-tree / commit diffs carry no posted PR threads.
                let no_threads = crate::review::ForgeThreads::new();
                let review_agent = self.review_agent.label().to_owned();
                let pane_ids = layout.pane_ids();
                // In Agents mode the per-repo terminal tree isn't rendered (the
                // dashboard owns the central area). The list view mirrors the SELECTED
                // agent's pane, the column view mirrors EVERY agent's pane, so the
                // central closure borrows the whole `caches.panes` map (`panes_all`).
                // The active tab's panes are only spawned/fed in Terminal mode — this
                // scoped borrow ends before the map-wide one; they persist in
                // `caches.panes` and respawn on return to Terminal.
                if !agents_mode {
                    let panes = self.caches.panes.entry(pane_key.clone()).or_default();
                    if let (Some(pc), Some(&first)) = (post_create.as_ref(), pane_ids.first()) {
                        panes
                            .entry(first)
                            .or_insert_with(|| open_terminal_with_env(ctx, &cwd, &pc.env));
                    }
                    for id in &pane_ids {
                        panes.entry(*id).or_insert_with(|| open_terminal(ctx, &cwd));
                    }
                    if let Some(pc) = post_create {
                        if let Some(TerminalState::Live(pane)) =
                            pane_ids.first().and_then(|id| panes.get(id))
                        {
                            let _ = pane.feed(post_create_payload(&pc.script).as_bytes());
                        }
                    }
                }
                // Scans the Run strip only while the browser sidebar shows.
                let browser_was_shown = self.prefs.shows_browser(&cwd);
                let browser_pip = self.prefs.browser_pip(&cwd);
                let mut browser_toggle = crate::ui::BrowserToggle {
                    shown: browser_was_shown,
                    floating: browser_pip.floating,
                };
                let server_url = browser_was_shown
                    .then(|| server_url_from(&self.caches.run_panes, &run_key, run_port))
                    .flatten();
                let browser = browser_was_shown.then(|| {
                    self.caches
                        .browsers
                        .entry(run_key.clone())
                        .or_insert_with(|| WorktreeBrowser::opening(server_url.clone()))
                });
                // Full window (browser.md §15) grows out of the sidebar or the
                // floating panel and back: neither draws the browser meanwhile.
                let full_window = browser.as_ref().is_some_and(|b| b.full_window)
                    && !(agents_active || pr_active);
                let full_progress = ctx.animate_bool_with_time_and_easing(
                    egui::Id::new(("browser_full_window", &run_key)),
                    full_window,
                    BROWSER_FULL_WINDOW_MOTION,
                    egui::emath::easing::cubic_out,
                );
                let (sidebar_browser, floating_browser, full_browser) = match browser {
                    Some(browser) if full_progress > 0.0 => (None, None, Some(browser)),
                    Some(browser) if browser_pip.floating => (None, Some(browser), None),
                    browser => (browser, None, None),
                };
                let mut empty_browser_block = None;
                let project_name = self
                    .workspace
                    .active()
                    .and_then(|index| self.workspace.project_name(index))
                    .unwrap_or_default();
                let exit_full_window = keymap
                    .shortcut_for(Action::ToggleBrowserFullWindow)
                    .map(|s| s.display());
                let files_were_shown = self.prefs.shows_files(&cwd);
                let mut files_panel = crate::ui::FilesPanel {
                    shown: files_were_shown,
                    tree: &mut self.file_tree,
                };
                let browser_project = run_root.display().to_string();
                let server_running = match self.caches.run_panes.get_mut(&run_key) {
                    Some(TerminalState::Live(pane)) => pane.exit_code().is_none(),
                    _ => false,
                };
                let browser_chrome = crate::ui::browser_panel::BrowserChrome {
                    sites: self
                        .web_engine
                        .as_ref()
                        .and_then(|engine| engine.stored_sites()),
                    palette: &palette,
                    server: server_url.as_deref(),
                    server_running,
                    full_window,
                    project: &browser_project,
                    library: &self.browser_library.library,
                    import: &self.browser_import.status,
                    icons: self.site_icons.textures(),
                    shots: self.page_shots.textures(),
                    worktree: &cwd,
                    hue: self
                        .workspace
                        .active()
                        .and_then(|index| hue_of_repo.get(index).copied())
                        .unwrap_or(crate::theme::WORKTREE_HUES[0]),
                };
                let mut browser_output = None;
                let panes_all = &mut self.caches.panes;
                let mut pane_chats = PaneChats {
                    panes: &mut self.chat_panes,
                    conversations: &self.conversations,
                    open_in_chat: self.open_claude_in_chat,
                    readings: &self.agent_readings,
                    places: pane_places,
                    switches: host_switches,
                    host_choice: None,
                };
                // Disjoint `caches` field ⇒ borrowed alongside `panes_all` for the two
                // root_layout closures (the run strip and the central area).
                let run_panes_all = &mut self.caches.run_panes;
                let run_edit = self.run_command_edit.as_mut();
                let run_port_edit = self.run_port_edit.as_mut();
                let mut run_action = crate::ui::run_panel::RunPanelAction::default();

                let mut output = None;
                let mut any_focused = false;
                let mut central_area = egui::Rect::NOTHING;
                let mut tab_action = TabBarAction::default();
                let mut switch_request = None;
                let central_mode = self.central_mode;
                let shows_file = matches!(central_mode, CentralMode::Terminal | CentralMode::Graph)
                    && (diff.as_ref().is_some_and(|d| {
                        matches!(d.source, DiffSource::WorkingTree { .. }) && d.loaded.is_some()
                    }) || viewer.as_ref().is_some_and(|v| v.loaded.is_some()));
                let is_covered = conflict_editor.is_some() || shows_file;
                let mut graph_action = GraphAction::default();
                let mut toolbar_action = ToolbarAction::default();
                let mut rebase_page_action = RebasePageAction::default();
                let mut conflict_editor_action = ConflictEditorAction::default();
                let tab_rename = &mut self.tab_rename;
                root_layout(
                    ui,
                    &palette,
                    &items,
                    &child_flags,
                    &project_visibility,
                    Some(active),
                    &branch_label,
                    status,
                    op_in_progress,
                    op,
                    git_state,
                    &mut intents,
                    show_workspace,
                    show_git,
                    Some(&mut browser_toggle),
                    Some(&mut files_panel),
                    graph_mode && selected_commit.is_some(),
                    commit_detail,
                    can_amend_head,
                    commit_diff_file.as_ref(),
                    &mut open_commit_file_request,
                    Some(cwd.as_path()),
                    &mut file_menu,
                    self.git_file_view,
                    default_workspace_opener,
                    &installed_openers,
                    &mut open_workspace_request,
                    &mut toggle_preferences_request,
                    &mut open_feedback_request,
                    phone_indicator.as_ref(),
                    &mut open_phone_request,
                    agents_badge,
                    agents_active,
                    &agent_children,
                    pr_to_review,
                    pr_active,
                    &mut sidebar,
                    None,
                    left_sidebar_width,
                    right_sidebar_width,
                    browser_sidebar_width,
                    files_sidebar_width,
                    keymap,
                    true,
                    run_collapsed,
                    run_panel_height,
                    |ui| {
                        if central_mode == CentralMode::Agents && !agent_rows.is_empty() {
                            agents_page_switch = wall_pager(ui, &palette, wall_pages);
                        }
                        if !matches!(central_mode, CentralMode::Terminal | CentralMode::Graph) {
                            return;
                        }
                        if let Some((project, worktree)) = &project_reminder {
                            let place = worktree.as_deref().unwrap_or(&branch_label);
                            title_context(ui, &palette, TitleContext { project, place });
                        }
                        if !is_covered && !unversioned {
                            let graph_active = central_mode == CentralMode::Graph;
                            switch_request = central_switch(ui, &palette, graph_active, keymap);
                        }
                    },
                    |ui| {
                        // ⌘R badge next to Run/Relaunch while Cmd is held alone
                        // (keybindings §5); unbound ⇒ no badge.
                        let run_shortcut = ui
                            .input(|i| {
                                let m = i.modifiers;
                                m.command && !m.shift && !m.alt && !m.ctrl
                            })
                            .then(|| keymap.shortcut_for(Action::Run).map(|s| s.display()))
                            .flatten();
                        run_action = crate::ui::run_panel::run_panel(
                            ui,
                            &palette,
                            &run_status,
                            &run_command_resolved,
                            run_port,
                            run_collapsed,
                            run_edit,
                            run_port_edit,
                            run_shortcut.as_deref(),
                            |ui| match run_panes_all.get_mut(&run_key) {
                                Some(TerminalState::Live(pane)) => {
                                    pane.set_visible(true);
                                    pane.set_reply_palette(term_palette);
                                    let exited = pane.has_exited();
                                    let out = terminal_view_readonly(
                                        ui,
                                        pane.grid(),
                                        &term_palette,
                                        font_size,
                                        exited,
                                    );
                                    if let Some(scroll) = out.scroll {
                                        pane.scroll(scroll);
                                    }
                                    let _ = pane.fit_desktop(out.size);
                                }
                                Some(TerminalState::Failed(err)) => {
                                    ui.label(
                                        egui::RichText::new(format!("Run failed: {err}"))
                                            .color(palette.text_muted),
                                    );
                                }
                                None => {}
                            },
                        );
                    },
                    |ui| match sidebar_browser {
                        Some(browser) => {
                            browser_output =
                                Some(render_browser_sidebar(ui, browser, &browser_chrome));
                        }
                        None => empty_browser_block = Some(ui.available_rect_before_wrap()),
                    },
                    |ui| {
                        let shows_panes = central_mode == CentralMode::Terminal && !is_covered;
                        let mut page;
                        let ui = if shows_panes {
                            ui
                        } else {
                            page = central_page(ui);
                            &mut page
                        };
                        // The in-app conflict editor (conflicts.md §3) owns the whole
                        // central area while open, regardless of the current mode.
                        if let Some(state) = conflict_editor.as_mut() {
                            conflict_editor_action = conflict_view(ui, &palette, state, sync_busy);
                        }
                        // The cross-repo dashboard owns the whole central area; it
                        // takes priority over the per-repo diff overlay.
                        else if central_mode == CentralMode::Agents {
                            let wall = crate::ui::agents_view::WallView {
                                layout: wall_layout.as_ref(),
                                slots: &wall_slots,
                                full: wall_full,
                            };
                            let action = crate::ui::agents_view::agents_page(
                                ui,
                                &palette,
                                &agent_rows,
                                selected_index,
                                &wall,
                                |idx, term_ui| {
                                    mirror_agent_terminal(
                                        term_ui,
                                        panes_all,
                                        &agent_keys,
                                        idx,
                                        selected_agent.as_ref(),
                                        font_size,
                                        &term_palette,
                                        &palette,
                                        clear_shortcut,
                                        &mut agents_terminal_focused,
                                        &mut open_link,
                                        &mut pane_chats,
                                    )
                                },
                            );
                            agents_select = action.select;
                            agents_focus = action.jump;
                            agents_toggle = action.toggle;
                            agents_wall_rect = action.wall_rect;
                            agents_resize = action.resize;
                            agents_drop = action.drop;
                        }
                        // The PR cockpit owns the central area like the dashboard, so
                        // the term/graph switch is suppressed and it takes priority
                        // over the per-repo diff overlay; its two-pane body is drawn
                        // by `pull_requests_view`.
                        else if central_mode == CentralMode::PullRequests {
                            let mut review_view = pr_review_local.as_mut().map(|r| {
                                pr_review_view(
                                    r,
                                    &pr_agent,
                                    pr_current_user.as_deref(),
                                    diff_layout,
                                )
                            });
                            if let Some(view) = review_view.as_mut() {
                                view.local = pr_review_local_state;
                            }
                            let hints = crate::ui::pull_requests_view::PrSourceHints {
                                github: pr_github_hint.as_deref(),
                                bitbucket: pr_bitbucket_hint.as_deref(),
                                no_repos: pr_no_repos,
                                loading: pr_loading,
                                refreshed_at: pr_refreshed_at,
                            };
                            let action = crate::ui::pull_requests_view::pull_requests_page(
                                ui,
                                &palette,
                                &pr_list,
                                &crate::ui::pull_requests_view::PrWorkspaceView {
                                    local: &pr_local,
                                    review_agents: &pr_review_agents,
                                },
                                &self.prefs.pr_inbox_hidden,
                                pr_selected,
                                &hints,
                                review_view.as_mut(),
                                pr_detail_width,
                                pr_rail_collapsed,
                                self.git_file_view,
                            );
                            pr_select = action.select;
                            pr_open_url = action.open_url;
                            pr_checkout = pr_checkout || action.checkout;
                            pr_set_detail_width = action.set_detail_width;
                            set_file_view = action.set_file_view;
                            set_diff_layout = action.set_diff_layout.or(set_diff_layout);
                            pr_back = pr_back || action.back;
                            pr_close_file = pr_close_file || action.close_file;
                            pr_select_file = pr_select_file.or(action.select_file);
                            pr_toggle_minor_changes |= action.toggle_minor_changes;
                            if pr_select_commit.is_none() {
                                pr_select_commit = action.select_commit;
                            }
                            pr_open_inline = pr_open_inline.or(action.open_inline_comment);
                            pr_review_intents = action.review_intents;
                            pr_submit_review = pr_submit_review || action.submit_review;
                            pr_refresh = pr_refresh || action.refresh;
                            if action.agent.is_some() {
                                pr_agent_action = action.agent;
                            }
                            if let Some(pr) = action.open_worktree.and_then(|i| pr_list.get(i)) {
                                pr_open_worktree = Some(pr.clone());
                            }
                            if let Some(pr) =
                                action.toggle_inbox_hidden.and_then(|i| pr_list.get(i))
                            {
                                pr_toggle_inbox_hidden = Some(pr.clone());
                            }
                            if pr_merge.is_none() {
                                pr_merge =
                                    action.merge.and_then(|i| pr_list.get(i).cloned()).or_else(
                                        || action.merge_open.then(|| review_pr.clone()).flatten(),
                                    );
                            }
                        }
                        // A loaded working-tree file overlays the central area for
                        // Terminal/Graph only — the Agents/PR cockpits above already won.
                        else if let Some(DiffState {
                            source: DiffSource::WorkingTree { staged },
                            loaded: Some(file),
                            inherited,
                            view,
                            ..
                        }) = diff.as_mut()
                        {
                            let surface = if *inherited {
                                crate::ui::diff_view::DiffSurface::WorkingTreeFrozen {
                                    staged: *staged,
                                }
                            } else {
                                crate::ui::diff_view::DiffSurface::WorkingTree { staged: *staged }
                            };
                            close_diff = diff_view(
                                ui,
                                &palette,
                                file,
                                crate::ui::diff_view::DiffDisplay {
                                    surface,
                                    layout: diff_layout,
                                },
                                view,
                                &mut diff_intents,
                                Some(&mut crate::ui::diff_view::DiffReview {
                                    comments: review_comments,
                                    forge: None,
                                    existing: &no_threads,
                                    agent: &review_agent,
                                    intents: &mut review_intents,
                                    worktree: viewer_root.as_deref(),
                                }),
                            );
                        } else if let (
                            Some(FileViewer {
                                loaded: Some(snapshot),
                                view,
                                ..
                            }),
                            Some(root),
                        ) = (viewer.as_mut(), viewer_root.as_deref())
                        {
                            let file = ViewedFile {
                                palette: &palette,
                                root,
                                snapshot,
                                change: viewed_change,
                                batch: NoteBatch {
                                    comments: review_comments,
                                    agent: &review_agent,
                                },
                            };
                            let mut out = ViewerIntents::default();
                            close_viewer = file_viewer(ui, &file, view, &mut out);
                            diff_intents.append(&mut out.git);
                            review_intents.append(&mut out.review);
                        } else {
                            match central_mode {
                                CentralMode::Terminal => {
                                    let spacing =
                                        std::mem::take(&mut ui.spacing_mut().item_spacing.y);
                                    let mut reserved_right = 0.0;
                                    if let Some(view) = &workflow_strip_view {
                                        let row = ui.available_rect_before_wrap().with_max_y(
                                            ui.cursor().top() + crate::ui::tab_bar::BAR_HEIGHT,
                                        );
                                        let mut slot = ui.new_child(
                                            egui::UiBuilder::new().max_rect(row).layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                            ),
                                        );
                                        workflow_strip_action =
                                            crate::ui::workflow_strip::workflow_strip(
                                                &mut slot, &palette, view,
                                            );
                                        reserved_right = slot.min_rect().width();
                                    }
                                    tab_bar(
                                        ui,
                                        &palette,
                                        &TabStrip {
                                            tabs: &tabs,
                                            active: active_tab,
                                            reserved_right,
                                        },
                                        tab_rename,
                                        keymap,
                                        &mut tab_action,
                                    );
                                    ui.spacing_mut().item_spacing.y = spacing;
                                    central_area = ui.available_rect_before_wrap();
                                    let panes = panes_all.entry(pane_key.clone()).or_default();
                                    let mut pane_link = None;
                                    output = Some(terminal_tree(
                                        ui,
                                        layout,
                                        &palette,
                                        Grips::Always,
                                        |ui, id, focused| {
                                            let uid = match panes.get(&id) {
                                                Some(TerminalState::Live(pane)) => Some(pane.uid()),
                                                _ => None,
                                            };
                                            let switch =
                                                uid.and_then(|uid| pane_chats.switches.get(&uid));
                                            let is_chat = uid.is_some_and(|uid| {
                                                pane_chats.panes.shows_chat(uid)
                                            });
                                            let header_clicked = pane_titles.get(&id).is_some_and(
                                                |(title, badge)| {
                                                    pane_header(
                                                        ui,
                                                        &palette,
                                                        PaneHeader {
                                                            title,
                                                            badge: *badge,
                                                            focused,
                                                            host: switch
                                                                .and_then(HostSwitch::runs_on),
                                                            switch: switch.filter(|_| !is_chat),
                                                        },
                                                    )
                                                },
                                            );
                                            let clicked = render_pane(
                                                ui,
                                                panes,
                                                PaneSlot {
                                                    id,
                                                    focused,
                                                    terminal_inset: TERMINAL_INSET,
                                                },
                                                font_size,
                                                &term_palette,
                                                &palette,
                                                clear_shortcut,
                                                &mut any_focused,
                                                &mut pane_link,
                                                Some(&mut pane_chats),
                                            );
                                            header_clicked || clicked
                                        },
                                    ));
                                    if let Some(action) = pane_link {
                                        open_link = Some(LinkClick {
                                            action,
                                            agent: None,
                                        });
                                    }
                                }
                                CentralMode::Graph => {
                                    // Interactive-rebase page (git.md §9): exclusive
                                    // takeover of the central area while the plan is
                                    // prepared — Start/Cancel arbitrated by the caller.
                                    if let Some(page) = rebase_page.as_mut() {
                                        rebase_page_action =
                                            rebase_view(ui, &palette, page, sync_busy);
                                    }
                                    // Fullscreen commit diff (M9-7, git.md §9): a loaded
                                    // file replaces the graph read-only; otherwise we
                                    // render the graph. Close/`Esc` returns to the graph.
                                    else if let Some(DiffState {
                                        source: DiffSource::Commit(_),
                                        loaded: Some(file),
                                        view,
                                        ..
                                    }) = diff.as_mut()
                                    {
                                        close_diff = diff_view(
                                            ui,
                                            &palette,
                                            file,
                                            crate::ui::diff_view::DiffDisplay {
                                                surface: crate::ui::diff_view::DiffSurface::Commit,
                                                layout: diff_layout,
                                            },
                                            view,
                                            &mut diff_intents,
                                            Some(&mut crate::ui::diff_view::DiffReview {
                                                comments: review_comments,
                                                forge: None,
                                                existing: &no_threads,
                                                agent: &review_agent,
                                                intents: &mut review_intents,
                                                worktree: viewer_root.as_deref(),
                                            }),
                                        );
                                    } else {
                                        if let Some(state) = &toolbar_state {
                                            toolbar_action =
                                                graph_toolbar(ui, &palette, state, branch_editor);
                                        }
                                        graph_action = graph_view(
                                            ui,
                                            &palette,
                                            &GraphViewState {
                                                graph,
                                                wip,
                                                selected: selected_commit,
                                                scroll_to_head,
                                                keyboard_nav: graph_keyboard_nav,
                                                can_pull_request,
                                            },
                                            lane_cache,
                                            branch_editor,
                                            graph_search,
                                        );
                                    }
                                }
                                CentralMode::Agents => {}
                                CentralMode::PullRequests => {}
                            }
                        }
                    },
                );
                let files_toggled = files_panel.shown != files_were_shown;
                let mut pip_moved = None;
                if let Some(browser) = floating_browser.filter(|_| !(agents_active || pr_active)) {
                    let placement =
                        PipPlacement::in_window(ui.ctx(), browser_pip.frame, central_area);
                    let (output, frame) =
                        render_browser_pip(ui, browser, &browser_chrome, placement);
                    browser_output = Some(output);
                    pip_moved = (browser_pip.frame != Some(frame)).then_some(frame);
                }
                if let Some(browser) = full_browser {
                    let window = ui.ctx().content_rect();
                    let edge = egui::Rect::from_x_y_ranges(
                        (window.right() - 1.0)..=window.right(),
                        window.y_range(),
                    );
                    let home = empty_browser_block
                        .filter(|_| browser_was_shown && !browser_pip.floating)
                        .unwrap_or_else(|| browser.home_or(edge));
                    let stage = FullWindowStage {
                        progress: full_progress,
                        home,
                        project: &project_name,
                        branch: &branch_label,
                        exit_shortcut: exit_full_window.as_deref(),
                    };
                    let draw = FullWindowDraw { browser, stage };
                    browser_output = Some(render_browser_full_window(ui, &browser_chrome, draw));
                }
                host_choice = pane_chats.host_choice;
                // ⌘R (keybindings §1) runs the active project, or relaunches it when
                // already running (run+relaunch share one apply path). Reveal the git
                // sidebar and expand the strip so the launch is visible; with no command
                // resolved yet, open the inline editor instead of spawning a no-op shell.
                if action_pressed(ctx, &self.keymap, Action::Run) && !unversioned {
                    self.sidebars.git = true;
                    self.run_collapsed.insert(run_key.clone(), false);
                    if run_command_resolved.trim().is_empty() {
                        run_action.begin_edit = true;
                    } else {
                        run_action.run = true;
                    }
                }
                // Run strip intents are applied after the match, where the closure
                // borrows are released and `&mut self` is free again (git.md §3).
                if run_action.any() {
                    run_intent = Some(RunIntent {
                        key: run_key,
                        cwd: cwd.clone(),
                        root: run_root,
                        command: run_command_resolved,
                        launch_command: run_launch_command,
                        port: run_port,
                        action: run_action,
                    });
                }
                // The switch click wins; otherwise ⌘⇧G toggles to the other mode.
                let switch_request =
                    switch_request.or(toggle_graph.then(|| central_mode != CentralMode::Graph));
                if let Some(graph) = switch_request {
                    // A mode switch closes the graph search (git.md §9): reopening
                    // Graph later starts fresh.
                    self.graph_search = GraphSearch::default();
                    self.central_mode = if graph {
                        CentralMode::Graph
                    } else {
                        CentralMode::Terminal
                    };
                    if graph {
                        self.sidebars.git = true;
                        if let Some(git) = self.git.as_mut() {
                            // Restarts at the first page on every entry into Graph mode
                            // (M9-8); **Load more** will grow it afterwards. Also
                            // re-arms the auto-scroll to the HEAD row (git.md §9) —
                            // honored on the fresh graph: outside Graph mode the poll
                            // doesn't reload, the displayed one may date from a HEAD
                            // moved in the terminal.
                            git.graph_limit = graph::PAGE_SIZE;
                            git.scroll_to_head = true;
                            git.graph_fresh = false;
                            git.reload_graph();
                            ctx.request_repaint();
                        }
                    } else {
                        // Switching back to Terminal exits the fullscreen commit diff (§9).
                        if matches!(
                            *diff,
                            Some(DiffState {
                                source: DiffSource::Commit(_),
                                ..
                            })
                        ) {
                            *diff = None;
                        }
                    }
                }
                if graph_action.selected.is_some() || graph_action.wip_selected {
                    self.sidebars.git = true;
                }
                if let (Some(oid), Some(git)) = (graph_action.selected, self.git.as_mut()) {
                    // Selecting a commit (M9-5) ⇒ loads its detail (M9-2) off the UI
                    // thread to show it in the right sidebar (M9-6). Always re-requested:
                    // a re-click acts as a retry after an error reply (drain discards
                    // stale replies). Changing commit drops the old detail to never
                    // render a stale file list.
                    if git.selected_commit != Some(oid) {
                        git.detail = None;
                    }
                    git.selected_commit = Some(oid);
                    git.worker.send(GitCommand::CommitDetail(oid));
                    ctx.request_repaint();
                }
                if graph_action.wip_selected {
                    // Click on the WIP row (M10-7): clears the commit selection — the
                    // right sidebar switches back to the status sections on the next
                    // render (WIP is the implicit selection without a commit).
                    if let Some(git) = self.git.as_mut() {
                        git.selected_commit = None;
                        git.detail = None;
                        ctx.request_repaint();
                    }
                }
                if graph_action.scrolled_to_head {
                    // The one-shot is consumed only if the rendered graph was fresh: on a
                    // stale graph (cache from a switch, reload in flight), the scroll
                    // targeted the old HEAD's row — it must replay on the fresh graph to
                    // come.
                    if let Some(git) = self.git.as_mut() {
                        if git.graph_fresh {
                            git.scroll_to_head = false;
                        }
                    }
                }
                if graph_action.load_more {
                    // **Load more** (M9-8): grows the page by one slice and reloads
                    // (explicit pagination, never silent truncation, git.md §9).
                    if let Some(git) = self.git.as_mut() {
                        git.graph_limit += graph::PAGE_SIZE;
                        git.reload_graph();
                        ctx.request_repaint();
                    }
                }
                if let (Some(branch), Some(git)) = (graph_action.checkout.take(), self.git.as_mut())
                {
                    git.checkout(branch);
                    ctx.request_repaint();
                }
                // Graph toolbar intents (M12-6, git.md §10): network ops to the
                // SyncRunner (one at a time; refresh status+graph on return via
                // drain_sync), local actions to the worker (the mutating command itself
                // replies with a status snapshot).
                if let (Some(command), Some(git)) = (toolbar_action.sync, self.git.as_mut()) {
                    git.request_sync(command, &mut self.toasts, ctx.input(|i| i.time));
                    ctx.request_repaint();
                }
                // Force push (Push chevron, git.md §10): a deliberate, one-shot
                // act behind a confirmation modal naming the branch + remote —
                // nothing runs before it. The entry is only emittable with an
                // upstream (`has_upstream`), so the remote is always present. The
                // lease is pinned here, to the remote tip the user is looking at:
                // read at push time it would already have been refreshed by the
                // background fetch and could never refuse.
                if toolbar_action.force_push {
                    if let Some(modal) = armed_force_push(self.git.as_ref()) {
                        self.modal = Some(modal);
                        ctx.request_repaint();
                    }
                }
                if let Some(default) = toolbar_action.set_default {
                    // Selection **without execution** (git.md §10).
                    self.pull_default = default;
                    pull_default_to_persist = Some(default);
                }
                if let (Some(name), Some(git)) = (graph_action.create_branch, self.git.as_mut()) {
                    git.send_then_reload_graph(GitCommand::CreateBranch(name));
                    ctx.request_repaint();
                }
                // Create branch confirmed in the inline editor opened from a chip
                // (git.md §9): the editor's target holds the source committish; the
                // branch is created at it **without checkout**. The editor stays
                // open until the worker replies (closed on success, inline error on
                // duplicate — resolved in `on_status`). Graph reloaded behind it.
                if let Some(name) = graph_action.create_branch_at {
                    if let (Some(git), Some(target)) =
                        (self.git.as_mut(), self.branch_editor.target.as_ref())
                    {
                        git.send_then_reload_graph(GitCommand::CreateBranchAt {
                            name,
                            at: target.source.clone(),
                        });
                        ctx.request_repaint();
                    }
                }
                // Create tag confirmed in the inline editor (git.md §9): a
                // lightweight tag on the editor's commit (`target.oid`), no
                // checkout and no push. Same open-until-reply contract as Create
                // branch (inline error on duplicate, graph reloaded behind it).
                if let Some(name) = graph_action.create_tag_at {
                    if let (Some(git), Some(target)) =
                        (self.git.as_mut(), self.branch_editor.target.as_ref())
                    {
                        git.send_then_reload_graph(GitCommand::CreateTagAt {
                            name,
                            at: target.oid,
                        });
                        ctx.request_repaint();
                    }
                }
                // Rename confirmed in the inline editor opened from a chip
                // (git.md §9): `git branch -m` semantics on the worker — HEAD
                // follows when it is the current branch, upstream config moves
                // with it. Same open-until-reply contract as Create branch
                // (closed on success, inline error on duplicate); graph reloaded
                // behind it (FIFO).
                if let Some((from, to)) = graph_action.rename_branch {
                    if let Some(git) = self.git.as_mut() {
                        git.send_then_reload_graph(GitCommand::RenameBranch { from, to });
                        ctx.request_repaint();
                    }
                }
                if let Some(branch) = graph_action.create_worktree {
                    if let Some(root) = active_project_root.clone() {
                        create_worktree_request = Some((root, branch));
                        ctx.request_repaint();
                    }
                }
                // Create branch entry of a chip's menu (git.md §9): opens the
                // inline editor on the targeted ref's row (same field as the
                // toolbar Branch button) — its `Enter` creates a local branch at
                // the ref's commit without checkout. Nothing is sent before.
                if let Some(request) = graph_action.open_branch_editor {
                    self.branch_editor = BranchEditor {
                        open: true,
                        target: Some(BranchEditorTarget {
                            oid: request.oid,
                            source: request.source,
                        }),
                        ..BranchEditor::default()
                    };
                    ctx.request_repaint();
                }
                // Create tag entry of a commit row's menu (git.md §9): opens the
                // inline editor (tag mode) on that commit's row — its `Enter` tags
                // the commit. The source committish is unused for tags (created by
                // oid); `target.oid` anchors the field. Nothing is sent before.
                if let Some(oid) = graph_action.open_tag_editor {
                    self.branch_editor = BranchEditor {
                        open: true,
                        tag: true,
                        target: Some(BranchEditorTarget {
                            oid,
                            source: String::new(),
                        }),
                        ..BranchEditor::default()
                    };
                    ctx.request_repaint();
                }
                // Rename entry of a chip's menu (git.md §9): opens the inline
                // editor on the branch's row **pre-filled** with the current name
                // — `Enter` renames. `target.oid` anchors the field (source unused
                // for a rename); `rename` carries the old name. Nothing is sent
                // before.
                if let Some(request) = graph_action.open_rename_editor {
                    self.branch_editor = BranchEditor {
                        open: true,
                        name: request.name.clone(),
                        rename: Some(request.name),
                        target: Some(BranchEditorTarget {
                            oid: request.oid,
                            source: String::new(),
                        }),
                        ..BranchEditor::default()
                    };
                    ctx.request_repaint();
                }
                // Rebase onto entry of the chips' menu (git.md §9): current branch
                // rebased onto the targeted ref — same execution rules as the
                // toolbar's network ops (sync runner, one op at a time, outcome
                // toasts + status/graph refresh via drain_sync).
                if let (Some(onto), Some(git)) = (graph_action.rebase_onto, self.git.as_mut()) {
                    git.request_sync(
                        SyncCommand::Rebase(onto),
                        &mut self.toasts,
                        ctx.input(|i| i.time),
                    );
                    ctx.request_repaint();
                }
                // Merge entry of the chips' menu (git.md §9): the targeted ref
                // merged into the current branch — same execution rules as
                // Rebase onto (sync runner, one op at a time, spinner + toasts).
                if let (Some(branch), Some(git)) = (graph_action.merge, self.git.as_mut()) {
                    git.request_sync(
                        SyncCommand::Merge(branch),
                        &mut self.toasts,
                        ctx.input(|i| i.time),
                    );
                    ctx.request_repaint();
                }
                // Create pull request entry of the chips' menu (git.md §9): the
                // clicked ref is the destination, the current branch the source.
                // Not a git op — the forge's prefilled create-PR page opens in
                // the browser (the entry only appears with a recognized forge).
                if let Some(dest) = graph_action.create_pull_request {
                    let now = ctx.input(|i| i.time);
                    let url =
                        self.git
                            .as_ref()
                            .and_then(|git| match (&git.pr_remote, &git.branch) {
                                (Some(forge), Branch::Named(source)) => {
                                    Some(forge.pull_request_url(source, &dest))
                                }
                                _ => None,
                            });
                    if let Some(url) = url {
                        match crate::terminal::links::open_url(&url) {
                            Ok(()) => self.toasts.success("Opening pull request…", now),
                            Err(err) => self.toasts.error(
                                format!("Couldn't open the pull request — {}", err.message()),
                                now,
                            ),
                        }
                    }
                    ctx.request_repaint();
                }
                // Interactive rebase entry (git.md §9): opens the plan page on
                // the clicked ref — nothing runs before its Start. Refused up
                // front when the rebase could not start anyway: op already in
                // progress (resolve or abort it first) or detached HEAD.
                if let (Some(onto), Some(git)) =
                    (graph_action.interactive_rebase_onto, self.git.as_mut())
                {
                    let now = ctx.input(|i| i.time);
                    if git.op_in_progress {
                        self.toasts.error(
                            "A merge or rebase is already in progress — resolve or abort it first",
                            now,
                        );
                    } else if matches!(git.branch, Branch::Detached(_)) {
                        self.toasts
                            .error("HEAD is detached — check out a branch to rebase", now);
                    } else {
                        self.rebase_page = Some(RebasePage::loading(git.branch.label(), &onto));
                        git.worker.send(GitCommand::RebaseTodo { onto });
                    }
                    ctx.request_repaint();
                }
                // Rebase page outcomes: Start hands the plan to the sync runner
                // (one op at a time — busy ⇒ refusal toast, the page stays open
                // for a retry); Cancel/Esc/Close just drops the page, nothing
                // has run.
                if rebase_page_action.start {
                    if let (Some(page), Some(git)) = (self.rebase_page.as_ref(), self.git.as_mut())
                    {
                        let command = SyncCommand::InteractiveRebase {
                            current: page.current.clone(),
                            onto: page.onto.clone(),
                            steps: page.steps(),
                        };
                        if git.request_sync(command, &mut self.toasts, ctx.input(|i| i.time)) {
                            self.rebase_page = None;
                        }
                        ctx.request_repaint();
                    }
                } else if rebase_page_action.cancel {
                    self.rebase_page = None;
                    ctx.request_repaint();
                }
                // Conflict editor outcomes (conflicts.md §3): Close drops the editor;
                // a resolve maps to a worker command (Compose/Delete → ResolveFile,
                // Keep → Stage) and re-reads the rail so the resolved file drops out
                // (the editor closes when the last conflict is gone).
                if conflict_editor_action.close {
                    self.conflict_editor = None;
                    ctx.request_repaint();
                } else if let Some(request) = conflict_editor_action.resolve {
                    if let Some(git) = self.git.as_ref() {
                        let command = match request {
                            ResolveRequest::Compose { path, content } => GitCommand::ResolveFile {
                                path,
                                content: Some(content),
                            },
                            ResolveRequest::Delete { path } => GitCommand::ResolveFile {
                                path,
                                content: None,
                            },
                            ResolveRequest::Keep { path } => GitCommand::Stage(path),
                            ResolveRequest::UseSide { path, ours } => {
                                GitCommand::ResolveFileSide { path, ours }
                            }
                        };
                        git.worker.send(command);
                        git.worker.send(GitCommand::ReadConflicts);
                    }
                    if let Some(editor) = self.conflict_editor.as_mut() {
                        editor.reload();
                    }
                    ctx.request_repaint();
                }
                // Delete entries of the chips' context menu (git.md §9): nothing is sent
                // until the modal confirms.
                if let Some(target) = graph_action.delete {
                    self.modal = Some(Modal::DeleteBranch(target));
                }
                // Checkout entry of a tag's menu (git.md §9): detached checkout on
                // the tag's commit (auto-stash if the tree is dirty), then graph
                // reload — same pagination reset as a branch checkout so the new
                // (detached) HEAD's row stays in page.
                if let (Some(tag), Some(git)) = (graph_action.checkout_tag, self.git.as_mut()) {
                    git.graph_limit = graph::PAGE_SIZE;
                    git.graph_fresh = false;
                    git.send_then_reload_graph(GitCommand::CheckoutTag(tag));
                    ctx.request_repaint();
                }
                // Push tag entry (git.md §9): `git push origin <tag>` on the sync
                // runner — same execution rules as the toolbar network ops (one op
                // at a time, spinner + outcome toast via drain_sync).
                if let (Some(tag), Some(git)) = (graph_action.push_tag, self.git.as_mut()) {
                    git.request_sync(
                        SyncCommand::PushTag(tag),
                        &mut self.toasts,
                        ctx.input(|i| i.time),
                    );
                    ctx.request_repaint();
                }
                // Cherry-pick / Revert entries (git.md §9): replay or invert the
                // row's commit on the current branch — same execution rules as the
                // plain rebase (sync runner, one op at a time, spinner + toast); a
                // conflict leaves the op in progress for the banner to resolve.
                if let (Some(oid), Some(git)) = (graph_action.cherry_pick, self.git.as_mut()) {
                    git.request_sync(
                        SyncCommand::CherryPick(oid.to_string()),
                        &mut self.toasts,
                        ctx.input(|i| i.time),
                    );
                    ctx.request_repaint();
                }
                if let (Some(oid), Some(git)) = (graph_action.revert, self.git.as_mut()) {
                    git.request_sync(
                        SyncCommand::Revert(oid.to_string()),
                        &mut self.toasts,
                        ctx.input(|i| i.time),
                    );
                    ctx.request_repaint();
                }
                // Reset <current> to here (git.md §9): Soft/Mixed lose nothing, so
                // they run straight on the worker (graph reloaded behind); Hard is
                // destructive ⇒ gated behind a red modal naming the branch and the
                // target commit. The entry is absent on a detached HEAD, so a branch
                // is always checked out here.
                if let (Some((oid, mode)), Some(git)) = (graph_action.reset, self.git.as_ref()) {
                    if mode == git2::ResetType::Hard {
                        let short = oid.to_string();
                        self.modal = Some(Modal::ResetHard {
                            branch: git.branch.label().to_owned(),
                            target: oid,
                            short: short[..short.len().min(7)].to_owned(),
                        });
                    } else {
                        git.send_then_reload_graph(GitCommand::Reset { target: oid, mode });
                        ctx.request_repaint();
                    }
                }
                // Delete tag entry (git.md §9): nothing is sent until the modal
                // confirms (it carries the "Also delete on origin" choice).
                if let Some(tag) = graph_action.delete_tag {
                    self.modal = Some(Modal::DeleteTag {
                        tag,
                        also_remote: false,
                    });
                }
                // Apply stash: the stash stays and HEAD doesn't move, so only the
                // status is refreshed (worker reply) — no graph reload, unlike Pop.
                if let (Some(oid), Some(git)) = (graph_action.stash_apply, self.git.as_ref()) {
                    git.worker.send(GitCommand::StashApplyAt(oid));
                    ctx.request_repaint();
                }
                if let (Some(oid), Some(git)) = (graph_action.stash_pop, self.git.as_ref()) {
                    git.send_then_reload_graph(GitCommand::StashPopAt(oid));
                    ctx.request_repaint();
                }
                // Delete stash entry: nothing is sent until the modal confirms.
                if let Some(target) = graph_action.stash_drop {
                    self.modal = Some(Modal::DropStash(target));
                }
                if self.branch_editor.open
                    && !branch_editor_was_open
                    && self.branch_editor.target.is_none()
                {
                    // Branch editor opened this frame (toolbar click): scrolls to the
                    // HEAD row — it's the one that carries the field. A chip-targeted
                    // editor anchors on its own (already-visible) row, no scroll.
                    if let Some(git) = self.git.as_mut() {
                        git.scroll_to_head = true;
                        ctx.request_repaint();
                    }
                }
                if toolbar_action.stash {
                    if let Some(git) = self.git.as_ref() {
                        git.send_then_reload_graph(GitCommand::Stash);
                        ctx.request_repaint();
                    }
                }
                if toolbar_action.pop {
                    if let Some(git) = self.git.as_ref() {
                        git.send_then_reload_graph(GitCommand::StashPop);
                        ctx.request_repaint();
                    }
                }
                if let Some((oid, path)) = open_commit_file_request {
                    // Click on a file in the detail (M9-6) ⇒ opens its fullscreen diff
                    // (M9-7, read-only, vs first parent): we record the diff state and
                    // ask the worker to compute it; the result arrives via `drain`. The
                    // intent carries the oid of the commit whose list was displayed — not
                    // the current selection, which may have changed in the meantime.
                    if let Some(git) = &self.git {
                        git.worker.send(GitCommand::CommitFileDiff {
                            oid,
                            path: path.clone(),
                        });
                        DiffState::open(diff, DiffSource::Commit(oid), path);
                        *viewer = None;
                        ctx.request_repaint();
                    }
                }

                // A terminal holding keyboard focus reclaims the arrows (they go to the
                // PTY, keybindings §2): the sidebar's ↑/↓ file nav disarms, otherwise it
                // would reopen diffs from the terminal. Rearmed on the next click on a
                // row (git.md §3).
                if any_focused {
                    self.git_panel_state.file_nav_active = false;
                    self.file_tree.nav_armed = false;
                }
                // Only the working-tree overlay claims the DiffView zone: the commit
                // diff is read-only and never had the §3 staging shortcuts.
                let diff_open = diff.as_ref().is_some_and(|d| {
                    matches!(d.source, DiffSource::WorkingTree { .. }) && d.loaded.is_some()
                });
                if browser_toggle.shown != browser_was_shown {
                    self.toggle_browser();
                }
                if files_toggled {
                    self.toggle_files();
                }
                if let Some(frame) = pip_moved {
                    self.move_browser_pip(frame);
                }
                if let Some(browser) = browser_output {
                    self.apply_browser_intents(&pane_key.0, browser.intents, ctx);
                    self.record_browser_visits(browser.visits);
                    self.fetch_site_icons(browser.icons, ctx);
                }
                let zone = focus_zone(diff_open, any_focused);
                let mut close_tab_requested = false;
                if let Some(active_layout) = self.workspace.active_layout_mut() {
                    if let Some(output) = output {
                        if let Some(id) = output.focus {
                            active_layout.set_focus(id);
                        }
                        if let Some(drag) = output.resize {
                            active_layout.resize_split(
                                drag.first,
                                drag.second,
                                drag.delta,
                                rect(central_area),
                                split_pane_min(ctx, font_size),
                            );
                        }
                        if let Some(drop) = output.drop {
                            match drop.zone {
                                crate::ui::terminal_view::DropZone::Swap => {
                                    active_layout.swap_panes(drop.src, drop.target)
                                }
                                crate::ui::terminal_view::DropZone::Side(side) => {
                                    active_layout.move_pane(drop.src, drop.target, side)
                                }
                            }
                        }
                    }
                    if zone.terminal_shortcuts_active() {
                        route_layout_keys(
                            ctx,
                            &self.keymap,
                            active_layout,
                            central_area,
                            font_size,
                            &mut close_tab_requested,
                        );
                    }
                    let live: std::collections::HashSet<PaneId> =
                        active_layout.pane_ids().into_iter().collect();
                    if let Some(panes) = self.caches.panes.get_mut(&pane_key) {
                        panes.retain(|id, _| live.contains(id));
                    }
                }
                if zone.terminal_shortcuts_active() {
                    route_zoom_keys(ctx, &self.keymap, &mut self.font_zoom);
                }
                if close_tab_requested {
                    self.close_active_tab(active_tab);
                }
                if let Some(tab) = tab_action.select {
                    self.workspace.set_active_tab(tab);
                }
                if tab_action.new {
                    self.workspace.add_tab();
                }
                if let Some(drop) = tab_action.reorder {
                    self.workspace.reorder_tab(drop);
                }
                if let Some((pane, dest)) = tab_action.pane_to {
                    self.move_pane_to_tab(pane, dest, ctx.input(|i| i.time));
                }
                // Before `close`: an edit commit and a close in the same frame must
                // rename the targeted tab before the reindexing.
                if let Some((tab, name)) = tab_action.rename {
                    self.workspace.rename_tab(tab, &name);
                }
                if let Some(action) = workflow_strip_action {
                    self.apply_workflow_strip(&pane_key, action);
                }
                if let Some(tab) = tab_action.close {
                    self.close_active_tab(tab);
                }
            }
            None => {
                let panes_all = &mut self.caches.panes;
                let mut pane_chats = PaneChats {
                    panes: &mut self.chat_panes,
                    conversations: &self.conversations,
                    open_in_chat: self.open_claude_in_chat,
                    readings: &self.agent_readings,
                    places: pane_places,
                    switches: host_switches,
                    host_choice: None,
                };
                root_layout(
                    ui,
                    &palette,
                    &items,
                    &child_flags,
                    &project_visibility,
                    None,
                    &branch_label,
                    status,
                    op_in_progress,
                    op,
                    git_state,
                    &mut intents,
                    show_workspace,
                    show_git,
                    None,
                    None,
                    false,
                    None,
                    false,
                    None,
                    &mut open_commit_file_request,
                    None,
                    &mut file_menu,
                    self.git_file_view,
                    default_workspace_opener,
                    &installed_openers,
                    &mut open_workspace_request,
                    &mut toggle_preferences_request,
                    &mut open_feedback_request,
                    phone_indicator.as_ref(),
                    &mut open_phone_request,
                    agents_badge,
                    agents_active,
                    &agent_children,
                    pr_to_review,
                    pr_active,
                    &mut sidebar,
                    sets_up.as_mut(),
                    left_sidebar_width,
                    right_sidebar_width,
                    browser_sidebar_width,
                    files_sidebar_width,
                    keymap,
                    false,
                    true,
                    crate::ui::run_panel::HEADER_HEIGHT,
                    |ui| {
                        if agents_active && !agent_rows.is_empty() {
                            agents_page_switch = wall_pager(ui, &palette, wall_pages);
                        }
                    },
                    |_ui| {},
                    |_ui| {},
                    |ui| {
                        let ui = &mut central_page(ui);
                        if agents_active {
                            let wall = crate::ui::agents_view::WallView {
                                layout: wall_layout.as_ref(),
                                slots: &wall_slots,
                                full: wall_full,
                            };
                            let action = crate::ui::agents_view::agents_page(
                                ui,
                                &palette,
                                &agent_rows,
                                selected_index,
                                &wall,
                                |idx, term_ui| {
                                    mirror_agent_terminal(
                                        term_ui,
                                        panes_all,
                                        &agent_keys,
                                        idx,
                                        selected_agent.as_ref(),
                                        font_size,
                                        &term_palette,
                                        &palette,
                                        clear_shortcut,
                                        &mut agents_terminal_focused,
                                        &mut open_link,
                                        &mut pane_chats,
                                    )
                                },
                            );
                            agents_select = action.select;
                            agents_focus = action.jump;
                            agents_toggle = action.toggle;
                            agents_wall_rect = action.wall_rect;
                            agents_resize = action.resize;
                            agents_drop = action.drop;
                        } else if pr_active {
                            let mut review_view = pr_review_local.as_mut().map(|r| {
                                pr_review_view(
                                    r,
                                    &pr_agent,
                                    pr_current_user.as_deref(),
                                    diff_layout,
                                )
                            });
                            if let Some(view) = review_view.as_mut() {
                                view.local = pr_review_local_state;
                            }
                            let hints = crate::ui::pull_requests_view::PrSourceHints {
                                github: pr_github_hint.as_deref(),
                                bitbucket: pr_bitbucket_hint.as_deref(),
                                no_repos: pr_no_repos,
                                loading: pr_loading,
                                refreshed_at: pr_refreshed_at,
                            };
                            let action = crate::ui::pull_requests_view::pull_requests_page(
                                ui,
                                &palette,
                                &pr_list,
                                &crate::ui::pull_requests_view::PrWorkspaceView {
                                    local: &pr_local,
                                    review_agents: &pr_review_agents,
                                },
                                &self.prefs.pr_inbox_hidden,
                                pr_selected,
                                &hints,
                                review_view.as_mut(),
                                pr_detail_width,
                                pr_rail_collapsed,
                                self.git_file_view,
                            );
                            pr_select = action.select;
                            pr_open_url = action.open_url;
                            pr_checkout = pr_checkout || action.checkout;
                            pr_set_detail_width = action.set_detail_width;
                            set_file_view = action.set_file_view;
                            set_diff_layout = action.set_diff_layout.or(set_diff_layout);
                            pr_back = pr_back || action.back;
                            pr_close_file = pr_close_file || action.close_file;
                            pr_select_file = pr_select_file.or(action.select_file);
                            pr_toggle_minor_changes |= action.toggle_minor_changes;
                            if pr_select_commit.is_none() {
                                pr_select_commit = action.select_commit;
                            }
                            pr_open_inline = pr_open_inline.or(action.open_inline_comment);
                            pr_review_intents = action.review_intents;
                            pr_submit_review = pr_submit_review || action.submit_review;
                            pr_refresh = pr_refresh || action.refresh;
                            if action.agent.is_some() {
                                pr_agent_action = action.agent;
                            }
                            if let Some(pr) = action.open_worktree.and_then(|i| pr_list.get(i)) {
                                pr_open_worktree = Some(pr.clone());
                            }
                            if let Some(pr) =
                                action.toggle_inbox_hidden.and_then(|i| pr_list.get(i))
                            {
                                pr_toggle_inbox_hidden = Some(pr.clone());
                            }
                            if pr_merge.is_none() {
                                pr_merge =
                                    action.merge.and_then(|i| pr_list.get(i).cloned()).or_else(
                                        || action.merge_open.then(|| review_pr.clone()).flatten(),
                                    );
                            }
                        }
                    },
                );
                host_choice = pane_chats.host_choice;
            }
        }
        if let Some((uid, choice)) = host_choice {
            self.choose_host(uid, choice, ctx);
        }

        if let Some(default) = pull_default_to_persist {
            self.persist(|prefs| Prefs {
                pull_default: default,
                ..prefs
            });
        }
        if let Some(intent) = run_intent {
            self.apply_run_intent(intent, ctx);
        }

        // Close/`Esc` on either kind: the fullscreen commit diff (M9-7) returns to
        // the graph without changing the central mode (still Graph).
        if close_diff {
            self.diff = None;
        }
        if close_viewer {
            self.viewer = None;
        }
        intents.append(&mut diff_intents);
        for intent in review_intents {
            self.apply_review_intent(intent, ctx);
        }

        let mut tree_edits = Vec::new();
        intents.retain(|intent| match tree_edit(intent) {
            Some(edit) => {
                tree_edits.push(edit);
                false
            }
            None => true,
        });
        if !tree_edits.is_empty() {
            self.apply_tree_edits(tree_edits);
        }
        intents.retain(|intent| match intent {
            GitIntent::RevealEntry { path, opener } => {
                self.reveal_entry_in(*opener, path);
                false
            }
            GitIntent::NameEntry(naming) => {
                self.modal = Some(Modal::NameEntry(NameEntryForm::new(naming.clone())));
                false
            }
            GitIntent::ChangeEntry(change) => {
                self.request_entry_change(change.clone());
                false
            }
            _ => true,
        });

        let mut generate_requested = false;
        let mut continue_op_requested = false;
        let mut amend_requested = false;
        if let Some(git) = &self.git {
            let mut sent = false;
            let mut reload_diff = false;
            for intent in intents {
                match intent {
                    GitIntent::GenerateMessage => generate_requested = true,
                    // Amend HEAD's message (git.md §5): reword + reload the graph, then
                    // re-select the new HEAD after the loop so the detail panel follows
                    // the reworded commit (its oid changes).
                    GitIntent::AmendMessage(message) => {
                        git.send_then_reload_graph(GitCommand::AmendMessage(message));
                        amend_requested = true;
                        sent = true;
                    }
                    // Banner Abort (git.md §10): confirmation modal first —
                    // resolutions in progress are discarded by the abort.
                    GitIntent::AbortOp => self.modal = Some(Modal::AbortOp),
                    // Banner Continue (conflicts.md §2): finalize the op once every
                    // conflict is resolved — handled after the loop (needs `&mut`).
                    GitIntent::ContinueOp => continue_op_requested = true,
                    // Resolve button / conflicted row (conflicts.md §3): open the
                    // editor and read the conflict rail; an optional focus selects
                    // the clicked file once loaded.
                    GitIntent::OpenConflictEditor { focus } => {
                        git.worker.send(GitCommand::ReadConflicts);
                        self.conflict_editor = Some(ConflictEditorState::opening(focus));
                        sent = true;
                    }
                    // Discard hunk (git.md §4): destructive, so it arms a
                    // confirmation modal capturing the open file — never straight
                    // to the worker.
                    GitIntent::DiscardHunk(hunk) => {
                        if let Some(d) = self.diff.as_ref().filter(|d| d.granular_writes_allowed())
                        {
                            self.modal = Some(Modal::DiscardHunk {
                                path: d.path.clone(),
                                hunk,
                            });
                        }
                    }
                    GitIntent::OpenDiff { path, staged } => {
                        // Another file takes the view: a buffer still open in it is
                        // written on the way out (git.md §4). A click in the sidebar has
                        // already blurred it — this covers the paths that never do, the
                        // notice's *Reload* excepted (it drops the buffer deliberately,
                        // and has cleared the editor before emitting).
                        git.flush_open_edit(&self.diff, &self.viewer);
                        git.worker.send(GitCommand::Diff {
                            path: path.clone(),
                            staged,
                        });
                        DiffState::open(&mut self.diff, DiffSource::WorkingTree { staged }, path);
                        self.viewer = None;
                        sent = true;
                    }
                    GitIntent::OpenFile(path) => {
                        git.open_in_viewer(&mut self.diff, &mut self.viewer, path);
                        sent = true;
                    }
                    // Shared flat/tree mode (M40): applied + persisted after the
                    // loop, once the `&self.git` borrow is released.
                    GitIntent::SetFileView(view) => set_file_view = Some(view),
                    GitIntent::SetDiffLayout(layout) => set_diff_layout = Some(layout),
                    other => {
                        if let Some(command) = overlay_or_command(other, self.diff.as_ref()) {
                            if matches!(
                                command,
                                GitCommand::StageHunk { .. }
                                    | GitCommand::UnstageHunk { .. }
                                    | GitCommand::StageLines { .. }
                                    | GitCommand::UnstageLines { .. }
                            ) {
                                reload_diff = true;
                            }
                            git.worker.send(command);
                            sent = true;
                        }
                    }
                }
            }
            // After granular staging, re-request the open file's diff so the overlay
            // reflects the current index state.
            if reload_diff {
                if let Some(DiffState {
                    source: DiffSource::WorkingTree { staged },
                    path,
                    view,
                    ..
                }) = &mut self.diff
                {
                    view.clear();
                    git.worker.send(GitCommand::Diff {
                        path: path.clone(),
                        staged: *staged,
                    });
                }
            }
            if sent {
                ctx.request_repaint();
            }
        }
        if let Some((root, source)) = create_worktree_request {
            let base = self.project_worktree_base(&root);
            let source = crate::git::worktree::CreateSource::Existing(source);
            self.request_create_worktree(root, source, None, base, ctx);
        }

        // Banner Continue (conflicts.md §2): the status refresh that follows clears
        // the banner once the op ends.
        if continue_op_requested {
            self.continue_op(ctx.input(|i| i.time));
            ctx.request_repaint();
        }

        // Arm the one-shot HEAD re-selection consumed by the next graph reload
        // (`&mut` needed, unavailable during the immutable-borrow intent loop).
        if amend_requested {
            if let Some(git) = self.git.as_mut() {
                git.select_head_after_amend = true;
            }
        }

        // AI generation (commit card): carried by the session's `AiRunner` — one
        // request at a time, the result comes back via `drain_ai`.
        if generate_requested {
            match self.commit_message.request_in(&self.agents) {
                Some(request) => {
                    if self.git.as_mut().is_some_and(|git| git.ai.request(request)) {
                        ctx.request_repaint();
                    }
                }
                None => self.toasts.error(
                    "No agent for the commit message — pick one in Preferences › Agents",
                    ctx.input(|i| i.time),
                ),
            }
        }

        if let Some(opener) = open_workspace_request {
            self.open_active_in(opener);
        }
        if let Some(index) = sidebar.select {
            self.workspace.set_active(index);
            // Picking a project leaves a cross-repo Helm mode for its terminal.
            if matches!(
                self.central_mode,
                CentralMode::Agents | CentralMode::PullRequests
            ) {
                self.central_mode = CentralMode::Terminal;
            }
        }
        // The sidebar's Agents entry opens the dashboard in the central area; `Esc`
        // (with no terminal focused — the dashboard owns the area) closes it.
        if sidebar.open_agents {
            self.central_mode = CentralMode::Agents;
            ctx.request_repaint();
        }
        // The Pull Requests entry opens the cockpit; `Esc` closes it (pull-requests.md §2).
        if sidebar.open_pull_requests {
            self.central_mode = CentralMode::PullRequests;
            ctx.request_repaint();
        }
        // A Done child row under the Agents entry was clicked: jump to that pane (the
        // focus then acknowledges its green, clearing the row).
        if let Some(index) = sidebar.focus_agent {
            self.focus_agent(index, ctx);
        }
        if let Some(index) = agents_select {
            if let Some(entry) = self.caches.agents.get(index) {
                self.selected_agent = Some((entry.repo_key.clone(), entry.tab_id, entry.pane_id));
            }
        }
        if let Some(index) = agents_focus {
            self.focus_agent(index, ctx);
        }
        if let Some(index) = agents_toggle {
            self.toggle_wall_agent(index, agents_wall_rect.unwrap_or(egui::Rect::ZERO));
            ctx.request_repaint();
        }
        if let Some(page) = agents_page_switch {
            self.open_wall_page(page);
            ctx.request_repaint();
        }
        // Wall relayout — the split tree's own gestures and chords (terminal.md §5,
        // keybindings §2), applied to the wall's tree exactly as the workspace applies
        // them to a tab's.
        if agents_active {
            // A grip drag carries the focus with the pane it moves, and a focus chord
            // moves it outright: either way the dashboard's selection follows the tree.
            let mut focus_moved = agents_drop.is_some();
            if let (Some(area), Some(layout)) =
                (agents_wall_rect, self.agents_wall.active_mut().layout_mut())
            {
                if let Some(drag) = agents_resize {
                    layout.resize_split(
                        drag.first,
                        drag.second,
                        drag.delta,
                        rect(area),
                        MinPane::of_cells(cell_metrics(ctx, font_size)),
                    );
                }
                if let Some(drop) = agents_drop {
                    match drop.zone {
                        crate::ui::terminal_view::DropZone::Swap => {
                            layout.swap_panes(drop.src, drop.target)
                        }
                        crate::ui::terminal_view::DropZone::Side(side) => {
                            layout.move_pane(drop.src, drop.target, side)
                        }
                    }
                }
                focus_moved |= route_wall_keys(ctx, &self.keymap, layout, area, font_size);
            }
            if focus_moved {
                if let Some(key) = self.agents_wall.active().focused().cloned() {
                    self.selected_agent = Some(key);
                }
            }
        }
        if let Some(view) = set_file_view {
            self.git_file_view = view;
            self.persist(move |prefs| Prefs {
                git_file_view: view,
                ..prefs
            });
        }
        if let Some(layout) = set_diff_layout {
            self.diff_layout = layout;
            self.persist(move |prefs| Prefs {
                diff_layout: layout,
                ..prefs
            });
        }
        // Reinsert the active review surface (taken out for the frame) into the cache
        // before the actions that open / close / mutate it run.
        if let Some(review) = pr_review_local {
            self.pr_reviews.insert(review.key.clone(), review);
        }
        if !pr_review_intents.is_empty() {
            self.apply_pr_review_intents(pr_review_intents, ctx);
        }
        if pr_refresh {
            self.refresh_pull_requests(ctx);
        }
        // Merging is outward-facing and helm cannot undo it: arm the confirmation
        // rather than posting straight away (pull-requests.md §5).
        if let Some(pr) = pr_merge {
            self.modal = Some(Modal::MergePr(Box::new(pr)));
        }
        if pr_back {
            // Leave the cockpit's browse list; keep the surface cached so reopening
            // the PR is instant (drafts + loaded diff retained).
            self.pr_active = None;
        }
        if pr_close_file {
            self.close_pr_file();
        }
        if let Some(index) = pr_select {
            self.open_pr_review(index, ctx);
        }
        if let Some(idx) = pr_select_file {
            self.select_pr_file(idx, ctx);
        }
        if pr_toggle_minor_changes {
            self.toggle_minor_changes(ctx);
        }
        if let Some(sel) = pr_select_commit {
            self.select_pr_commit(sel, ctx);
        }
        if let Some((idx, line)) = pr_open_inline {
            self.open_pr_inline_comment(idx, line, ctx);
        }
        if pr_submit_review {
            self.submit_pr_review(ctx);
        }
        if pr_checkout {
            if let Some(pr) = self.active_review().map(|review| review.pr.clone()) {
                self.request_pr_checkout(&pr, ctx);
            }
        }
        if let Some(pr) = pr_open_worktree {
            self.request_pr_checkout(&pr, ctx);
        }
        if let Some(action) = pr_agent_action {
            self.apply_pr_agent_action(action, ctx);
        }
        if let Some(url) = pr_open_url {
            let now = ctx.input(|i| i.time);
            match crate::terminal::links::open_url(&url) {
                Ok(()) => self.toasts.success("Opening pull request…", now),
                Err(err) => self.toasts.error(
                    format!("Couldn't open the pull request — {}", err.message()),
                    now,
                ),
            }
        }
        if let Some(width) = pr_set_detail_width {
            self.pr_detail_width = width;
            self.persist(move |prefs| Prefs {
                pr_detail_width: width,
                ..prefs
            });
        }
        if let Some(pr) = pr_toggle_inbox_hidden {
            self.persist(move |mut prefs| {
                prefs.pr_inbox_hidden.toggle(&pr);
                prefs
            });
        }
        // `Esc` leaves the dashboard — unless its mirrored terminal holds focus, in
        // which case `Esc` is the agent's interrupt and stays with the pane.
        if agents_active
            && !agents_terminal_focused
            && ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.central_mode = CentralMode::Terminal;
            ctx.request_repaint();
        }
        // `Esc` leaves the PR cockpit (no mirrored terminal to compete for the key) —
        // from the browse list only: inside a review the surface owns the key, and
        // stepping out of it lands on that list rather than on the terminal.
        if pr_active && !pr_review_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.central_mode = CentralMode::Terminal;
            ctx.request_repaint();
        }
        if let Some(index) = sidebar.reveal {
            reveal_in_finder(self.workspace.repo(index).map(|r| r.path.as_path()));
        }
        // File-row context menu (sidebar.md): reveal opens Finder on the file,
        // open-in-editor rides the same channel as a terminal link click.
        if let Some(path) = &file_menu.reveal {
            reveal_in_finder(Some(path.as_path()));
        }
        if let Some(path) = file_menu.open_in_editor {
            open_link.get_or_insert(LinkClick {
                action: LinkAction::File {
                    path,
                    line: None,
                    column: None,
                },
                agent: None,
            });
        }
        if let Some(index) = sidebar.remove {
            remove_repo_or_group(&mut self.workspace, index);
            self.caches.sync(&self.workspace);
            let next = prefs_from_workspace(self.prefs.clone(), &self.workspace);
            self.persist(move |_| next);
            self.request_group_refresh(ctx);
        }
        if let Some((index, branch)) = sidebar.delete_worktree {
            self.request_delete_worktree(index, branch, ctx);
        }
        if let Some(index) = sidebar.rename_worktree {
            self.open_rename_worktree_modal(index);
        }
        if let Some(index) = sidebar.create_worktree {
            self.open_create_worktree_modal(index, ctx);
        }
        if let Some(index) = sidebar.toggle_collapse {
            self.workspace.toggle_collapsed(index);
            let next = prefs_from_workspace(self.prefs.clone(), &self.workspace);
            self.persist(move |_| next);
        }
        if let Some(index) = sidebar.toggle_agents {
            self.workspace.toggle_agents_open(index);
            let next = prefs_from_workspace(self.prefs.clone(), &self.workspace);
            self.persist(move |_| next);
        }
        if let Some(index) = sidebar.toggle_hidden {
            self.set_project_hidden(index, !self.workspace.is_user_hidden(index));
        }
        if let Some(reorder) = sidebar.reorder {
            if self
                .workspace
                .reorder(reorder.from, reorder.anchor, reorder.after)
            {
                self.caches.sync(&self.workspace);
                let next = prefs_from_workspace(self.prefs.clone(), &self.workspace);
                self.persist(move |_| next);
            }
        }
        if open_feedback_request {
            self.modal = Some(Modal::Feedback(FeedbackPage::default()));
        }
        if open_phone_request {
            self.open_on_phone(ctx, ctx.input(|i| i.time));
        }
        PageActions {
            open_folder: sidebar.open,
            toggle_preferences: toggle_preferences_request,
            set_up_with_agent: sets_up == Some(true),
            open_link,
        }
    }

    pub(super) fn render_modals(
        &mut self,
        ui: &mut egui::Ui,
        palette: theme::Palette,
        ctx: &egui::Context,
    ) {
        if let Some(Modal::CreateWorktree(pending)) = self.modal.as_mut() {
            let busy = self
                .worktree_create
                .as_ref()
                .is_some_and(|runner| runner.busy());
            let mut action = crate::ui::repo_sidebar::CreateWorktreeModalAction::default();
            crate::ui::repo_sidebar::create_worktree_modal(
                ui,
                &palette,
                &crate::ui::repo_sidebar::CreateWorktreePrompt {
                    root_label: &pending.root_label,
                    root: &pending.root,
                    base: pending.base.as_deref(),
                    sources: pending.sources.as_deref().unwrap_or(&[]),
                    selected: pending.selected,
                    base_branch: &pending.base_branch,
                    taken: &pending.taken,
                    error: pending.error.as_deref(),
                    loading: pending.sources.is_none() && pending.error.is_none(),
                    busy,
                },
                &mut pending.view,
                &mut action,
            );
            // Selection first: create can ride the same frame as a filter-driven
            // reselect (Enter right after typing).
            if let Some(selection) = action.select {
                pending.selected = Some(selection);
                pending.error = None;
            }
            let request = if action.create {
                create_request_from(pending)
            } else {
                None
            };
            if let Some((root, source, name, base)) = request {
                self.request_create_worktree(root, source, name, base, ctx);
                ctx.request_repaint();
            } else if action.dismiss {
                self.modal = None;
            }
            return;
        }

        // Rename worktree (worktrees.md §6): the move is a directory rename, fast
        // enough to run on the frame — no runner. A refusal (locked worktree,
        // destination taken) keeps the modal open with the reason inline.
        if let Some(Modal::RenameWorktree(pending)) = self.modal.as_mut() {
            let mut action = crate::ui::repo_sidebar::RenameModalAction::default();
            crate::ui::repo_sidebar::rename_worktree_modal(
                ui,
                &palette,
                &crate::ui::repo_sidebar::RenameWorktreePrompt {
                    path: &pending.path,
                    error: pending.error.as_deref(),
                },
                &mut pending.view,
                &mut action,
            );
            if action.rename {
                let root = pending.root.clone();
                let path = pending.path.clone();
                let name = pending.view.name.clone();
                let now = ctx.input(|i| i.time);
                match self.rename_worktree(&root, &path, &name, ctx) {
                    Ok(moved) => {
                        self.modal = None;
                        let label = moved
                            .file_name()
                            .unwrap_or(moved.as_os_str())
                            .to_string_lossy();
                        self.toasts
                            .success(format!("Renamed worktree — {label}"), now);
                    }
                    Err(message) => {
                        if let Some(Modal::RenameWorktree(pending)) = self.modal.as_mut() {
                            pending.error = Some(message);
                        }
                    }
                }
                ctx.request_repaint();
            } else if action.dismiss {
                self.modal = None;
            }
            return;
        }

        if let Some(Modal::NameEntry(form)) = self.modal.as_mut() {
            let Some(root) = self.workspace.active_repo().map(|repo| repo.path.as_path()) else {
                self.modal = None;
                return;
            };
            let action = name_entry_modal(ui, &palette, root, form);
            if let Some(change) = action.change {
                self.modal = None;
                self.request_entry_change(change);
                ctx.request_repaint();
            } else if action.dismiss {
                self.modal = None;
            }
            return;
        }

        if let Some(Modal::TrustProjects(untrusted)) = self.modal.as_ref() {
            let action = crate::ui::trust_projects_modal::trust_projects_modal(
                ui,
                &palette,
                &untrusted.repositories,
            );
            if action.trust {
                if let Some(Modal::TrustProjects(trusted)) = self.modal.take() {
                    self.open_trusted_projects(trusted.opening, ctx);
                }
            } else if action.dismiss {
                self.modal = None;
            }
            return;
        }

        if matches!(self.modal, Some(Modal::CommandPalette(_))) {
            self.render_command_palette(ui, &palette, ctx);
            return;
        }
        if matches!(self.modal, Some(Modal::PhoneAccess)) {
            self.render_phone_access_modal(ui, &palette, ctx);
            return;
        }
        if matches!(self.modal, Some(Modal::FirstMove(_))) {
            self.render_first_move(ui, &palette, ctx);
            return;
        }
        if matches!(self.modal, Some(Modal::Move(_))) {
            self.render_move(ui, &palette, ctx);
            return;
        }
        if matches!(self.modal, Some(Modal::WhatsNew)) {
            if crate::ui::release_notes::modal(ui, &mut self.commonmark_cache) {
                self.modal = None;
            }
            return;
        }

        if let Some(Modal::LaunchWorkflow(form)) = self.modal.as_mut() {
            let action =
                crate::ui::workflow_launch_modal::workflow_launch_modal(ui, &palette, form);
            if action.launch {
                if let Some(Modal::LaunchWorkflow(form)) = self.modal.take() {
                    self.launch_workflow(&form.workflow, &form.values, ctx);
                }
                ctx.request_repaint();
            } else if action.dismiss {
                self.modal = None;
            }
            return;
        }

        // Feedback (specs/feedback.md): Submit opens the GitHub "new issue" form
        // pre-filled in the browser (synchronous, instant) and closes the modal.
        if let Some(Modal::Feedback(page)) = self.modal.as_mut() {
            let action = feedback_modal(ui, &palette, page);
            if action.submit {
                let now = ctx.input(|i| i.time);
                match crate::feedback::open_issue(page.kind, &page.description) {
                    Ok(()) => self.toasts.success("Opening GitHub…", now),
                    Err(err) => self
                        .toasts
                        .error(format!("Feedback failed — {}", err.message()), now),
                }
                self.modal = None;
                ctx.request_repaint();
            } else if action.dismiss {
                self.modal = None;
            }
            return;
        }

        // Tag deletion (graph tag menu, git.md §9): the modal mutates its "Also
        // delete on origin" checkbox (`also_remote`), so it is handled here with a
        // mutable borrow rather than in the shared read-only match below. Checked,
        // the remote deletion runs first on the sync runner (busy ⇒ refusal toast,
        // nothing happens — never a silent half) and the local one is enqueued
        // behind its success (`sync_follow_up`); unchecked, the local deletion goes
        // straight to the worker, graph reloaded behind it.
        if let Some(Modal::DeleteTag { tag, also_remote }) = self.modal.as_mut() {
            let has_remote = self.git.as_ref().is_some_and(|git| git.has_remote);
            let mut modal_action = DeleteModalAction::default();
            delete_tag_modal(
                ui,
                &palette,
                tag,
                has_remote,
                also_remote,
                &mut modal_action,
            );
            if modal_action.confirm {
                let tag = tag.clone();
                let also_remote = *also_remote;
                self.modal = None;
                if let Some(git) = self.git.as_mut() {
                    let now = ctx.input(|i| i.time);
                    if also_remote {
                        git.request_sync(
                            SyncCommand::DeleteRemoteThenLocalTag(tag),
                            &mut self.toasts,
                            now,
                        );
                    } else {
                        git.send_then_reload_graph(GitCommand::DeleteTag(tag));
                    }
                    ctx.request_repaint();
                }
            } else if modal_action.dismiss {
                self.modal = None;
            }
            return;
        }

        if let Some(modal) = &self.modal {
            let mut modal_action = DeleteModalAction::default();
            match modal {
                Modal::DeleteWorktree(pending) => {
                    delete_worktree_modal(ui, &palette, &pending.prompt, &mut modal_action)
                }
                Modal::DeleteBranch(target) => {
                    delete_branch_modal(ui, &palette, target, &mut modal_action)
                }
                Modal::DropStash(target) => {
                    delete_stash_modal(ui, &palette, target, &mut modal_action)
                }
                Modal::ResetHard { branch, short, .. } => {
                    reset_hard_modal(ui, &palette, branch, short, &mut modal_action)
                }
                Modal::AbortOp => abort_op_modal(ui, &palette, &mut modal_action),
                Modal::Quit => match quit_modal(ui, &palette, &self.hosts_at_work()) {
                    Some(QuitChoice::Cancel) => modal_action.dismiss = true,
                    Some(choice) => {
                        self.quitting = Some(choice);
                        modal_action.confirm = true;
                    }
                    None => {}
                },
                Modal::MergePr(pr) => {
                    crate::ui::pull_requests_view::merge_modal(ui, &palette, pr, &mut modal_action)
                }
                Modal::ForcePush { branch, remote, .. } => {
                    force_push_modal(ui, &palette, branch, remote, &mut modal_action)
                }
                Modal::DiscardHunk { .. } => discard_hunk_modal(ui, &palette, &mut modal_action),
                Modal::CreateWorktree(_)
                | Modal::RenameWorktree(_)
                | Modal::NameEntry(_)
                | Modal::DeleteTag { .. }
                | Modal::Feedback(_)
                | Modal::CommandPalette(_)
                | Modal::PhoneAccess
                | Modal::TrustProjects(_)
                | Modal::FirstMove(_)
                | Modal::Move(_)
                | Modal::LaunchWorkflow(_)
                | Modal::WhatsNew => {
                    unreachable!("handled above")
                }
            }
            if modal_action.confirm {
                match self.modal.take() {
                    Some(Modal::DeleteWorktree(PendingDelete {
                        root,
                        path,
                        label,
                        branch,
                        ..
                    })) => {
                        self.delete_runner(ctx).request(DeleteRequest {
                            root,
                            path,
                            label,
                            options: DeleteOptions {
                                force: true,
                                branch,
                            },
                        });
                    }
                    // Branch deletion (graph context menu, git.md §9): local to the
                    // worker (graph reloaded behind, FIFO), remote to the SyncRunner
                    // (refresh status+graph via drain_sync).
                    Some(Modal::DeleteBranch(target)) => {
                        if let Some(git) = self.git.as_mut() {
                            // One network op at a time (git.md §10): never a silently
                            // lost deletion. `Both` goes remote first; the local branch
                            // is enqueued only after the remote deletion reply succeeds
                            // (`drain_sync_refresh`).
                            let network = match target {
                                DeleteBranchTarget::Local(name) => {
                                    git.send_then_reload_graph(GitCommand::DeleteBranch(name));
                                    None
                                }
                                DeleteBranchTarget::Remote(name) => {
                                    Some(SyncCommand::DeleteRemoteBranch(name))
                                }
                                DeleteBranchTarget::Both { local, remote } => {
                                    Some(SyncCommand::DeleteRemoteThenLocalBranch { remote, local })
                                }
                            };
                            if let Some(command) = network {
                                if !git.sync.request(command) {
                                    let now = ctx.input(|i| i.time);
                                    self.toasts
                                        .error("Another network operation is in progress", now);
                                }
                            }
                            ctx.request_repaint();
                        }
                    }
                    // Stash deletion (stash row context menu, git.md §9): to the worker,
                    // graph reloaded behind (FIFO) so the row disappears at once.
                    Some(Modal::DropStash(target)) => {
                        if let Some(git) = self.git.as_ref() {
                            git.send_then_reload_graph(GitCommand::StashDropAt(target.oid));
                            ctx.request_repaint();
                        }
                    }
                    // Hard reset confirmed (graph row menu, git.md §9): to the
                    // worker, graph reloaded behind (FIFO) so the moved branch and
                    // the reset working tree show at once.
                    Some(Modal::ResetHard { target, .. }) => {
                        if let Some(git) = self.git.as_ref() {
                            git.send_then_reload_graph(GitCommand::Reset {
                                target,
                                mode: git2::ResetType::Hard,
                            });
                            ctx.request_repaint();
                        }
                    }
                    // Merge confirmed (pull-requests.md §5): off-thread on the post
                    // runner; the success toast and the list refresh land in
                    // `poll_pr_post`, which also drops the merged PR's review.
                    Some(Modal::MergePr(pr)) => {
                        self.request_pr_merge(ctx, *pr);
                    }
                    Some(Modal::Quit) => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    // Abort confirmed (banner, git.md §10): to the sync runner —
                    // one op at a time, outcome toast + refresh via drain_sync.
                    Some(Modal::AbortOp) => {
                        if let Some(git) = self.git.as_mut() {
                            git.request_sync(
                                SyncCommand::AbortOp,
                                &mut self.toasts,
                                ctx.input(|i| i.time),
                            );
                            ctx.request_repaint();
                        }
                    }
                    // Force push confirmed (Push chevron, git.md §10): to the sync
                    // runner — `--force-with-lease` pinned to the oid captured when
                    // the modal was armed, outcome toast + refresh via drain_sync
                    // (a lease refusal surfaces as a persistent toast).
                    Some(Modal::ForcePush { branch, lease, .. }) => {
                        if let Some(git) = self.git.as_mut() {
                            git.request_sync(
                                SyncCommand::ForcePush { branch, lease },
                                &mut self.toasts,
                                ctx.input(|i| i.time),
                            );
                            ctx.request_repaint();
                        }
                    }
                    // Discard hunk confirmed (diff view, git.md §4): to the worker,
                    // then re-request the open diff so the overlay reflects the
                    // reverted working tree (as granular staging does).
                    Some(Modal::DiscardHunk { path, hunk }) => {
                        let reload = if let Some(DiffState {
                            source: DiffSource::WorkingTree { staged },
                            path: dpath,
                            view,
                            ..
                        }) = &mut self.diff
                        {
                            view.clear();
                            Some((dpath.clone(), *staged))
                        } else {
                            None
                        };
                        if let Some(git) = self.git.as_ref() {
                            git.worker.send(GitCommand::DiscardHunk { path, hunk });
                            if let Some((dpath, staged)) = reload {
                                git.worker.send(GitCommand::Diff {
                                    path: dpath,
                                    staged,
                                });
                            }
                            ctx.request_repaint();
                        }
                    }
                    Some(
                        Modal::CreateWorktree(_)
                        | Modal::RenameWorktree(_)
                        | Modal::NameEntry(_)
                        | Modal::DeleteTag { .. }
                        | Modal::Feedback(_)
                        | Modal::CommandPalette(_)
                        | Modal::PhoneAccess
                        | Modal::TrustProjects(_)
                        | Modal::FirstMove(_)
                        | Modal::Move(_)
                        | Modal::LaunchWorkflow(_)
                        | Modal::WhatsNew,
                    )
                    | None => {}
                }
            } else if modal_action.dismiss {
                self.modal = None;
            }
        }
    }

    pub(super) fn flush_persistence(
        &mut self,
        ctx: &egui::Context,
        sidebars_were: SidebarVisibility,
    ) {
        self.persist_sidebar_widths_if_changed(ctx);
        self.persist_sidebar_visibility_if_changed(sidebars_were);
        self.persist_git_section_split_if_changed();
        self.flush_prefs_if_due(ctx);
    }
}

/// The force-push confirmation, pinned to the remote tip the session is
/// **displaying** (git.md §10). The pin belongs here, not to the runner: a lease
/// read at push time is compared against a remote-tracking ref the background
/// fetch refreshes every 10 s, so it would always agree with itself and never
/// refuse. `None` when there is nothing to arm — no session, detached HEAD, or no
/// upstream tip to overwrite.
pub(crate) fn armed_force_push(git: Option<&super::git_session::GitSession>) -> Option<Modal> {
    let git = git?;
    let (Branch::Named(branch), Some(remote), Some(lease)) =
        (&git.branch, &git.upstream_remote, git.upstream_oid)
    else {
        return None;
    };
    Some(Modal::ForcePush {
        branch: branch.clone(),
        remote: remote.clone(),
        lease,
    })
}

/// *Paired <date> · Last seen <age>* under a device of Preferences › Phone.
fn phone_device_row(device: &crate::remote::devices::PairedDevice, now_ms: u64) -> PhoneDeviceRow {
    let seen_secs = now_ms.saturating_sub(device.last_seen_ms) / 1000;
    PhoneDeviceRow {
        name: device.name.clone(),
        detail: format!(
            "Paired {} · Last seen {}",
            crate::ui::format_date((device.paired_at_ms / 1000) as i64),
            crate::pull_requests::model::age_label(seen_secs as i64)
        ),
    }
}

/// What an agent does, and on which host when it is not here.
fn agent_detail(entry: &crate::app::git_session::AgentEntry, now_ms: u64) -> String {
    let doing = match entry.badge {
        AgentBadge::Working => "Working…".to_owned(),
        AgentBadge::Waiting => "Needs you".to_owned(),
        AgentBadge::Done => finished_ago(now_ms.saturating_sub(entry.last_output_ms)),
        _ => "Idle".to_owned(),
    };
    match &entry.host {
        Some(host) => format!("{doing} · on {host}"),
        None => doing,
    }
}

/// Compact caption for a finished agent on the dashboard (the green arms ~6 s
/// after the last output, so sub-minute reads "just now").
/// The agents the sidebar lists under its Agents entry, by their index in `agents`:
/// those done in workspace order, then those waiting on the user.
fn agent_children(
    agents: &[super::git_session::AgentEntry],
) -> impl Iterator<Item = (usize, &super::git_session::AgentEntry)> {
    [AgentBadge::Done, AgentBadge::Waiting]
        .into_iter()
        .flat_map(move |badge| {
            let listed = agents.iter().enumerate();
            listed.filter(move |(_, entry)| entry.badge == badge)
        })
}

fn finished_ago(elapsed_ms: u64) -> String {
    let since = std::time::Duration::from_millis(elapsed_ms);
    format!(
        "Finished {}",
        crate::conversation::background::ended_label(since)
    )
}

/// Display name of a project root: its folder name, falling back to the full
/// path when there is none (e.g. a filesystem root).
pub(super) fn project_root_label(root: &Path) -> String {
    root.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string())
}

/// Keeps the Terminals wall in step with what is running (specs/agents.md §5), and with
/// the page's selection. Off screen it only rearms the seed — `live` is empty then, and
/// pruning against it would wipe a wall the user set up. On screen: an agent that stopped
/// running loses its tile **on every page**, since a parked composition mirrors dead panes
/// just the same; the **first** frame of a visit seeds an empty wall with the selected
/// agent, so the view never opens on an empty grid, while a wall the user emptied
/// afterwards stays empty for the rest of the visit; and the tree's focus tracks the
/// selection, so the wall marks the tile the keyboard drives. Only the page on screen is
/// seeded and focused — a page the user flips to empty is their answer, as an emptied wall
/// is.
///
/// Takes the two fields rather than `&mut self`: the frame's agent rows borrow
/// `caches.agents` throughout.
pub(super) fn sync_agents_wall<K: Clone + PartialEq>(
    pages: &mut crate::agents_wall::AgentWallPages<K>,
    seeded: &mut bool,
    live: &[K],
    selected: Option<&K>,
    on_screen: bool,
) {
    if !on_screen {
        *seeded = false;
        return;
    }
    for wall in pages.all_mut() {
        wall.retain(|key| live.contains(key));
    }
    let wall = pages.active_mut();
    if !*seeded {
        *seeded = true;
        if let (true, Some(key)) = (wall.is_empty(), selected) {
            wall.show(key.clone(), rect(egui::Rect::ZERO));
        }
    }
    if let Some(key) = selected {
        wall.set_focus(key);
    }
}

/// The pane's terminal, its input forwarded to the PTY; `true` when clicked.
/// The central area of a page that keeps clear of the sidebars.
fn central_page(ui: &mut egui::Ui) -> egui::Ui {
    let room = ui.available_rect_before_wrap();
    ui.new_child(egui::UiBuilder::new().id_salt("central_page").max_rect(
        room - egui::Margin {
            top: 0,
            ..CENTRAL_PAGE_MARGIN
        },
    ))
}

#[allow(clippy::too_many_arguments)]
fn live_terminal(
    ui: &mut egui::Ui,
    pane: &mut Pane,
    slot: PaneSlot,
    font_size: f32,
    term_palette: &TermPalette,
    palette: &theme::Palette,
    clear_shortcut: Option<Shortcut>,
    any_focused: &mut bool,
    open_link: &mut Option<LinkAction>,
) -> bool {
    let exited = pane.has_exited();
    // Resolve the live cwd for link detection only while Cmd is held, so the
    // proc_pidinfo syscall stays off the per-frame path (terminal.md §12).
    let cmd_held = ui
        .ctx()
        .input(|i| i.modifiers.command || i.modifiers.mac_cmd);
    let link_cwd = (cmd_held && !exited).then(|| {
        pane.shell_pid()
            .and_then(crate::terminal::cwd::live_cwd)
            .unwrap_or_else(|| pane.spawn_cwd().to_path_buf())
    });
    let surface = ui.available_rect_before_wrap();
    let margin = ui.interact(
        surface,
        ui.id().with("terminal_margin"),
        egui::Sense::click(),
    );
    ui.painter().rect_filled(
        surface,
        0.0,
        crate::ui::terminal_view::rgb(term_palette.background),
    );
    let pane_rect = egui::Rect::from_min_max(
        surface.min + slot.terminal_inset,
        surface.max - egui::vec2(slot.terminal_inset.x, 0.0),
    );
    let mut ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("terminal")
            .max_rect(pane_rect),
    );
    let ui = &mut ui;
    let input = terminal_view(
        ui,
        pane.grid(),
        term_palette,
        font_size,
        slot.focused,
        exited,
        clear_shortcut,
        link_cwd.as_deref(),
    );
    if let Some(link) = input.open_link {
        *open_link = Some(link);
    }
    let focus_id = ui.id().with("terminal_focus");
    if ui.ctx().memory(|m| m.has_focus(focus_id)) {
        *any_focused = true;
    }
    if exited {
        if input.relaunch {
            let _ = pane.relaunch();
        }
    } else {
        if input.clear {
            pane.clear();
        }
        if let Some(scroll) = input.scroll {
            pane.scroll(scroll);
        }
        let take_back = pane.is_sized_by_phone() && phone_sized_banner(ui, pane_rect, palette);
        let acted = take_back
            || input.clicked
            || input.paste.is_some()
            || !input.bytes.is_empty()
            || !input.mouse_bytes.is_empty();
        if acted {
            let _ = pane.claim_desktop();
        }
        if !input.scroll_bytes.is_empty() {
            let _ = pane.input(&input.scroll_bytes);
        }
        if !input.mouse_bytes.is_empty() {
            let _ = pane.input(&input.mouse_bytes);
        }
        if !input.bytes.is_empty() {
            let _ = pane.input(&input.bytes);
        }
        if let Some(text) = &input.paste {
            let _ = pane.paste(text);
        }
        let _ = pane.fit_desktop(input.size);
    }
    input.clicked || margin.clicked()
}

/// Mirrors agent `idx`'s live pane into a dashboard card (list panel or column
/// terminal). `focused` is true for the single `selected` agent; clicking an
/// unfocused card returns `true` so the caller can promote it. Missing keys or
/// panes render nothing — agents come and go between watch ticks.
#[allow(clippy::too_many_arguments)]
fn mirror_agent_terminal(
    ui: &mut egui::Ui,
    panes: &mut HashMap<PaneKey, Panes>,
    keys: &[(RepoKey, TabId, PaneId)],
    idx: usize,
    selected: Option<&(RepoKey, TabId, PaneId)>,
    font_size: f32,
    term_palette: &TermPalette,
    palette: &theme::Palette,
    clear_shortcut: Option<Shortcut>,
    any_focused: &mut bool,
    open_link: &mut Option<LinkClick>,
    chats: &mut PaneChats<'_>,
) -> bool {
    let Some(key) = keys.get(idx) else {
        return false;
    };
    let focused = selected == Some(key);
    let (rk, tid, pid) = key;
    let Some(panes) = panes.get_mut(&(rk.clone(), *tid)) else {
        return false;
    };
    let mut link = None;
    let clicked = render_pane(
        ui,
        panes,
        PaneSlot {
            id: *pid,
            focused,
            terminal_inset: egui::Vec2::ZERO,
        },
        font_size,
        term_palette,
        palette,
        clear_shortcut,
        any_focused,
        &mut link,
        Some(chats),
    );
    if let Some(action) = link {
        *open_link = Some(LinkClick {
            action,
            agent: Some(idx),
        });
    }
    clicked
}

/// One pane as its surface shows it.
#[derive(Clone, Copy)]
struct PaneSlot {
    id: PaneId,
    focused: bool,
    /// Margin of the terminal on its left, right and top.
    terminal_inset: egui::Vec2,
}

#[allow(clippy::too_many_arguments)]
fn render_pane(
    ui: &mut egui::Ui,
    panes: &mut HashMap<PaneId, TerminalState>,
    slot: PaneSlot,
    font_size: f32,
    term_palette: &TermPalette,
    palette: &theme::Palette,
    clear_shortcut: Option<Shortcut>,
    any_focused: &mut bool,
    open_link: &mut Option<LinkAction>,
    mut chats: Option<&mut PaneChats<'_>>,
) -> bool {
    let shown = render_view(
        ui,
        panes,
        slot,
        font_size,
        term_palette,
        palette,
        clear_shortcut,
        any_focused,
        open_link,
        chats.as_deref_mut(),
    );
    if let (Some(TerminalState::Live(pane)), Some(chats)) = (panes.get(&slot.id), chats) {
        if let Some(choice) = shown.host {
            chats.host_choice = Some((pane.uid(), choice));
        }
    }
    shown.clicked
}

/// What the user did in one pane this frame.
#[derive(Default)]
struct ViewOutput {
    clicked: bool,
    /// In the menu of its session's machine.
    host: Option<HostChoice>,
}

/// The chat or the terminal of a pane, and the switch between them.
#[allow(clippy::too_many_arguments)]
fn render_view(
    ui: &mut egui::Ui,
    panes: &mut HashMap<PaneId, TerminalState>,
    slot: PaneSlot,
    font_size: f32,
    term_palette: &TermPalette,
    palette: &theme::Palette,
    clear_shortcut: Option<Shortcut>,
    any_focused: &mut bool,
    open_link: &mut Option<LinkAction>,
    chats: Option<&mut PaneChats<'_>>,
) -> ViewOutput {
    let focused = slot.focused;
    match panes.get_mut(&slot.id) {
        Some(TerminalState::Live(pane)) => {
            // On screen this frame: let its reader pace the event loop (cleared for
            // all panes at frame start, so unpainted panes stay silent).
            pane.set_visible(true);
            pane.set_reply_palette(*term_palette);
            let pane_rect = ui.max_rect();
            let uid = pane.uid();
            let no_chat = chats.as_ref().and_then(|chats| chats.no_chat(uid));
            let switch = chats
                .as_ref()
                .and_then(|chats| chats.switches.get(&uid).cloned());
            let is_held = switch.as_ref().is_some_and(HostSwitch::holds_messages);
            let over_terminal = |ui: &mut egui::Ui| {
                let switch = switch.as_ref()?;
                host_switch(ui, palette, pane_rect, switch)
            };
            let chat = chats.and_then(|chats| {
                let conversations = chats.conversations;
                chats.chat_of(uid).map(|chat| (chat, conversations))
            });
            let Some((chat, conversations)) = chat else {
                let clicked = live_terminal(
                    ui,
                    pane,
                    slot,
                    font_size,
                    term_palette,
                    palette,
                    clear_shortcut,
                    any_focused,
                    open_link,
                );
                if let Some(no_chat) = no_chat {
                    crate::ui::chat_view::no_chat_view_switch(
                        ui,
                        palette,
                        pane_rect,
                        no_chat.reason(),
                    );
                }
                return ViewOutput {
                    clicked,
                    host: over_terminal(ui),
                };
            };
            if chat.shows_chat() {
                let mut output =
                    crate::ui::chat_view::chat_view(ui, palette, &mut chat.chat, focused);
                for command in output.commands() {
                    if is_held {
                        chat.hold(command);
                    } else {
                        chat.command(pane, conversations, command);
                    }
                }
                chat.search_files(output.mention_query.as_deref(), ui.ctx());
                if output.attach {
                    chat.pick_attachments();
                }
                if output.list_sessions {
                    chat.list_sessions();
                }
                if let Some(answer) = output.answer {
                    chat.answer(uid, conversations, answer);
                }
                if output.to_terminal {
                    chat.toggle();
                }
                if let Some(link) = output.open {
                    *open_link = Some(link);
                }
                reveal_in_finder(output.reveal.as_deref());
                *any_focused |= output.typing;
                ViewOutput {
                    clicked: output.clicked,
                    host: output.host,
                }
            } else {
                let clicked = live_terminal(
                    ui,
                    pane,
                    slot,
                    font_size,
                    term_palette,
                    palette,
                    clear_shortcut,
                    any_focused,
                    open_link,
                );
                if crate::ui::chat_view::terminal_view_switch(ui, palette, pane_rect) {
                    chat.toggle();
                }
                ViewOutput {
                    clicked,
                    host: over_terminal(ui),
                }
            }
        }
        Some(TerminalState::Failed(err)) => {
            ui.centered_and_justified(|ui| {
                ui.label(
                    egui::RichText::new(format!("Terminal unavailable: {err}"))
                        .color(palette.text_muted),
                );
            });
            ViewOutput::default()
        }
        None => ViewOutput::default(),
    }
}
