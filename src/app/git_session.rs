//! Background git session: drains the worker's replies into the per-repo
//! caches (status / diff / graph / commit detail / rebase plan) consumed by the
//! UI, plus the diff-overlay and file-viewer state and cache keys (git.md,
//! files.md, architecture.md).

use std::collections::BTreeSet;

use super::*;
use crate::files::content::{FileSnapshot, ReadOutcome, Stamp};
use crate::files::entry_change::EntryChange;
use crate::files::search::runner::SearchRunner;
use crate::files::tint::StatusTints;
use crate::files::tree::{shown_folders, Listings};

/// Stable repo identity (M17-11): path canonicalized once at key creation — cache
/// keys survive workspace reorders and removals, no positional reindexing.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct RepoKey(PathBuf);

impl RepoKey {
    pub(crate) fn of(path: &Path) -> RepoKey {
        RepoKey(canonical_path(path))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

/// Live terminal sessions are keyed by **(repo, tab)** identity: each tab of a repo
/// carries its own pane tree (terminal.md §10), hence its own set of PTYs. Switching
/// tab or repo does not touch the sets of the other keys.
pub(crate) type PaneKey = (RepoKey, TabId);

/// Commit-drafting state of a repo that is **not** the active one, preserved
/// across switches (the `GitSession` is re-spawned on switch). Parked on
/// switch-out, restored on switch-back: a typed message never shows under
/// another repo, and an in-flight AI generation is not cancelled — its runner
/// (background thread + result channel) lives on here until the repo is
/// reopened, where the queued suggestion is drained into the inputs.
pub(crate) struct CommitDraft {
    pub(crate) subject: String,
    pub(crate) description: String,
    pub(crate) ai: AiRunner,
}

/// One running (or recently finished) agent, for the cross-repo dashboard
/// (specs/agents.md). Rebuilt each agent-watch tick from `panes` +
/// `agent_watch`; carries the stable identity needed to focus it on click and
/// the labels the page renders.
#[derive(Clone)]
pub(crate) struct AgentEntry {
    pub(crate) repo_key: RepoKey,
    /// Project name = the group root's name; a root and its worktrees share it so
    /// the dashboard groups them under one card (specs/agents.md §5).
    pub(crate) group_name: String,
    pub(crate) branch: Option<String>,
    pub(crate) tab_id: TabId,
    pub(crate) pane_name: String,
    pub(crate) pane_id: PaneId,
    pub(crate) agent: &'static str,
    /// What the agent is doing, for its sidebar row (specs/agents.md §6).
    pub(crate) recap: String,
    /// Last prompt of a Claude Code session, from its transcript (specs/agents.md §6).
    pub(crate) last_prompt: Option<String>,
    /// The name of the one that runs the agent, when it is not this Mac (hosts.md §2).
    pub(crate) host: Option<String>,
    pub(crate) badge: AgentBadge,
    /// Monotonic stamp (`activity::now_ms`) of the pane's last spontaneous output
    /// — the page renders "finished <ago>" off the live clock.
    pub(crate) last_output_ms: u64,
    /// Monotonic stamp of the **rising edge** into `Done` (`None` in any other
    /// state), held for as long as the green lasts: the dashboard flashes the tile
    /// for a moment after a turn lands. Not `last_output_ms` — the badge only flips
    /// once the silence window has passed, so the output stamp is already stale.
    pub(crate) done_at_ms: Option<u64>,
}

/// Agents running in the worktree keyed `key`, for its sidebar row's fold-out list
/// (specs/agents.md §6); `agents` is already in workspace order.
pub(crate) fn row_agents<'a>(
    agents: &'a [AgentEntry],
    key: Option<&RepoKey>,
) -> Vec<crate::ui::repo_sidebar::RowAgent<'a>> {
    agents
        .iter()
        .enumerate()
        .filter(|(_, e)| Some(&e.repo_key) == key)
        .map(|(index, e)| crate::ui::repo_sidebar::RowAgent {
            index,
            badge: e.badge,
            recap: &e.recap,
            last_prompt: e.last_prompt.as_deref(),
            host: e.host.as_deref(),
        })
        .collect()
}

/// Per-repo UI state under one roof (M17-11), reconciled by `sync` after every
/// workspace mutation. Stable keys mean a removal/regroup/close only ever *drops*
/// entries — nothing shifts.
#[derive(Default)]
pub(crate) struct RepoCaches {
    /// Workspace order → key, rebuilt by `sync`: per-frame lookups never touch the
    /// filesystem (canonicalization happens once per mutation).
    pub(crate) keys: Vec<RepoKey>,
    pub(crate) panes: HashMap<PaneKey, Panes>,
    /// The per-worktree Run terminal process (git.md §3): one PTY per repo key,
    /// shared by every tab of that worktree. Spawned on demand by the Run button,
    /// dropped (killing its tree) on Stop or when the worktree leaves the workspace.
    pub(crate) run_panes: HashMap<RepoKey, TerminalState>,
    /// Each worktree's browser (browser.md), made the first time its sidebar shows.
    pub(crate) browsers: HashMap<RepoKey, super::browser_sidebar::WorktreeBrowser>,
    /// Aggregated badge per repo (sidebar), recomputed at tick.
    pub(crate) agent_badges: HashMap<RepoKey, AgentBadge>,
    /// Flat list of agents across every repo (cross-repo dashboard), rebuilt at
    /// tick and read by the Agents page; ordered by workspace then pane.
    pub(crate) agents: Vec<AgentEntry>,
    /// Current branch per repo, for the sidebar's second line. Refreshed on sync
    /// triggers + on every workspace mutation; the active row also follows the live
    /// `GitSession` snapshot (checkout from the terminal or the graph).
    pub(crate) branch_labels: HashMap<RepoKey, String>,
    /// Uncommitted line stats `(additions, deletions)` per dirty repo, for the
    /// sidebar's right-edge `+N −M`. Membership = dirty (value may be `(0, 0)` for a
    /// change with no countable lines). Refreshed for all repos by the off-thread
    /// group refresh; the active repo also follows its live `GitSession` status every
    /// frame.
    pub(crate) dirty: HashMap<RepoKey, (usize, usize)>,
    /// Last graph (+ page size) per left-behind repo: switching back to a repo in
    /// Graph mode displays it immediately while the worker reloads a fresh graph — no
    /// more loader on switch-back.
    pub(crate) graph_cache: HashMap<RepoKey, (Graph, usize)>,
    /// Per-repo commit-drafting state parked while the repo is inactive (message
    /// draft + AI runner, see [`CommitDraft`]): the active repo's draft lives in
    /// `git_panel_state` and its runner in the `GitSession`.
    pub(crate) commit_drafts: HashMap<RepoKey, CommitDraft>,
    /// The mutation lock of each repo, outliving the sessions that use it: a
    /// session re-spawned on the same repo adopts the lock, so an op left
    /// running by the previous one still refuses mutations (git.md §9).
    pub(crate) mutation_locks: HashMap<RepoKey, MutationLock>,
    /// Memoized graph lanes (M10-8): content-addressed (reconciles by comparison,
    /// including on repo switch), nothing to re-key.
    pub(crate) lane_cache: LaneCache,
}

impl RepoCaches {
    /// Clears every live pane's "painted this frame" flag (called at frame start).
    /// The render path re-sets it for the panes it actually draws; a pane left
    /// false keeps reading into its grid without pacing the event loop.
    pub(crate) fn clear_pane_visibility(&self) {
        for panes in self.panes.values() {
            for state in panes.values() {
                if let TerminalState::Live(pane) = state {
                    pane.set_visible(false);
                }
            }
        }
        for state in self.run_panes.values() {
            if let TerminalState::Live(pane) = state {
                pane.set_visible(false);
            }
        }
    }

    /// Single reconciliation point (M17-11): rebuild the order→key alignment and
    /// drop every entry whose repo or tab no longer exists in the workspace.
    /// Dropping a pane set kills its process trees (`Pty::drop`).
    pub(crate) fn sync(&mut self, workspace: &Workspace) {
        self.keys = workspace.repos().map(|r| RepoKey::of(&r.path)).collect();
        let live_tabs: std::collections::HashSet<PaneKey> = workspace
            .all_tab_ids()
            .filter_map(|(i, id)| Some((self.keys.get(i)?.clone(), id)))
            .collect();
        self.panes.retain(|key, _| live_tabs.contains(key));
        self.run_panes.retain(|key, _| self.keys.contains(key));
        self.browsers.retain(|key, _| self.keys.contains(key));
        self.agent_badges.retain(|key, _| self.keys.contains(key));
        self.branch_labels.retain(|key, _| self.keys.contains(key));
        self.dirty.retain(|key, _| self.keys.contains(key));
        self.graph_cache.retain(|key, _| self.keys.contains(key));
        self.commit_drafts.retain(|key, _| self.keys.contains(key));
        self.mutation_locks.retain(|key, _| self.keys.contains(key));
    }

    /// Carries every entry of a renamed worktree over to its new key (worktrees.md
    /// §6). The keys are the repo's canonical path, so a rename would otherwise read
    /// as a repo leaving the workspace: `sync` would drop the pane sets and kill
    /// their process trees — an agent running in the renamed worktree included.
    pub(crate) fn rekey(&mut self, from: &RepoKey, to: &RepoKey) {
        fn carry<V>(map: &mut HashMap<RepoKey, V>, from: &RepoKey, to: &RepoKey) {
            if let Some(value) = map.remove(from) {
                map.insert(to.clone(), value);
            }
        }
        let swap = |key: RepoKey| if &key == from { to.clone() } else { key };
        self.panes = std::mem::take(&mut self.panes)
            .into_iter()
            .map(|((repo, tab), panes)| ((swap(repo), tab), panes))
            .collect();
        carry(&mut self.run_panes, from, to);
        carry(&mut self.browsers, from, to);
        carry(&mut self.agent_badges, from, to);
        carry(&mut self.branch_labels, from, to);
        carry(&mut self.dirty, from, to);
        carry(&mut self.graph_cache, from, to);
        carry(&mut self.commit_drafts, from, to);
        carry(&mut self.mutation_locks, from, to);
    }

    /// Carries a pane moved to another tab of repo `repo` (terminal.md §5) with its
    /// live terminal: done before `sync`, which would otherwise kill it with a closed
    /// source tab.
    pub(crate) fn carry_pane(&mut self, repo: &RepoKey, moved: PaneMove) {
        let (from_tab, from_pane) = moved.from;
        let (to_tab, to_pane) = moved.to;
        let Some(state) = self
            .panes
            .get_mut(&(repo.clone(), from_tab))
            .and_then(|panes| panes.remove(&from_pane))
        else {
            return;
        };
        self.panes
            .entry((repo.clone(), to_tab))
            .or_default()
            .insert(to_pane, state);
    }

    /// The repo's mutation lock, minted on first use. Shared by every runner of
    /// every session opened on that repo — the guarantee the per-session lock
    /// could not give: a run abandoned by a repo switch keeps refusing the
    /// mutations of the session that replaces it, until it actually ends.
    pub(crate) fn mutation_lock(&mut self, key: &RepoKey) -> MutationLock {
        self.mutation_locks.entry(key.clone()).or_default().clone()
    }

    /// Pane-set key of `(repo index, tab index)`, `None` if either is stale.
    pub(crate) fn pane_key(
        &self,
        workspace: &Workspace,
        index: usize,
        tab: usize,
    ) -> Option<PaneKey> {
        Some((self.keys.get(index)?.clone(), workspace.tab_id(index, tab)?))
    }
}

/// Diff open in the central area: one open/adopt/close lifecycle for both sources
/// (M17-9). `Esc` or a repo switch closes it; a re-stage refreshes a working-tree
/// `loaded` via a new Diff command, leaving Graph mode closes a commit diff.
pub(crate) struct DiffState {
    pub(crate) source: DiffSource,
    pub(crate) path: String,
    pub(crate) loaded: Option<FileDiff>,
    /// `loaded` comes from the previously open file (arrow-key navigation): kept
    /// displayed frozen during the worker round-trip — otherwise the central area
    /// falls back to terminal/graph for a few frames (flash). Reset (view included)
    /// when the requested diff arrives.
    pub(crate) inherited: bool,
    pub(crate) view: DiffViewState,
}

/// File open in the read-only viewer (files.md §4), over the center zone in the
/// diff's place: opening either one closes the other. `Esc` or a repo switch
/// closes it.
pub(crate) struct FileViewer {
    pub(crate) path: String,
    /// The last read of `path` — or, until that lands, of the file open before
    /// (arrow keys through the tree): kept on screen instead of flashing the
    /// terminal for the worker's round-trip.
    pub(crate) loaded: Option<FileSnapshot>,
    pub(crate) view: FileViewerState,
}

impl FileViewer {
    /// Opens `path` in the viewer, keeping what is on screen until it is read. An
    /// editor still open was flushed by the caller (`GitSession::flush_open_edit`): it
    /// closes rather than follow the viewer to another file.
    pub(crate) fn open(slot: &mut Option<FileViewer>, path: String) {
        let (loaded, mut view) = slot
            .take()
            .map(|open| (open.loaded, open.view))
            .unwrap_or_default();
        view.hand_off_editor();
        *slot = Some(FileViewer { path, loaded, view });
    }

    /// Stamp of `path`'s content on screen; `None` until it was read, which makes
    /// the next read unconditional.
    fn known_stamp(&self) -> Option<Stamp> {
        self.loaded
            .as_ref()
            .filter(|snapshot| snapshot.path == self.path)
            .and_then(|snapshot| snapshot.stamp)
    }

    fn adopt(&mut self, outcome: ReadOutcome) {
        if let ReadOutcome::Read(snapshot) = outcome {
            if snapshot.path == self.path {
                self.loaded = Some(snapshot);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiffSource {
    /// Status-section overlay (M6-3): workdir vs index (`staged == false`) or index
    /// vs HEAD (`staged == true`); granular staging allowed.
    WorkingTree { staged: bool },
    /// Commit file vs first parent, **fullscreen and read-only** in Graph mode
    /// (M9-7, git.md §9): a worker reply is adopted only if it targets this commit
    /// **and** this path (never one from a previous click).
    Commit(git2::Oid),
}

impl DiffState {
    /// Single open path (M17-9): content already displayed for the **same source
    /// kind** stays frozen on screen during the worker round-trip (`inherited`);
    /// switching kinds starts fresh — inheriting across kinds would render the
    /// other source's content under the wrong chrome (staging buttons on a commit
    /// file).
    pub(crate) fn open(slot: &mut Option<DiffState>, source: DiffSource, path: String) {
        let kept = slot.take().filter(|open| {
            open.loaded.is_some()
                && std::mem::discriminant(&open.source) == std::mem::discriminant(&source)
        });
        let inherited = kept.is_some();
        let (loaded, view) = kept
            .map(|open| (open.loaded, open.view))
            .unwrap_or_default();
        *slot = Some(DiffState {
            source,
            path,
            loaded,
            inherited,
            view,
        });
    }

    /// Single adoption path (M17-9): inherited content gives way to the requested
    /// diff (fresh view, like a direct open); a poll-driven reload (on-disk change,
    /// git.md §8) instead reconciles the selection, dropping and signaling what
    /// became invalid.
    pub(crate) fn adopt(&mut self, file: FileDiff) {
        if self.inherited {
            self.view.clear();
            self.inherited = false;
        }
        self.view.reconcile(&file);
        self.loaded = Some(file);
    }

    /// Per-hunk / per-line writes target `path`, but while `inherited` the hunks on
    /// screen still belong to the **previously** open file — acting on them would
    /// stage/discard a hunk index the user never pointed at, in another file.
    pub(crate) fn granular_writes_allowed(&self) -> bool {
        matches!(self.source, DiffSource::WorkingTree { .. }) && !self.inherited
    }

    /// The write an open inline editor still owes (git.md §4), against the section it was
    /// typed in. `None` on a read-only source — no caret ever opened there.
    pub(crate) fn pending_edit(&self) -> Option<EditRequest> {
        let DiffSource::WorkingTree { .. } = self.source else {
            return None;
        };
        self.view.pending_write()
    }
}

/// Git session of the active repo: libgit2 worker (off the UI thread, architecture §3)
/// + last received snapshot (status + branch). Re-spawned on repo switch.
pub(crate) struct GitSession {
    /// Stable repo identity: what the session is aligned on (a workspace index
    /// shifts under a removal/regroup), graph-cache key on switch, branch-label
    /// key live.
    pub(crate) key: RepoKey,
    /// `false` ⇒ the session only serves the project's files: nothing git is asked.
    pub(crate) versioned: bool,
    /// The repo's lock, shared with every runner of the session **and** with the
    /// sessions that preceded it on this repo (owned by `RepoCaches`): read to
    /// know whether mutations are currently refused, including by a run the
    /// previous session left going.
    pub(crate) mutation_lock: MutationLock,
    pub(crate) worker: GitWorker,
    /// Network ops (M12-3) on dedicated threads: the sequential worker and the poll
    /// are not blocked; one op at a time (`busy`).
    pub(crate) sync: SyncRunner,
    /// Silent background fetch (git.md §7): refreshes `refs/remotes/*` on a fixed
    /// cadence so the graph reflects the real remote position without a manual pull.
    /// Held, never read — it ticks on its own thread and its `Drop` stops it with
    /// the session. `None` without a repository.
    #[allow(dead_code)]
    pub(crate) fetch: Option<FetchRunner>,
    /// AI generation of the commit message, off the UI thread; one request at a time
    /// (`busy` ⇒ spinner on the commit card button).
    pub(crate) ai: AiRunner,
    pub(crate) status: RepoStatus,
    pub(crate) branch: Branch,
    /// Stash count + presence of a remote (worker snapshot, M12-6): drive the
    /// Pop / Pull / Push states of the graph toolbar.
    pub(crate) stash_count: usize,
    pub(crate) has_remote: bool,
    /// Checkout targets + stashes, read on demand (`GitCommand::Refs`) by the
    /// command palette; `None` until the first reply.
    pub(crate) refs: Option<RepoRefs>,
    /// Remote name of the current branch's upstream (worker snapshot, git.md §10):
    /// `None` ⇒ force push greyed out; otherwise names the remote in its modal.
    pub(crate) upstream_remote: Option<String>,
    /// Tip of the remote-tracking ref a force push would overwrite (worker
    /// snapshot, git.md §10): the oid the lease is pinned to when the modal is
    /// armed. `None` ⇒ nothing recorded to overwrite, force push greyed out.
    pub(crate) upstream_oid: Option<git2::Oid>,
    /// Cloud forge behind `origin` (worker snapshot, git.md §9): `Some` ⇒ the
    /// **Create pull request** graph entry is offered and this builds its URL.
    pub(crate) pr_remote: Option<crate::git::forge::Forge>,
    /// Merge / rebase in progress (M12-8, worker snapshot): banner in the status
    /// sidebar, including for an op started from the terminal.
    pub(crate) op_in_progress: bool,
    /// Summary of the in-progress op (worker snapshot, conflicts.md §2): verb +
    /// source/target for the conflict panel header. `None` outside an op.
    pub(crate) op: Option<crate::git::status::OpSummary>,
    /// `git` binary missing from PATH (detected at spawn, M12-9): toolbar network
    /// actions greyed out with a tooltip.
    pub(crate) git_missing: bool,
    /// `false` until the first status snapshot lands: `status` still holds the
    /// `default()` placeholder — the sidebar shows a loader, not a clean tree.
    pub(crate) status_loaded: bool,
    /// Anti-spam for **polled** failures (status / graph re-run at a fixed cadence):
    /// one toast per failure episode, rearmed on the first success.
    pub(crate) status_error_seen: bool,
    pub(crate) graph_error_seen: bool,
    /// Last received graph (M9-1) rendered in Graph mode; commit selected by click
    /// (intent M9-5) whose detail (meta + files, M9-2) shows in the right sidebar
    /// (M9-6). `None` until a graph has arrived: the view shows a loader, not
    /// **No commits** (reserved for a truly empty repo).
    pub(crate) graph: Option<Graph>,
    /// Page size requested from the worker (M9-8); **Load more** grows it by one
    /// `graph::PAGE_SIZE` slice then reloads (explicit pagination).
    pub(crate) graph_limit: usize,
    /// Commit selected by click (M9-5). `None` ⇒ the WIP row is the implicit
    /// selection: the right sidebar keeps the status sections (M10-7) — the
    /// graph never shows an empty "select a commit" state.
    pub(crate) selected_commit: Option<git2::Oid>,
    pub(crate) detail: Option<CommitDetail>,
    /// One-shot: on the next graph render, scroll to the HEAD row (armed at spawn and
    /// on every entry into Graph mode, consumed via `GraphAction::scrolled_to_head`).
    pub(crate) scroll_to_head: bool,
    /// `false` when the displayed graph may no longer reflect the repo's HEAD (cache
    /// from a switch, entry into Graph mode after a stint in the terminal, checkout in
    /// flight): consuming `scroll_to_head` then waits for the next fresh graph —
    /// otherwise the one-shot would be consumed on the row of the **old** HEAD and the
    /// scroll would miss the real one.
    pub(crate) graph_fresh: bool,
    /// One-shot: the next fresh graph re-selects the (moved) HEAD commit, armed
    /// after a message amend (git.md §5) so the detail follows the reworded commit
    /// instead of the vanished pre-amend oid.
    pub(crate) select_head_after_amend: bool,
    pub(crate) last_poll: f64,
    /// The Files tab's folders read so far (files.md §3), and the polled status as
    /// its rows tint it.
    pub(crate) listings: Listings,
    pub(crate) tints: StatusTints,
    pub(crate) last_folders_poll: f64,
    /// The files sidebar's search (files.md §3.2): started by a query, dropped
    /// when it is cleared.
    pub(crate) file_search: Option<SearchRunner>,
    pub(crate) last_viewer_poll: f64,
    /// Replies to `ChangeEntry` not applied to the app yet.
    pub(crate) entry_outcomes: Vec<EntryOutcome>,
}

/// What a change asked from the tree's context menu came to (files.md §3.4): the path
/// the entry stands at, or why it failed.
pub(crate) struct EntryOutcome {
    pub(crate) change: EntryChange,
    pub(crate) result: Result<String, String>,
}

/// Worker → UI wakeup: the callback every background runner gets so a reply
/// landing off-frame still schedules a paint.
pub(crate) fn repainter(ctx: &egui::Context) -> impl Fn() + Send + Sync + 'static {
    let ctx = ctx.clone();
    move || ctx.request_repaint()
}

impl GitSession {
    /// Sends no command: the caller orders the first load itself (graph before status
    /// in Graph mode — the worker is sequential).
    pub(crate) fn spawn(
        key: RepoKey,
        repo: &Repo,
        ctx: &egui::Context,
        ai: AiRunner,
        mutation_lock: MutationLock,
    ) -> Self {
        let Repo {
            path, versioned, ..
        } = repo;
        let now = ctx.input(|i| i.time);
        let worker = GitWorker::spawn_with_lock(path, mutation_lock.clone(), repainter(ctx));
        let sync = SyncRunner::new_with_lock(path, mutation_lock.clone(), repainter(ctx));
        let fetch =
            versioned.then(|| FetchRunner::new(path, mutation_lock.clone(), repainter(ctx)));
        Self {
            key,
            versioned: *versioned,
            mutation_lock,
            worker,
            sync,
            fetch,
            ai,
            status: RepoStatus::default(),
            branch: Branch::Named(String::new()),
            stash_count: 0,
            refs: None,
            has_remote: false,
            upstream_remote: None,
            upstream_oid: None,
            pr_remote: None,
            op_in_progress: false,
            op: None,
            git_missing: crate::git::cli::locate_git().is_none(),
            status_loaded: false,
            status_error_seen: false,
            graph_error_seen: false,
            graph: None,
            graph_limit: graph::PAGE_SIZE,
            selected_commit: None,
            detail: None,
            scroll_to_head: true,
            graph_fresh: true,
            select_head_after_amend: false,
            last_poll: now,
            listings: Listings::default(),
            tints: StatusTints::default(),
            last_folders_poll: now,
            file_search: None,
            last_viewer_poll: now,
            entry_outcomes: Vec::new(),
        }
    }

    /// Poll: re-requests the status once the interval has elapsed, independent of any
    /// interaction. The result comes back via the worker (callback → repaint). If a
    /// diff view is open, its diff is also reloaded to reflect a possible on-disk
    /// change (git.md §8). In Graph mode, the graph is reloaded at the same cadence: a
    /// commit made in the terminal or a HEAD moved outside the app appears without
    /// going through a switch (git.md §9).
    pub(crate) fn poll(&mut self, now: f64, diff: Option<&DiffState>, graph_mode: bool) {
        if !self.versioned {
            return;
        }
        if now - self.last_poll >= GIT_POLL_INTERVAL.as_secs_f64() {
            // Each kind re-polls only once the previous same-kind request has
            // been drained: on a repo slower than the cadence, the queue would
            // otherwise grow without bound (the worker computing snapshots the
            // staleness gate then throws away).
            if !self.worker.has_pending(ResultKind::Status) {
                self.request_status();
            }
            if let Some(DiffState {
                source: DiffSource::WorkingTree { staged },
                path,
                view,
                ..
            }) = diff
            {
                // An open inline editor freezes the diff under it (git.md §4/§7):
                // nothing reflows under the caret, and the buffer's anchor keeps
                // meaning what it meant when the caret appeared. The status keeps
                // polling; the diff is re-requested when the editor closes.
                if view.inline_edit().is_none() && !self.worker.has_pending(ResultKind::Diff) {
                    self.worker.send(GitCommand::Diff {
                        path: path.clone(),
                        staged: *staged,
                    });
                }
            }
            if graph_mode && !self.worker.has_pending(ResultKind::Graph) {
                self.reload_graph();
            }
            self.last_poll = now;
        }
    }

    /// Files tab (files.md §3, §6): the shown folders not read yet are listed right
    /// away, all of them again on the poll cadence — a tick is skipped while the
    /// previous listing runs.
    pub(crate) fn poll_folders(&mut self, now: f64, unfolded: &BTreeSet<String>) {
        let due = now - self.last_folders_poll >= GIT_POLL_INTERVAL.as_secs_f64();
        if due {
            self.last_folders_poll = now;
        }
        if self.worker.has_pending(ResultKind::Folders) {
            return;
        }
        let folders = if due {
            shown_folders(unfolded)
        } else {
            self.listings.unread(unfolded)
        };
        if !folders.is_empty() {
            self.worker.send(GitCommand::ListFolders(folders));
        }
    }

    /// Lists the shown folders again without waiting for the poll: a listing already in
    /// the worker is superseded, its reply dropped.
    pub(crate) fn relist_folders(&self, unfolded: &BTreeSet<String>) {
        self.worker
            .send(GitCommand::ListFolders(shown_folders(unfolded)));
    }

    /// The viewer takes the diff's place on `path` (files.md §4), a buffer open in
    /// either written on the way out.
    pub(crate) fn open_in_viewer(
        &self,
        diff: &mut Option<DiffState>,
        viewer: &mut Option<FileViewer>,
        path: String,
    ) {
        self.flush_open_edit(diff, viewer);
        *diff = None;
        self.worker.send(GitCommand::ReadFile {
            path: path.clone(),
            known: None,
        });
        FileViewer::open(viewer, path);
    }

    /// The viewer's file (files.md §4) is re-read on the poll cadence, a tick skipped
    /// while the previous read runs; the worker reads it only once its mtime or size
    /// moved.
    pub(crate) fn poll_viewer(&mut self, now: f64, viewer: &FileViewer) {
        let due = now - self.last_viewer_poll >= GIT_POLL_INTERVAL.as_secs_f64();
        // Nothing reflows under the caret: the re-read waits for the editor to close.
        if !due || viewer.view.is_editing() || self.worker.has_pending(ResultKind::File) {
            return;
        }
        self.last_viewer_poll = now;
        self.worker.send(GitCommand::ReadFile {
            path: viewer.path.clone(),
            known: viewer.known_stamp(),
        });
    }

    /// Writes an open inline editor's buffer before the diff or the viewer that holds it
    /// is dropped — keybindings.md §4: an action that tears them down flushes first, and
    /// a repo switch or another file taking their place is not a discard. The buffer
    /// belongs to **this** session's repo, so this runs before the session is parked: the
    /// worker still applies a queued mutation once cancelled, and its `Drop` joins on one.
    pub(crate) fn flush_open_edit(&self, diff: &Option<DiffState>, viewer: &Option<FileViewer>) {
        let pending = diff
            .as_ref()
            .and_then(DiffState::pending_edit)
            .into_iter()
            .chain(viewer.as_ref().and_then(|open| open.view.pending_write()));
        for request in pending {
            self.worker.send(GitCommand::EditFile(request));
        }
    }

    pub(crate) fn request_status(&self) {
        if self.versioned {
            self.worker.send(GitCommand::Status);
        }
    }

    /// Requests the graph at the current pagination.
    pub(crate) fn reload_graph(&self) {
        self.worker.send(GitCommand::Graph {
            limit: self.graph_limit,
        });
    }

    /// Mutating command with the graph reloaded behind it (worker FIFO): the
    /// affected rows/chips update without waiting for the poll
    /// (D-2026-06-03-graph-stash-rows).
    pub(crate) fn send_then_reload_graph(&self, command: GitCommand) {
        self.worker.send(command);
        self.reload_graph();
    }

    /// Checkout (automatic stash if the tree is dirty), then graph reload — the
    /// status snapshot comes back from the mutating command itself. Pagination
    /// restarts at the first page: extending to the **new** HEAD re-covers the
    /// target branch, and a limit inflated by an old deep branch is not paid on
    /// every poll after returning to a recent branch.
    pub(crate) fn checkout(&mut self, branch: String) {
        self.graph_limit = graph::PAGE_SIZE;
        self.graph_fresh = false;
        self.send_then_reload_graph(GitCommand::Checkout(branch));
    }

    /// Hands a CLI-git op to the runner (one at a time, git.md §10): busy ⇒
    /// the shared refusal toast, nothing queued. `true` when accepted.
    pub(crate) fn request_sync(
        &mut self,
        command: SyncCommand,
        toasts: &mut Toasts,
        now: f64,
    ) -> bool {
        let accepted = self.sync.request(command);
        if !accepted {
            toasts.error("Another Git operation is in progress", now);
        }
        accepted
    }

    /// Drains the worker's results: the staleness gate (M17-13), then one
    /// handler per result domain (M17-14) — a new `GitResult` variant touches
    /// one small fn, not a god-match.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn drain(
        &mut self,
        diff: &mut Option<DiffState>,
        viewer: &mut Option<FileViewer>,
        editor: &mut BranchEditor,
        panel: &mut GitPanelState,
        rebase_page: &mut Option<RebasePage>,
        conflict_editor: &mut Option<ConflictEditorState>,
        modal: &mut Option<Modal>,
        toasts: &mut Toasts,
        now: f64,
    ) {
        while let Some((generation, result)) = self.worker.try_recv() {
            // Single staleness gate (M17-13): an `Ok` payload whose request was
            // superseded by a newer same-kind request is dropped — the fresher
            // reply is already in flight. Errors always flow through: they
            // report on the command (toast, inline editor error), and a
            // `CreateBranch` failure must surface even with a status poll
            // queued behind it. Exception: a `RebaseTodo` error is page state
            // and is gated like one (`GitResult::carries_state`).
            let stale = result.carries_state() && self.worker.superseded(generation, result.kind());
            // A stale `Status` is still handed to `on_status`: its command-scoped
            // side effects fire once, on the reply of the command that ran them —
            // only the snapshot application is staleness-dependent.
            if stale && !matches!(result, GitResult::Status { .. }) {
                continue;
            }
            match result {
                GitResult::Status { source, result } => {
                    self.on_status(source, result, stale, editor, panel, toasts, now)
                }
                GitResult::Diff(result) => Self::on_diff(result, diff, modal, toasts, now),
                GitResult::Graph { result, .. } => self.on_graph(result, diff, toasts, now),
                GitResult::RebaseTodo { onto, result } => {
                    Self::on_rebase_todo(onto, result, rebase_page)
                }
                GitResult::CommitDetail(result) => self.on_commit_detail(result, toasts, now),
                GitResult::CommitFileDiff { oid, result } => {
                    Self::on_commit_file_diff(oid, result, diff, toasts, now)
                }
                GitResult::Conflicts { result } => {
                    Self::on_conflicts(result, conflict_editor, toasts, now)
                }
                GitResult::Edit { request, result } => {
                    self.on_edit(request, result, (diff, viewer), toasts, now)
                }
                GitResult::Refs(result) => self.on_refs(result, toasts, now),
                GitResult::Folders(listed) => self.listings.store(listed),
                GitResult::File(outcome) => {
                    if let Some(open) = viewer.as_mut() {
                        open.adopt(outcome);
                    }
                }
                GitResult::Entry { change, result } => {
                    self.entry_outcomes.push(EntryOutcome { change, result })
                }
            }
        }
    }

    /// Status snapshots feed the panel. The pending Branch editor (M12-6)
    /// resolves here: snapshot on the requested branch ⇒ success (closed),
    /// `CreateBranch` error (duplicate…) ⇒ inline error. The **Create branch**
    /// flavor opened from a chip (`CreateBranchAt`, no checkout ⇒ HEAD unchanged)
    /// resolves on its own command — editor closed on success, inline error on
    /// failure. Any other failure goes to a toast (git.md §10), routed by its
    /// originating command. `stale` ⇒ the snapshot was superseded by a newer
    /// request and is dropped (the fresher reply is in flight, and re-derives
    /// everything read off it); the **command-scoped** effects still run — they
    /// answer `source`, which no other reply will ever carry again.
    #[allow(clippy::too_many_arguments)]
    fn on_status(
        &mut self,
        source: GitCommand,
        result: Result<RepoSnapshot, git2::Error>,
        stale: bool,
        editor: &mut BranchEditor,
        panel: &mut GitPanelState,
        toasts: &mut Toasts,
        now: f64,
    ) {
        match result {
            Ok(snapshot) => {
                // Read before the fields move — and before the staleness gate: a
                // checkout reply names the branch it landed on (DWIM resolves
                // `origin/x` to `x`), and the auto-stash is the only way the count
                // can grow on that reply.
                let auto_stashed = snapshot.stash_count > self.stash_count;
                let checked_out = match &source {
                    GitCommand::Checkout(_) => Some(snapshot.branch.label().to_owned()),
                    GitCommand::CheckoutTag(name) => Some(name.clone()),
                    _ => None,
                };
                if !stale {
                    self.status = snapshot.status;
                    self.tints = StatusTints::of(&self.status);
                    self.branch = snapshot.branch;
                    self.stash_count = snapshot.stash_count;
                    self.has_remote = snapshot.has_remote;
                    self.upstream_remote = snapshot.upstream_remote;
                    self.upstream_oid = snapshot.upstream_oid;
                    self.pr_remote = snapshot.pr_remote;
                    self.op_in_progress = snapshot.op_in_progress;
                    self.op = snapshot.op;
                    self.status_loaded = true;
                    self.status_error_seen = false;
                    // Resolved against the adopted snapshot, not against `source`:
                    // any status reply landing on the requested branch closes the
                    // editor, so a dropped one costs nothing.
                    if editor.pending && self.branch.label() == editor.name.trim() {
                        *editor = BranchEditor::default();
                    }
                }
                if matches!(source, GitCommand::Commit(_)) {
                    panel.subject.clear();
                    panel.description.clear();
                }
                // Create branch from a chip / Create tag / Rename of a
                // **non-current** branch succeeded: HEAD did not move, so the
                // close is keyed on the command (not a branch comparison). The
                // current-branch rename closes above — HEAD now carries the new
                // name, matching `editor.name`.
                if editor.pending
                    && matches!(
                        source,
                        GitCommand::CreateBranchAt { .. }
                            | GitCommand::CreateTagAt { .. }
                            | GitCommand::RenameBranch { .. }
                    )
                {
                    *editor = BranchEditor::default();
                }
                // A checkout only shows up as a moved branch indicator; when it
                // auto-stashed a dirty tree the changes also left the panel, so
                // the toast says where they went (git.md §9).
                if let Some(name) = checked_out {
                    let message = if auto_stashed {
                        format!("Checked out {name} — your changes were stashed")
                    } else {
                        format!("Checked out {name}")
                    };
                    toasts.success(message, now);
                }
            }
            Err(err) => match source {
                // The failure is routed by its originating command: only a
                // `CreateBranch`/`CreateBranchAt` feeds the editor's inline error —
                // a concurrent stash/pop can no longer be blamed on it.
                GitCommand::CreateBranch(_)
                | GitCommand::CreateBranchAt { .. }
                | GitCommand::CreateTagAt { .. }
                | GitCommand::RenameBranch { .. }
                    if editor.pending =>
                {
                    editor.pending = false;
                    editor.error = Some(err.message().to_owned());
                }
                // Failure of the **polled** status (repo become unreadable…): one
                // toast per episode, rearmed on the next success.
                GitCommand::Status => {
                    if !self.status_error_seen {
                        self.status_error_seen = true;
                        toasts.error(command_failure_message(&source, &err), now);
                    }
                }
                _ => toasts.error(command_failure_message(&source, &err), now),
            },
        }
    }

    /// Working-tree diff for the overlay (M6-3): adopted only if the overlay
    /// still targets that file. An overlay still empty — or frozen on the
    /// previous file — will never arrive on error: closed with a toast; a poll
    /// reload that fails keeps the displayed content.
    fn on_diff(
        result: Result<FileDiff, git2::Error>,
        diff: &mut Option<DiffState>,
        modal: &mut Option<Modal>,
        toasts: &mut Toasts,
        now: f64,
    ) {
        match result {
            Ok(file) => {
                if let Some(open) = diff.as_mut() {
                    if matches!(open.source, DiffSource::WorkingTree { .. })
                        && open.path == file.path
                    {
                        let replaced = open.loaded.as_ref() != Some(&file);
                        open.adopt(file);
                        // A pending confirmation names its hunk by **index** in the
                        // content it was armed on; the 1 s poll (git.md §8) can swap
                        // that content under it, and the same index then addresses
                        // another hunk. Disarmed rather than fired on the wrong lines —
                        // the same guard `DiffViewState::reconcile` applies to the
                        // selection.
                        if replaced
                            && matches!(modal, Some(Modal::DiscardHunk { path, .. }) if *path == open.path)
                        {
                            *modal = None;
                        }
                    }
                }
            }
            Err(err) => {
                if diff.as_ref().is_some_and(|open| {
                    matches!(open.source, DiffSource::WorkingTree { .. })
                        && (open.loaded.is_none() || open.inherited)
                }) {
                    *diff = None;
                    toasts.error(format!("Failed to load the diff — {}", err.message()), now);
                }
            }
        }
    }

    /// Reply to an inline-editor save (git.md §4), from the diff or the viewer: the
    /// write already happened on the worker, so this only reports and refreshes. A
    /// **NotStaged** landing is a successful save whose file-level stage was skipped —
    /// the toast says where the text went. The status and the open diff are re-requested
    /// behind every reply rather than waiting for the poll: the failing cases
    /// (`Diverged`) are precisely the ones where the displayed diff is known to be out of
    /// date. The viewer re-reads on its own poll, which resumed with the editor closed.
    fn on_edit(
        &mut self,
        request: EditRequest,
        result: Result<Landing, EditError>,
        (diff, viewer): (&mut Option<DiffState>, &mut Option<FileViewer>),
        toasts: &mut Toasts,
        now: f64,
    ) {
        let viewed = viewer
            .as_mut()
            .filter(|open| open.path == request.path)
            .map(|open| &mut open.view);
        // The editor the reply answers, if it is still open on the file it wrote: it
        // owns both outcomes — the anchor to advance and the divergence to arbitrate.
        let editor = diff
            .as_mut()
            .filter(|open| open.path == request.path)
            .map(|open| &mut open.view)
            .filter(|view| view.inline_edit().is_some());
        match result {
            Ok(landing) => {
                if let Landing::NotStaged(reason) = landing {
                    toasts.success(format!("Saved — {reason}"), now);
                }
                if let Some(view) = editor {
                    view.edit_written(&request);
                }
                if let Some(view) = viewed {
                    view.edit_written(&request);
                }
            }
            // The buffer is never dropped on a divergence (git.md §4): the notice puts
            // the choice — take the disk's version, or overwrite it — to the user. It
            // outlives the editor, since the write on the way out can be the refused one.
            Err(EditError::Diverged) => {
                match (diff.as_mut().filter(|d| d.path == request.path), viewed) {
                    (Some(open), _) => open.view.edit_diverged(request.clone()),
                    (None, Some(view)) => view.edit_diverged(request.clone()),
                    (None, None) => {
                        toasts.error(format!("Save failed — {}", EditError::Diverged), now)
                    }
                }
            }
            Err(err) => {
                if let Some(view) = viewed {
                    view.drop_written();
                }
                toasts.error(format!("Save failed — {err}"), now)
            }
        }
        self.request_status();
        if let Some(DiffState {
            source: DiffSource::WorkingTree { staged },
            path: open,
            view,
            ..
        }) = diff
        {
            // The diff recomposes once the editor is gone — while it is open the rows it
            // replaced must not move under it (git.md §4).
            if *open == request.path && view.inline_edit().is_none() {
                self.worker.send(GitCommand::Diff {
                    path: request.path.clone(),
                    staged: *staged,
                });
            }
        }
    }

    /// Graph (M9-1) rendered in the central area in Graph mode (M9-5); a
    /// selection now absent from the new set is dropped (along with its
    /// detail). The fullscreen diff carries its own oid (which may differ from
    /// the selection): it is dropped only if ITS commit disappeared. The graph
    /// is reloaded by the poll ⇒ one error toast per episode; an auto-scroll
    /// waiting for a fresh graph is disarmed if a (stale) graph is displayed —
    /// otherwise a persistent failure would pin the view to the old HEAD's row.
    fn on_graph(
        &mut self,
        result: Result<Graph, git2::Error>,
        diff: &mut Option<DiffState>,
        toasts: &mut Toasts,
        now: f64,
    ) {
        match result {
            Ok(graph) => {
                self.graph_error_seen = false;
                // Page extended to the HEAD commit on the domain side (branch
                // checked out beyond the limit): the requested size realigns on the
                // received size, otherwise **Load more** would restart from a page
                // smaller than the one displayed.
                self.graph_limit = self.graph_limit.max(graph.page_len());
                self.graph_fresh = true;
                if let Some(oid) = self.selected_commit {
                    if !graph.commits.iter().any(|c| c.oid == oid) {
                        self.selected_commit = None;
                        self.detail = None;
                    }
                }
                if let Some(DiffSource::Commit(oid)) = diff.as_ref().map(|open| open.source) {
                    if !graph.commits.iter().any(|c| c.oid == oid) {
                        *diff = None;
                    }
                }
                // Amend moved HEAD (git.md §5): the pre-amend oid vanished above, so
                // re-select the reworded commit (the fresh HEAD) and reload its
                // detail — the sidebar stays on the commit the user just edited.
                if self.select_head_after_amend {
                    self.select_head_after_amend = false;
                    if let Some(head) = graph
                        .commits
                        .iter()
                        .find(|c| c.refs.iter().any(|r| r.is_head))
                    {
                        let oid = head.oid;
                        self.selected_commit = Some(oid);
                        self.detail = None;
                        self.worker.send(GitCommand::CommitDetail(oid));
                    }
                }
                self.graph = Some(graph);
            }
            Err(err) => {
                if self.graph.is_some() {
                    self.scroll_to_head = false;
                }
                if !self.graph_error_seen {
                    self.graph_error_seen = true;
                    toasts.error(format!("Failed to load the graph — {}", err.message()), now);
                }
            }
        }
    }

    /// Commit list for the interactive-rebase page (git.md §9): adopted only
    /// while the page is still loading **this** target — a page reopened on
    /// another branch never inherits the previous plan. A failure (unknown ref,
    /// capped range) lands as the page's clean error state, not a toast: it is
    /// what the click opened.
    fn on_rebase_todo(
        onto: String,
        result: Result<Vec<RebaseCommit>, git2::Error>,
        page: &mut Option<RebasePage>,
    ) {
        let Some(open) = page.as_mut() else {
            return;
        };
        if open.onto != onto || !open.loading {
            return;
        }
        match result {
            Ok(commits) => open.adopt(commits),
            Err(err) => open.fail(err.message()),
        }
    }

    /// `ReadConflicts` reply (conflicts.md §8): fills the open editor's rail while
    /// it is loading. An empty set (the op finalised meanwhile) or a read error
    /// closes the editor; a reply arriving after Close / reopen is ignored — only
    /// a loading editor adopts, mirroring `on_rebase_todo`.
    fn on_conflicts(
        result: Result<Vec<crate::git::conflict::ConflictFile>, git2::Error>,
        editor: &mut Option<ConflictEditorState>,
        toasts: &mut Toasts,
        now: f64,
    ) {
        let Some(open) = editor.as_mut() else {
            return;
        };
        if !open.loading() {
            return;
        }
        match result {
            Ok(files) if files.is_empty() => *editor = None,
            Ok(files) => open.adopt(files),
            Err(err) => {
                *editor = None;
                toasts.error(err.message(), now);
            }
        }
    }

    /// Detail of the selected commit (M9-2) rendered in the right sidebar
    /// (M9-6); we adopt only the detail of the still-selected commit.
    fn on_refs(&mut self, result: Result<RepoRefs, git2::Error>, toasts: &mut Toasts, now: f64) {
        match result {
            Ok(refs) => self.refs = Some(refs),
            Err(err) => {
                self.refs = Some(RepoRefs::default());
                toasts.error(
                    format!("Failed to list branches and stashes — {}", err.message()),
                    now,
                );
            }
        }
    }

    fn on_commit_detail(
        &mut self,
        result: Result<CommitDetail, git2::Error>,
        toasts: &mut Toasts,
        now: f64,
    ) {
        match result {
            Ok(detail) => {
                if self.selected_commit == Some(detail.meta.oid) {
                    self.detail = Some(detail);
                }
            }
            Err(err) => {
                toasts.error(
                    format!("Failed to load the commit details — {}", err.message()),
                    now,
                );
            }
        }
    }

    /// Fullscreen commit diff (M9-7, read-only): attached to the open diff if
    /// it targets this commit and this file. On error, a diff still empty (or
    /// inherited) is closed with a toast — without this, the file click stayed
    /// without effect (the wait never resolved).
    fn on_commit_file_diff(
        oid: git2::Oid,
        result: Result<FileDiff, git2::Error>,
        diff: &mut Option<DiffState>,
        toasts: &mut Toasts,
        now: f64,
    ) {
        match result {
            Ok(file) => {
                if let Some(open) = diff.as_mut() {
                    if open.source == DiffSource::Commit(oid) && open.path == file.path {
                        open.adopt(file);
                    }
                }
            }
            Err(err) => {
                if diff.as_ref().is_some_and(|open| {
                    open.source == DiffSource::Commit(oid)
                        && (open.loaded.is_none() || open.inherited)
                }) {
                    *diff = None;
                    toasts.error(
                        format!("Failed to load the file diff — {}", err.message()),
                        now,
                    );
                }
            }
        }
    }

    /// A long op holds the repo's **mutation lock** (git.md §9): every staging,
    /// discard or commit sent meanwhile is refused by the worker, so the sidebar
    /// greys them out instead of offering a click that can only fail. The lock is
    /// also read directly: it may be held by a run this session never started —
    /// one the previous session on this repo left going across a switch.
    pub(crate) fn lock_busy(&self) -> bool {
        self.sync.busy() || self.mutation_lock.is_locked()
    }

    /// Git command in progress, as seen by the graph toolbar: network op first
    /// (spinner on its button), otherwise the first mutating command pending in the
    /// worker. Any command ⇒ loader + all other buttons greyed out
    /// (D-2026-06-03-toolbar-loader-commandes-git).
    pub(crate) fn busy_action(&self) -> Option<BusyAction> {
        match self.sync.in_flight() {
            Some(SyncCommand::Push | SyncCommand::ForcePush { .. }) => Some(BusyAction::Push),
            // Remote deletion and rebase: no dedicated button — generic end-of-row
            // spinner, all buttons greyed out. Exhaustive on purpose: a future
            // command must pick its spinner, not inherit Pull's.
            Some(
                SyncCommand::DeleteRemoteBranch(_)
                | SyncCommand::DeleteRemoteThenLocalBranch { .. }
                | SyncCommand::Rebase(_)
                | SyncCommand::InteractiveRebase { .. }
                | SyncCommand::Merge(_)
                | SyncCommand::CherryPick(_)
                | SyncCommand::Revert(_)
                | SyncCommand::AbortOp
                | SyncCommand::ContinueOp
                | SyncCommand::PushTag(_)
                | SyncCommand::DeleteRemoteThenLocalTag(_),
            ) => Some(BusyAction::Other),
            Some(SyncCommand::FetchAll | SyncCommand::Pull(_)) => Some(BusyAction::Pull),
            None => self.worker.pending_mutation().map(|command| match command {
                GitCommand::Stash => BusyAction::Stash,
                GitCommand::StashPop => BusyAction::Pop,
                GitCommand::CreateBranch(_) => BusyAction::Branch,
                _ => BusyAction::Other,
            }),
        }
    }

    /// End of a network op (M12-3): refresh status + graph, and the outcome goes to a
    /// toast (git.md §10) — auto-expiring success ("Pulled — branch updated"),
    /// persistent failure with the useful message. `Conflicts` **also** toasts: the
    /// sidebar's Merge/Rebase in progress banner shows the lasting state, the toast
    /// says why the op just stopped.
    pub(crate) fn drain_sync(&mut self, graph_mode: bool, toasts: &mut Toasts, now: f64) {
        let replies =
            worker::drain_sync_refresh(&mut self.sync, &self.worker, graph_mode, self.graph_limit);
        for reply in replies {
            match reply.result {
                Ok(outcome) => toasts.success(sync_success_message(reply.command, outcome), now),
                // Upstream gone on the remote (merged elsewhere): pruned in `pull`,
                // surfaced silently — no toast (git.md §10).
                Err(crate::git::sync::SyncError::RemoteBranchGone) => {}
                Err(err) => toasts.error(sync_error_message(reply.command, &err), now),
            }
        }
    }

    /// End of an AI generation: fills the commit card inputs — never an automatic
    /// commit; failure ⇒ persistent toast (git.md §10).
    pub(crate) fn drain_ai(&mut self, panel: &mut GitPanelState, toasts: &mut Toasts, now: f64) {
        while let Some(reply) = self.ai.try_recv() {
            match reply {
                Ok(suggestion) => {
                    panel.subject = suggestion.subject;
                    panel.description = suggestion.description;
                }
                Err(err) => toasts.error(err.message(), now),
            }
        }
    }
}

/// Toast message for a failed git command from the worker (git.md §10): the action in
/// plain words, then the git2 message — never the raw message alone.
pub fn command_failure_message(source: &GitCommand, err: &git2::Error) -> String {
    let action = match source {
        GitCommand::Status => "Git status failed",
        GitCommand::Stage(_)
        | GitCommand::StageAll
        | GitCommand::StageHunk { .. }
        | GitCommand::StageLines { .. } => "Stage failed",
        GitCommand::Unstage(_)
        | GitCommand::UnstageAll
        | GitCommand::UnstageHunk { .. }
        | GitCommand::UnstageLines { .. } => "Unstage failed",
        GitCommand::Discard(_) | GitCommand::DiscardAll | GitCommand::DiscardHunk { .. } => {
            "Discard failed"
        }
        GitCommand::Commit(_) => "Commit failed",
        GitCommand::AmendMessage(_) => "Amend failed",
        GitCommand::Stash | GitCommand::StashFiles(_) => "Stash failed",
        GitCommand::StashPop | GitCommand::StashPopAt(_) => "Stash pop failed",
        GitCommand::StashApplyAt(_) => "Applying stash failed",
        GitCommand::StashDropAt(_) => "Deleting stash failed",
        GitCommand::Checkout(name) => {
            return format!("Checkout of '{name}' failed — {}", err.message());
        }
        GitCommand::CreateBranch(name) | GitCommand::CreateBranchAt { name, .. } => {
            return format!("Creating branch '{name}' failed — {}", err.message());
        }
        GitCommand::CreateTagAt { name, .. } => {
            return format!("Creating tag '{name}' failed — {}", err.message());
        }
        GitCommand::DeleteBranch(name) => {
            return format!("Deleting branch '{name}' failed — {}", err.message());
        }
        GitCommand::RenameBranch { from, to } => {
            return format!("Renaming '{from}' to '{to}' failed — {}", err.message());
        }
        GitCommand::CheckoutTag(name) => {
            return format!("Checkout of '{name}' failed — {}", err.message());
        }
        GitCommand::DeleteTag(name) => {
            return format!("Deleting tag '{name}' failed — {}", err.message());
        }
        GitCommand::Reset { .. } => "Reset failed",
        GitCommand::ResolveFile { .. } => "Saving the resolution failed",
        GitCommand::ResolveFileSide { .. } => "Taking the side failed",
        // Answered by their own variant, never by `Status` (the reads, plus the
        // inline edit — `GitResult::Edit` carries its own typed failure).
        GitCommand::Diff { .. }
        | GitCommand::Graph { .. }
        | GitCommand::RebaseTodo { .. }
        | GitCommand::CommitDetail(_)
        | GitCommand::CommitFileDiff { .. }
        | GitCommand::ReadConflicts
        | GitCommand::Refs
        | GitCommand::ListFolders(_)
        | GitCommand::ReadFile { .. }
        | GitCommand::EditFile { .. }
        | GitCommand::ChangeEntry(_) => "Git command failed",
    };
    format!("{action} — {}", err.message())
}
