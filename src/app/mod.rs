use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::agent_watch::watcher::{
    AgentWatcher, PaneOrigin, PaneReading, Readings, Track, WatchedPane,
};
use crate::agent_watch::AgentBadge;
use crate::agents::{
    Agent, CommitMessageSettings, MinorChangesSettings, PullRequestRef, ReviewSettings,
};
use crate::ai::AiRunner;
use crate::cli::TargetError;
use crate::files::entry_change::{is_within, name_of, renamed_path, EntryChange};
use crate::files::search::runner::SearchRunner;
use crate::files::search::SearchQuery;
use crate::files::sidebar::{FilesSidebar, TreeEdit};
use crate::git::branch::Branch;
use crate::git::commit_detail::CommitDetail;
use crate::git::diff::FileDiff;
use crate::git::edit::{EditError, EditRequest, Landing};
use crate::git::graph::{self, Graph, LaneCache};
use crate::git::rebase::RebaseCommit;
use crate::git::status::RepoStatus;
use crate::git::worker::{
    self, FetchRunner, GitCommand, GitResult, GitWorker, MutationLock, RepoRefs, RepoSnapshot,
    ResultKind, SyncCommand, SyncRunner,
};
use crate::git::worktree::{
    BranchCleanup, DeleteOptions, DeleteReply, DeleteRequest, DeleteRunner,
};
use crate::keybindings::{Action, Keymap, Shortcut};
use crate::persistence::Prefs;
use crate::pull_requests::minor_changes::{JudgedMinor, MinorChanges, MinorChangesJob};
use crate::run::ServerBadge;
use crate::terminal::emu::FontZoom;
use crate::terminal::layout::{Dir, Layout, MinPane, Orient, PaneId, Rect};
use crate::terminal::links::{Editor, LinkAction};
use crate::terminal::palette::TermPalette;
use crate::terminal::pane::{Pane, PaneUid, TypedCommand};
use crate::terminal::sizing::GridSize;
use crate::theme::{self, ThemeMode};
use crate::ui::agents_view::{wall_pager, WallPages};
use crate::ui::conflict_view::{
    conflict_view, ConflictEditorAction, ConflictEditorState, ResolveRequest,
};
use crate::ui::diff_view::{diff_view, DiffViewState};
use crate::ui::feedback_modal::{feedback_modal, FeedbackPage};
use crate::ui::file_tree::{FileTreeState, SearchResults};
use crate::ui::file_viewer::{file_viewer, FileViewerState, ViewedFile, ViewerIntents};
use crate::ui::git_panel::{abort_op_modal, discard_hunk_modal, GitIntent, GitPanelState};
use crate::ui::graph_toolbar::{
    force_push_modal, graph_toolbar, reset_hard_modal, sync_error_message, sync_success_message,
    BusyAction, PullDefault, ToolbarAction, ToolbarState,
};
use crate::ui::graph_view::{
    close_chip_menu, delete_branch_modal, delete_stash_modal, delete_tag_modal, graph_view,
    BranchEditor, BranchEditorTarget, DeleteBranchTarget, GraphAction, GraphSearch, GraphViewState,
    StashTarget, WipRow,
};
use crate::ui::name_entry_modal::{name_entry_modal, NameEntryForm};
use crate::ui::pane_header::{pane_header, PaneHeader, PANE_HEADER_H, TERMINAL_INSET};
use crate::ui::preferences::{
    preferences_page, AgentsView, KeyboardState, PhoneDeviceRow, PhoneView, PreferencesSection,
    UpdatesView,
};
use crate::ui::quit_modal::{quit_modal, QuitChoice};
use crate::ui::rebase_view::{rebase_view, RebasePage, RebasePageAction};
use crate::ui::repo_sidebar::{
    delete_worktree_modal, CreateSelection, DeleteModalAction, DeletePrompt, ProjectHeader,
    ProjectVisibility, RepoRow, SidebarAction, SidebarItem,
};
use crate::ui::review_notes::NoteBatch;
use crate::ui::tab_bar::{tab_bar, TabBarAction, TabItem, TabRename, TabStrip};
use crate::ui::terminal_view::{
    cell_metrics, phone_sized_banner, terminal_tree, terminal_view, terminal_view_readonly, Grips,
};
use crate::ui::toast::{toast_overlay, ToastAction, Toasts};
use crate::ui::workflow_launch_modal::LaunchForm;
use crate::ui::{central_switch, root_layout, title_context, TitleContext, CENTRAL_PAGE_MARGIN};
use crate::update::{self, UpdateOutcome, UpdateRunner};
use crate::workspace::{GroupSync, PaneDestination, PaneMove, Repo, TabId, Workspace};
use crate::workspace_launcher::{
    installed_openers, open_workspace as launch_workspace, resolve_default, reveal_entry,
    WorkspaceOpener,
};

/// Support-dir folder of the conversations' journals (conversation.md §4.3).
const CONVERSATIONS_DIR: &str = "conversations";
/// Its name dates from eframe: a window found where an earlier helm left it.
const WINDOW_GEOMETRY_FILE: &str = "app.ron";
const INITIAL_ROWS: u16 = 24;
const INITIAL_COLS: u16 = 80;
/// Git status refresh cadence: the worker is re-queried at a fixed interval to
/// reflect external changes (editing, git from the terminal).
const GIT_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);
/// Worktree discovery/purge cadence while the window is focused (worktrees.md §4):
/// a 4th sync trigger so a worktree created from a terminal appears without a
/// defocus/refocus round-trip. Off-focus the focus-regain trigger already covers it.
const GROUP_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);
/// Workspace branch/dirty probe cadence on that tick (worktrees.md §4): a status walk
/// per repo, far costlier than discovery, while the active repo is kept fresh by its
/// own 1 s status poll.
const GROUP_PROBE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);
/// Workspace PR refresh cadence while the cockpit is open and focused
/// (pull-requests.md §6): network-bound (`gh`/`curl`), so far coarser than the
/// git/worktree ticks.
const PR_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60);
/// Same tick while the cockpit is *not* on screen (pull-requests.md §6): the sidebar
/// review badge must stay live from any zone, but nobody is reading the list, so the
/// cadence is slower still.
const PR_BACKGROUND_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(180);
/// Bound on the per-PR review cache (pull-requests.md §11): the most recently opened
/// surfaces are kept warm (drafts + loaded diff) so navigating back is instant; older
/// ones are evicted by `LruOrder`.
const PR_REVIEW_CACHE_CAP: usize = 8;
/// A cached review surface re-opened after this many seconds re-fetches its detail +
/// files in the background, swapping the data in on arrival without touching drafts.
const PR_REVIEW_REFRESH_SECS: f64 = 60.0;
/// Min cache age before a *focus-regain* refetches the PR list (pull-requests.md §6):
/// coming back to the app refreshes only a stale cockpit, so rapid focus toggling no
/// longer spams `gh`/`curl`. The periodic 60 s tick is unaffected.
const PR_FOCUS_REFRESH_SECS: f64 = 30.0;
type Panes = HashMap<PaneId, TerminalState>;

/// What `open_pr_review` should do for a (re)selected PR given whether its surface is
/// already cached and how old that cache is — the cache policy (pull-requests.md §11)
/// kept pure and out of the rendering layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewOpen {
    /// Not cached — build a fresh surface and fetch its detail + files.
    Build,
    /// Cached and fresh — adopt it as-is, fetch nothing.
    Adopt,
    /// Cached but stale — adopt it (drafts and shown data kept) and re-fetch in the
    /// background, swapping the data in on arrival.
    AdoptAndRefetch,
}

/// Decide how to open a review surface from its cache state. `age_secs` is the time
/// since the cached surface last fetched; `Build` when absent, `Adopt` when fresh,
/// `AdoptAndRefetch` once older than `max_age_secs`.
pub fn review_open(cached: bool, age_secs: f64, max_age_secs: f64) -> ReviewOpen {
    match (cached, age_secs >= max_age_secs) {
        (false, _) => ReviewOpen::Build,
        (true, false) => ReviewOpen::Adopt,
        (true, true) => ReviewOpen::AdoptAndRefetch,
    }
}

/// Whether to refetch the PR list (pull-requests.md §6): always on a cold cache or a
/// workspace change; on a focus regain only once the cache is older than `min_age_secs`
/// so toggling focus doesn't spam the forge. The periodic tick is decided by the caller.
pub fn should_refresh_pr(
    cold: bool,
    repos_changed: bool,
    focus_regained: bool,
    age_secs: f64,
    min_age_secs: f64,
) -> bool {
    cold || repos_changed || (focus_regained && age_secs >= min_age_secs)
}

/// Whether a group-sync trigger also re-probes the workspace (worktrees.md §4): a focus
/// regain or a membership change always does, the periodic tick only once the last
/// probe is `GROUP_PROBE_INTERVAL` old.
fn group_probe_due(focus_regained: bool, membership_changed: bool, age_secs: f64) -> bool {
    focus_regained || membership_changed || age_secs >= GROUP_PROBE_INTERVAL.as_secs_f64()
}

mod keys;
use keys::route_wall_keys;
use keys::{
    action_pressed, command_palette_pressed, open_agents_pressed, overlay_or_command,
    split_pane_min, tree_edit,
};
pub use keys::{
    focus_zone, route_cycle_repo_keys, route_layout_keys, route_select_repo_keys, route_tab_keys,
    route_zoom_keys,
};

mod git_session;
pub use git_session::command_failure_message;
use git_session::{
    repainter, AgentEntry, CommitDraft, DiffSource, DiffState, EntryOutcome, FileViewer,
    GitSession, PaneKey, RepoCaches, RepoKey,
};

mod background_textures;
mod browser_sidebar;
mod chat_panes;
mod child_session;
mod command_palette;
mod earlier_claude_hooks;
mod hosts;
mod onboarding;
pub use onboarding::AgentsPlace;
mod page_shots;
mod phone_access;
mod render;
mod site_icons;
mod workflow;

pub mod url_scheme;

/// What the central area renders (M9-4). The header switch toggles between the
/// terminal (MVP core) and the Git graph (post-MVP, read-only). Graph rendering
/// arrives in M9-5; switching to `Graph` reveals the git sidebar and triggers a
/// `Graph` load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CentralMode {
    #[default]
    Terminal,
    Graph,
    /// Cross-repo agents dashboard in the central area (specs/agents.md §5): the
    /// project sidebar stays, the per-repo git panel is hidden.
    Agents,
    /// Workspace pull-requests cockpit in the central area
    /// (specs/pull-requests.md §6): my PRs and PRs to review across the
    /// workspace repos, fetched on entry and on a focused tick.
    PullRequests,
}

/// Open PR review surface state (pull-requests.md §11): the PR being reviewed, the
/// workspace repo its diff is fetched into, and the lazily-loaded forge detail +
/// git diff (each with its own loading/error slot). Adopted replies are matched on
/// `key` so a stale fetch for a closed surface is dropped.
struct PrReview {
    key: crate::pull_requests::runner::PrReviewKey,
    pr: crate::pull_requests::model::PullRequest,
    /// Local repo the PR refs are fetched into for the read-only diff.
    root: PathBuf,
    /// `egui` time the detail + files were last (re)fetched — gates the staleness
    /// re-fetch when this surface is re-opened from the cache (§11).
    fetched_at: f64,
    detail: Option<crate::pull_requests::model::PrDetail>,
    detail_error: Option<String>,
    /// The forge replied with the PR itself but its comments (and commits) are still
    /// in flight — the conversation shows a loader under the threads it has.
    comments_loading: bool,
    files: Vec<crate::git::commit_detail::CommitFile>,
    /// The currently-displayed diff range: the three-dot anchors below for "All
    /// commits", or `commit^..commit` when a commit is selected (per-commit diff: T5).
    base: Option<git2::Oid>,
    head: Option<git2::Oid>,
    /// The three-dot anchors (`merge-base(dest,head)..head`) set once by the network
    /// files load, so returning to "All commits" restores them without a refetch.
    all_base: Option<git2::Oid>,
    all_head: Option<git2::Oid>,
    /// The selected commit's full sha, or `None` for "All commits" (the three-dot diff).
    selected_commit: Option<String>,
    files_loading: bool,
    files_error: Option<String>,
    selected_file: Option<usize>,
    minor_changes: MinorChanges,
    /// Diffs already loaded for this PR, keyed by `(base, head, path)` so switching
    /// commits (T5) serves from the cache and fetches on miss only
    /// (pull-requests.md §11).
    diffs: HashMap<(git2::Oid, git2::Oid, String), crate::git::diff::FileDiff>,
    /// Files whose local diff has already been requested (keyed like `diffs`), so the
    /// per-frame prefetch fires once per (range, file) even while the fetch is still
    /// in flight.
    diff_requests: HashSet<(git2::Oid, git2::Oid, String)>,
    /// Per-file fetch failures for the current range, so one band can report its own
    /// error while the rest of the column renders.
    diff_errors: HashMap<(git2::Oid, git2::Oid, String), String>,
    /// One-shot: the file the column must scroll to (a rail click, or opening an
    /// inline comment). Consumed by the view on the frame it reaches that band.
    scroll_to_file: Option<usize>,
    /// Render state **per file**: the column diffs every changed file at once, and a
    /// `DiffViewState` holds a single file's syntax + width caches and its open
    /// editors (pull-requests.md §11).
    file_views: HashMap<String, crate::ui::diff_view::DiffViewState>,
    /// The conversation tab's own state (its reply / comment composers).
    diff_view: crate::ui::diff_view::DiffViewState,
    /// Inline comments already posted on the PR, grouped per file/line (read-only),
    /// rebuilt from `detail.comments` when the detail lands.
    existing: crate::review::ForgeThreads,
    /// The user's in-progress forge review comments for this PR (posted to GitHub /
    /// Bitbucket on submit — §11).
    draft: crate::review::FileComments,
    /// The user's in-progress agent notes for this PR — a pool kept apart from
    /// `draft` so forge comments are never forced through the agent (§11). Batched
    /// to the agent via the diff's "Send to …" recap.
    agent_notes: crate::review::FileComments,
    /// Composer state for the review submission (pull-requests.md §11): the chosen
    /// verdict and the overall summary, plus the in-flight / error feedback.
    verdict: crate::pull_requests::model::ReviewVerdict,
    summary: String,
    posting: bool,
    post_error: Option<String>,
}

impl PrReview {
    fn adopt_detail(&mut self, detail: crate::pull_requests::model::PrDetail) {
        self.existing = crate::pull_requests::model::forge_threads(&detail.comments);
        self.detail = Some(detail);
        self.detail_error = None;
    }

    /// New commits void what was judged minor: a stale answer would hide them.
    fn adopt_anchors(&mut self, base: git2::Oid, head: git2::Oid) {
        if (self.all_base, self.all_head) != (Some(base), Some(head)) {
            self.minor_changes = MinorChanges::Unsorted;
        }
        self.all_base = Some(base);
        self.all_head = Some(head);
    }

    fn awaits_minor_changes_of(&self, (base, head): (git2::Oid, git2::Oid)) -> bool {
        self.minor_changes == MinorChanges::Sorting
            && (self.all_base, self.all_head) == (Some(base), Some(head))
    }
}

/// Target of a pending Delete worktree: what's needed to re-run with force after the
/// dirty modal (the libgit2 name is re-resolved by path in the thread).
/// Where a live pane sits: its worktree's index, its tab's cache key, its id.
pub(super) struct PaneLocation {
    pub index: usize,
    pub key: PaneKey,
    pub pane: PaneId,
}

struct PendingDelete {
    root: PathBuf,
    path: PathBuf,
    label: String,
    branch: BranchCleanup,
    prompt: DeletePrompt,
}

/// Target of a Rename worktree (worktrees.md §6): the folder to move and the group
/// root the `git worktree move` runs from. The entry is re-found by `path` when the
/// rename is confirmed — a sync tick may have reordered the sidebar meanwhile.
struct PendingRename {
    root: PathBuf,
    path: PathBuf,
    view: crate::ui::repo_sidebar::RenameWorktreeState,
    error: Option<String>,
}

/// Worktree creation modal state: sources are pre-filtered by the domain and the
/// selected source is revalidated by the async runner before writing.
struct PendingCreate {
    root: PathBuf,
    root_label: String,
    /// Per-project worktree base captured at open (worktrees.md §6); threads into
    /// the source list, the path preview and the create request.
    base: Option<PathBuf>,
    sources: Option<Vec<crate::git::worktree::WorktreeSource>>,
    /// Names already taken (lowercased) and the base label, both filled from the
    /// async source reply: they gate and label the on-the-fly "Create branch" row.
    taken: HashSet<String>,
    base_branch: String,
    selected: Option<CreateSelection>,
    error: Option<String>,
    view: crate::ui::repo_sidebar::CreateWorktreeState,
}

/// Create request for the modal's current selection: an existing source by index,
/// or the on-the-fly new branch typed in the filter. Only a folder name diverging
/// from the followed branch travels — the domain re-derives the path otherwise.
fn create_request_from(
    pending: &PendingCreate,
) -> Option<(
    PathBuf,
    crate::git::worktree::CreateSource,
    Option<String>,
    Option<PathBuf>,
)> {
    use crate::git::worktree::CreateSource;
    let (source, follow) = match pending.selected? {
        CreateSelection::Source(index) => {
            let source = pending.sources.as_ref()?.get(index)?;
            (
                CreateSource::Existing(source.name.clone()),
                source.local_branch.clone(),
            )
        }
        CreateSelection::NewBranch => {
            let branch = pending.view.query.trim().to_owned();
            if branch.is_empty() {
                return None;
            }
            (CreateSource::NewBranch(branch.clone()), branch)
        }
    };
    let name = pending.view.effective_name(&follow);
    let custom = (name != follow).then(|| name.to_owned());
    Some((pending.root.clone(), source, custom, pending.base.clone()))
}

/// Edit buffers for the active project's settings while the Preferences "Project"
/// section is open (worktrees.md §6); rebuilt when the active project changes.
/// The page mutates these; the app writes them back to `prefs` on change.
struct ProjectSettingsEdit {
    root: PathBuf,
    worktree_base: String,
    post_create: String,
    run_command: String,
    base_port: String,
    /// The address of a host.
    starts_on: Option<String>,
}

/// One-shot post-create command (worktrees.md §6): set when a worktree is created
/// with a non-empty script, consumed the moment that worktree's first terminal
/// goes live — the script is typed into it, the env exported invisibly.
struct PendingPostCreate {
    /// Canonical worktree path; matched against the active repo before injecting.
    worktree_path: PathBuf,
    script: String,
    env: Vec<(&'static str, String)>,
}

/// An **Ask {agent}** (pull-requests.md §11) deferred while its PR is checked out:
/// the agent can't launch until the worktree exists, so the prompt is held here
/// across the off-thread fetch + create, then resumed once the new worktree is
/// live and its post-create script (if any) has been consumed — running the agent
/// in a *second* tab keeps the two from sharing a pane.
struct PendingPrAsk {
    root: PathBuf,
    branch: String,
    ask: PrAsk,
    /// Canonical path of the worktree, set once it exists — the resume poll waits
    /// on this (and on `pending_post_create` clearing for the path).
    worktree_path: Option<PathBuf>,
}

/// What an agent is launched on in a PR's worktree (pull-requests.md §12).
struct PrAsk {
    prompt: AskPrompt,
    command: String,
    /// Names the agent's tab and the toasts.
    agent: String,
    /// Activate the worktree and land in the agent's terminal, rather than start it
    /// in a tab behind the cockpit.
    foreground: bool,
}

enum AskPrompt {
    Ready(String),
    /// Every unresolved thread of that PR, rendered once its detail has landed.
    OpenThreads(crate::pull_requests::runner::PrReviewKey),
}

enum AskStep {
    Wait,
    Done,
}

enum AskPromptState {
    Ready(String),
    Loading,
    Unavailable(&'static str),
}

impl PendingPrAsk {
    fn awaits_worktree(&self, root: &Path, branch: &str) -> bool {
        self.worktree_path.is_none() && self.root == root && self.branch == branch
    }
}

/// At most one confirmation modal on screen (M17-8): a single field makes the
/// invariant structural — confirm dispatches per variant, dismiss closes
/// whichever is open.
enum Modal {
    /// What the first session of a project takes to a host (hosts.md §2).
    FirstMove(hosts::FirstMove),
    /// A session that began changes machine (hosts.md §9.2).
    Move(hosts::AskedMove),
    /// Sessions at work on a host go on without helm, or stop (hosts.md §9.3).
    Quit,
    /// Delete worktree awaiting arbitration (worktrees.md §6): dirty modal or
    /// refusal (locked / git error).
    DeleteWorktree(PendingDelete),
    /// Create worktree from a source branch selected in the sidebar modal.
    CreateWorktree(PendingCreate),
    /// Rename worktree from a linked row's context menu (worktrees.md §6).
    RenameWorktree(PendingRename),
    /// Branch deletion (local or remote) from the graph context menu (git.md §9).
    DeleteBranch(DeleteBranchTarget),
    /// Stash deletion from a stash row's context menu (git.md §9).
    DropStash(StashTarget),
    /// Tag deletion from the graph tag menu (git.md §9): names the tag;
    /// `also_remote` mirrors the "Also delete on origin" checkbox — checked, the
    /// remote deletion runs first on the sync runner, then the local one.
    DeleteTag { tag: String, also_remote: bool },
    /// Hard reset from the graph row menu (git.md §9): names the `branch` it
    /// moves and the `short` target sha; destructive (the working tree is
    /// overwritten), confirmed before the `git2` reset runs on the worker.
    ResetHard {
        branch: String,
        target: git2::Oid,
        short: String,
    },
    /// Abort of the merge/rebase in progress (banner button, git.md §10):
    /// resolutions in progress are discarded — confirmed before anything runs.
    AbortOp,
    /// Force push (with lease) from the toolbar Push chevron (git.md §10): names
    /// the `branch` and its `remote`; confirmed before `--force-with-lease` runs.
    /// `lease` is the remote-tracking tip **at arming time** — the oid the user was
    /// shown, which the push is pinned to so a remote that moved since is refused.
    ForcePush {
        branch: String,
        remote: String,
        lease: git2::Oid,
    },
    /// Discard of a single unstaged hunk from the diff view (git.md §4): reverting
    /// the working tree cannot be undone — confirmed before it runs. `path` is the
    /// open file, captured when the intent is raised.
    DiscardHunk { path: String, hunk: usize },
    /// Feedback report (specs/feedback.md): Suggestion/Bug + description, filed
    /// as a GitHub issue on the helm repo via the browser.
    Feedback(FeedbackPage),
    /// Release notes shown once after an update (update.md §9): renders the
    /// bundled `release-notes.md`; carries no data.
    WhatsNew,
    /// Merge of a PR on its forge (pull-requests.md §5): outward-facing and not
    /// undoable from helm, so it is confirmed before `PrMergeRunner` posts.
    MergePr(Box<crate::pull_requests::model::PullRequest>),
    /// `Cmd+P` palette (keybindings.md §1): commands and the screens they open.
    CommandPalette(crate::command_palette::CommandPalette),
    /// Pairing QR code of phone access (specs/remote.md §2); the server it shows
    /// lives in `HelmApp::phone`.
    PhoneAccess,
    /// Inputs of a workflow about to launch on the active worktree (workflows.md §3).
    LaunchWorkflow(LaunchForm),
    /// Name of a new or renamed entry of the files sidebar (files.md §3.4).
    NameEntry(NameEntryForm),
    /// Repositories new to the workspace, asked about before they open (worktrees.md §2).
    TrustProjects(UntrustedOpening),
}

/// What the user, the CLI or a `helm://` link asks to open.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Opening {
    Folders(Vec<PathBuf>),
    Target(PathBuf),
}

struct UntrustedOpening {
    opening: Opening,
    repositories: Vec<PathBuf>,
}

impl Modal {
    /// Confirmations resolved against `self.git` at confirm time: they name a
    /// branch/tag/stash/hunk of the repo they were armed on. Stamped with
    /// their repo and dropped when it stops being the active one
    /// ([`HelmApp::drop_foreign_modal`]). The worktree, feedback and release-notes
    /// modals address themselves (a path, a form) and survive a switch.
    fn targets_active_repo(&self) -> bool {
        match self {
            Modal::DeleteBranch(_)
            | Modal::DropStash(_)
            | Modal::DeleteTag { .. }
            | Modal::ResetHard { .. }
            | Modal::AbortOp
            | Modal::ForcePush { .. }
            | Modal::DiscardHunk { .. }
            | Modal::LaunchWorkflow(_)
            | Modal::NameEntry(_) => true,
            Modal::DeleteWorktree(_)
            | Modal::RenameWorktree(_)
            | Modal::CreateWorktree(_)
            | Modal::Feedback(_)
            | Modal::MergePr(_)
            | Modal::CommandPalette(_)
            | Modal::PhoneAccess
            | Modal::TrustProjects(_)
            | Modal::FirstMove(_)
            | Modal::Move(_)
            | Modal::Quit
            | Modal::WhatsNew => false,
        }
    }
}

/// The only truly exclusive routes (M17-10): Preferences and the setup with an agent
/// replace the 3 zones full-window (preferences.md §2); everything else — sidebars, central mode,
/// overlays — composes within `Main`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Main,
    Preferences,
    /// *Set up with an agent* (specs/onboarding.md).
    Onboarding,
}

impl Page {
    /// ⌘, and the header gear both toggle the same route.
    fn toggled(self) -> Page {
        match self {
            Page::Main => Page::Preferences,
            Page::Preferences | Page::Onboarding => Page::Main,
        }
    }
}

/// The sidebars are independent (⌘B / ⌘G can both be open) — grouped for
/// persistence, **never** collapsed into one exclusive enum (M17-10). The browser
/// and files sidebars show per worktree: `Prefs::{browser_worktrees, files_sidebars}`.
#[derive(Clone, Copy, PartialEq, Eq)]
struct SidebarVisibility {
    workspace: bool,
    git: bool,
}

pub struct HelmApp {
    theme_mode: ThemeMode,
    /// Theme families per mode (`theme::PRESETS`), persisted: a single choice
    /// recolors chrome, terminal and diff together.
    light_theme: String,
    dark_theme: String,
    caches: RepoCaches,
    font_zoom: FontZoom,
    central_mode: CentralMode,
    /// Agent picked in the cross-repo dashboard (specs/agents.md §5): its tile is the
    /// active one, the single pane of the wall that owns the keyboard. The stable
    /// triple survives the per-tick rebuild of `caches.agents`; a selection whose
    /// tab/pane closed is dropped (and the most urgent agent re-picked) each frame.
    selected_agent: Option<(RepoKey, TabId, PaneId)>,
    /// Which agents the dashboard's wall mirrors, and how their tiles are
    /// laid out (specs/agents.md §5) — one composition per page, the header flips
    /// between them. Session state — an agent key only means something while its pane
    /// runs, so nothing is persisted.
    agents_wall: crate::agents_wall::AgentWallPages<(RepoKey, TabId, PaneId)>,
    /// The wall is seeded with the most urgent agent when the dashboard opens, so it
    /// never opens empty; cleared on leaving, so hiding every tile stays the user's
    /// answer for as long as the page is up.
    agents_wall_seeded: bool,
    /// Shared flat/tree mode of the Git file lists — WIP sections and the
    /// commit-detail "Files changed" (specs/git.md, M40). Persisted; toggled from
    /// either header.
    git_file_view: crate::ui::file_list::FileViewMode,
    /// Unified ⇄ side-by-side rows of every diff (git.md §4). Persisted; toggled
    /// from any diff header.
    diff_layout: crate::ui::diff_view::DiffLayout,
    /// Height of the Run terminal strip in the git sidebar (git.md §3); live source
    /// for rendering, mirrored into `Prefs` on drag (persisted).
    run_panel_height: f32,
    /// Run terminal strip folded to its header, tracked per worktree so folding one
    /// project's strip leaves the others untouched (git.md §3). Absent ⇒ the
    /// persisted `prefs.run_panel_collapsed` seed; in-memory only.
    run_collapsed: HashMap<RepoKey, bool>,
    /// Inline edit buffer of the Run command, while the header's pencil is active
    /// (git.md §3); `None` when not editing. Committing writes it to the project's
    /// `ProjectSettings.run_command`.
    run_command_edit: Option<String>,
    /// Inline edit buffer of the worktree's `$PORT` override, while the header's
    /// port chip is active (git.md §3); `None` when not editing. Mutually exclusive
    /// with `run_command_edit`.
    run_port_edit: Option<String>,
    /// Wheel `End` withheld by `rewrite_wheel_phases` until the next frame's
    /// hook: replayed there (after egui zeroed its per-frame scroll buffer) so
    /// the gesture reset never destroys motion already accumulated this frame.
    deferred_wheel_end: Option<egui::Event>,
    sidebars: SidebarVisibility,
    page: Page,
    /// Active section of the Preferences page — session memory only
    /// (preferences.md §5): not persisted, defaults to Appearance on each launch.
    preferences_section: PreferencesSection,
    /// Keyboard-section recorder (preferences.md §4): while armed, `Esc` and the
    /// preferences toggle are captured as combos instead of acting.
    keyboard_prefs: KeyboardState,
    workspace: Workspace,
    git: Option<GitSession>,
    git_panel_state: GitPanelState,
    /// The files sidebar's tree (files.md §3), projected each frame from the
    /// active worktree's listings.
    file_tree: FileTreeState,
    diff: Option<DiffState>,
    viewer: Option<FileViewer>,
    /// Interactive-rebase page (git.md §9), replacing the graph while open:
    /// created on the menu click (loading), filled by the worker's `RebaseTodo`
    /// reply, dropped on Start/Cancel and on repo switch (stale plan).
    rebase_page: Option<RebasePage>,
    /// In-app conflict editor (conflicts.md §2), taking over the central zone:
    /// opened from the banner's Resolve or a conflicted row, filled by the
    /// worker's `ReadConflicts` reply, dropped on Close / Continue / op end /
    /// repo switch. Exists only while an operation is in progress.
    conflict_editor: Option<ConflictEditorState>,
    /// Last-used launcher app (shown on the main button) and the apps actually
    /// installed on this Mac (the menu choices), detected once at startup.
    workspace_opener: WorkspaceOpener,
    installed_openers: Vec<WorkspaceOpener>,
    left_sidebar_width: f32,
    right_sidebar_width: f32,
    browser_sidebar_width: f32,
    files_sidebar_width: f32,
    tab_rename: Option<TabRename>,
    modal: Option<Modal>,
    /// Repo the open modal was armed on ([`Modal::targets_active_repo`]), stamped
    /// on the frame after it opened — the session cannot have changed in between,
    /// `self.git` only swaps inside `sync_git_session`.
    modal_repo: Option<RepoKey>,
    /// Worktree deletion running on a **dedicated thread**: pruning the folder (dirty
    /// status included) took long seconds on a large worktree and froze the UI thread.
    /// Created on the first Delete (it carries the `ctx` repaint).
    worktree_delete: Option<DeleteRunner>,
    /// Branch-source enumeration for the Create worktree modal runs off the UI thread:
    /// large repos can have many refs/worktrees and opening the modal must stay instant.
    worktree_sources: Option<crate::git::worktree::SourceRunner>,
    /// Worktree creation also runs off the UI thread: checking out a branch can touch
    /// many files and must not freeze rendering.
    worktree_create: Option<crate::git::worktree::CreateRunner>,
    /// PR Checkout's off-thread fetch (pull-requests.md §7): brings the PR source
    /// branch local, then hands off to `worktree_create`.
    worktree_checkout: Option<crate::pull_requests::runner::CheckoutRunner>,
    /// One-shot post-create script injected into a freshly created worktree's first
    /// terminal (worktrees.md §6).
    pending_post_create: Option<PendingPostCreate>,
    /// An **Ask {agent}** held while its PR is checked out (pull-requests.md §11):
    /// resumed once the worktree lands.
    pending_pr_asks: Vec<PendingPrAsk>,
    /// `(root, forge, repo label)` of the workspace projects, refreshed with the PR
    /// list: matching a PR to its project each frame must not read git config.
    pr_forge_roots: Vec<(PathBuf, crate::pull_requests::model::ForgeKind, String)>,
    /// Edit buffers of the Preferences "Project" section, scoped to the active
    /// project (worktrees.md §6).
    project_settings_edit: Option<ProjectSettingsEdit>,
    /// Project the "Project" section configures — session memory (preferences.md
    /// §5): seeded to the active project each time the page opens, switchable via
    /// the section's picker. `None` falls back to the first workspace project.
    selected_project: Option<PathBuf>,
    /// Default operation of the Pull split-button (git.md §10), persisted in
    /// `prefs.toml` (M12-7): loaded at boot, saved on change in the menu.
    pull_default: PullDefault,
    /// Command + prompt of the AI commit message, persisted in `prefs.toml`:
    /// loaded at boot, saved on change in Preferences.
    commit_message: CommitMessageSettings,
    minor_changes: MinorChangesSettings,
    /// Agent the review notes and the PR review surface hand work to, persisted
    /// in `prefs.toml`: loaded at boot, saved on change in Preferences.
    review_agent: ReviewSettings,
    /// In-diff review comments accumulated per repo (M-RC), in memory only: the
    /// active repo's set feeds the diff view and the `Send` prompt.
    review: HashMap<RepoKey, crate::review::FileComments>,
    /// IDE opening terminal Cmd+click file links (terminal.md §12), persisted in
    /// `prefs.toml`: loaded at boot, saved on change in Preferences.
    editor: Editor,
    /// Native banner on agent completion (specs/agents.md), persisted in
    /// `prefs.toml`: loaded at boot, toggled in Preferences.
    notify_on_agent_completion: bool,
    /// Preferences › Agents: a pane's first `SessionStart` switches it to its chat.
    open_claude_in_chat: bool,
    phone_access_at_launch: bool,
    /// Agents helm can start (preferences.md §4), edited in Preferences.
    agents: Vec<Agent>,
    /// What an agent's program word expands to: Claude Code behind an alias.
    shell_aliases: crate::agents::ShellAliases,
    agents_place: Option<onboarding::AgentsPlace>,
    /// Lives as long as its page is open.
    onboarding: Option<onboarding::Onboarding>,
    /// What the hooks of those sessions built: the phone's chats (conversation.md §4).
    conversations: crate::conversation::store::Conversations,
    /// What each pane running Claude Code shows of it on the Mac (conversation.md §14).
    chat_panes: chat_panes::ChatPanes,
    /// The child sessions helm reads the reports of (specs/cli.md §11).
    children: crate::child_session::children::Children,
    /// Panes whose session runs on a host (specs/hosts.md).
    hosted: crate::host::hosted::HostedPanes,
    /// Where the session of each pane runs, and its way from there (hosts.md §2).
    switches: crate::host::switches::Switches,
    forwards: crate::host::forwards::Forwards,
    offers: hosts::Offers,
    hosts_page: hosts::HostsPage,
    /// What the user chose for the sessions at work on a host, once they quit.
    quitting: Option<QuitChoice>,
    /// Workflow definitions edited in Preferences (workflows.md §2); persisted into
    /// `prefs.workflows`, which the palette reads.
    workflow_definitions: Vec<crate::workflow::definition::Workflow>,
    /// Live workflow runs (workflows.md §6), shared with the control-socket thread.
    workflows: crate::workflow::runner::WorkflowRunner,
    /// The run each workflow tab carries, and the pane Claude runs in.
    workflow_tabs: HashMap<PaneKey, workflow::WorkflowTab>,
    /// Branch editor (M12-6): opened by the toolbar button, rendered by `graph_view`
    /// on the HEAD row; stays open while waiting for the worker, which writes the
    /// inline error into it or closes it on success.
    branch_editor: BranchEditor,
    /// In-graph commit search (⌘F, git.md §9): floating box rendered by
    /// `graph_view`, filters the loaded commits and cycles through the matches.
    /// Reset whenever the central mode switches.
    graph_search: GraphSearch,
    /// Markdown layout cache shared by the What's new modal and the Preferences
    /// release-notes block (update.md §9.4) — both render the same bundled file.
    commonmark_cache: egui_commonmark::CommonMarkCache,
    /// Global notifications (git.md §10): outcomes of git actions (persistent errors,
    /// auto-expiring network successes), rendered as a bottom-right overlay in **all**
    /// modes — the old banner was only visible in Graph.
    toasts: Toasts,
    last_agent_poll: f64,
    /// Agent state machine off the UI thread (specs/remote.md §4); spawned with the
    /// first pane (it carries the `ctx` repaint), dropped with the last.
    agent_watcher: Option<AgentWatcher>,
    /// Follows on the Codex daemon the threads the watcher reads off Codex panes;
    /// lives as long as the watcher.
    codex_client: Option<crate::conversation::codex::client::CodexClient>,
    agent_readings: Readings,
    /// Phone access (specs/remote.md), `None` while off.
    phone: Option<phone_access::PhoneAccess>,
    /// Phones paired with helm: outlive phone access (specs/remote.md §3.2).
    phone_devices: crate::remote::devices::PairedDevices,
    phone_starter: phone_access::PhoneStarter,
    /// The theme of the last frame: what the phone page and mirror paint with.
    theme_preset: &'static theme::ThemePreset,
    last_group_poll: f64,
    last_group_probe: f64,
    /// Workspace PR fetch running off the UI thread (pull-requests.md §6): `gh`
    /// and `curl` calls plus libgit2 remote resolution must not freeze rendering.
    /// Created lazily on the first refresh (it carries the `ctx` repaint).
    pr_runner: Option<crate::pull_requests::runner::PrRunner>,
    /// Last PR fetch result shown in the cockpit, refreshed in place each reply.
    pr_cache: crate::pull_requests::runner::PrCache,
    /// Current-user display name per forge for the conversation composer avatar
    /// (pull-requests.md §11), captured from the PR runner's identity resolution and
    /// kept across later replies that no longer re-resolve it.
    pr_user_github: Option<String>,
    pr_user_bitbucket: Option<String>,
    last_pr_poll: f64,
    /// Project roots queried by the last PR fetch; a change re-queries (§6).
    last_pr_roots: Vec<PathBuf>,
    /// Selected PR row in the cockpit, indexing `pr_cache.pull_requests`. Drives
    /// the list highlight; the open review surface (if any) is `active_review()`.
    /// Session-only, like the cache itself.
    pr_selected: Option<usize>,
    /// Per-PR review surfaces kept warm (pull-requests.md §11): the active one is
    /// `pr_reviews[pr_active]`, the others stay cached with their drafts + loaded
    /// diff so navigating back is instant. Bounded by `pr_review_lru`.
    pr_reviews: HashMap<crate::pull_requests::runner::PrReviewKey, PrReview>,
    /// Key of the open review surface, or `None` ⇒ the cockpit shows the browse list.
    pr_active: Option<crate::pull_requests::runner::PrReviewKey>,
    /// Most-recently-used order bounding `pr_reviews` to `PR_REVIEW_CACHE_CAP`.
    pr_review_lru: crate::lru::LruOrder<crate::pull_requests::runner::PrReviewKey>,
    /// Off-thread review fetch (changed files + per-file diffs, §5).
    pr_review_runner: Option<crate::pull_requests::runner::PrReviewRunner>,
    /// Off-thread per-PR detail fetch (body / comments / checks, §5).
    pr_detail_runner: Option<crate::pull_requests::runner::PrDetailRunner>,
    /// Off-thread review submission (verdict + draft line comments, §11).
    pr_post_runner: Option<crate::pull_requests::runner::PrPostRunner>,
    /// Width of the review surface's changed-files rail (pull-requests.md §11);
    /// live source for rendering, mirrored into `Prefs` on drag (persisted).
    pr_detail_width: f32,
    /// Review surface's changed-files rail collapsed (pull-requests.md §11);
    /// toggled from the header, mirrored into `Prefs` (persisted).
    pr_rail_collapsed: bool,
    /// Bitbucket account email bound to the Preferences field (pull-requests.md
    /// §3): live mirror of `prefs.bitbucket_email`, persisted on edit.
    bitbucket_email: String,
    /// Transient Bitbucket token typed in Preferences, before "Save" writes it to
    /// the Keychain (pull-requests.md §3) — never persisted, cleared after a save
    /// and each time the page opens.
    bitbucket_token_input: String,
    /// Prefs file to rewrite. `None` (constructors) = ephemeral app: tests and headless
    /// verification must never touch the user's real TOML; only `run()` injects the
    /// persisted path.
    prefs_path: Option<PathBuf>,
    /// In-memory prefs, single base for every `persist` (M17-6): the TOML is no
    /// longer re-read per change, and writes are debounced (`prefs_dirty_at`).
    prefs: Prefs,
    /// Resolved shortcuts (keybindings.md §6): `prefs.keybindings` over the spec
    /// defaults, rebuilt whenever the keybindings prefs change.
    keymap: Keymap,
    /// Last `persist` call; trailing debounce — flushed once `PREFS_DEBOUNCE`
    /// elapses without a new change, and unconditionally on save/exit.
    prefs_dirty_at: Option<Instant>,
    /// In-app updater (update.md): created on the first frame (it carries the `ctx`
    /// repaint) with a silent boot check — a no-op outside an `.app` bundle.
    update_runner: Option<UpdateRunner>,
    /// Off-thread refresh of the sidebar branch labels + dirty stats (sync triggers):
    /// the full per-dirty-repo diff this pass runs cost ~1-2s on a large/dirty
    /// workspace and froze the focus-regain frame when it lived on the UI thread.
    /// Created lazily by `run_group_sync` (it carries the `ctx` repaint).
    group_refresh: Option<GroupRefreshRunner>,
    /// Last fullscreen state pushed to the native titlebar accessory
    /// (`titlebar::sync_fullscreen`): the strip must hide in fullscreen, where
    /// the reveal band would otherwise draw it on the opaque system bar.
    titlebar_fullscreen: Option<bool>,
    /// Frame-pacing instrumentation (`HELM_FRAME_LOG=1`), `None` otherwise.
    frame_log: Option<crate::frame_log::FrameLog>,
    /// Opens the browser panes' pages (browser.md §2); `None` headless.
    web_engine: Option<Box<dyn crate::browser::WebEngine>>,
    /// Favorites and history of every browser pane (browser.md §7, §8); in
    /// memory unless loaded at boot.
    browser_library: crate::browser::library::LibraryStore,
    browser_import: browser_sidebar::BrowserImport,
    site_icons: site_icons::SiteIcons,
    page_shots: page_shots::PageShots,
}

impl Default for HelmApp {
    fn default() -> Self {
        Self::from_prefs(Prefs::default())
    }
}

impl HelmApp {
    pub fn pane_count(&self) -> usize {
        self.workspace
            .active_layout()
            .map_or(0, |layout| layout.pane_ids().len())
    }

    /// Closes tab `tab` of the active repo: its id vanishes from the workspace and
    /// the cache sync drops its PTY set (terminal.md §11). Closing the last tab does
    /// not remove the repo — it restarts on a fresh id, so the old set is dropped
    /// and the key repopulates on the next render.
    pub fn close_active_tab(&mut self, tab: usize) -> bool {
        if !self.workspace.close_tab(tab) {
            return false;
        }
        self.caches.sync(&self.workspace);
        true
    }

    /// Moves pane `pane` of the active tab to `dest` (terminal.md §5): its live
    /// terminal and its agents-wall slot follow it. A workflow's Claude pane stays
    /// in its tab, the run being bound to it.
    pub fn move_pane_to_tab(&mut self, pane: PaneId, dest: PaneDestination, now: f64) -> bool {
        let Some((repo, tab)) = self.active_pane_key() else {
            return false;
        };
        let runs_workflow = self
            .workflow_tabs
            .get(&(repo.clone(), tab))
            .is_some_and(|run| run.pane == pane);
        if runs_workflow {
            self.toasts.error("A workflow's pane stays in its tab", now);
            return false;
        }
        let Some(moved) = self.workspace.move_pane_to_tab(pane, dest) else {
            return false;
        };
        self.caches.carry_pane(&repo, moved);
        self.rekey_moved_agent(repo, moved);
        self.caches.sync(&self.workspace);
        true
    }

    fn rekey_moved_agent(&mut self, repo: RepoKey, moved: PaneMove) {
        let from = (repo.clone(), moved.from.0, moved.from.1);
        let to = (repo, moved.to.0, moved.to.1);
        for wall in self.agents_wall.all_mut() {
            wall.rekey(&from, to.clone());
        }
        if self.selected_agent.as_ref() == Some(&from) {
            self.selected_agent = Some(to);
        }
    }

    /// Rebuilds the application state from the persisted preferences (M7-5,
    /// architecture §4): ordered repos + active one, theme, widths and open/closed
    /// state of the sidebars. PTYs and window geometry are not restored (`helm_window` handles
    /// geometry).
    pub fn from_prefs(prefs: Prefs) -> Self {
        let snapshot = prefs.clone();
        let mut workspace = Workspace::new();
        for project in prefs.projects {
            let collapsed = project.collapsed;
            let hidden = project.hidden;
            let agents_open = project.agents_open;
            let root = Repo::new(project.root.clone());
            let root_index = if project.worktrees.is_empty() {
                workspace.add(root)
            } else {
                let children = project.worktrees.into_iter().map(Repo::new).collect();
                let root_index = workspace.add_group(root, children);
                workspace.set_collapsed(root_index, collapsed);
                root_index
            };
            workspace.set_user_hidden(root_index, hidden);
            for path in &agents_open {
                workspace.open_agents_at(path);
            }
        }
        if let Some(active) = prefs.active {
            let index = workspace.repos().position(|r| r.path == active);
            if let Some(index) = index {
                workspace.set_active(index);
            }
        }
        let mut caches = RepoCaches::default();
        caches.sync(&workspace);
        let hosted = crate::host::hosted::HostedPanes::default();
        let installed_openers = installed_openers();
        let workspace_opener = resolve_default(prefs.workspace_opener, &installed_openers);
        Self {
            theme_mode: prefs.theme,
            light_theme: prefs.light_theme,
            dark_theme: prefs.dark_theme,
            caches,
            font_zoom: FontZoom::default(),
            central_mode: CentralMode::default(),
            selected_agent: None,
            agents_wall: crate::agents_wall::AgentWallPages::new(),
            agents_wall_seeded: false,
            git_file_view: prefs.git_file_view,
            diff_layout: prefs.diff_layout,
            run_panel_height: prefs.run_panel_height,
            run_collapsed: HashMap::new(),
            run_command_edit: None,
            run_port_edit: None,
            deferred_wheel_end: None,
            sidebars: SidebarVisibility {
                workspace: prefs.show_workspace,
                git: prefs.show_git,
            },
            page: Page::Main,
            preferences_section: PreferencesSection::default(),
            keyboard_prefs: KeyboardState::default(),
            workspace,
            git: None,
            git_panel_state: GitPanelState {
                unstaged_share: prefs.git_unstaged_share,
                ..GitPanelState::default()
            },
            file_tree: FileTreeState::default(),
            diff: None,
            viewer: None,
            rebase_page: None,
            conflict_editor: None,
            workspace_opener,
            installed_openers,
            left_sidebar_width: prefs.left_sidebar_width,
            right_sidebar_width: prefs.right_sidebar_width,
            browser_sidebar_width: prefs.browser_sidebar_width,
            files_sidebar_width: prefs.files_sidebar_width,
            tab_rename: None,
            modal: None,
            modal_repo: None,
            worktree_delete: None,
            worktree_sources: None,
            worktree_create: None,
            worktree_checkout: None,
            pending_post_create: None,
            pending_pr_asks: Vec::new(),
            pr_forge_roots: Vec::new(),
            project_settings_edit: None,
            selected_project: None,
            pull_default: prefs.pull_default,
            commit_message: prefs.commit_message,
            minor_changes: prefs.minor_changes,
            review_agent: prefs.review,
            review: HashMap::new(),
            editor: prefs.editor,
            notify_on_agent_completion: prefs.notify_on_agent_completion,
            open_claude_in_chat: prefs.open_claude_in_chat,
            phone_access_at_launch: prefs.phone_access_at_launch,
            agents: prefs.agents,
            shell_aliases: crate::agents::ShellAliases::default(),
            agents_place: None,
            onboarding: None,
            conversations: crate::conversation::store::Conversations::new(
                None,
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_default(),
            ),
            chat_panes: chat_panes::ChatPanes::default(),
            children: crate::child_session::children::Children::default(),
            switches: crate::host::switches::Switches::new(hosted.clone(), Default::default()),
            forwards: Default::default(),
            hosted,
            offers: hosts::Offers::default(),
            hosts_page: hosts::HostsPage::of(&snapshot.hosts),
            quitting: None,
            workflow_definitions: prefs.workflows.clone(),
            branch_editor: BranchEditor::default(),
            graph_search: GraphSearch::default(),
            commonmark_cache: egui_commonmark::CommonMarkCache::default(),
            toasts: Toasts::default(),
            last_agent_poll: 0.0,
            agent_watcher: None,
            codex_client: None,
            agent_readings: Readings::default(),
            phone: None,
            phone_devices: Default::default(),
            phone_starter: Default::default(),
            theme_preset: theme::preset("helm", true),
            last_group_poll: 0.0,
            last_group_probe: 0.0,
            pr_runner: None,
            pr_cache: crate::pull_requests::runner::PrCache::default(),
            pr_user_github: None,
            pr_user_bitbucket: None,
            last_pr_poll: 0.0,
            last_pr_roots: Vec::new(),
            pr_selected: None,
            pr_reviews: HashMap::new(),
            pr_active: None,
            pr_review_lru: crate::lru::LruOrder::new(PR_REVIEW_CACHE_CAP),
            pr_review_runner: None,
            pr_detail_runner: None,
            pr_post_runner: None,
            pr_detail_width: prefs.pr_detail_width,
            pr_rail_collapsed: prefs.pr_rail_collapsed,
            bitbucket_email: prefs.bitbucket_email.clone(),
            bitbucket_token_input: String::new(),
            prefs_path: None,
            keymap: snapshot.keymap(),
            prefs: snapshot,
            prefs_dirty_at: None,
            workflows: workflow::default_runner(),
            workflow_tabs: HashMap::new(),
            update_runner: None,
            group_refresh: None,
            titlebar_fullscreen: None,
            frame_log: crate::frame_log::FrameLog::from_env(),
            web_engine: None,
            browser_library: crate::browser::library::LibraryStore::default(),
            browser_import: browser_sidebar::BrowserImport::default(),
            site_icons: site_icons::SiteIcons::default(),
            page_shots: page_shots::PageShots::default(),
        }
    }

    // Seeding seam: opening a repo in prod goes through the native `rfd` dialog
    // (NSOpenPanel), undrivable headless. This constructor injects an already-populated
    // workspace for headless verification. See the `headless-verify` skill.
    pub fn with_workspace(workspace: Workspace) -> Self {
        let mut app = Self {
            workspace,
            ..Default::default()
        };
        app.caches.sync(&app.workspace);
        // Probed inline: the seam has no `egui::Context` to spawn the off-thread pass
        // on, and a headless run must have the labels from its very first frame.
        let probes = workspace_probes(&app.workspace);
        app.apply_group_refresh(probes.iter().map(probe_repo).collect());
        app
    }

    /// Parks the active session's per-repo state before the session is dropped on a
    /// repo switch (or release): the last graph (redrawn instantly on return) and the
    /// commit-drafting state — the message draft (so it never shows under another repo)
    /// and the AI runner (so an in-flight generation survives the switch instead of
    /// being cancelled with the dropped session). Empties `git_panel_state` so the next
    /// repo starts from its own draft. Disarms the panel's per-repo confirmations
    /// and file selection, which point at files the next session does not own.
    fn park_active_session(&mut self) {
        self.git_panel_state.disarm_on_repo_switch();
        let Some(old) = self.git.take() else {
            return;
        };
        if let Some(graph) = old.graph {
            self.caches
                .graph_cache
                .insert(old.key.clone(), (graph, old.graph_limit));
        }
        self.caches.commit_drafts.insert(
            old.key,
            CommitDraft {
                subject: std::mem::take(&mut self.git_panel_state.subject),
                description: std::mem::take(&mut self.git_panel_state.description),
                ai: old.ai,
            },
        );
    }

    /// Aligns the git session on the active repo: re-spawn on switch, release for a
    /// non-git repo or in the absence of an active repo. A repo change also closes the
    /// diff overlay view (git.md §4) and the fullscreen commit diff (§9).
    fn sync_git_session(&mut self, ctx: &egui::Context) {
        self.stamp_modal_repo();
        // Keyed by repo **identity**, never by workspace index: a removal or a
        // regroup reassigns `active` to another repo at the same index (and shifts a
        // kept repo to another index) — an index gate would then read/write the
        // wrong repo, and respawn on a mere shift.
        let target = self
            .workspace
            .active()
            .and_then(|i| Some((self.caches.keys.get(i)?.clone(), self.workspace.repo(i)?)));
        match target {
            Some((key, repo)) => {
                let needs_spawn = self
                    .git
                    .as_ref()
                    .is_none_or(|g| g.key != key || g.versioned != repo.versioned);
                if needs_spawn {
                    // Owned before parking: `park_active_session` reborrows all of `self`,
                    // while `repo` still borrows `self.workspace`.
                    let repo = repo.clone();
                    // The chip menu lives in egui memory, outside any session: left
                    // open, its entries name the previous repo's refs.
                    close_chip_menu(ctx);
                    // A buffer open in the diff never gets another frame to blur on: its
                    // write goes out on the leaving repo's worker, before the session that
                    // owns it is parked (git.md §4).
                    if let Some(git) = self.git.as_ref() {
                        git.flush_open_edit(&self.diff, &self.viewer);
                    }
                    // Park the left-behind repo's state (graph for an instant redraw,
                    // commit draft + AI runner so a draft never shows under another repo
                    // and an in-flight generation is not cancelled).
                    self.park_active_session();
                    // Restore this repo's parked draft (the active draft lives in
                    // `git_panel_state`), reattaching its runner — a fresh one for a repo
                    // opened for the first time this session.
                    let ai = match self.caches.commit_drafts.remove(&key) {
                        Some(draft) => {
                            self.git_panel_state.subject = draft.subject;
                            self.git_panel_state.description = draft.description;
                            draft.ai
                        }
                        None => AiRunner::new(&repo.path, repainter(ctx)),
                    };
                    let lock = self.caches.mutation_lock(&key);
                    let mut session = GitSession::spawn(key, &repo, ctx, ai, lock);
                    if let Some((graph, limit)) = self.caches.graph_cache.remove(&session.key) {
                        // HEAD may have moved during the absence (checkout in the repo's
                        // terminal): the scroll-to-head auto-scroll waits for the fresh
                        // graph rather than targeting a stale row.
                        session.graph = Some(graph);
                        session.graph_limit = limit;
                        session.graph_fresh = false;
                    }
                    // Already in Graph mode (repo switch, reopen): graph requested
                    // **before** the status — the worker is sequential and the status
                    // (full scan + line stats) would delay the visible central content.
                    if self.central_mode == CentralMode::Graph {
                        session.reload_graph();
                    }
                    session.request_status();
                    self.git = Some(session);
                    self.diff = None;
                    self.viewer = None;
                    self.branch_editor = BranchEditor::default();
                    // The plan targets the left repo's refs: always stale here.
                    self.rebase_page = None;
                    // The editor's rail belongs to the previous repo's index.
                    self.conflict_editor = None;
                }
            }
            None => {
                if let Some(git) = self.git.as_ref() {
                    close_chip_menu(ctx);
                    git.flush_open_edit(&self.diff, &self.viewer);
                }
                self.park_active_session();
                self.diff = None;
                self.viewer = None;
                self.branch_editor = BranchEditor::default();
                self.rebase_page = None;
                self.conflict_editor = None;
            }
        }
        self.drop_foreign_modal();
        // An unversioned project has no graph to land on (overview.md §3.1).
        if self.central_mode == CentralMode::Graph && self.workspace.is_active_unversioned() {
            self.central_mode = CentralMode::Terminal;
        }
        let graph_mode = self.central_mode == CentralMode::Graph;
        if let Some(git) = &mut self.git {
            let now = ctx.input(|i| i.time);
            git.poll(now, self.diff.as_ref(), graph_mode);
            if let Some(viewer) = &self.viewer {
                git.poll_viewer(now, viewer);
            }
            git.drain_sync(graph_mode, &mut self.toasts, now);
            git.drain_ai(&mut self.git_panel_state, &mut self.toasts, now);
            git.drain(
                &mut self.diff,
                &mut self.viewer,
                &mut self.branch_editor,
                &mut self.git_panel_state,
                &mut self.rebase_page,
                &mut self.conflict_editor,
                &mut self.modal,
                &mut self.toasts,
                now,
            );
            // Wake the idle app so the next poll fires (reactive mode).
            ctx.request_repaint_after(GIT_POLL_INTERVAL);
            let outcomes = std::mem::take(&mut git.entry_outcomes);
            for outcome in outcomes {
                self.apply_entry_outcome(outcome, now);
            }
        }
    }

    /// Stamps the open confirmation with the session it was armed on, at the top
    /// of the frame — before any switch is applied, so the stamp is the repo that
    /// was active when the click landed.
    fn stamp_modal_repo(&mut self) {
        if self.modal.as_ref().is_some_and(Modal::targets_active_repo) && self.modal_repo.is_none()
        {
            self.modal_repo = self.git.as_ref().map(|git| git.key.clone());
        }
    }

    /// Drops a confirmation whose repo is no longer the active one: it resolves
    /// `self.git` at confirm time, so it would fire on the new session — a
    /// `ForcePush` armed on A resolves its remote against B's session.
    fn drop_foreign_modal(&mut self) {
        let active = self.git.as_ref().map(|git| &git.key);
        if self.modal.as_ref().is_some_and(Modal::targets_active_repo)
            && self.modal_repo.as_ref() != active
        {
            self.modal = None;
        }
        if self.modal.is_none() {
            self.modal_repo = None;
        }
    }

    /// 1 s tick of agent detection (specs/agents.md): probes the foreground process
    /// group of each live pane, advances its state machine, then aggregates per
    /// workspace entry for the sidebar badge.
    fn update_agent_watch(&mut self, ctx: &egui::Context) {
        self.adopt_launched_panes();
        self.apply_phone_visibility_requests();
        self.close_panes_closed_on_phone();
        if self.caches.panes.is_empty() {
            self.caches.agent_badges.clear();
            self.caches.agents.clear();
            self.chat_panes.retain(&HashSet::new());
            self.switches.retain(&HashSet::new());
            self.children.retain(&HashSet::new());
            self.codex_client = None;
            self.agent_watcher = None;
            self.agent_readings = Readings::default();
            self.sync_phone_access(ctx);
            return;
        }
        // Idle wake-up: the watched set and the focus reach the watcher at this
        // cadence, and the tab auto-naming follows it.
        ctx.request_repaint_after(GIT_POLL_INTERVAL);
        let now = ctx.input(|i| i.time);
        let poll_due = now - self.last_agent_poll >= GIT_POLL_INTERVAL.as_secs_f64();
        if poll_due {
            self.last_agent_poll = now;
            let focused = self.seen_pane_uid(ctx);
            let watched = self.watched_panes();
            let live = watched.iter().map(WatchedPane::uid).collect();
            self.chat_panes.retain(&live);
            self.switches.retain(&live);
            self.children
                .retain(&watched.iter().map(|pane| pane.uid().get()).collect());
            self.agent_watcher
                .get_or_insert_with(|| {
                    let ctx = ctx.clone();
                    AgentWatcher::spawn(move || ctx.request_repaint(), crate::notify::post_alert)
                })
                .track(Track {
                    panes: watched,
                    focused,
                    alerts: self.notify_on_agent_completion,
                    conversations: Some(self.conversations.clone()),
                    hosted: self.hosted.clone(),
                });
            self.start_codex_client();
            self.sync_phone_access(ctx);
            self.start_on_hosts(ctx);
            self.lend_servers(ctx);
        }
        let changed = self
            .agent_watcher
            .as_ref()
            .and_then(|watcher| watcher.changed_since(self.agent_readings.generation));
        let readings_moved = changed.is_some();
        if let Some(readings) = changed {
            self.agent_readings = readings;
        }
        // Also on the poll: the rows carry labels (tab, branch) that move on their own.
        if readings_moved || poll_due {
            self.rebuild_agent_entries();
        }
        if poll_due {
            self.auto_name_tabs();
        }
    }

    /// A hidden window draws no frame to poll in: the pane's agent would go unseen
    /// until the user came back.
    fn watch_new_pane(&mut self, ctx: &egui::Context) {
        self.last_agent_poll = f64::NEG_INFINITY;
        self.update_agent_watch(ctx);
    }

    fn start_codex_client(&mut self) {
        let (None, Some(watcher), Some(home)) = (
            &self.codex_client,
            &self.agent_watcher,
            std::env::var_os("HOME"),
        ) else {
            return;
        };
        let link = watcher.link();
        self.codex_client = Some(crate::conversation::codex::client::CodexClient::spawn(
            crate::conversation::codex::app_server::socket_path(std::path::Path::new(&home)),
            self.conversations.clone(),
            move || link.codex_panes(),
        ));
    }

    /// Each live pane's project and branch, as its empty chat names them.
    fn pane_places(&self) -> HashMap<PaneUid, String> {
        let mut places = HashMap::new();
        for ((key, _), panes) in &self.caches.panes {
            let Some(index) = self.caches.keys.iter().position(|held| held == key) else {
                continue;
            };
            let project = self.workspace.project_name(index).unwrap_or_default();
            let place = match self.caches.branch_labels.get(key) {
                Some(branch) => format!("{project} · {branch}"),
                None => project,
            };
            for pane in panes.values() {
                if let TerminalState::Live(pane) = pane {
                    places.insert(pane.uid(), place.clone());
                }
            }
        }
        places
    }

    fn watched_panes(&self) -> Vec<WatchedPane> {
        self.caches
            .panes
            .iter()
            .flat_map(|(key, panes)| {
                let origin = self.pane_origin(&key.0);
                panes.values().filter_map(move |state| match state {
                    TerminalState::Live(pane) => Some(WatchedPane::of(pane, origin.clone())),
                    TerminalState::Failed(_) => None,
                })
            })
            .collect()
    }

    fn pane_origin(&self, repo: &RepoKey) -> PaneOrigin {
        let name = self
            .caches
            .keys
            .iter()
            .position(|key| key == repo)
            .and_then(|i| self.workspace.repo(i))
            .map(|repo| repo.name.clone());
        PaneOrigin {
            repo: name.unwrap_or_default(),
            branch: self.caches.branch_labels.get(repo).cloned(),
        }
    }

    /// The active worktree's active tab.
    pub(super) fn active_pane_key(&self) -> Option<PaneKey> {
        let (index, tab) = self.workspace.active().zip(self.workspace.active_tab())?;
        self.caches.pane_key(&self.workspace, index, tab)
    }

    /// The focused pane, when it runs: the selected agent's on the Agents view, else
    /// the active tab's.
    pub(super) fn focused_pane_uid(&self) -> Option<PaneUid> {
        let (key, focus) = if self.central_mode == CentralMode::Agents {
            let (repo, tab, pane) = self.selected_agent.clone()?;
            ((repo, tab), pane)
        } else {
            (
                self.active_pane_key()?,
                self.workspace.active_layout()?.focus(),
            )
        };
        match self.caches.panes.get(&key)?.get(&focus)? {
            TerminalState::Live(pane) => Some(pane.uid()),
            TerminalState::Failed(_) => None,
        }
    }

    /// The live pane whose `HELM_PANE` is `uid`.
    pub(super) fn locate_pane(&self, uid: u64) -> Option<PaneLocation> {
        let (key, pane) = self.caches.panes.iter().find_map(|(key, panes)| {
            panes.iter().find_map(|(pane_id, state)| match state {
                TerminalState::Live(pane) if pane.uid().get() == uid => {
                    Some((key.clone(), *pane_id))
                }
                _ => None,
            })
        })?;
        let index = self.caches.keys.iter().position(|repo| repo == &key.0)?;
        Some(PaneLocation { index, key, pane })
    }

    /// Chat ⇄ Terminal on the focused pane (conversation.md §14).
    pub(super) fn toggle_focused_chat(&mut self) {
        if let Some(uid) = self.focused_pane_uid() {
            self.chat_panes.toggle(uid, &self.conversations);
        }
    }

    /// The pane whose green is acknowledged: the focused one, not its split siblings,
    /// and only on the terminal view — the dashboard lists completions, so reading it
    /// must not auto-ack them.
    pub(super) fn seen_pane_uid(&self, ctx: &egui::Context) -> Option<PaneUid> {
        let on_terminal_view = self.page == Page::Main
            && !matches!(
                self.central_mode,
                CentralMode::Agents | CentralMode::PullRequests
            )
            && ctx.input(|i| i.focused);
        if on_terminal_view {
            self.focused_pane_uid()
        } else {
            None
        }
    }

    /// Rebuilds the sidebar badges and the cross-repo agent list from the watcher's
    /// readings.
    fn rebuild_agent_entries(&mut self) {
        let readings = &self.agent_readings.panes;
        let now_ms = crate::terminal::activity::now_ms();
        // Previous tick's per-pane badge, agent name and completion stamp: the rising
        // edge into `Done` stamps the flash, a green that persists carries its stamp
        // forward, and a just-departed agent (the green outlives the probe by one
        // tolerated absent tick) keeps its name.
        let prev: HashMap<(PaneKey, PaneId), (AgentBadge, &'static str, Option<u64>)> = self
            .caches
            .agents
            .iter()
            .map(|e| {
                (
                    ((e.repo_key.clone(), e.tab_id), e.pane_id),
                    (e.badge, e.agent, e.done_at_ms),
                )
            })
            .collect();
        let group_names: HashMap<RepoKey, String> = self
            .caches
            .keys
            .iter()
            .enumerate()
            .filter_map(|(i, key)| Some((key.clone(), self.workspace.project_name(i)?)))
            .collect();
        let mut badges: HashMap<RepoKey, AgentBadge> = HashMap::new();
        let mut entries: Vec<AgentEntry> = Vec::new();
        for (key, panes) in &self.caches.panes {
            for (pane_id, state) in panes {
                let TerminalState::Live(pane) = state else {
                    continue;
                };
                let Some(&PaneReading { agent, badge, .. }) = readings.get(&pane.uid()) else {
                    continue;
                };
                let snapshot = pane.activity().snapshot();
                let slot = badges.entry(key.0.clone()).or_insert(AgentBadge::None);
                *slot = (*slot).max(badge);
                if badge == AgentBadge::None {
                    continue;
                }
                let prev_entry = prev.get(&(key.clone(), *pane_id));
                let agent = agent
                    .or_else(|| prev_entry.map(|(_, name, _)| *name))
                    .unwrap_or("agent");
                let prev_badge = prev_entry.map_or(AgentBadge::None, |(b, _, _)| *b);
                let done_at_ms = crate::agent_watch::done_stamp(
                    prev_badge,
                    prev_entry.and_then(|(_, _, at)| *at),
                    badge,
                    now_ms,
                );
                let group_name = group_names.get(&key.0).cloned().unwrap_or_default();
                let branch = self.caches.branch_labels.get(&key.0).cloned();
                entries.push(AgentEntry {
                    repo_key: key.0.clone(),
                    group_name,
                    branch,
                    tab_id: key.1,
                    pane_name: self
                        .workspace
                        .pane_label(key.1, *pane_id)
                        .unwrap_or_else(|| "Terminal".to_owned()),
                    pane_id: *pane_id,
                    agent,
                    recap: crate::agent_watch::recap(pane.osc_title().as_deref(), agent),
                    last_prompt: self.agent_readings.prompts.get(&pane.uid()).cloned(),
                    host: self
                        .host_switch(pane.uid())
                        .and_then(|switch| switch.runs_on().map(str::to_owned)),
                    badge,
                    last_output_ms: snapshot.last_spont_output_ms,
                    done_at_ms,
                });
            }
        }
        // `panes` is a map (arbitrary order); the dashboard groups *consecutive*
        // rows by project, so order by workspace position (a root and its
        // worktrees sit adjacent there) then tab/pane.
        entries.sort_by_key(|e| {
            let repo = self
                .caches
                .keys
                .iter()
                .position(|k| k == &e.repo_key)
                .unwrap_or(usize::MAX);
            (repo, e.tab_id, e.pane_id.0)
        });
        self.caches.agent_badges = badges;
        self.caches.agents = entries;
    }

    /// The active repo's tabs as their bar shows them.
    fn tab_items(&self) -> Option<Vec<TabItem>> {
        let index = self.workspace.active()?;
        let repo = self.active_repo_key()?;
        let titles = self.workspace.tab_titles()?;
        let item = |(tab, title): (usize, String)| {
            let id = self.workspace.tab_id(index, tab)?;
            let agents = self.caches.agents.iter();
            let own = agents.filter(|e| e.tab_id == id && e.repo_key == repo);
            Some(TabItem {
                title,
                badge: crate::agent_watch::aggregate(own.clone().map(|e| e.badge)),
                panes: self.workspace.pane_count(id)?,
                host: own.filter_map(|e| e.host.clone()).next(),
            })
        };
        titles.into_iter().enumerate().map(item).collect()
    }

    /// Title and agent state of each pane of the active tab once split; empty for a
    /// lone pane, which shows no title line (terminal.md §5).
    fn split_pane_titles(&self) -> HashMap<PaneId, (String, AgentBadge)> {
        let active_tab = self
            .workspace
            .active()
            .zip(self.workspace.active_tab())
            .and_then(|(index, tab)| self.workspace.tab_id(index, tab));
        let (Some(layout), Some(tab), Some(repo)) = (
            self.workspace.active_layout(),
            active_tab,
            self.active_repo_key(),
        ) else {
            return HashMap::new();
        };
        let panes = layout.pane_ids();
        if panes.len() < 2 {
            return HashMap::new();
        }
        let badge_of = |pane: PaneId| {
            self.caches
                .agents
                .iter()
                .find(|e| e.pane_id == pane && e.tab_id == tab && e.repo_key == repo)
                .map_or(AgentBadge::None, |e| e.badge)
        };
        panes
            .into_iter()
            .filter_map(|pane| {
                let title = self.workspace.pane_label(tab, pane)?;
                Some((pane, (title, badge_of(pane))))
            })
            .collect()
    }

    /// Tab auto-naming (terminal.md §4): name each pane after its current activity;
    /// the workspace keeps the names sticky and lets the focused pane name the tab.
    fn auto_name_tabs(&mut self) {
        for (key, panes) in &self.caches.panes {
            let activities = panes.iter().filter_map(|(pane_id, state)| match state {
                TerminalState::Live(pane) => {
                    let hosted = self.hosted.get(pane.uid().get());
                    let agent = hosted.and_then(|hosted| hosted.agent);
                    let agent = agent.map(|agent| agent.program);
                    Some((*pane_id, name_candidate(pane, agent)?))
                }
                _ => None,
            });
            self.workspace.refresh_auto_names(key.1, activities);
        }
    }

    /// Re-reads the effective sidebar widths after render and persists them if the user
    /// resized them (M7-5, architecture §4). With `persist_egui_memory` disabled, the
    /// TOML is the single source of truth for the widths.
    fn persist_sidebar_widths_if_changed(&mut self, ctx: &egui::Context) {
        let left = crate::ui::left_sidebar_width(ctx).unwrap_or(self.left_sidebar_width);
        let right = crate::ui::right_sidebar_width(ctx).unwrap_or(self.right_sidebar_width);
        let browser = crate::ui::browser_sidebar_width(ctx).unwrap_or(self.browser_sidebar_width);
        let files = crate::ui::files_sidebar_width(ctx).unwrap_or(self.files_sidebar_width);
        if left != self.left_sidebar_width
            || right != self.right_sidebar_width
            || browser != self.browser_sidebar_width
            || files != self.files_sidebar_width
        {
            self.left_sidebar_width = left;
            self.right_sidebar_width = right;
            self.browser_sidebar_width = browser;
            self.files_sidebar_width = files;
            self.persist(|prefs| Prefs {
                left_sidebar_width: left,
                right_sidebar_width: right,
                browser_sidebar_width: browser,
                files_sidebar_width: files,
                ..prefs
            });
        }
        let height = crate::ui::dragged_run_panel_height(ctx).unwrap_or(self.run_panel_height);
        if height != self.run_panel_height {
            self.run_panel_height = height;
            self.persist(|prefs| Prefs {
                run_panel_height: height,
                ..prefs
            });
        }
    }

    fn persist_git_section_split_if_changed(&mut self) {
        let share = self.git_panel_state.unstaged_share;
        if share != self.prefs.git_unstaged_share {
            self.persist(move |prefs| Prefs {
                git_unstaged_share: share,
                ..prefs
            });
        }
    }

    /// Persists the open/closed state of the sidebars when a toggle during the frame
    /// (⌘B / ⌘G, header buttons, entry into Graph) changed it — restored by
    /// `from_prefs` on the next launch.
    fn persist_sidebar_visibility_if_changed(&mut self, was: SidebarVisibility) {
        let sidebars = self.sidebars;
        if sidebars != was {
            self.persist(move |prefs| Prefs {
                show_workspace: sidebars.workspace,
                show_git: sidebars.git,
                ..prefs
            });
        }
    }

    /// From the sidebar's eye or the phone. Hiding the active project leaves the
    /// central area on the dashboard — no orphaned terminal for a row no longer in
    /// the sidebar.
    fn set_project_hidden(&mut self, root: usize, hidden: bool) {
        self.workspace.set_user_hidden(root, hidden);
        if self
            .workspace
            .active()
            .is_some_and(|a| self.workspace.is_in_hidden_project(a))
        {
            self.central_mode = CentralMode::Agents;
        }
        let next = prefs_from_workspace(self.prefs.clone(), &self.workspace);
        self.persist(move |_| next);
    }

    /// Records the change in the in-memory prefs; the TOML write is debounced
    /// (one write per burst — a sidebar drag was one read+write per frame). The
    /// dirty stamp is only armed with an injected path, so test/headless apps
    /// never schedule a flush.
    fn persist(&mut self, update: impl FnOnce(Prefs) -> Prefs) {
        self.prefs = update(std::mem::take(&mut self.prefs));
        if self.prefs_path.is_some() {
            self.prefs_dirty_at = Some(Instant::now());
        }
    }

    fn flush_prefs(&mut self) {
        if self.prefs_dirty_at.take().is_none() {
            return;
        }
        let Some(path) = &self.prefs_path else {
            return;
        };
        if let Err(err) = self.prefs.save_to(path) {
            eprintln!("helm: cannot save prefs {}: {err}", path.display());
        }
    }

    fn flush_prefs_if_due(&mut self, ctx: &egui::Context) {
        let Some(dirty_at) = self.prefs_dirty_at else {
            return;
        };
        match prefs_flush_wait(dirty_at, Instant::now()) {
            None => self.flush_prefs(),
            // No event may come before the deadline: book the frame that will
            // perform the flush.
            Some(wait) => ctx.request_repaint_after(wait),
        }
    }

    /// Sync trigger (worktrees.md §4): startup, window focus regain, after a Delete
    /// worktree (M11-7).
    fn run_group_sync(&mut self, ctx: &egui::Context) {
        self.sync_groups_with_disk();
        self.request_group_refresh(ctx);
    }

    /// Discovery + purge (worktrees.md §4), persisted on change; returns whether the
    /// workspace membership changed.
    fn sync_groups_with_disk(&mut self) -> bool {
        let outcome = sync_workspace_groups(&mut self.workspace);
        self.caches.sync(&self.workspace);
        if outcome.changed {
            let next = prefs_from_workspace(self.prefs.clone(), &self.workspace);
            self.persist(move |_| next);
        }
        outcome.changed
    }

    /// Applies a target handed over by the CLI or a `helm://` URL (specs/cli.md §4):
    /// imports the group when it is unknown, reveals the row, and activates it.
    /// Activation goes through plain `set_active`, i.e. the same path a sidebar
    /// click takes — `sync_git_session` then parks the leaving session and drops
    /// the modals armed on it, exactly as on any repo switch.
    /// Opens at once what the workspace already holds or git does not version; a new
    /// repository waits for the user's trust, no git command run on it before.
    fn open_projects(&mut self, opening: Opening, ctx: &egui::Context) {
        let repositories = match &opening {
            Opening::Folders(paths) => unknown_repositories(&self.workspace, paths),
            Opening::Target(target) => crate::cli::resolve_target(target)
                .map(|target| unknown_repositories(&self.workspace, &[target]))
                .unwrap_or_default(),
        };
        if repositories.is_empty() {
            self.open_trusted_projects(opening, ctx);
            return;
        }
        self.page = Page::Main;
        self.modal = Some(Modal::TrustProjects(UntrustedOpening {
            opening,
            repositories,
        }));
        ctx.request_repaint();
    }

    fn open_trusted_projects(&mut self, opening: Opening, ctx: &egui::Context) {
        let opened = match &opening {
            Opening::Folders(paths) => {
                let rejected = add_picked_folders(&mut self.workspace, paths.clone()).rejected;
                match rejected.is_empty() {
                    true => Ok(()),
                    false => Err(rejected_folders_toast(&rejected)),
                }
            }
            Opening::Target(target) => activate_target(&mut self.workspace, target).map(|()| {
                self.page = Page::Main;
                self.central_mode = CentralMode::Terminal;
            }),
        };
        if let Err(message) = opened {
            self.toasts.error(message, ctx.input(|i| i.time));
        }
        self.caches.sync(&self.workspace);
        let next = prefs_from_workspace(self.prefs.clone(), &self.workspace);
        self.persist(move |_| next);
        self.request_group_refresh(ctx);
        ctx.request_repaint();
    }

    /// Single entry point for the workspace-wide branch/dirty read: the sync triggers
    /// and every membership change (Open Folder, Finder drop, sidebar Remove). Runs off
    /// the UI thread — the full diff per dirty repo froze the frame here — and
    /// `poll_group_refresh` adopts the reply.
    fn request_group_refresh(&mut self, ctx: &egui::Context) {
        let probes = workspace_probes(&self.workspace);
        self.last_group_probe = ctx.input(|i| i.time);
        self.group_refresh
            .get_or_insert_with(|| GroupRefreshRunner::new(repainter(ctx)))
            .request(probes);
    }

    /// Adopts a completed off-thread branch/dirty refresh; called every frame.
    fn poll_group_refresh(&mut self) {
        let refreshed = self
            .group_refresh
            .as_mut()
            .and_then(GroupRefreshRunner::try_recv);
        if let Some(refreshed) = refreshed {
            self.apply_group_refresh(refreshed);
        }
    }

    /// Merges a refresh keyed by `RepoKey` (workspace order may have changed since the
    /// snapshot was taken): touches only still-present repos, leaving any added in the
    /// meantime to their own refresh. `None` clears the entry (clean / unversioned /
    /// bare), `Some` sets it; the active repo's live overlay re-applies next frame.
    fn apply_group_refresh(&mut self, refreshed: Vec<RepoRefresh>) {
        for refresh in refreshed {
            if !self.caches.keys.contains(&refresh.key) {
                continue;
            }
            match refresh.branch {
                Some(label) => {
                    self.caches.branch_labels.insert(refresh.key.clone(), label);
                }
                None => {
                    self.caches.branch_labels.remove(&refresh.key);
                }
            }
            match refresh.dirty {
                Some(stat) => {
                    self.caches.dirty.insert(refresh.key.clone(), stat);
                }
                None => {
                    self.caches.dirty.remove(&refresh.key);
                }
            }
        }
    }

    fn project_root_for_index(&self, index: usize) -> Option<PathBuf> {
        self.workspace
            .parent_root(index)
            .map(Path::to_path_buf)
            .or_else(|| self.workspace.repo(index).map(|repo| repo.path.clone()))
    }

    /// Distinct project roots across the workspace, in sidebar order — the choices
    /// of the Preferences "Project" picker. A group root and its worktrees collapse
    /// to the one shared root (`project_root_for_index`).
    fn workspace_project_roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        for index in 0..self.workspace.len() {
            if let Some(root) = self.project_root_for_index(index) {
                if !roots.contains(&root) {
                    roots.push(root);
                }
            }
        }
        roots
    }

    /// Toggles the Preferences page; entering it seeds the Project section's picker
    /// with the active project (preferences.md §5).
    fn toggle_preferences_page(&mut self) {
        self.page = self.page.toggled();
        if self.page == Page::Preferences {
            self.selected_project = self
                .workspace
                .active()
                .and_then(|index| self.project_root_for_index(index));
            self.bitbucket_token_input.clear();
        }
    }

    fn open_create_worktree_modal(&mut self, index: usize, ctx: &egui::Context) {
        let Some(root) = self.project_root_for_index(index) else {
            return;
        };
        let root_label = self
            .workspace
            .repo(index)
            .map(|repo| repo.name.clone())
            .unwrap_or_else(|| root.display().to_string());
        let base = self.project_worktree_base(&root);
        let request = crate::git::worktree::SourceRequest {
            root: root.clone(),
            base: base.clone(),
        };
        let requested = self.source_runner(ctx).request(request);
        self.modal = Some(Modal::CreateWorktree(PendingCreate {
            root,
            root_label,
            base,
            sources: None,
            taken: HashSet::new(),
            base_branch: String::new(),
            selected: None,
            error: (!requested).then(|| "Another branch list is already loading".to_owned()),
            view: Default::default(),
        }));
    }

    /// Configured worktree base of the project rooted at `root` (worktrees.md §6),
    /// or `None` for the default `<root>.worktrees`.
    fn project_worktree_base(&self, root: &Path) -> Option<PathBuf> {
        self.prefs
            .project_settings(root)
            .and_then(|s| s.worktree_base.clone())
    }

    /// Run command for the project rooted at `root` (git.md §3): the per-project
    /// override when set, else auto-detected from `workdir`'s manifest. Empty when
    /// neither yields one — the Run panel then prompts for an explicit command.
    /// Takes `prefs` rather than `&self` so the caller can compute it while other
    /// `self` fields stay mutably borrowed for the frame's render closures.
    fn resolved_run_command(prefs: &Prefs, root: &Path, workdir: &Path) -> String {
        prefs
            .project_settings(root)
            .map(|s| s.run_command.clone())
            .filter(|c| !c.trim().is_empty())
            .or_else(|| crate::run::detect_run_command(workdir))
            .unwrap_or_default()
    }

    /// `$PORT` value for this worktree (git.md §3), or `None` when `command` doesn't
    /// consume the placeholder. The manual per-worktree override wins; otherwise the
    /// group's base port (default 3000) plus the worktree's offset within the group.
    fn resolved_run_port(
        prefs: &Prefs,
        root: &Path,
        workdir: &Path,
        offset: usize,
        command: &str,
    ) -> Option<u16> {
        if !crate::run::uses_port(command) {
            return None;
        }
        let settings = prefs.project_settings(root);
        let base = settings
            .and_then(|s| s.base_port)
            .unwrap_or(crate::run::DEFAULT_BASE_PORT);
        let override_port = settings.and_then(|s| s.port_overrides.get(workdir).copied());
        Some(crate::run::resolved_port(base, offset, override_port))
    }

    /// Applies a Run strip intent (git.md §3). Run/Relaunch drop any live pane
    /// first so its process tree is killed (`Pty::drop`) before a fresh one spawns;
    /// Stop just drops it. Collapse and the inline command edit persist to prefs —
    /// the command is shared by the whole project group.
    fn apply_run_intent(&mut self, intent: RunIntent, ctx: &egui::Context) {
        let RunIntent {
            key,
            cwd,
            root,
            command,
            launch_command,
            port,
            action,
        } = intent;
        if action.run || action.relaunch {
            self.caches.run_panes.remove(&key);
            self.caches
                .run_panes
                .insert(key.clone(), open_run_terminal(ctx, &cwd, &launch_command));
            ctx.request_repaint();
        } else if action.stop {
            self.caches.run_panes.remove(&key);
        }
        if action.toggle_collapsed {
            let collapsed = !self.is_run_collapsed(&key);
            self.run_collapsed.insert(key, collapsed);
        }
        if action.begin_edit {
            self.run_port_edit = None;
            self.run_command_edit = Some(command);
        } else if action.commit_edit {
            if let Some(value) = self.run_command_edit.take() {
                let run_command = value.trim().to_owned();
                self.persist(move |mut prefs| {
                    let existing = prefs.project_settings(&root);
                    let worktree_base = existing.and_then(|s| s.worktree_base.clone());
                    let post_create = existing.map(|s| s.post_create.clone()).unwrap_or_default();
                    prefs.set_project_settings(root, worktree_base, post_create, run_command);
                    prefs
                });
            }
        } else if action.cancel_edit {
            self.run_command_edit = None;
        } else if action.begin_port_edit {
            self.run_command_edit = None;
            self.run_port_edit = Some(port.map(|p| p.to_string()).unwrap_or_default());
        } else if action.commit_port_edit {
            if let Some(value) = self.run_port_edit.take() {
                // An empty or unparsable field clears the override back to auto.
                let override_port = value.trim().parse::<u16>().ok();
                self.persist(move |mut prefs| {
                    prefs.set_worktree_port(&root, &cwd, override_port);
                    prefs
                });
            }
        } else if action.cancel_port_edit {
            self.run_port_edit = None;
        }
    }

    /// Every worktree's Run strip, resolved exactly as the render pass does
    /// (command, group offset, `$PORT`) — the control socket answers about
    /// worktrees that are not the active one (specs/cli.md §9).
    fn run_targets(&self) -> Vec<RunTarget> {
        (0..self.workspace.len())
            .filter_map(|index| self.run_target_at(index))
            .collect()
    }

    /// The one worktree a request names. Resolving it alone matters: the manifest
    /// sniffing behind `resolved_run_command` costs a stat (and a `package.json`
    /// read) per entry, and this runs on the UI thread.
    fn run_target_for(&self, key: &RepoKey) -> Option<RunTarget> {
        let index = self.caches.keys.iter().position(|k| k == key)?;
        self.run_target_at(index)
    }

    fn run_target_at(&self, index: usize) -> Option<RunTarget> {
        let repo = self.workspace.repo(index)?;
        let key = self.caches.keys.get(index)?.clone();
        // A bare root owns no working tree, an unversioned project no git sidebar to
        // hold the strip — a server started before its `.git` went away can be stopped.
        let has_strip = repo.versioned || self.caches.run_panes.contains_key(&key);
        if repo.bare || !has_strip {
            return None;
        }
        let root = self
            .workspace
            .parent_root(index)
            .map(Path::to_path_buf)
            .unwrap_or_else(|| repo.path.clone());
        let command = Self::resolved_run_command(&self.prefs, &root, &repo.path);
        let offset = self.workspace.group_offset(&root, &repo.path);
        let port = Self::resolved_run_port(&self.prefs, &root, &repo.path, offset, &command);
        let launch_command = match port {
            Some(port) => crate::run::apply_port(&command, port),
            None => command.clone(),
        };
        Some(RunTarget {
            key,
            project: self.workspace.project_name(index).unwrap_or_default(),
            path: repo.path.clone(),
            root,
            command,
            launch_command,
            port,
        })
    }

    /// `&mut` because reading the live status reaps an exited child (`exit_code`).
    fn run_entry_of(&mut self, target: &RunTarget) -> crate::ipc::RunEntry {
        use crate::ipc::RunState;
        let (state, error, exit_code) = match self.caches.run_panes.get_mut(&target.key) {
            None => (RunState::Stopped, None, None),
            Some(TerminalState::Live(pane)) => match pane.exit_code() {
                Some(code) => (RunState::Exited, None, Some(code)),
                None => (RunState::Running, None, None),
            },
            Some(TerminalState::Failed(err)) => (RunState::Failed, Some(err.clone()), None),
        };
        crate::ipc::RunEntry {
            worktree: target.path.clone(),
            project: target.project.clone(),
            branch: self.caches.branch_labels.get(&target.key).cloned(),
            state,
            port: target.port,
            command: target.command.clone(),
            launch_command: target.launch_command.clone(),
            error,
            exit_code,
        }
    }

    /// Answers one control-socket request (specs/cli.md §9). Mutating requests go
    /// through `apply_run_intent`, the very path the strip's buttons take.
    fn handle_ipc(
        &mut self,
        request: crate::ipc::Request,
        ctx: &egui::Context,
    ) -> crate::ipc::Response {
        use crate::ipc::{Request, Response};
        if let Request::Spawn(spawn) = request {
            return self.spawn_child_session(spawn, ctx);
        }
        if let Request::Send(send) = request {
            return self.send_to_child(send);
        }
        if let Request::List = request {
            let targets = self.run_targets();
            let entries = targets.iter().map(|t| self.run_entry_of(t)).collect();
            return Response::Runs { runs: entries };
        }
        let Some(path) = request.path().map(Path::to_path_buf) else {
            return Response::Error {
                message: "missing path".to_owned(),
            };
        };
        let key = RepoKey::of(&path);
        let target = self.run_target_for(&key).or_else(|| {
            // A worktree created outside helm only joins its group on the next
            // sync, and that tick is gated on the window being focused: an agent
            // would be refused for as long as helm sits in the background. Sync
            // once, on the miss alone, before saying no.
            self.run_group_sync(ctx);
            self.run_target_for(&key)
        });
        let Some(target) = target else {
            let path = path.display();
            let message = if self.caches.keys.contains(&key) {
                format!("“{path}” is not a git repository, so it has no Run strip — start its server in a terminal")
            } else {
                format!("“{path}” is not open in helm — `helm {path}` first")
            };
            return Response::Error { message };
        };
        if let Request::Logs { lines, .. } = request {
            let entry = self.run_entry_of(&target);
            // Only a live pane holds a grid: Stop drops it, and with it the buffer.
            let captured = match self.caches.run_panes.get(&target.key) {
                Some(TerminalState::Live(pane)) => {
                    crate::terminal::emu::tail_text(&pane.grid().lock(), lines)
                }
                _ => Vec::new(),
            };
            return Response::Logs {
                entry,
                lines: captured,
            };
        }
        let mut action = crate::ui::run_panel::RunPanelAction::default();
        match request {
            Request::Status { .. } => {}
            // Start is "make sure it is up": a live process is left alone, so an
            // agent cannot silently kill the server it is talking to. Relaunch is
            // the explicit restart.
            Request::Start { .. } => {
                action.run = !matches!(
                    run_status_of(self.caches.run_panes.get_mut(&target.key)),
                    crate::ui::run_panel::RunStatus::Running
                );
            }
            Request::Stop { .. } => action.stop = true,
            Request::Relaunch { .. } => action.relaunch = true,
            Request::List | Request::Logs { .. } => unreachable!("handled above"),
            Request::Hook { .. }
            | Request::Opencode(_)
            | Request::Wait(_)
            | Request::Hosted { .. } => unreachable!("routed off the UI thread"),
            Request::Spawn(_) | Request::Send(_) => unreachable!("handled above"),
        }
        if (action.run || action.relaunch) && target.launch_command.trim().is_empty() {
            return Response::Error {
                message: format!(
                    "no run command for “{}” — set one in the Run strip or in Preferences",
                    target.project
                ),
            };
        }
        if action.any() {
            self.apply_run_intent(target.intent(action), ctx);
        }
        Response::Runs {
            runs: vec![self.run_entry_of(&target)],
        }
    }

    /// `⌘⇧E` or the folder toggle, on the active worktree only (files.md §2).
    pub(super) fn toggle_files(&mut self) {
        let Some(worktree) = self.workspace.active_repo().map(|repo| repo.path.clone()) else {
            return;
        };
        self.persist(|mut prefs| {
            prefs.toggle_files(&worktree);
            prefs
        });
    }

    /// The active worktree's files sidebar while on screen: hidden with the git
    /// sidebar in the Agents and PR modes (files.md §2).
    fn shown_files_sidebar(&self) -> Option<FilesSidebar> {
        if matches!(
            self.central_mode,
            CentralMode::Agents | CentralMode::PullRequests
        ) {
            return None;
        }
        let repo = self.workspace.active_repo()?;
        let sidebar = self.prefs.files_sidebar(&repo.path);
        sidebar.shown.then_some(sidebar)
    }

    /// The files sidebar's tree (files.md §3, §6, §7): lists the folders on show,
    /// forgets the paths gone from disk, hands the rows to the sidebar.
    pub(super) fn sync_file_tree(&mut self, now: f64) {
        let (Some(sidebar), Some(git)) = (self.shown_files_sidebar(), self.git.as_mut()) else {
            self.file_tree.rows = None;
            return;
        };
        git.poll_folders(now, &sidebar.unfolded);
        // A listing on its way may hold what the current one misses: an entry just created.
        let pruned = if git.worker.has_pending(ResultKind::Folders) {
            sidebar.clone()
        } else {
            git.listings.prune(&sidebar)
        };
        self.file_tree.rows = git.listings.rows(&pruned, &git.tints);
        self.file_tree.selected = pruned.selected.clone();
        self.file_tree.hide_ignored = pruned.hide_ignored;
        if pruned != sidebar {
            self.edit_active_files_sidebar(|edited| *edited = pruned);
        }
    }

    /// The files sidebar's search (files.md §3.2): indexes the worktree while a query
    /// is typed, hands the ranked hits to the sidebar.
    /// The files sidebar's search (files.md §3.2): a query starts the worktree's
    /// read on its own thread, each new one is ranked there, a cleared one drops it.
    pub(super) fn sync_file_search(&mut self, ctx: &egui::Context) {
        let query = SearchQuery {
            text: self.file_tree.query.trim().to_owned(),
            hide_ignored: self.file_tree.hide_ignored,
        };
        let worktree = self
            .shown_files_sidebar()
            .and_then(|_| self.workspace.active_repo())
            .map(|repo| repo.path.clone());
        let (Some(git), Some(worktree)) = (self.git.as_mut(), worktree) else {
            self.file_tree.search = None;
            return;
        };
        if query.text.is_empty() {
            git.file_search = None;
            self.file_tree.search = None;
            return;
        }
        let search = git
            .file_search
            .get_or_insert_with(|| SearchRunner::spawn(&worktree, repainter(ctx)));
        search.send(&query);
        self.file_tree.search = Some(match search.latest() {
            None => SearchResults::Indexing,
            Some(ranked) => SearchResults::Ranked(ranked.clone()),
        });
    }

    /// The active worktree's tree edits; a revealed path is also scrolled to once listed.
    pub(super) fn apply_tree_edits(&mut self, edits: Vec<TreeEdit>) {
        for edit in &edits {
            if let TreeEdit::Reveal(path) = edit {
                self.file_tree.reveal = Some(path.clone());
            }
        }
        self.edit_active_files_sidebar(|sidebar| {
            edits.into_iter().for_each(|edit| sidebar.apply(edit))
        });
    }

    /// Sends a change of the tree's context menu (files.md §3.4) to the worker, the
    /// buffer open on the entry written first.
    pub(super) fn request_entry_change(&mut self, change: EntryChange) {
        let Some(git) = self.git.as_ref() else {
            return;
        };
        let changed_view = self.viewer.as_mut().filter(|viewer| {
            change
                .target()
                .is_some_and(|entry| is_within(&viewer.path, entry))
        });
        if let Some(viewer) = changed_view {
            if let Some(edit) = viewer.view.pending_write() {
                git.worker.send(GitCommand::EditFile(edit));
            }
            viewer.view.hand_off_editor();
        }
        git.worker.send(GitCommand::ChangeEntry(change));
    }

    /// The tree, the viewer and the notes follow a change once it is on disk
    /// (files.md §3.4); a failure toasts and leaves them alone.
    fn apply_entry_outcome(&mut self, outcome: EntryOutcome, now: f64) {
        let EntryOutcome { change, result } = outcome;
        let path = match result {
            Ok(path) => path,
            Err(reason) => {
                let action = entry_change_label(&change);
                self.toasts
                    .error(format!("{action} failed — {reason}"), now);
                return;
            }
        };
        match change {
            EntryChange::CreateFile(_) => {
                self.apply_tree_edits(vec![TreeEdit::Reveal(path.clone())]);
                self.open_in_viewer(path);
            }
            EntryChange::CreateFolder(_) | EntryChange::DuplicateFile(_) => {
                self.apply_tree_edits(vec![TreeEdit::Reveal(path)]);
            }
            EntryChange::Rename { from, to } => self.follow_rename(from, to),
            EntryChange::Trash(_) => {
                if self
                    .viewer
                    .as_ref()
                    .is_some_and(|viewer| is_within(&viewer.path, &path))
                {
                    self.viewer = None;
                }
                self.toasts
                    .success(format!("Moved “{}” to the Trash", name_of(&path)), now);
            }
        }
        let sidebar = self.shown_files_sidebar();
        if let Some(git) = self.git.as_mut() {
            // The search indexed the worktree before the change: a query still typed reads it again.
            git.file_search = None;
            if let Some(sidebar) = sidebar {
                git.relist_folders(&sidebar.unfolded);
            }
            git.request_status();
        }
    }

    fn follow_rename(&mut self, from: String, to: String) {
        let viewed = self
            .viewer
            .as_ref()
            .and_then(|viewer| renamed_path(&viewer.path, &from, &to));
        if let Some(path) = viewed {
            self.open_in_viewer(path);
        }
        if let Some(notes) = self
            .active_repo_key()
            .and_then(|key| self.review.get_mut(&key))
        {
            crate::review::rename_entry(notes, &from, &to);
        }
        self.apply_tree_edits(vec![
            TreeEdit::Rename {
                from,
                to: to.clone(),
            },
            TreeEdit::Reveal(to),
        ]);
    }

    fn open_in_viewer(&mut self, path: String) {
        if let Some(git) = self.git.as_ref() {
            git.open_in_viewer(&mut self.diff, &mut self.viewer, path);
        }
    }

    fn edit_active_files_sidebar(&mut self, edit: impl FnOnce(&mut FilesSidebar)) {
        let Some(worktree) = self.workspace.active_repo().map(|repo| repo.path.clone()) else {
            return;
        };
        self.persist(|mut prefs| {
            prefs.edit_files_sidebar(&worktree, edit);
            prefs
        });
    }

    /// A terminal Cmd+click (terminal.md §12): a URL opens in the browser of the
    /// pane's worktree — reached first from an agent card; a file or folder goes
    /// to the configured editor, a failure toasting the command.
    fn open_link(&mut self, link: LinkClick, ctx: &egui::Context) {
        if let LinkAction::Url(url) = &link.action {
            if let Some(agent) = link.agent {
                self.focus_agent(agent, ctx);
            }
            if self.open_in_browser(url.clone()) {
                return;
            }
        }
        if let Err(err) = crate::terminal::links::execute(&link.action, self.editor.template()) {
            let now = ctx.input(|i| i.time);
            self.toasts.error(err.message(), now);
        }
    }

    fn active_repo_key(&self) -> Option<RepoKey> {
        let index = self.workspace.active()?;
        self.caches.keys.get(index).cloned()
    }

    /// Whether this worktree's Run strip is folded (git.md §3): its own toggle if the
    /// user set one this session, else folded until something is launched.
    fn is_run_collapsed(&self, key: &RepoKey) -> bool {
        self.run_collapsed
            .get(key)
            .copied()
            .unwrap_or_else(|| Self::folds_run_by_default(&self.prefs, &self.caches.run_panes, key))
    }

    /// Before anything was launched, an open strip would only take the files' room.
    fn folds_run_by_default(
        prefs: &Prefs,
        run_panes: &HashMap<RepoKey, TerminalState>,
        key: &RepoKey,
    ) -> bool {
        prefs.run_panel_collapsed || !run_panes.contains_key(key)
    }

    /// Applies a review action raised by the diff view or the file viewer (M-RC): the editing
    /// intents mutate the active repo's in-memory comment store; `SendToAgent`
    /// spawns the agent tab.
    fn apply_review_intent(&mut self, intent: crate::review::ReviewIntent, ctx: &egui::Context) {
        use crate::review::ReviewIntent;
        // The working-tree / commit surfaces have only the agent pool, so `pool`
        // is always `Agent` here; the PR surface routes via `apply_pr_review_intents`.
        match intent {
            ReviewIntent::SaveComment { file, comment, .. } => {
                if let Some(key) = self.active_repo_key() {
                    crate::review::add_comment(self.review.entry(key).or_default(), &file, comment);
                }
            }
            ReviewIntent::DeleteComment { file, line, .. } => {
                if let Some(key) = self.active_repo_key() {
                    if let Some(store) = self.review.get_mut(&key) {
                        crate::review::delete_comment(store, &file, line);
                    }
                }
            }
            ReviewIntent::SendToAgent => self.send_review_to_agent(ctx),
            // Only raised on the PR surface (handled by `apply_pr_review_intents`):
            // there is no forge thread in the working-tree / commit review.
            ReviewIntent::AskAgentOnThread { .. }
            | ReviewIntent::ReplyToThread { .. }
            | ReviewIntent::PostConversationComment { .. }
            | ReviewIntent::ResolveThread { .. } => {}
        }
    }

    /// Opens the aggregated review of the active repo in a fresh terminal tab
    /// running the agent CLI (M-RC). The pane is pre-inserted under the new tab's
    /// key so the render loop adopts it instead of spawning a plain shell, then
    /// the central area switches to the terminal to surface it. The repo's
    /// comments are cleared once handed off — the new tab is the only signal.
    fn send_review_to_agent(&mut self, ctx: &egui::Context) {
        let Some(index) = self.workspace.active() else {
            return;
        };
        let Some(key) = self.caches.keys.get(index).cloned() else {
            return;
        };
        let Some(store) = self.review.get(&key) else {
            return;
        };
        if crate::review::count(store) == 0 {
            return;
        }
        let Some(command) = self.review_command(ctx.input(|i| i.time)) else {
            return;
        };
        let Some(store) = self.review.get(&key) else {
            return;
        };
        let prompt = self
            .review_agent
            .comments_prompt_for(&crate::review::render_comments(store));
        let Some(cwd) = self.workspace.repo(index).map(|r| r.path.clone()) else {
            return;
        };
        let Some(tab) = self.workspace.add_tab() else {
            return;
        };
        let (Some(tab_id), Some(pane_id)) = (
            self.workspace.tab_id(index, tab),
            self.workspace.active_layout().map(|l| l.focus()),
        ) else {
            return;
        };
        self.workspace.rename_tab(tab, self.review_agent.label());
        let pane = open_agent_terminal(ctx, &cwd, &command, &prompt);
        self.caches
            .panes
            .entry((key.clone(), tab_id))
            .or_default()
            .insert(pane_id, pane);
        self.review.remove(&key);
        self.central_mode = CentralMode::Terminal;
        if let Some(git) = self.git.as_ref() {
            git.flush_open_edit(&self.diff, &self.viewer);
        }
        self.diff = None;
        self.viewer = None;
    }

    /// `None` + an error toast when no agent of the table can take the review.
    fn review_command(&mut self, now: f64) -> Option<String> {
        let command = self
            .review_agent
            .command_in(&self.agents)
            .map(str::to_owned);
        if command.is_none() {
            self.toasts.error(
                "No agent for the review — pick one in Preferences › Agents",
                now,
            );
        }
        command
    }

    /// Arms the one-shot post-create injection (worktrees.md §6) when the project
    /// configured a non-empty script; the `HELM_*` env is exported on the new
    /// pane (set on spawn, not echoed). No-op for an empty script.
    fn arm_post_create(
        &mut self,
        request: &crate::git::worktree::CreateRequest,
        created: &crate::git::worktree::CreatedWorktree,
    ) {
        if let Some(post_create) = self.post_create_of(request, created) {
            self.pending_post_create = Some(post_create);
        }
    }

    /// The project's post-create script for a worktree just made, with its `HELM_*`
    /// env; `None` when the project configured none (worktrees.md §6).
    fn post_create_of(
        &self,
        request: &crate::git::worktree::CreateRequest,
        created: &crate::git::worktree::CreatedWorktree,
    ) -> Option<PendingPostCreate> {
        let script = self
            .prefs
            .project_settings(&request.root)
            .and_then(|settings| settings.post_create_script())?
            .to_owned();
        Some(PendingPostCreate {
            worktree_path: canonical_path(&created.path),
            script,
            env: vec![
                ("HELM_WORKTREE_PATH", created.path.display().to_string()),
                ("HELM_WORKTREE_BRANCH", created.source.local_branch.clone()),
                ("HELM_PROJECT_ROOT", request.root.display().to_string()),
                ("HELM_SOURCE_BRANCH", created.source.name.clone()),
            ],
        })
    }

    /// Runs a post-create script in the first pane of worktree `index` without
    /// bringing that worktree on screen (pull-requests.md §12).
    fn run_post_create_behind(
        &mut self,
        index: usize,
        post_create: &PendingPostCreate,
        ctx: &egui::Context,
    ) {
        let (Some((tab_id, pane_id)), Some(key), Some(cwd)) = (
            self.workspace.first_pane(index),
            self.caches.keys.get(index).cloned(),
            self.workspace.repo(index).map(|repo| repo.path.clone()),
        ) else {
            return;
        };
        let pane = open_terminal_with_env(ctx, &cwd, &post_create.env);
        if let TerminalState::Live(live) = &pane {
            let _ = live.feed(post_create_payload(&post_create.script).as_bytes());
        }
        self.caches
            .panes
            .entry((key, tab_id))
            .or_default()
            .insert(pane_id, pane);
    }

    /// Keeps the Project section's edit buffers in sync with the active project:
    /// rebuilt from prefs when the project changes (or cleared with no repo open),
    /// left untouched while the same project is being edited (worktrees.md §6).
    fn ensure_project_edit(&mut self, root: Option<&Path>) {
        let Some(root) = root else {
            self.project_settings_edit = None;
            return;
        };
        let stale = self
            .project_settings_edit
            .as_ref()
            .is_none_or(|e| e.root != root);
        if !stale {
            return;
        }
        let settings = self.prefs.project_settings(root);
        self.project_settings_edit = Some(ProjectSettingsEdit {
            root: root.to_path_buf(),
            worktree_base: settings
                .and_then(|s| s.worktree_base.as_ref())
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            post_create: settings.map(|s| s.post_create.clone()).unwrap_or_default(),
            run_command: settings.map(|s| s.run_command.clone()).unwrap_or_default(),
            base_port: settings
                .and_then(|s| s.base_port)
                .map(|p| p.to_string())
                .unwrap_or_default(),
            starts_on: settings.and_then(|s| s.starts_on.clone()),
        });
    }

    /// Native folder picker for the worktree base (worktrees.md §6), seeded at the
    /// current base (if absolute) or the project root; the choice updates the edit
    /// buffer and persists. Cancelling is a no-op.
    fn pick_worktree_base(&mut self) {
        let (root, post_create, run_command, start) = match self.project_settings_edit.as_ref() {
            Some(edit) => {
                let typed = edit.worktree_base.trim();
                let start = if !typed.is_empty() && Path::new(typed).is_absolute() {
                    PathBuf::from(typed)
                } else {
                    edit.root.clone()
                };
                (
                    edit.root.clone(),
                    edit.post_create.clone(),
                    edit.run_command.clone(),
                    start,
                )
            }
            None => return,
        };
        let Some(path) = rfd::FileDialog::new().set_directory(&start).pick_folder() else {
            return;
        };
        if let Some(edit) = self.project_settings_edit.as_mut() {
            edit.worktree_base = path.display().to_string();
        }
        self.persist(move |mut prefs| {
            prefs.set_project_settings(root, Some(path), post_create, run_command);
            prefs
        });
    }

    fn source_runner(&mut self, ctx: &egui::Context) -> &mut crate::git::worktree::SourceRunner {
        self.worktree_sources
            .get_or_insert_with(|| crate::git::worktree::SourceRunner::new(repainter(ctx)))
    }

    fn request_create_worktree(
        &mut self,
        root: PathBuf,
        source: crate::git::worktree::CreateSource,
        name: Option<String>,
        base: Option<PathBuf>,
        ctx: &egui::Context,
    ) {
        let request = crate::git::worktree::CreateRequest {
            root,
            source,
            name,
            base,
        };
        if !self.create_runner(ctx).request(request) {
            self.toasts.error(
                "Another worktree creation is already in progress",
                ctx.input(|i| i.time),
            );
        }
    }

    /// Banner Continue (conflicts.md §2): runs the op's `--continue` on the sync
    /// runner (one op at a time) and closes the editor. Unsaved editor work arms its
    /// discard confirmation and holds the run back; a refused request (runner busy)
    /// leaves the editor open — closing it would drop the composition for an op that
    /// never started.
    pub(crate) fn continue_op(&mut self, now: f64) {
        let held_back = self
            .conflict_editor
            .as_mut()
            .is_some_and(|editor| !editor.request_close());
        if held_back {
            return;
        }
        let accepted = self
            .git
            .as_mut()
            .is_some_and(|git| git.request_sync(SyncCommand::ContinueOp, &mut self.toasts, now));
        if accepted {
            self.conflict_editor = None;
        }
    }

    fn create_runner(&mut self, ctx: &egui::Context) -> &mut crate::git::worktree::CreateRunner {
        self.worktree_create
            .get_or_insert_with(|| crate::git::worktree::CreateRunner::new(repainter(ctx)))
    }

    fn checkout_runner(
        &mut self,
        ctx: &egui::Context,
    ) -> &mut crate::pull_requests::runner::CheckoutRunner {
        self.worktree_checkout.get_or_insert_with(|| {
            crate::pull_requests::runner::CheckoutRunner::new(repainter(ctx))
        })
    }

    /// Workspace repo whose `origin` matches the PR's forge/repo (the local clone
    /// its refs are fetched into), or `None` if none is open.
    fn pr_repo_root(&self, pr: &crate::pull_requests::model::PullRequest) -> Option<PathBuf> {
        use crate::pull_requests::runner::match_pr_root;
        match_pr_root(&self.forge_roots(), pr.forge_kind, &pr.repo_label)
    }

    fn forge_roots(&self) -> Vec<(PathBuf, crate::pull_requests::model::ForgeKind, String)> {
        use crate::pull_requests::runner::forge_kind_of_root;
        self.workspace_project_roots()
            .into_iter()
            .filter_map(|root| forge_kind_of_root(&root).map(|(kind, label)| (root, kind, label)))
            .collect()
    }

    /// What the workspace holds for each of `prs` (pull-requests.md §12), from memory.
    pub(super) fn pr_local_states(
        &self,
        prs: &[crate::pull_requests::model::PullRequest],
    ) -> Vec<crate::pull_requests::model::LocalState> {
        use crate::pull_requests::runner::{match_pr_root, matching_worktree};
        let rows = self.workspace_branch_rows();
        prs.iter()
            .map(|pr| {
                let index = match_pr_root(&self.pr_forge_roots, pr.forge_kind, &pr.repo_label)
                    .and_then(|root| matching_worktree(&rows, &root, &pr.source_branch));
                let agent = index
                    .and_then(|index| self.caches.keys.get(index))
                    .and_then(|key| self.caches.agent_badges.get(key))
                    .copied()
                    .unwrap_or_default();
                crate::pull_requests::model::LocalState {
                    checked_out: index.is_some(),
                    agent,
                }
            })
            .collect()
    }

    /// Agents a review can go to, the configured one first (pull-requests.md §12).
    pub(super) fn review_agent_names(&self) -> Vec<String> {
        let configured = self.review_agent.agent.as_str();
        let mut names: Vec<String> = self
            .agents
            .iter()
            .filter(|agent| agent.can_review())
            .map(|agent| agent.name.clone())
            .collect();
        names.sort_by_key(|name| name != configured);
        names
    }

    /// `(index, project_root, branch_label)` for every workspace repo — the input
    /// `matching_worktree` scans for a row already on a PR's source branch.
    fn workspace_branch_rows(&self) -> Vec<(usize, PathBuf, String)> {
        (0..self.workspace.len())
            .filter_map(|index| {
                let project = self.project_root_for_index(index)?;
                let key = RepoKey::of(&self.workspace.repo(index)?.path);
                let branch = self.caches.branch_labels.get(&key)?.clone();
                Some((index, project, branch))
            })
            .collect()
    }

    fn pr_review_runner(
        &mut self,
        ctx: &egui::Context,
    ) -> &mut crate::pull_requests::runner::PrReviewRunner {
        self.pr_review_runner.get_or_insert_with(|| {
            crate::pull_requests::runner::PrReviewRunner::new(repainter(ctx))
        })
    }

    fn pr_detail_runner(
        &mut self,
        ctx: &egui::Context,
    ) -> &mut crate::pull_requests::runner::PrDetailRunner {
        self.pr_detail_runner.get_or_insert_with(|| {
            crate::pull_requests::runner::PrDetailRunner::new(repainter(ctx))
        })
    }

    fn pr_post_runner(
        &mut self,
        ctx: &egui::Context,
    ) -> &mut crate::pull_requests::runner::PrPostRunner {
        self.pr_post_runner
            .get_or_insert_with(|| crate::pull_requests::runner::PrPostRunner::new(repainter(ctx)))
    }

    fn active_review(&self) -> Option<&PrReview> {
        self.pr_active
            .as_ref()
            .and_then(|key| self.pr_reviews.get(key))
    }

    fn active_review_mut(&mut self) -> Option<&mut PrReview> {
        let key = self.pr_active.clone()?;
        self.pr_reviews.get_mut(&key)
    }

    /// Open the review surface for the PR at `index` (pull-requests.md §11): adopt a
    /// cached surface instantly (drafts + loaded diff kept), re-fetching only when it
    /// is stale; otherwise build a fresh one and fetch its detail + changed files.
    /// No-op with a toast when no workspace repo matches the PR.
    fn open_pr_review(&mut self, index: usize, ctx: &egui::Context) {
        let Some(pr) = self.pr_cache.pull_requests.get(index).cloned() else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let Some(root) = self.pr_repo_root(&pr) else {
            self.toasts
                .error("No workspace repo matches this pull request", now);
            return;
        };
        let key = crate::pull_requests::runner::PrReviewKey::of(&pr);
        self.pr_selected = Some(index);
        self.pr_active = Some(key);
        self.cache_pr_review(&pr, &root, ctx);
    }

    /// Have `pr`'s review surface in the cache, fresh or being re-fetched.
    fn cache_pr_review(
        &mut self,
        pr: &crate::pull_requests::model::PullRequest,
        root: &Path,
        ctx: &egui::Context,
    ) {
        let now = ctx.input(|i| i.time);
        let key = crate::pull_requests::runner::PrReviewKey::of(pr);
        if let Some(evicted) = self.pr_review_lru.touch(key.clone()) {
            self.pr_reviews.remove(&evicted);
        }
        let age = self
            .pr_reviews
            .get(&key)
            .map(|review| now - review.fetched_at);
        match review_open(age.is_some(), age.unwrap_or(0.0), PR_REVIEW_REFRESH_SECS) {
            ReviewOpen::Adopt => {}
            ReviewOpen::AdoptAndRefetch => {
                if let Some(review) = self.pr_reviews.get_mut(&key) {
                    review.fetched_at = now;
                }
                self.request_pr_review_fetch(pr, root, &key, ctx);
            }
            ReviewOpen::Build => self.build_pr_review(pr, root, &key, ctx),
        }
    }

    /// Cache a fresh review surface for `key` and fetch its detail + changed files.
    fn build_pr_review(
        &mut self,
        pr: &crate::pull_requests::model::PullRequest,
        root: &Path,
        key: &crate::pull_requests::runner::PrReviewKey,
        ctx: &egui::Context,
    ) {
        self.pr_reviews.insert(
            key.clone(),
            PrReview {
                key: key.clone(),
                pr: pr.clone(),
                root: root.to_path_buf(),
                fetched_at: ctx.input(|i| i.time),
                detail: None,
                detail_error: None,
                comments_loading: true,
                files: Vec::new(),
                base: None,
                head: None,
                all_base: None,
                all_head: None,
                selected_commit: None,
                files_loading: true,
                files_error: None,
                selected_file: None,
                minor_changes: MinorChanges::default(),
                diffs: HashMap::new(),
                diff_requests: HashSet::new(),
                diff_errors: HashMap::new(),
                scroll_to_file: None,
                file_views: HashMap::new(),
                diff_view: crate::ui::diff_view::DiffViewState::default(),
                existing: crate::review::ForgeThreads::new(),
                draft: crate::review::FileComments::new(),
                agent_notes: crate::review::FileComments::new(),
                verdict: crate::pull_requests::model::ReviewVerdict::default(),
                summary: String::new(),
                posting: false,
                post_error: None,
            },
        );
        self.request_pr_review_fetch(pr, root, key, ctx);
    }

    /// Fire the off-thread detail (forge) + changed-files (git) fetches for `key`.
    /// Shared by a fresh open and a stale-cache re-fetch; the replies are adopted by
    /// `poll_pr_review` into whichever cached surface still carries `key`.
    fn request_pr_review_fetch(
        &mut self,
        pr: &crate::pull_requests::model::PullRequest,
        root: &Path,
        key: &crate::pull_requests::runner::PrReviewKey,
        ctx: &egui::Context,
    ) {
        self.request_pr_detail(key.clone(), pr, ctx);
        self.pr_review_runner(ctx)
            .request(crate::pull_requests::runner::PrReviewRequest::Files(
                crate::pull_requests::runner::PrFilesRequest {
                    key: key.clone(),
                    root: root.to_path_buf(),
                    forge_kind: pr.forge_kind,
                    number: pr.number,
                    source_branch: pr.source_branch.clone(),
                    dest_branch: pr.dest_branch.clone(),
                    source_commit: pr.source_commit.clone(),
                    dest_commit: pr.dest_commit.clone(),
                },
            ));
    }

    /// Select a changed file in the open review: the column scrolls to that file's
    /// band on the next frame (the diffs themselves are fetched for the whole range
    /// by `ensure_range_diffs`).
    fn select_pr_file(&mut self, idx: usize, ctx: &egui::Context) {
        if let Some(review) = self.active_review_mut() {
            review.selected_file = Some(idx);
            review.scroll_to_file = Some(idx);
        }
        self.ensure_range_diffs(ctx);
    }

    /// Open the file an inline comment was left on (from the center's inline-comments
    /// section) and queue a one-shot scroll to its new-side line; the diff reveals it
    /// once it has loaded (pull-requests.md §5).
    fn open_pr_inline_comment(&mut self, idx: usize, line: Option<u32>, ctx: &egui::Context) {
        self.select_pr_file(idx, ctx);
        if let (Some(review), Some(line)) = (self.active_review_mut(), line) {
            let Some(path) = review.files.get(idx).map(|f| f.path.clone()) else {
                return;
            };
            review.file_views.entry(path).or_default().reveal_line(line);
        }
    }

    /// Switch the review's diff range to a single commit (`commit^..commit`) or back to
    /// "All commits" (the three-dot anchors), recomputing the changed files off-thread
    /// (local, no network — the commits are already fetched). Selecting the current
    /// range is a no-op; the file selection resets since the list changes (T5).
    fn select_pr_commit(
        &mut self,
        selection: crate::ui::pull_requests_view::CommitSelection,
        ctx: &egui::Context,
    ) {
        use crate::pull_requests::runner::CommitRange;
        use crate::ui::pull_requests_view::CommitSelection;

        let Some(review) = self.active_review() else {
            return;
        };
        let (new_selected, range) = match selection {
            CommitSelection::All => match (review.all_base, review.all_head) {
                (Some(base), Some(head)) => (None, CommitRange::Range { base, head }),
                // Anchors not loaded yet — the network files load will land on All commits.
                _ => return,
            },
            CommitSelection::Commit(sha) => match git2::Oid::from_str(&sha) {
                Ok(oid) => (Some(sha), CommitRange::Commit(oid)),
                Err(_) => return,
            },
        };
        if review.selected_commit == new_selected {
            return;
        }
        let (key, root) = (review.key.clone(), review.root.clone());
        if let Some(review) = self.active_review_mut() {
            review.selected_commit = new_selected.clone();
            review.selected_file = None;
            review.files_loading = true;
            review.files_error = None;
        }
        self.pr_review_runner(ctx).request(
            crate::pull_requests::runner::PrReviewRequest::CommitFiles {
                key,
                root,
                selection: new_selected,
                range,
            },
        );
    }

    /// **Hide minor changes**: the first click has the agent judge the pull request, the
    /// next ones show and hide what it found (pull-requests.md §11).
    fn toggle_minor_changes(&mut self, ctx: &egui::Context) {
        let request = self.minor_changes.request_in(&self.agents);
        let Some(review) = self.active_review_mut() else {
            return;
        };
        match &mut review.minor_changes {
            MinorChanges::Sorting => return,
            MinorChanges::Sorted { hidden, .. } => {
                *hidden = !*hidden;
                return;
            }
            MinorChanges::Unsorted => {}
        }
        let (Some(base), Some(head)) = (review.all_base, review.all_head) else {
            return;
        };
        let Some(request) = request else {
            self.toasts.error(
                "No agent for the minor changes — pick one in Preferences › Agents",
                ctx.input(|i| i.time),
            );
            return;
        };
        review.minor_changes = MinorChanges::Sorting;
        let key = review.key.clone();
        let job = MinorChangesJob {
            root: review.root.clone(),
            base,
            head,
            request,
        };
        self.pr_review_runner(ctx)
            .request(crate::pull_requests::runner::PrReviewRequest::MinorChanges { key, job });
    }

    fn adopt_minor_changes(
        &mut self,
        key: &crate::pull_requests::runner::PrReviewKey,
        range: (git2::Oid, git2::Oid),
        result: Result<JudgedMinor, String>,
        now: f64,
    ) {
        let Some(review) = self
            .pr_reviews
            .get_mut(key)
            .filter(|review| review.awaits_minor_changes_of(range))
        else {
            return;
        };
        match result {
            Ok(judged) => {
                if let Some(shortfall) = &judged.shortfall {
                    self.toasts
                        .error(format!("Minor changes: {shortfall}"), now);
                }
                review.minor_changes = MinorChanges::Sorted {
                    hidden: !judged.is_empty(),
                    judged,
                };
            }
            Err(message) => {
                review.minor_changes = MinorChanges::Unsorted;
                self.toasts
                    .error(format!("Finding the minor changes failed — {message}"), now);
            }
        }
    }

    /// Drop the file selection: the column stays on screen (it diffs every file), so
    /// this only clears which row the rail highlights. The cached diffs and the draft
    /// review pools are left untouched — closing never discards notes.
    fn close_pr_file(&mut self) {
        if let Some(review) = self.active_review_mut() {
            review.selected_file = None;
            review.scroll_to_file = None;
        }
    }

    /// Request the diff of **every** file of the current range that isn't loaded or in
    /// flight: the Files tab stacks them all in one column (pull-requests.md §11).
    /// Idempotent per frame — `diff_requests` remembers what has been asked for.
    fn ensure_range_diffs(&mut self, ctx: &egui::Context) {
        let Some(review) = self.active_review() else {
            return;
        };
        let (Some(base), Some(head)) = (review.base, review.head) else {
            return;
        };
        let mut wanted: Vec<String> = review
            .files
            .iter()
            .map(|f| f.path.clone())
            .filter(|path| {
                let key = (base, head, path.clone());
                !review.diffs.contains_key(&key) && !review.diff_requests.contains(&key)
            })
            .collect();
        if wanted.is_empty() {
            return;
        }
        // The file the user is on (a rail click, an opened inline comment) leads;
        // the pool serves the batch in order, so its band fills first.
        if let Some(selected) = review.selected_file.and_then(|i| review.files.get(i)) {
            if let Some(at) = wanted.iter().position(|p| *p == selected.path) {
                wanted.rotate_left(at);
            }
        }
        self.request_file_diffs(base, head, wanted, ctx);
    }

    /// Marks `paths` as requested on the active review and hands them to the review
    /// runner's diff pool as one batch, ahead of anything still queued.
    fn request_file_diffs(
        &mut self,
        base: git2::Oid,
        head: git2::Oid,
        paths: Vec<String>,
        ctx: &egui::Context,
    ) {
        let Some(review) = self.active_review_mut() else {
            return;
        };
        let key = review.key.clone();
        let root = review.root.clone();
        let batch = paths
            .into_iter()
            .map(|path| {
                review.diff_requests.insert((base, head, path.clone()));
                crate::pull_requests::runner::PrFileDiffRequest {
                    key: key.clone(),
                    root: root.clone(),
                    base,
                    head,
                    path,
                }
            })
            .collect();
        self.pr_review_runner(ctx).request_file_diffs(batch);
    }

    /// Prefetch the local diff of every file in the current range that carries an
    /// inline comment without a forge hunk (Bitbucket), so the center inline cards can
    /// window a code preview even when that file isn't the open one (pull-requests.md
    /// §5). GitHub comments carry their own `diff_hunk`, so they are skipped.
    fn ensure_comment_diffs(&mut self, ctx: &egui::Context) {
        let Some(review) = self.active_review() else {
            return;
        };
        let (Some(base), Some(head)) = (review.base, review.head) else {
            return;
        };
        let Some(detail) = review.detail.as_ref() else {
            return;
        };
        let mut wanted: Vec<String> = Vec::new();
        for c in &detail.comments {
            let Some(path) = c.path.as_deref() else {
                continue;
            };
            if c.context.is_some() || c.new_lineno.is_none() {
                continue;
            }
            let cache_key = (base, head, path.to_owned());
            if review.diffs.contains_key(&cache_key)
                || review.diff_requests.contains(&cache_key)
                || wanted.iter().any(|p| p == path)
            {
                continue;
            }
            wanted.push(path.to_owned());
        }
        if wanted.is_empty() {
            return;
        }
        self.request_file_diffs(base, head, wanted, ctx);
    }

    /// Drain the detail and review runners into the cached surface their `key` (and,
    /// for a diff, path) names — so a re-fetch lands even when the user has navigated
    /// to another PR in the meantime, keeping every cached surface warm.
    fn poll_pr_review(&mut self, ctx: &egui::Context) {
        use crate::pull_requests::runner::{PrDetailReply, PrReviewReply};
        let mut details = Vec::new();
        if let Some(runner) = self.pr_detail_runner.as_ref() {
            while let Some(reply) = runner.try_recv() {
                details.push(reply);
            }
        }
        for reply in details {
            match reply {
                // A partial only fills an empty surface: a refetch keeps the full
                // detail on screen until its complete reply.
                PrDetailReply::Partial { key, detail } => {
                    if let Some(review) = self.pr_reviews.get_mut(&key) {
                        if review.detail.is_none() {
                            review.adopt_detail(detail);
                        }
                    }
                }
                PrDetailReply::Complete { key, result } => {
                    if let Some(review) = self.pr_reviews.get_mut(&key) {
                        review.comments_loading = false;
                        match result {
                            Ok(detail) => review.adopt_detail(detail),
                            Err(message) => review.detail_error = Some(message),
                        }
                    }
                }
            }
        }

        let mut replies = Vec::new();
        if let Some(runner) = self.pr_review_runner.as_ref() {
            while let Some(reply) = runner.try_recv() {
                replies.push(reply);
            }
        }
        for reply in replies {
            match reply {
                PrReviewReply::Files { key, result } => {
                    if let Some(review) = self.pr_reviews.get_mut(&key) {
                        match result {
                            Ok(loaded) => {
                                // The three-dot anchors are recorded even if a commit
                                // selection raced ahead; the visible range is only
                                // adopted while still on "All commits".
                                review.adopt_anchors(loaded.base, loaded.head);
                                if review.selected_commit.is_none() {
                                    review.base = Some(loaded.base);
                                    review.head = Some(loaded.head);
                                    review.files = loaded.files;
                                    review.files_error = None;
                                    review.files_loading = false;
                                }
                            }
                            Err(message) => {
                                if review.selected_commit.is_none() {
                                    review.files_error = Some(message);
                                    review.files_loading = false;
                                }
                            }
                        }
                    }
                }
                PrReviewReply::CommitFiles {
                    key,
                    selection,
                    result,
                } => {
                    if let Some(review) = self.pr_reviews.get_mut(&key) {
                        // Adopt only if this reply is for the still-selected commit; a
                        // stale recompute from a since-changed selection is dropped.
                        if review.selected_commit == selection {
                            review.files_loading = false;
                            match result {
                                Ok(loaded) => {
                                    review.base = Some(loaded.base);
                                    review.head = Some(loaded.head);
                                    review.files = loaded.files;
                                    review.files_error = None;
                                }
                                Err(message) => review.files_error = Some(message),
                            }
                        }
                    }
                }
                PrReviewReply::FileDiff { key, path, result } => {
                    if let Some(review) = self.pr_reviews.get_mut(&key) {
                        // Adopt into the cache even if the user has switched away, so
                        // returning to this PR is instant. base/head are the review's
                        // current refs (commit switching is T5).
                        let (Some(base), Some(head)) = (review.base, review.head) else {
                            continue;
                        };
                        match result {
                            Ok(diff) => {
                                review.diff_errors.remove(&(base, head, path.clone()));
                                review.diffs.insert((base, head, path), diff);
                            }
                            // Per file: one failed fetch leaves the rest of the column
                            // rendering, and its own band reports the reason.
                            Err(message) => {
                                review.diff_errors.insert((base, head, path), message);
                            }
                        }
                    }
                }
                PrReviewReply::MinorChanges { key, range, result } => {
                    self.adopt_minor_changes(&key, range, result, ctx.input(|i| i.time));
                }
                PrReviewReply::Image { url, result } => self.adopt_pr_image(ctx, url, result),
            }
        }
        self.ensure_range_diffs(ctx);
        self.ensure_comment_diffs(ctx);
        self.ensure_markdown_images(ctx);
        self.open_markdown_links(ctx);
    }

    /// Open the links clicked in a PR body / comment on the last frame: the renderer
    /// names the URL, the app is what reaches outside (pull-requests.md §11).
    fn open_markdown_links(&mut self, ctx: &egui::Context) {
        let clicked: Vec<String> = ctx.data_mut(|d| {
            std::mem::take(
                d.get_temp_mut_or_default::<Vec<String>>(crate::ui::markdown::md_link_clicked_id()),
            )
        });
        let now = ctx.input(|i| i.time);
        for url in clicked {
            match crate::terminal::links::open_url(&url) {
                Ok(()) => self.toasts.success("Opening link…", now),
                Err(err) => self
                    .toasts
                    .error(format!("Couldn't open the link — {}", err.message()), now),
            }
        }
    }

    /// Fire the reads the markdown renderer asked for on the last frame: an embedded
    /// image is requested once per URL, whichever body, comment or worktree file
    /// referenced it, and again once let go (pull-requests.md §11, files.md §4.3).
    fn ensure_markdown_images(&mut self, ctx: &egui::Context) {
        use crate::pull_requests::runner::PrReviewRequest;
        use crate::ui::embedded_images::{adopt, take_wanted, MdImage};
        use crate::ui::markdown::{CHAT_FILE_SCHEME, LOCAL_SCHEME};
        let wanted = take_wanted(ctx);
        if wanted.is_empty() {
            return;
        }
        // The forge decides which credentials a fetch may carry: only a review's
        // bodies are its own; a worktree file's preview fetches with none.
        let forge_kind = self
            .active_review()
            .filter(|_| self.central_mode == CentralMode::PullRequests)
            .map(|review| review.pr.forge_kind);
        let root = self.git.as_ref().map(|git| git.key.path().to_owned());
        let bitbucket_email = self.prefs.bitbucket_email.clone();
        for url in wanted {
            if let Some(request) = chat_image_request(&url, CHAT_FILE_SCHEME) {
                self.pr_review_runner(ctx).request(request);
                continue;
            }
            let request = match url.strip_prefix(LOCAL_SCHEME) {
                Some(path) => {
                    let relative = root.as_deref().and_then(|root| {
                        let relative = Path::new(path).strip_prefix(root).ok()?;
                        Some((root.to_owned(), relative.to_str()?.to_owned()))
                    });
                    let Some((root, relative)) = relative else {
                        adopt(
                            ctx,
                            &url,
                            MdImage::Failed("outside the worktree".to_owned()),
                        );
                        continue;
                    };
                    PrReviewRequest::LocalImage {
                        url: url.clone(),
                        root,
                        relative,
                    }
                }
                None => PrReviewRequest::Image {
                    url: url.clone(),
                    forge_kind,
                    bitbucket_email: bitbucket_email.clone(),
                },
            };
            self.pr_review_runner(ctx).request(request);
        }
    }

    /// Decode a fetched image into a texture the renderer can draw. Decoding is the
    /// app's job, not the worker's: a `TextureHandle` needs the egui context.
    fn adopt_pr_image(
        &mut self,
        ctx: &egui::Context,
        url: String,
        result: Result<Vec<u8>, String>,
    ) {
        use crate::ui::embedded_images::{adopt, MdImage};
        let max_side = ctx.input(|input| input.max_texture_side);
        let decoded = result.and_then(|bytes| {
            crate::ui::picture::decode_fitted(&bytes, max_side)
                .ok_or_else(|| "unsupported format".to_owned())
        });
        let slot = match decoded {
            Ok(image) => MdImage::Ready(ctx.load_texture(
                format!("md-image:{url}"),
                image,
                // A screenshot drawn as a thumbnail shimmers without its smaller levels.
                egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
            )),
            Err(message) => MdImage::Failed(message),
        };
        adopt(ctx, &url, slot);
        ctx.request_repaint();
    }

    /// Submit the open PR's review (pull-requests.md §11): flatten the draft line
    /// comments and fire the off-thread post with the verdict + summary. A wholly
    /// empty review (no comments, no summary, plain Comment verdict) is a no-op.
    fn submit_pr_review(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let Some(review) = self.active_review() else {
            return;
        };
        if review.posting {
            return;
        }
        let comments = crate::pull_requests::model::draft_comments(&review.draft);
        let summary = review.summary.trim().to_owned();
        let verdict = review.verdict;
        if comments.is_empty()
            && summary.is_empty()
            && verdict == crate::pull_requests::model::ReviewVerdict::Comment
        {
            self.toasts
                .error("Add a comment or pick a verdict before submitting", now);
            return;
        }
        let request = crate::pull_requests::runner::PrPostRequest {
            key: review.key.clone(),
            forge_kind: review.pr.forge_kind,
            repo_label: review.pr.repo_label.clone(),
            number: review.pr.number,
            bitbucket_email: self.prefs.bitbucket_email.clone(),
            verdict,
            summary,
            comments,
        };
        if let Some(review) = self.active_review_mut() {
            review.posting = true;
            review.post_error = None;
        }
        self.pr_post_runner(ctx).request(request);
    }

    /// Drain the post runner: on success clear the draft + composer and re-fetch the
    /// detail so the new comments appear inline; on failure surface the error.
    fn poll_pr_post(&mut self, ctx: &egui::Context) {
        let mut replies = Vec::new();
        if let Some(runner) = self.pr_post_runner.as_ref() {
            while let Some(reply) = runner.try_recv() {
                replies.push(reply);
            }
        }
        let now = ctx.input(|i| i.time);
        use crate::pull_requests::runner::PrPostKind;
        for reply in replies {
            // A merge can be raised from a *list* row, where no review is open — so it
            // is settled before the active-review guard below (pull-requests.md §5).
            if reply.kind == PrPostKind::Merge {
                match reply.result {
                    Ok(()) => {
                        // The PR has left the open set: drop its cached review and
                        // leave the surface if it was the one on screen.
                        self.pr_reviews.remove(&reply.key);
                        if self.pr_active.as_ref() == Some(&reply.key) {
                            self.pr_active = None;
                        }
                        self.toasts.success("Pull request merged", now);
                        self.refresh_pull_requests(ctx);
                    }
                    Err(message) => {
                        if let Some(review) = self.pr_reviews.get_mut(&reply.key) {
                            review.posting = false;
                            review.post_error = Some(message.clone());
                        }
                        self.toasts.error(message, now);
                    }
                }
                continue;
            }
            if self.active_review().map(|r| &r.key) != Some(&reply.key) {
                continue;
            }
            match reply.result {
                Ok(()) => {
                    if let Some(review) = self.active_review_mut() {
                        review.posting = false;
                        review.post_error = None;
                        // A submitted review consumes the draft; a posted reply leaves
                        // it untouched (the user may still be drafting line notes).
                        if reply.kind == PrPostKind::Review {
                            review.draft.clear();
                            review.summary.clear();
                            review.verdict = crate::pull_requests::model::ReviewVerdict::default();
                        }
                    }
                    let message = match reply.kind {
                        PrPostKind::Review => "Review submitted",
                        PrPostKind::Reply => "Reply posted",
                        PrPostKind::Conversation => "Comment posted",
                        PrPostKind::Resolve => "Thread updated",
                        // Settled above, before the active-review guard.
                        PrPostKind::Merge => "Pull request merged",
                    };
                    self.toasts.success(message, now);
                    self.refresh_pr_detail(ctx);
                }
                Err(message) => {
                    if let Some(review) = self.active_review_mut() {
                        review.posting = false;
                        review.post_error = Some(message.clone());
                    }
                    self.toasts.error(message, now);
                }
            }
        }
    }

    /// Merge `pr` on its forge (pull-requests.md §5), off-thread on the gated post
    /// runner. Confirmed by `Modal::MergePr` before it gets here; the outcome toast
    /// and the list refresh land in `poll_pr_post`.
    fn request_pr_merge(
        &mut self,
        ctx: &egui::Context,
        pr: crate::pull_requests::model::PullRequest,
    ) {
        let key = crate::pull_requests::runner::PrReviewKey::of(&pr);
        if let Some(review) = self.pr_reviews.get_mut(&key) {
            review.posting = true;
            review.post_error = None;
        }
        let bitbucket_email = self.prefs.bitbucket_email.clone();
        self.pr_post_runner(ctx)
            .request_merge(crate::pull_requests::runner::PrMergeRequest {
                key,
                forge_kind: pr.forge_kind,
                repo_label: pr.repo_label,
                number: pr.number,
                bitbucket_email,
            });
    }

    /// Re-fetch the open PR's detail (after a successful submit) so freshly-posted
    /// comments reappear inline once the forge serves them.
    fn refresh_pr_detail(&mut self, ctx: &egui::Context) {
        let Some((key, pr)) = self.active_review().map(|r| (r.key.clone(), r.pr.clone())) else {
            return;
        };
        self.request_pr_detail(key, &pr, ctx);
    }

    /// Fire the forge detail fetch for `key`, flagging its surface as awaiting the
    /// comments so the conversation shows a loader under what it already has.
    fn request_pr_detail(
        &mut self,
        key: crate::pull_requests::runner::PrReviewKey,
        pr: &crate::pull_requests::model::PullRequest,
        ctx: &egui::Context,
    ) {
        if let Some(review) = self.pr_reviews.get_mut(&key) {
            review.comments_loading = true;
        }
        let bitbucket_email = self.prefs.bitbucket_email.clone();
        self.pr_detail_runner(ctx)
            .request(crate::pull_requests::runner::PrDetailRequest {
                key,
                forge_kind: pr.forge_kind,
                repo_label: pr.repo_label.clone(),
                number: pr.number,
                bitbucket_email,
            });
    }

    /// Apply the draft-review actions the embedded diff raised: save / delete a
    /// line note in the PR's forge or agent pool (by `pool`), or send the agent
    /// pool to the agent (§11).
    fn apply_pr_review_intents(
        &mut self,
        intents: Vec<crate::review::ReviewIntent>,
        ctx: &egui::Context,
    ) {
        use crate::review::{ReviewIntent, ReviewPool};
        let mut send_to_agent = false;
        let mut ask_thread: Option<(String, Option<u32>, Option<u32>)> = None;
        let mut replies: Vec<(u64, String)> = Vec::new();
        let mut conversation: Vec<(Option<u64>, String)> = Vec::new();
        let mut resolves: Vec<(Option<String>, u64, bool)> = Vec::new();
        for intent in intents {
            match intent {
                ReviewIntent::SaveComment {
                    pool,
                    file,
                    comment,
                } => {
                    if let Some(review) = self.active_review_mut() {
                        let store = match pool {
                            ReviewPool::Forge => &mut review.draft,
                            ReviewPool::Agent => &mut review.agent_notes,
                        };
                        crate::review::add_comment(store, &file, comment);
                    }
                }
                ReviewIntent::DeleteComment { pool, file, line } => {
                    if let Some(review) = self.active_review_mut() {
                        let store = match pool {
                            ReviewPool::Forge => &mut review.draft,
                            ReviewPool::Agent => &mut review.agent_notes,
                        };
                        crate::review::delete_comment(store, &file, line);
                    }
                }
                ReviewIntent::SendToAgent => send_to_agent = true,
                ReviewIntent::AskAgentOnThread { file, old, new } => {
                    ask_thread = Some((file, old, new))
                }
                ReviewIntent::ReplyToThread { comment_id, body } => {
                    replies.push((comment_id, body))
                }
                ReviewIntent::PostConversationComment { parent, body } => {
                    conversation.push((parent, body))
                }
                ReviewIntent::ResolveThread {
                    thread_id,
                    comment_id,
                    resolved,
                } => resolves.push((thread_id, comment_id, resolved)),
            }
        }
        for (comment_id, body) in replies {
            self.post_pr_reply(comment_id, body, ctx);
        }
        for (parent, body) in conversation {
            self.post_pr_conversation(parent, body, ctx);
        }
        for (thread_id, comment_id, resolved) in resolves {
            self.post_pr_resolve(thread_id, comment_id, resolved, ctx);
        }
        if let Some((file, old, new)) = ask_thread {
            self.ask_review_agent_on_thread(&file, old, new, ctx);
        } else if send_to_agent {
            self.ask_review_agent_on_pr(ctx);
        }
    }

    /// Post a reply to an existing PR comment thread (pull-requests.md §11): fire the
    /// off-thread write with the thread root id + body, then let `poll_pr_post`
    /// re-fetch the detail so the reply lands inline. A blank body is a no-op.
    fn post_pr_reply(&mut self, comment_id: u64, body: String, ctx: &egui::Context) {
        let body = body.trim().to_owned();
        if body.is_empty() {
            return;
        }
        let Some(review) = self.active_review() else {
            return;
        };
        if review.posting {
            return;
        }
        let request = crate::pull_requests::runner::PrReplyRequest {
            key: review.key.clone(),
            forge_kind: review.pr.forge_kind,
            repo_label: review.pr.repo_label.clone(),
            number: review.pr.number,
            bitbucket_email: self.prefs.bitbucket_email.clone(),
            comment_id,
            body,
        };
        if let Some(review) = self.active_review_mut() {
            review.posting = true;
            review.post_error = None;
        }
        self.pr_post_runner(ctx).request_reply(request);
    }

    /// Post a conversation-level comment (pull-requests.md §11): `parent` is `None`
    /// for the standalone composer, `Some(id)` to nest under a top-level card. Fires
    /// the off-thread write, then `poll_pr_post` re-fetches the detail. Blank is a
    /// no-op.
    fn post_pr_conversation(&mut self, parent: Option<u64>, body: String, ctx: &egui::Context) {
        let body = body.trim().to_owned();
        if body.is_empty() {
            return;
        }
        let Some(review) = self.active_review() else {
            return;
        };
        if review.posting {
            return;
        }
        let request = crate::pull_requests::runner::PrConversationRequest {
            key: review.key.clone(),
            forge_kind: review.pr.forge_kind,
            repo_label: review.pr.repo_label.clone(),
            number: review.pr.number,
            bitbucket_email: self.prefs.bitbucket_email.clone(),
            parent,
            body,
        };
        if let Some(review) = self.active_review_mut() {
            review.posting = true;
            review.post_error = None;
        }
        self.pr_post_runner(ctx).request_conversation(request);
    }

    /// Resolve or reopen a review thread (pull-requests.md §11): fire the off-thread
    /// toggle, then `poll_pr_post` re-fetches the detail so the badge reflects the new
    /// state. `thread_id` is the GitHub node id (`None` on Bitbucket, which resolves by
    /// `comment_id`).
    fn post_pr_resolve(
        &mut self,
        thread_id: Option<String>,
        comment_id: u64,
        resolved: bool,
        ctx: &egui::Context,
    ) {
        let Some(review) = self.active_review() else {
            return;
        };
        if review.posting {
            return;
        }
        let request = crate::pull_requests::runner::PrResolveRequest {
            key: review.key.clone(),
            forge_kind: review.pr.forge_kind,
            repo_label: review.pr.repo_label.clone(),
            number: review.pr.number,
            bitbucket_email: self.prefs.bitbucket_email.clone(),
            thread_id,
            comment_id,
            resolved,
        };
        if let Some(review) = self.active_review_mut() {
            review.posting = true;
            review.post_error = None;
        }
        self.pr_post_runner(ctx).request_resolve(request);
    }

    /// Launch the review agent on the whole PR (pull-requests.md §11), in the
    /// foreground: the surface's **Send to {agent}** pill.
    fn ask_review_agent_on_pr(&mut self, ctx: &egui::Context) {
        let Some(pr) = self.active_review().map(|r| r.pr.clone()) else {
            return;
        };
        let prompt = self.pr_review_prompt(&pr);
        self.ask_configured_agent(&pr, prompt, ctx);
    }

    /// The "review this branch" prompt, plus the user's agent-pool notes when the PR's
    /// surface holds some (never the forge draft, destined for GitHub / Bitbucket).
    fn pr_review_prompt(&self, pr: &crate::pull_requests::model::PullRequest) -> String {
        let pr_prompt = self.review_agent.pr_prompt_for(&PullRequestRef {
            source: &pr.source_branch,
            dest: &pr.dest_branch,
            title: &pr.title,
            number: pr.number,
        });
        let notes = self
            .pr_reviews
            .get(&crate::pull_requests::runner::PrReviewKey::of(pr))
            .filter(|review| crate::review::count(&review.agent_notes) > 0)
            .map(|review| crate::review::render_comments(&review.agent_notes));
        match notes {
            Some(notes) => format!(
                "{pr_prompt}\n\n{}",
                self.review_agent.comments_prompt_for(&notes)
            ),
            None => pr_prompt,
        }
    }

    /// Launch the review agent on one existing PR comment thread (pull-requests.md
    /// §11): the prompt carries the anchor and the posted comments so the agent can
    /// address the reviewer's feedback directly.
    fn ask_review_agent_on_thread(
        &mut self,
        file: &str,
        old: Option<u32>,
        new: Option<u32>,
        ctx: &egui::Context,
    ) {
        let Some((pr, comments)) = self.active_review().and_then(|r| {
            let thread = r.existing.get(file)?.get(&(old, new))?;
            let comments = crate::review::render_thread(file, new.or(old), thread);
            Some((r.pr.clone(), comments))
        }) else {
            return;
        };
        let prompt = self.review_agent.comments_prompt_for(&comments);
        self.ask_configured_agent(&pr, prompt, ctx);
    }

    fn ask_configured_agent(
        &mut self,
        pr: &crate::pull_requests::model::PullRequest,
        prompt: String,
        ctx: &egui::Context,
    ) {
        let Some(command) = self.review_command(ctx.input(|i| i.time)) else {
            return;
        };
        let ask = PrAsk {
            prompt: AskPrompt::Ready(prompt),
            command,
            agent: self.review_agent.label().to_owned(),
            foreground: true,
        };
        self.launch_pr_agent(pr, ask, ctx);
    }

    pub(super) fn apply_pr_agent_action(
        &mut self,
        action: crate::ui::pull_requests_view::AgentAction,
        ctx: &egui::Context,
    ) {
        use crate::ui::pull_requests_view::AgentAction;
        match action {
            AgentAction::Launch(launch) => self.launch_agent_on_pr(launch, ctx),
            AgentAction::Open(target) => self.open_pr_agent(target, ctx),
            AgentAction::EditPrompt => {
                if self.page != Page::Preferences {
                    self.toggle_preferences_page();
                }
                self.preferences_section = PreferencesSection::Agents;
            }
        }
    }

    fn pr_of(
        &self,
        target: crate::ui::pull_requests_view::PrTarget,
    ) -> Option<crate::pull_requests::model::PullRequest> {
        use crate::ui::pull_requests_view::PrTarget;
        match target {
            PrTarget::Row(index) => self.pr_cache.pull_requests.get(index).cloned(),
            PrTarget::Open => self.active_review().map(|review| review.pr.clone()),
        }
    }

    /// **Review** / **Address comments** (pull-requests.md §12).
    fn launch_agent_on_pr(
        &mut self,
        launch: crate::ui::pull_requests_view::AgentLaunch,
        ctx: &egui::Context,
    ) {
        use crate::ui::pull_requests_view::AgentTask;
        let Some(pr) = self.pr_of(launch.target) else {
            return;
        };
        let (agent, command) = match launch.agent {
            Some(name) => {
                let Some(command) = crate::agents::agent_named(&self.agents, &name)
                    .filter(|agent| agent.can_review())
                    .map(|agent| agent.prompt_command.clone())
                else {
                    return;
                };
                (name, command)
            }
            None => {
                let Some(command) = self.review_command(ctx.input(|i| i.time)) else {
                    return;
                };
                (self.review_agent.label().to_owned(), command)
            }
        };
        let prompt = match launch.task {
            AgentTask::Review => AskPrompt::Ready(self.pr_review_prompt(&pr)),
            AgentTask::AddressComments => {
                AskPrompt::OpenThreads(crate::pull_requests::runner::PrReviewKey::of(&pr))
            }
        };
        let ask = PrAsk {
            prompt,
            command,
            agent,
            foreground: false,
        };
        self.launch_pr_agent(&pr, ask, ctx);
    }

    /// **Read review** / **Open agent**: jump to the busiest agent of the PR's worktree.
    fn open_pr_agent(
        &mut self,
        target: crate::ui::pull_requests_view::PrTarget,
        ctx: &egui::Context,
    ) {
        use crate::pull_requests::runner::matching_worktree;
        let Some(pr) = self.pr_of(target) else {
            return;
        };
        let rows = self.workspace_branch_rows();
        let key = self
            .pr_repo_root(&pr)
            .and_then(|root| matching_worktree(&rows, &root, &pr.source_branch))
            .and_then(|index| self.caches.keys.get(index));
        let agent = self
            .caches
            .agents
            .iter()
            .enumerate()
            .filter(|(_, entry)| Some(&entry.repo_key) == key)
            .max_by_key(|(_, entry)| entry.badge)
            .map(|(position, _)| position);
        if let Some(position) = agent {
            self.focus_agent(position, ctx);
        }
    }

    /// Hand `pr` to an agent in its worktree (pull-requests.md §12): right away when
    /// a worktree sits on the source branch, else once the checkout made one.
    fn launch_pr_agent(
        &mut self,
        pr: &crate::pull_requests::model::PullRequest,
        ask: PrAsk,
        ctx: &egui::Context,
    ) {
        use crate::pull_requests::runner::matching_worktree;
        let now = ctx.input(|i| i.time);
        let Some(root) = self.pr_repo_root(pr) else {
            self.toasts
                .error("No workspace repo matches this pull request", now);
            return;
        };
        let branch = pr.source_branch.clone();
        let rows = self.workspace_branch_rows();
        let worktree_path = matching_worktree(&rows, &root, &branch)
            .and_then(|index| self.workspace.repo(index))
            .map(|repo| canonical_path(&repo.path));
        if worktree_path.is_none() {
            let already_asked = self
                .pending_pr_asks
                .iter()
                .any(|pending| pending.awaits_worktree(&root, &branch));
            if already_asked {
                self.toasts
                    .error("This pull request is already being checked out", now);
                return;
            }
            if !self.request_pr_fetch(pr, root.clone(), ctx) {
                return;
            }
            self.toasts.success(
                format!(
                    "Checking out the PR — {} starts once the worktree is ready",
                    ask.agent
                ),
                now,
            );
        }
        if matches!(ask.prompt, AskPrompt::OpenThreads(_)) {
            self.cache_pr_review(pr, &root, ctx);
        }
        self.pending_pr_asks.push(PendingPrAsk {
            root,
            branch,
            ask,
            worktree_path,
        });
        self.resume_pending_pr_asks(ctx);
    }

    /// Start every deferred ask whose worktree and prompt are ready. Polled each
    /// frame; an ask still waiting stays in the queue.
    fn resume_pending_pr_asks(&mut self, ctx: &egui::Context) {
        let mut waiting = Vec::new();
        for pending in std::mem::take(&mut self.pending_pr_asks) {
            match self.resume_pr_ask(&pending, ctx) {
                AskStep::Wait => waiting.push(pending),
                AskStep::Done => {}
            }
        }
        self.pending_pr_asks = waiting;
    }

    /// Waits on the worktree, on its post-create script (so the agent gets its own
    /// tab) and on the prompt, then starts the agent.
    fn resume_pr_ask(&mut self, pending: &PendingPrAsk, ctx: &egui::Context) -> AskStep {
        let Some(path) = &pending.worktree_path else {
            return AskStep::Wait;
        };
        let post_create_pending = self
            .pending_post_create
            .as_ref()
            .is_some_and(|post_create| &post_create.worktree_path == path);
        if post_create_pending {
            return AskStep::Wait;
        }
        let Some(index) = (0..self.workspace.len()).find(|&index| {
            self.workspace
                .repo(index)
                .is_some_and(|repo| &canonical_path(&repo.path) == path)
        }) else {
            return AskStep::Wait;
        };
        let now = ctx.input(|i| i.time);
        let prompt = match self.ask_prompt_state(&pending.ask.prompt) {
            AskPromptState::Ready(prompt) => prompt,
            AskPromptState::Loading => return AskStep::Wait,
            AskPromptState::Unavailable(reason) => {
                self.toasts.error(reason, now);
                return AskStep::Done;
            }
        };
        let ask = &pending.ask;
        let pane = open_agent_terminal(ctx, path, &ask.command, &prompt);
        let Some(tab_id) = self.append_agent_tab(index, &ask.agent, pane) else {
            return AskStep::Done;
        };
        if ask.foreground {
            self.show_worktree_tab(index, tab_id);
        } else {
            self.toasts
                .success(format!("{} started on {}", ask.agent, pending.branch), now);
        }
        AskStep::Done
    }

    fn ask_prompt_state(&self, prompt: &AskPrompt) -> AskPromptState {
        let key = match prompt {
            AskPrompt::Ready(text) => return AskPromptState::Ready(text.clone()),
            AskPrompt::OpenThreads(key) => key,
        };
        let Some(review) = self.pr_reviews.get(key) else {
            return AskPromptState::Unavailable("The pull request's comments are gone");
        };
        if review.detail_error.is_some() {
            return AskPromptState::Unavailable("Couldn't load the pull request's comments");
        }
        let Some(detail) = review.detail.as_ref().filter(|_| !review.comments_loading) else {
            return AskPromptState::Loading;
        };
        let threads = crate::pull_requests::model::render_open_threads(&detail.comments);
        if threads.is_empty() {
            return AskPromptState::Unavailable("No open comment to address");
        }
        AskPromptState::Ready(self.review_agent.comments_prompt_for(&threads))
    }

    /// A tab named after `agent` appended to worktree `index`, behind whatever is on
    /// screen. A new tab (not the worktree's first pane) so a post-create script
    /// never shares the agent's pane.
    fn append_agent_tab(
        &mut self,
        index: usize,
        agent: &str,
        pane: TerminalState,
    ) -> Option<TabId> {
        let tab_id = self.append_tab_of(index, pane)?;
        self.workspace.name_tab(tab_id, agent);
        Some(tab_id)
    }

    /// The same, named after what its pane runs.
    fn append_tab_of(&mut self, index: usize, pane: TerminalState) -> Option<TabId> {
        let key = self.caches.keys.get(index)?.clone();
        let (tab_id, pane_id) = self.workspace.append_tab(index)?;
        self.caches
            .panes
            .entry((key, tab_id))
            .or_default()
            .insert(pane_id, pane);
        Some(tab_id)
    }

    /// Leaves the cockpit for tab `tab_id` of worktree `index`.
    fn show_worktree_tab(&mut self, index: usize, tab_id: TabId) {
        self.workspace.set_active(index);
        if let Some(tab) = self.workspace.tab_index(index, tab_id) {
            self.workspace.set_active_tab(tab);
        }
        let next = prefs_from_workspace(self.prefs.clone(), &self.workspace);
        self.persist(move |_| next);
        self.pr_active = None;
        self.central_mode = CentralMode::Terminal;
    }

    /// Whether the worktree on its way for `branch` serves background asks only: it
    /// then stays behind the cockpit (pull-requests.md §12).
    fn is_fetched_for_background_asks(&self, root: &Path, branch: &str) -> bool {
        let mut asks = self
            .pending_pr_asks
            .iter()
            .filter(|pending| pending.awaits_worktree(root, branch))
            .peekable();
        asks.peek().is_some() && asks.all(|pending| !pending.ask.foreground)
    }

    /// Checkout a PR (pull-requests.md §7): activate an existing worktree already
    /// on the source branch, else fetch the branch off-thread then create one.
    pub(super) fn request_pr_checkout(
        &mut self,
        pr: &crate::pull_requests::model::PullRequest,
        ctx: &egui::Context,
    ) {
        use crate::pull_requests::runner::matching_worktree;
        let Some(root) = self.pr_repo_root(pr) else {
            self.toasts.error(
                "No workspace repo matches this pull request",
                ctx.input(|i| i.time),
            );
            return;
        };
        let rows = self.workspace_branch_rows();
        if let Some(index) = matching_worktree(&rows, &root, &pr.source_branch) {
            self.workspace.set_active(index);
            let next = prefs_from_workspace(self.prefs.clone(), &self.workspace);
            self.persist(move |_| next);
            self.central_mode = CentralMode::Terminal;
            ctx.request_repaint();
            return;
        }
        self.request_pr_fetch(pr, root, ctx);
    }

    /// Fetch the PR's source branch off-thread, a worktree following in
    /// `drain_worktree_checkout`. `false` + a toast while another fetch is in flight.
    fn request_pr_fetch(
        &mut self,
        pr: &crate::pull_requests::model::PullRequest,
        root: PathBuf,
        ctx: &egui::Context,
    ) -> bool {
        let request = crate::pull_requests::runner::CheckoutRequest {
            root,
            forge_kind: pr.forge_kind,
            number: pr.number,
            source_branch: pr.source_branch.clone(),
        };
        let accepted = self.checkout_runner(ctx).request(request);
        if !accepted {
            self.toasts.error(
                "Another checkout is already in progress",
                ctx.input(|i| i.time),
            );
        }
        accepted
    }

    /// The fetch landed: hand the now-local branch to `CreateRunner`, whose drain
    /// then activates the new worktree (pull-requests.md §7), leaving the cockpit
    /// for that worktree's terminal — unless it serves background asks only (§12).
    /// A fetch failure surfaces one line.
    fn drain_worktree_checkout(&mut self, ctx: &egui::Context) {
        let Some(reply) = self
            .worktree_checkout
            .as_mut()
            .and_then(crate::pull_requests::runner::CheckoutRunner::try_recv)
        else {
            return;
        };
        let crate::pull_requests::runner::CheckoutReply { request, result } = reply;
        match result {
            Ok(()) => {
                let behind =
                    self.is_fetched_for_background_asks(&request.root, &request.source_branch);
                let base = self.project_worktree_base(&request.root);
                let source = crate::git::worktree::CreateSource::Existing(request.source_branch);
                self.request_create_worktree(request.root, source, None, base, ctx);
                if !behind {
                    self.central_mode = CentralMode::Terminal;
                }
            }
            Err(message) => {
                self.pending_pr_asks.retain(|pending| {
                    !pending.awaits_worktree(&request.root, &request.source_branch)
                });
                self.toasts.error(
                    format!("Checkout failed — {message}"),
                    ctx.input(|i| i.time),
                );
            }
        }
    }

    fn pr_runner(&mut self, ctx: &egui::Context) -> &mut crate::pull_requests::runner::PrRunner {
        self.pr_runner
            .get_or_insert_with(|| crate::pull_requests::runner::PrRunner::new(repainter(ctx)))
    }

    /// Kick a workspace PR fetch (pull-requests.md §6): the detached runner resolves
    /// each project's `origin` and queries the forges against the cached identity.
    /// A no-op while one is already in flight.
    fn refresh_pull_requests(&mut self, ctx: &egui::Context) {
        let request = crate::pull_requests::runner::PrRequest {
            roots: self.workspace_project_roots(),
            bitbucket_email: self.prefs.bitbucket_email.clone(),
        };
        self.pr_runner(ctx).request(request);
    }

    fn poll_pr_runner(&mut self) {
        if let Some(reply) = self
            .pr_runner
            .as_mut()
            .and_then(crate::pull_requests::runner::PrRunner::try_recv)
        {
            if reply.github_name.is_some() {
                self.pr_user_github = reply.github_name.clone();
            }
            if reply.bitbucket_name.is_some() {
                self.pr_user_bitbucket = reply.bitbucket_name.clone();
            }
            self.pr_cache.apply(reply);
            self.pr_forge_roots = self.forge_roots();
            self.reconcile_pr_selection();
            let still_hidden = self
                .prefs
                .pr_inbox_hidden
                .without_closed(&self.pr_cache.pull_requests);
            if still_hidden != self.prefs.pr_inbox_hidden {
                self.persist(move |prefs| Prefs {
                    pr_inbox_hidden: still_hidden,
                    ..prefs
                });
            }
        }
    }

    /// Re-point the list selection after a refresh re-orders or drops rows: track
    /// the open review's PR by identity, else clear an out-of-range highlight.
    fn reconcile_pr_selection(&mut self) {
        if let Some((forge, repo, number)) = self
            .active_review()
            .map(|r| (r.pr.forge_kind, r.pr.repo_label.clone(), r.pr.number))
        {
            self.pr_selected = self.pr_cache.pull_requests.iter().position(|pr| {
                pr.forge_kind == forge && pr.repo_label == repo && pr.number == number
            });
        } else if self
            .pr_selected
            .is_some_and(|index| index >= self.pr_cache.pull_requests.len())
        {
            self.pr_selected = None;
        }
    }

    /// Store the typed Bitbucket token in the Keychain (pull-requests.md §3) under
    /// the configured email, then re-fetch so the source status reflects the new
    /// creds. The token never reaches `prefs`; the input is cleared on success.
    fn save_bitbucket_token(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let email = self.bitbucket_email.trim().to_owned();
        if email.is_empty() {
            self.toasts.error("Enter your Bitbucket email first", now);
            return;
        }
        let token = self.bitbucket_token_input.trim().to_owned();
        if token.is_empty() {
            return;
        }
        if crate::pull_requests::creds::store_token(&email, &token) {
            self.bitbucket_token_input.clear();
            self.toasts.success("Bitbucket token saved", now);
            self.refresh_pull_requests(ctx);
        } else {
            self.toasts
                .error("Couldn't save the Bitbucket token to the Keychain", now);
        }
    }

    fn request_delete_worktree(
        &mut self,
        index: usize,
        branch: BranchCleanup,
        ctx: &egui::Context,
    ) {
        let Some(root) = self.workspace.parent_root(index).map(Path::to_path_buf) else {
            return;
        };
        let Some(repo) = self.workspace.repo(index) else {
            return;
        };
        let request = DeleteRequest {
            root,
            path: repo.path.clone(),
            label: repo.name.clone(),
            options: DeleteOptions {
                force: false,
                branch,
            },
        };
        self.delete_runner(ctx).request(request);
    }

    /// Opens the Rename worktree modal (worktrees.md §6). Linked worktrees only —
    /// the main row has no Rename entry, `git worktree move` refuses it anyway.
    fn open_rename_worktree_modal(&mut self, index: usize) {
        let Some(root) = self.workspace.parent_root(index).map(Path::to_path_buf) else {
            return;
        };
        let Some(repo) = self.workspace.repo(index) else {
            return;
        };
        self.modal = Some(Modal::RenameWorktree(PendingRename {
            root,
            path: repo.path.clone(),
            view: crate::ui::repo_sidebar::RenameWorktreeState {
                name: repo.name.clone(),
                focused: false,
            },
            error: None,
        }));
    }

    /// Moves the worktree's folder, then follows it **in place**: the entry keeps
    /// its slot, its terminals and the selection (`set_repo_path` + `rekey_repo`),
    /// where a plain sync would read the rename as a delete plus a discovery and
    /// kill the panes. Returns the new path, or the failure to show in the modal.
    fn rename_worktree(
        &mut self,
        root: &Path,
        path: &Path,
        name: &str,
        ctx: &egui::Context,
    ) -> Result<PathBuf, String> {
        let moved = crate::git::worktree::rename(root, path, name).map_err(|err| err.message())?;
        let index = (0..self.workspace.len())
            .find(|&i| self.workspace.repo(i).is_some_and(|repo| repo.path == path));
        match index {
            Some(index) => {
                let (from, to) = (RepoKey::of(path), RepoKey::of(&moved));
                self.workspace.set_repo_path(index, moved.clone());
                self.rekey_repo(&from, &to);
                self.caches.sync(&self.workspace);
                let next = prefs_from_workspace(self.prefs.clone(), &self.workspace);
                self.persist(move |_| next);
                self.request_group_refresh(ctx);
            }
            // The row left the sidebar while the modal was open (external delete):
            // the sync adopts the moved folder as a discovery.
            None => self.run_group_sync(ctx),
        }
        Ok(moved)
    }

    /// Carries the per-repo state keyed by path over to a renamed worktree's new
    /// key: the caches (panes, git, agent state) plus the app-side maps.
    fn rekey_repo(&mut self, from: &RepoKey, to: &RepoKey) {
        self.caches.rekey(from, to);
        self.workflow_tabs = std::mem::take(&mut self.workflow_tabs)
            .into_iter()
            .map(|((repo, tab), run)| {
                let repo = if &repo == from { to.clone() } else { repo };
                ((repo, tab), run)
            })
            .collect();
        if let Some(collapsed) = self.run_collapsed.remove(from) {
            self.run_collapsed.insert(to.clone(), collapsed);
        }
        if let Some(review) = self.review.remove(from) {
            self.review.insert(to.clone(), review);
        }
        if let Some((key, ..)) = self.selected_agent.as_mut() {
            if key == from {
                *key = to.clone();
            }
        }
    }

    fn delete_runner(&mut self, ctx: &egui::Context) -> &mut DeleteRunner {
        self.worktree_delete
            .get_or_insert_with(|| DeleteRunner::new(repainter(ctx)))
    }

    fn drain_worktree_sources(&mut self) {
        let Some(reply) = self
            .worktree_sources
            .as_mut()
            .and_then(crate::git::worktree::SourceRunner::try_recv)
        else {
            return;
        };
        let crate::git::worktree::SourceReply { request, result } = reply;
        let Some(Modal::CreateWorktree(pending)) = self.modal.as_mut() else {
            return;
        };
        if pending.root != request.root {
            return;
        }
        match result {
            Ok(options) => {
                pending.selected =
                    (!options.sources.is_empty()).then_some(CreateSelection::Source(0));
                pending.sources = Some(options.sources);
                pending.taken = options.taken;
                pending.base_branch = options.base;
                pending.error = None;
            }
            Err(err) => {
                pending.sources = Some(Vec::new());
                pending.taken = HashSet::new();
                pending.base_branch = String::new();
                pending.selected = None;
                pending.error = Some(err.message().to_owned());
            }
        }
    }

    fn drain_worktree_create(&mut self, ctx: &egui::Context) {
        let Some(reply) = self
            .worktree_create
            .as_mut()
            .and_then(crate::git::worktree::CreateRunner::try_recv)
        else {
            return;
        };
        let crate::git::worktree::CreateReply { request, result } = reply;
        let now = ctx.input(|i| i.time);
        match result {
            Ok(created) => {
                if matches!(self.modal, Some(Modal::CreateWorktree(_))) {
                    self.modal = None;
                }
                self.run_group_sync(ctx);
                let created_path = canonical_path(&created.path);
                let created_index = (0..self.workspace.len()).find(|&index| {
                    self.workspace
                        .repo(index)
                        .is_some_and(|repo| canonical_path(&repo.path) == created_path)
                });
                let branch = &created.source.local_branch;
                let behind = self.is_fetched_for_background_asks(&request.root, branch);
                match created_index {
                    Some(index) if behind => {
                        if let Some(post_create) = self.post_create_of(&request, &created) {
                            self.run_post_create_behind(index, &post_create, ctx);
                        }
                    }
                    Some(index) => {
                        self.workspace.set_active(index);
                        let next = prefs_from_workspace(self.prefs.clone(), &self.workspace);
                        self.persist(move |_| next);
                        self.arm_post_create(&request, &created);
                    }
                    None => {}
                }
                for pending in &mut self.pending_pr_asks {
                    if pending.awaits_worktree(&request.root, branch) {
                        pending.worktree_path = Some(created_path.clone());
                    }
                }
                if let Some(git) = self.git.as_mut() {
                    git.request_status();
                    if self.central_mode == CentralMode::Graph {
                        git.graph_fresh = false;
                        git.reload_graph();
                    }
                }
                self.toasts.success(
                    format!("Created worktree — {}", created.source.local_branch),
                    now,
                );
            }
            Err(err) => {
                self.pending_pr_asks.retain(|pending| {
                    pending.worktree_path.is_some() || pending.root != request.root
                });
                let message = format!("Create worktree failed — {}", err.message());
                if let Some(Modal::CreateWorktree(pending)) = self.modal.as_mut() {
                    if pending.root == request.root && pending.selected.is_some() {
                        pending.error = Some(message);
                        return;
                    }
                }
                self.toasts.error(message, now);
            }
        }
    }

    /// Drains the reply from the deletion thread (one op at a time): success ⇒ group
    /// sync (purge the row), dirty or ignored-carrying ⇒ confirmation modal, locked /
    /// git error ⇒ refusal modal (worktrees.md §6).
    fn drain_worktree_delete(&mut self, ctx: &egui::Context) {
        use crate::git::worktree::DeleteError;
        // Every reply pending this frame: parallel deletions can land together, and a
        // left-over one would wait on an unrelated repaint.
        while let Some(reply) = self
            .worktree_delete
            .as_mut()
            .and_then(DeleteRunner::try_recv)
        {
            let DeleteReply { request, result } = reply;
            let refused = |label: &str, reason: String| DeletePrompt::Refused {
                label: label.to_owned(),
                reason,
            };
            let prompt = match result {
                Ok(()) => {
                    // Only the worktree modal may be dismissed by a background
                    // success — never an unrelated one opened in the meantime.
                    if matches!(self.modal, Some(Modal::DeleteWorktree(_))) {
                        self.modal = None;
                    }
                    self.run_group_sync(ctx);
                    if let Some(message) = branch_deleted_toast(&request) {
                        self.toasts.success(message, ctx.input(|i| i.time));
                    }
                    continue;
                }
                Err(DeleteError::BranchKept { branch, reason }) => {
                    if matches!(self.modal, Some(Modal::DeleteWorktree(_))) {
                        self.modal = None;
                    }
                    self.run_group_sync(ctx);
                    self.toasts.error(
                        format!("Deleted {} — branch {branch} kept: {reason}", request.label),
                        ctx.input(|i| i.time),
                    );
                    continue;
                }
                Err(DeleteError::Dirty(files)) => DeletePrompt::Dirty {
                    label: request.label.clone(),
                    files,
                },
                Err(DeleteError::Ignored(entries)) => DeletePrompt::Ignored {
                    label: request.label.clone(),
                    entries,
                },
                Err(DeleteError::Locked(reason)) => refused(
                    &request.label,
                    reason.unwrap_or_else(|| "Worktree is locked".to_owned()),
                ),
                Err(DeleteError::Detached) => refused(
                    &request.label,
                    "Detached HEAD — no branch to delete".to_owned(),
                ),
                Err(DeleteError::Remote(err)) => refused(
                    &request.label,
                    format!(
                        "Remote branch not deleted — {}",
                        crate::ui::graph_toolbar::sync_failure_message(&err)
                    ),
                ),
                Err(DeleteError::Git(err)) => refused(&request.label, err.message().to_owned()),
            };
            self.modal = Some(Modal::DeleteWorktree(PendingDelete {
                root: request.root,
                path: request.path,
                label: request.label,
                branch: request.options.branch,
                prompt,
            }));
        }
    }
}

fn entry_change_label(change: &EntryChange) -> &'static str {
    match change {
        EntryChange::CreateFile(_) => "New file",
        EntryChange::CreateFolder(_) => "New folder",
        EntryChange::Rename { .. } => "Rename",
        EntryChange::DuplicateFile(_) => "Duplicate",
        EntryChange::Trash(_) => "Move to Trash",
    }
}

/// Success toast of a Delete worktree that also removed its branch; a plain delete
/// stays silent — the row leaving the sidebar says it.
fn branch_deleted_toast(request: &DeleteRequest) -> Option<String> {
    let scope = match request.options.branch {
        BranchCleanup::Keep => return None,
        BranchCleanup::Local => "its local branch",
        BranchCleanup::LocalAndRemote => "its local and remote branch",
    };
    Some(format!("Deleted {} and {scope}", request.label))
}

/// Error-toast text for folders refused at import (§2): names a single one, counts
/// them otherwise.
fn rejected_folders_toast(rejected: &[RejectedFolder]) -> String {
    match rejected {
        [folder] => folder.reason.message(&folder.path),
        _ => format!("{} folders cannot be opened", rejected.len()),
    }
}

/// One repo's identity plus the bits the off-thread refresh reads from it.
#[derive(Clone)]
struct RepoProbe {
    key: RepoKey,
    path: PathBuf,
    bare: bool,
}

/// Outcome of probing one repo off the UI thread: its branch label and uncommitted
/// line stats. `None` ⇒ absent (unversioned / bare / clean / unreadable) and clears
/// the cache entry on adoption.
struct RepoRefresh {
    key: RepoKey,
    branch: Option<String>,
    dirty: Option<(usize, usize)>,
}

fn workspace_probes(workspace: &Workspace) -> Vec<RepoProbe> {
    workspace
        .repos()
        .map(|r| RepoProbe {
            key: RepoKey::of(&r.path),
            path: r.path.clone(),
            bare: r.bare,
        })
        .collect()
}

/// Branch label + dirty stats in a single repo open: a clean repo pays only the cheap
/// `is_dirty` probe, the full per-file diff (a patch per file) runs solely for the
/// dirty ones. Bare, unversioned and unreadable repos yield an empty refresh.
fn probe_repo(probe: &RepoProbe) -> RepoRefresh {
    let mut refresh = RepoRefresh {
        key: probe.key.clone(),
        branch: None,
        dirty: None,
    };
    if probe.bare {
        return refresh;
    }
    let Ok(repo) = git2::Repository::open(&probe.path) else {
        return refresh;
    };
    refresh.branch = crate::git::branch::current(&repo)
        .ok()
        .map(|b| b.label().to_owned());
    if crate::git::status::is_dirty(&repo).unwrap_or(false) {
        refresh.dirty = crate::git::status::load_repo(&repo)
            .ok()
            .map(|status| status.total_line_stats());
    }
    refresh
}

/// Runs the workspace-wide branch/dirty refresh on a dedicated thread (the full diff
/// per dirty repo froze the focus-regain frame on the UI thread); a request made while
/// a pass is in flight is coalesced into a single re-run.
struct GroupRefreshRunner {
    on_event: std::sync::Arc<dyn Fn() + Send + Sync>,
    results_tx: crossbeam_channel::Sender<Vec<RepoRefresh>>,
    results_rx: crossbeam_channel::Receiver<Vec<RepoRefresh>>,
    in_flight: bool,
    /// Latest request received mid-pass, re-issued when that pass lands: dropping it
    /// would leave a just-imported repo unlabelled until the next sync trigger.
    queued: Option<Vec<RepoProbe>>,
}

impl GroupRefreshRunner {
    fn new(on_event: impl Fn() + Send + Sync + 'static) -> Self {
        let (results_tx, results_rx) = crossbeam_channel::unbounded();
        Self {
            on_event: std::sync::Arc::new(on_event),
            results_tx,
            results_rx,
            in_flight: false,
            queued: None,
        }
    }

    fn request(&mut self, probes: Vec<RepoProbe>) {
        if self.in_flight {
            self.queued = Some(probes);
            return;
        }
        self.spawn(probes);
    }

    fn spawn(&mut self, probes: Vec<RepoProbe>) {
        self.in_flight = true;
        let tx = self.results_tx.clone();
        let on_event = std::sync::Arc::clone(&self.on_event);
        std::thread::spawn(move || {
            let refreshed: Vec<RepoRefresh> = probes.iter().map(probe_repo).collect();
            let _ = tx.send(refreshed);
            on_event();
        });
    }

    fn try_recv(&mut self) -> Option<Vec<RepoRefresh>> {
        let reply = self.results_rx.try_recv().ok()?;
        self.in_flight = false;
        if let Some(probes) = self.queued.take() {
            self.spawn(probes);
        }
        Some(reply)
    }
}

/// Result of an Open Folder import: the `sync_group` mappings to apply to the per-repo
/// indexed states, and the chosen paths that cannot be opened — surfaced as an error toast.
pub struct ImportOutcome {
    pub syncs: Vec<GroupSync>,
    pub rejected: Vec<RejectedFolder>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedFolder {
    pub path: PathBuf,
    pub reason: TargetError,
}

/// What a chosen folder opens: a project root, and the row to activate in its group.
struct ProjectFolder {
    root: PathBuf,
    chosen: PathBuf,
}

impl ProjectFolder {
    /// The repository containing `path` — brought back to its group root — or, when
    /// nothing above it is versioned, the folder itself.
    fn containing(path: &Path) -> Result<Self, TargetError> {
        let path = std::fs::canonicalize(path).map_err(|_| TargetError::Missing)?;
        if !path.is_dir() {
            return Err(TargetError::NotAFolder);
        }
        let repo = crate::git::containing_repo(&path).map_err(|_| TargetError::UnreadableRepo)?;
        let Some(repo) = repo else {
            return Ok(Self {
                root: path.clone(),
                chosen: path,
            });
        };
        let root = crate::git::worktree::resolve_root_repo(&repo)
            .map_err(|_| TargetError::UnreadableRepo)?;
        let chosen = repo.workdir().unwrap_or(&root).to_path_buf();
        Ok(Self { root, chosen })
    }
}

/// The roots of the repositories `paths` would bring into the workspace.
pub fn unknown_repositories(workspace: &Workspace, paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = paths
        .iter()
        .filter_map(|path| ProjectFolder::containing(path).ok())
        .map(|project| project.root)
        .filter(|root| index_of(workspace, root).is_none() && !crate::git::is_unversioned(root))
        .collect();
    roots.sort_unstable();
    roots.dedup();
    roots
}

/// Resolved import (worktrees.md §2): each folder is brought back to its project root,
/// deduplicated by canonicalized root, added as a full group (root + worktrees), and
/// the chosen checkout becomes the active row.
pub fn add_picked_folders(workspace: &mut Workspace, paths: Vec<PathBuf>) -> ImportOutcome {
    let mut syncs = Vec::new();
    let mut rejected = Vec::new();
    for path in paths {
        match ProjectFolder::containing(&path) {
            Ok(project) => syncs.extend(add_project(workspace, &project)),
            Err(reason) => rejected.push(RejectedFolder { path, reason }),
        }
    }
    ImportOutcome { syncs, rejected }
}

/// Brings a CLI / `helm://` target into the workspace and makes it the active
/// row (specs/cli.md §4): unknown project ⇒ full group import (worktrees.md §2),
/// then the row is revealed and activated. `Err` carries the toast text.
///
/// Activation is a plain `set_active`, the very move a sidebar click makes, so
/// `sync_git_session` parks the leaving session and drops the modals armed on it
/// exactly as on any repo switch.
pub fn activate_target(workspace: &mut Workspace, target: &Path) -> Result<(), String> {
    // Re-resolved here, with the CLI's own rules: a URL may come from anywhere —
    // a hand-written one never went through the CLI — and the repo may have
    // vanished since. Walking up also makes `helm://open?path=<subdir>` behave
    // like `helm <subdir>`, and a bare root is refused before any import.
    let target = crate::cli::resolve_target(target).map_err(|err| err.message(target))?;
    if index_of(workspace, &target).is_none() {
        let rejected = add_picked_folders(workspace, vec![target.clone()]).rejected;
        if !rejected.is_empty() {
            return Err(rejected_folders_toast(&rejected));
        }
    }
    let Some(index) = index_of(workspace, &target) else {
        return Err(format!(
            "“{}” has no working tree to open",
            target.display()
        ));
    };
    reveal_row(workspace, index);
    workspace.set_active(index);
    Ok(())
}

fn index_of(workspace: &Workspace, target: &Path) -> Option<usize> {
    workspace
        .repos()
        .position(|repo| canonical_path(&repo.path) == target)
}

/// Makes a row actually visible before selecting it: an opened target must be
/// seen. A hidden project would send the central area back to the agents
/// dashboard (worktrees.md §1); a folded group hides even the root's own main
/// row (§3).
fn reveal_row(workspace: &mut Workspace, index: usize) {
    let root = match workspace.parent_root(index) {
        Some(parent) => workspace.project_root_index(parent),
        None => Some(index),
    };
    if let Some(root) = root {
        workspace.set_user_hidden(root, false);
        workspace.set_collapsed(root, false);
    }
}

fn add_project(workspace: &mut Workspace, project: &ProjectFolder) -> Option<GroupSync> {
    let ProjectFolder { root, chosen } = project;
    let versioned = !crate::git::is_unversioned(root);
    let listing = crate::git::worktree::list(root).ok();
    let bare = listing.as_ref().is_some_and(|l| l.bare);
    let children: Vec<Repo> = listing
        .map(|listing| {
            listing
                .worktrees
                .into_iter()
                // Prunable = removed from disk (worktrees.md §8): never imported.
                .filter(|w| !w.prunable)
                .map(|w| Repo::new(w.path))
                .collect()
        })
        .unwrap_or_default();

    // sync_group compares raw paths: we find the entry by canonicalized root but pass
    // it its path as stored.
    let existing = workspace
        .repos()
        .position(|r| canonical_path(&r.path) == *root);
    let stored_root = existing.and_then(|i| workspace.repo(i).map(|r| r.path.clone()));
    let sync = match stored_root {
        Some(stored) => {
            if let Some(index) = existing {
                workspace.set_bare(index, bare);
                workspace.set_versioned(index, versioned);
            }
            workspace.sync_group(&stored, children)
        }
        None => {
            let root_repo = Repo {
                bare,
                versioned,
                ..Repo::new(root.to_path_buf())
            };
            // A fresh import has no manual order to honour: seed it alphabetically
            // (worktrees.md §3); later reorders and discoveries are order-preserving.
            let mut children = children;
            children.sort_by_key(|r| r.name.to_lowercase());
            workspace.add_group(root_repo, children);
            None
        }
    };

    let chosen = canonical_path(chosen);
    let index = workspace
        .repos()
        .position(|r| canonical_path(&r.path) == chosen);
    if let Some(index) = index {
        workspace.set_active(index);
    }
    sync
}

fn canonical_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// A trimmed, non-empty worktree-base field becomes a path; empty ⇒ `None` (the
/// default `<root>.worktrees`), so an empty entry is never persisted.
fn base_from_field(field: &str) -> Option<PathBuf> {
    let trimmed = field.trim();
    (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
}

/// Result of a sync pass (worktrees.md §4): mappings to apply to the per-repo indexed
/// states; `changed` ⇒ prefs to rewrite.
pub struct SyncOutcome {
    pub syncs: Vec<GroupSync>,
    pub changed: bool,
}

/// Discovery/purge sync (worktrees.md §4): re-enumerates each group from disk —
/// worktree created outside the app ⇒ added in its alpha position, vanished folder
/// (prunable) ⇒ entry removed, active one folded back to the root. Also folds back into
/// their group the flat entries that are actually worktrees (M11-4 migration, §5).
pub fn sync_workspace_groups(workspace: &mut Workspace) -> SyncOutcome {
    let before: Vec<Repo> = workspace.repos().cloned().collect();
    let mut syncs = Vec::new();

    let adopt_active = regroup_stray_worktrees(workspace, &mut syncs);

    let roots: Vec<PathBuf> = (0..workspace.len())
        .filter(|&i| workspace.parent_root(i).is_none())
        .filter_map(|i| workspace.repo(i))
        .map(|r| r.path.clone())
        .collect();
    for stored in roots {
        let root_index = (0..workspace.len()).find(|&i| {
            workspace.parent_root(i).is_none()
                && workspace.repo(i).is_some_and(|r| r.path == stored)
        });
        // Unreadable root (vanished, corrupted): left as is — purged at startup
        // (persistence) and M11-8 edge cases.
        let Ok(listing) = crate::git::worktree::list(&stored) else {
            if let Some(index) = root_index.filter(|_| crate::git::is_unversioned(&stored)) {
                workspace.set_versioned(index, false);
            }
            continue;
        };
        // Neither flag is persisted: reconciled here (worktrees.md §8).
        if let Some(index) = root_index {
            workspace.set_bare(index, listing.bare);
            workspace.set_versioned(index, true);
        }
        let children: Vec<Repo> = listing
            .worktrees
            .into_iter()
            .filter(|w| !w.prunable)
            .map(|w| Repo::new(w.path))
            .collect();
        syncs.extend(workspace.sync_group(&stored, children));
    }

    if let Some(path) = adopt_active {
        let index = workspace
            .repos()
            .position(|r| canonical_path(&r.path) == path);
        if let Some(index) = index {
            workspace.set_active(index);
        }
    }

    let after: Vec<Repo> = workspace.repos().cloned().collect();
    SyncOutcome {
        syncs,
        changed: before != after,
    }
}

/// Flat entries that are actually linked worktrees (inherited from the M11-4
/// migration): removed in favor of their group — the root is added if absent, and the
/// enumeration that follows recreates the child. Returns the (canonical) path to
/// reactivate if the removed entry was active.
fn regroup_stray_worktrees(
    workspace: &mut Workspace,
    syncs: &mut Vec<GroupSync>,
) -> Option<PathBuf> {
    let mut adopt_active = None;
    loop {
        let stray = (0..workspace.len())
            .filter(|&i| workspace.parent_root(i).is_none())
            .find_map(|i| {
                let repo = workspace.repo(i)?;
                let root = crate::git::worktree::resolve_root(&repo.path).ok()?;
                (root != canonical_path(&repo.path)).then_some((i, root))
            });
        let Some((index, root)) = stray else {
            return adopt_active;
        };
        if workspace.active() == Some(index) {
            adopt_active = Some(canonical_path(&workspace.repo(index).unwrap().path));
        }
        syncs.push(GroupSync {
            mapping: (0..workspace.len())
                .map(|i| match i.cmp(&index) {
                    std::cmp::Ordering::Less => Some(i),
                    std::cmp::Ordering::Equal => None,
                    std::cmp::Ordering::Greater => Some(i - 1),
                })
                .collect(),
        });
        workspace.remove(index);
        let has_root = workspace.repos().any(|r| canonical_path(&r.path) == root);
        if !has_root {
            workspace.add(Repo::new(root));
        }
    }
}

fn reveal_in_finder(path: Option<&Path>) {
    if let Some(path) = path {
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn();
    }
}

enum TerminalState {
    Live(Box<Pane>),
    Failed(String),
}

/// A Run strip intent captured during render and applied once the frame's borrows
/// are released (git.md §3): carries the worktree's key/cwd/root and the run command
/// alongside the buttons the user pressed.
struct RunIntent {
    key: RepoKey,
    cwd: PathBuf,
    root: PathBuf,
    /// Stored run command template — what the inline editor opens and commits.
    command: String,
    /// `command` with `$PORT` resolved for this worktree — what actually spawns.
    launch_command: String,
    /// This worktree's resolved port; seeds the inline override editor.
    port: Option<u16>,
    action: crate::ui::run_panel::RunPanelAction,
}

/// A worktree's Run strip resolved off the render pass — what the control socket
/// reads and drives (specs/cli.md §9).
struct RunTarget {
    key: RepoKey,
    /// Working tree the process runs in.
    path: PathBuf,
    /// Group root: owns the shared command and the base port.
    root: PathBuf,
    project: String,
    command: String,
    launch_command: String,
    port: Option<u16>,
}

impl RunTarget {
    fn intent(&self, action: crate::ui::run_panel::RunPanelAction) -> RunIntent {
        RunIntent {
            key: self.key.clone(),
            cwd: self.path.clone(),
            root: self.root.clone(),
            command: self.command.clone(),
            launch_command: self.launch_command.clone(),
            port: self.port,
            action,
        }
    }
}

/// Maps a worktree's run pane to the status the strip displays (git.md §3).
/// Takes `&mut` because the live-vs-exited check reaps the child (`has_exited`).
fn run_status_of(state: Option<&mut TerminalState>) -> crate::ui::run_panel::RunStatus {
    use crate::ui::run_panel::RunStatus;
    match state {
        None => RunStatus::Stopped,
        Some(TerminalState::Live(pane)) => {
            if pane.has_exited() {
                RunStatus::Exited
            } else {
                RunStatus::Running
            }
        }
        Some(TerminalState::Failed(err)) => RunStatus::Failed(err.clone()),
    }
}

/// `&mut` for the same reason as [`run_status_of`].
fn server_badge_of(state: Option<&mut TerminalState>) -> ServerBadge {
    match state {
        None => ServerBadge::None,
        Some(TerminalState::Live(pane)) => match pane.exit_code() {
            None => ServerBadge::Running,
            Some(0) => ServerBadge::None,
            Some(_) => ServerBadge::Failed,
        },
        Some(TerminalState::Failed(_)) => ServerBadge::Failed,
    }
}

/// Activity name for a tab's focused pane (terminal.md §4): the program's OSC
/// title if any, else the `hosted` agent it shows, else the foreground process, else
/// the live folder once the shell has left its spawn directory. `None` ⇒ the workspace
/// keeps the sticky name (idle prompt).
fn name_candidate(pane: &Pane, hosted: Option<String>) -> Option<String> {
    if let Some(title) = pane.osc_title() {
        let title = title.trim();
        if !title.is_empty() {
            return Some(title.to_owned());
        }
    }
    if hosted.is_some() {
        return hosted;
    }
    if let Some(name) = pane
        .foreground_pgid()
        .and_then(crate::agent_watch::probe::foreground_name)
    {
        return Some(name);
    }
    folder_label(pane)
}

/// Leaf folder of the pane's live cwd, only once the shell has left the directory
/// it was spawned in — at the repo root the sidebar entry already names it.
fn folder_label(pane: &Pane) -> Option<String> {
    let live = pane.shell_pid().and_then(crate::terminal::cwd::live_cwd)?;
    if live.as_path() == pane.spawn_cwd() {
        return None;
    }
    live.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// Remove on a group root ⇒ the whole group (worktrees.md §6); the disk is never
/// touched. Plain entry ⇒ existing removal. PTYs are dropped by the cache sync
/// that follows every workspace mutation.
fn remove_repo_or_group(workspace: &mut Workspace, index: usize) {
    let Some(root_path) = workspace.repo(index).map(|r| r.path.clone()) else {
        return;
    };
    let mut children: Vec<usize> = (0..workspace.len())
        .filter(|&i| workspace.parent_root(i) == Some(root_path.as_path()))
        .collect();
    children.push(index);
    children.sort_unstable();
    for i in children.into_iter().rev() {
        workspace.remove(i);
    }
}

const PREFS_DEBOUNCE: Duration = Duration::from_millis(500);

/// Trailing debounce decision: `None` ⇒ the flush is due, `Some(wait)` ⇒ check
/// again in `wait`.
fn prefs_flush_wait(dirty_at: Instant, now: Instant) -> Option<Duration> {
    let elapsed = now.duration_since(dirty_at);
    (elapsed < PREFS_DEBOUNCE).then(|| PREFS_DEBOUNCE - elapsed)
}

fn prefs_from_workspace(mut prefs: Prefs, workspace: &Workspace) -> Prefs {
    let projects = workspace.to_projects();
    // Drop per-project settings orphaned by a Remove-from-sidebar / purge.
    let roots: Vec<PathBuf> = projects.iter().map(|p| p.root.clone()).collect();
    prefs.retain_project_settings(&roots);
    Prefs {
        projects,
        active: workspace.active_repo().map(|r| r.path.clone()),
        ..prefs
    }
}

fn open_terminal(ctx: &egui::Context, cwd: &Path) -> TerminalState {
    open_terminal_with_env(ctx, cwd, &[])
}

/// PTY output redraw deadline. Requesting the repaint *after* a delay — instead
/// of immediately — matters beyond burst coalescing: an immediate
/// `request_repaint` puts the event loop in `ControlFlow::Poll` (the runloop never
/// sleeps between frames) and macOS then delivers scroll events in clumps,
/// the judder felt while scrolling during a streaming task. A deadline maps to
/// `ControlFlow::WaitUntil`: the runloop sleeps and drains input evenly.
///
/// 33 ms, not 16: egui subtracts `predicted_dt` (a constant 1/60 s — nothing
/// sets it) from every deadline, and anything ≤ 16.7 ms saturates to zero,
/// silently turning the deadline back into an immediate request (worse, even:
/// zero-delay requests book two passes). 33 ms nets out to ~16 ms of real sleep:
/// still ~60 FPS redraw under the reader throttle, but through `WaitUntil`.
const TERMINAL_REDRAW_INTERVAL: Duration = Duration::from_millis(33);

/// Repaint wakeup the reader fires on output. Visibility gating lives in the
/// pane's reader callback (`Pane::set_visible`): an off-screen pane stamps its
/// grid but never reaches this, so it does not pace the event loop.
fn repaint_pacer(ctx: &egui::Context) -> impl Fn() + Send + Sync + 'static {
    let repaint_ctx = ctx.clone();
    move || {
        crate::frame_log::note_pty_wakeup();
        repaint_ctx.request_repaint_after(TERMINAL_REDRAW_INTERVAL);
    }
}

/// Login-shell pane with extra environment exported on spawn (worktrees.md §6):
/// the post-create `HELM_*` vars reach the script without echoing `export` lines.
fn open_terminal_with_env(
    ctx: &egui::Context,
    cwd: &Path,
    env: &[(&str, String)],
) -> TerminalState {
    let mut cmd =
        crate::terminal::pty::login_shell_command(crate::terminal::pty::shell_program(), cwd);
    for (key, value) in env {
        cmd.env(key, value);
    }
    match Pane::from_command(cmd, INITIAL_ROWS, INITIAL_COLS, repaint_pacer(ctx)) {
        Ok(pane) => TerminalState::Live(Box::new(pane)),
        Err(err) => TerminalState::Failed(err.to_string()),
    }
}

/// Run terminal pane (git.md §3): a login shell that executes `command` then exits,
/// its output mirrored read-only in the sidebar strip. Dropping the pane kills the
/// process tree (`Pty::drop`); Stop and Relaunch both go through that drop.
fn open_run_terminal(ctx: &egui::Context, cwd: &Path, command: &str) -> TerminalState {
    let cmd =
        crate::terminal::pty::run_command(crate::terminal::pty::shell_program(), cwd, command);
    match Pane::from_command(cmd, INITIAL_ROWS, INITIAL_COLS, repaint_pacer(ctx)) {
        Ok(pane) => TerminalState::Live(Box::new(pane)),
        Err(err) => TerminalState::Failed(err.to_string()),
    }
}

/// Agent pane behind a Send-to-agent action (M-RC): the review command typed into
/// a login shell in `cwd`, the prompt handed over in `$HELM_PROMPT`.
fn open_agent_terminal(
    ctx: &egui::Context,
    cwd: &Path,
    command: &str,
    prompt: &str,
) -> TerminalState {
    let typed = TypedCommand {
        cwd,
        line: command,
        prompt: Some(prompt),
    };
    let size = GridSize {
        rows: INITIAL_ROWS,
        cols: INITIAL_COLS,
    };
    match Pane::typing(&typed, size, repaint_pacer(ctx)) {
        Ok(pane) => TerminalState::Live(Box::new(pane)),
        Err(err) => TerminalState::Failed(err.to_string()),
    }
}

/// Hands the post-create script to `bash` through a quoted heredoc instead of
/// typing it into the pane's interactive shell (often zsh): the quoted delimiter
/// blocks the interactive shell's history expansion / globbing, so a real bash
/// script (`#!/usr/bin/env bash`, `set -euo pipefail`, …) runs verbatim
/// (worktrees.md §6). The `HELM_*` env exported on the pane is inherited by bash.
fn post_create_payload(script: &str) -> String {
    let body = script.trim_end_matches('\n');
    format!("bash -s <<'HELM_POST_CREATE_EOF'\n{body}\nHELM_POST_CREATE_EOF\n")
}

fn fallback_cwd() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"))
}

fn repo_path_missing(path: &Path) -> bool {
    !path.exists()
}

/// Rewrites trackpad wheel phases so egui loses no motion at gesture
/// boundaries. In egui 0.34 (`WheelState::on_wheel_event`) a `Start` event
/// discards its own delta and an `End` event wipes the motion already
/// accumulated this frame — and winit (macOS) stamps `Start`/`End` on both the
/// touch gesture and the momentum stream, so every flick crosses four such
/// boundaries: the view hitches, then lurches.
///
/// - `Start` is split into `Start` (zero delta) + `Move` (the delta): egui's
///   `InTouch` status still engages (direct, low-latency application) and the
///   first delta still paints.
/// - `End`/`Cancel` is withheld and replayed at the **front of the next
///   frame's events**, where egui's per-frame scroll buffer is freshly zeroed:
///   the gesture reset still happens, but destroys nothing. A `Start` in the
///   same frame cancels the withheld reset — touch→momentum hand-offs stay
///   one continuous gesture.
///
/// Mouse-only scrolling (no phases, `Move` events) passes through untouched,
/// keeping egui's notch smoothing.
fn rewrite_wheel_phases(events: &mut Vec<egui::Event>, deferred_end: &mut Option<egui::Event>) {
    let mut out = Vec::with_capacity(events.len() + 2);
    out.extend(deferred_end.take());
    for event in events.drain(..) {
        let egui::Event::MouseWheel {
            unit,
            delta,
            modifiers,
            phase,
        } = event
        else {
            out.push(event);
            continue;
        };
        let moved = egui::Event::MouseWheel {
            unit,
            delta,
            modifiers,
            phase: egui::TouchPhase::Move,
        };
        let boundary = egui::Event::MouseWheel {
            unit,
            delta: egui::Vec2::ZERO,
            modifiers,
            phase,
        };
        match phase {
            egui::TouchPhase::Start => {
                *deferred_end = None;
                out.push(boundary);
                if delta != egui::Vec2::ZERO {
                    out.push(moved);
                }
            }
            egui::TouchPhase::Move => out.push(moved),
            egui::TouchPhase::End | egui::TouchPhase::Cancel => {
                if delta != egui::Vec2::ZERO {
                    out.push(moved);
                }
                *deferred_end = Some(boundary);
            }
        }
    }
    *events = out;
}

impl helm_window::App for HelmApp {
    fn holds_close(&self) -> bool {
        self.quitting.is_none() && !self.hosts_at_work().is_empty()
    }

    fn ask_to_close(&mut self) {
        self.modal = Some(Modal::Quit);
    }

    fn on_exit(&mut self) {
        self.leave_hosts();
    }

    /// Pending prefs survive a quit landing before the debounce deadline.
    fn save(&mut self) {
        self.flush_prefs();
        self.browser_library.save();
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        rewrite_wheel_phases(&mut raw_input.events, &mut self.deferred_wheel_end);
        if self.frame_log.is_some() {
            let wheel = raw_input
                .events
                .iter()
                .filter(|e| matches!(e, egui::Event::MouseWheel { .. }))
                .count() as u64;
            if wheel > 0 {
                crate::frame_log::note_wheel_events(wheel);
            }
        }
        // The withheld End needs a next frame to be replayed in; an idle app
        // (gesture stops, no other event) would otherwise sit on it until the
        // 1 Hz heartbeat.
        if self.deferred_wheel_end.is_some() {
            ctx.request_repaint();
        }
    }

    /// Runs even when the window is hidden, minimized or covered: `ui` is skipped then.
    fn logic(&mut self, ctx: &egui::Context, _frame: &helm_window::Frame) {
        for (request, reply) in crate::ipc::server::take_pending() {
            let opens_pane = matches!(request, crate::ipc::Request::Spawn(_));
            let response = self.handle_ipc(request, ctx);
            let _ = reply.send(response);
            if opens_pane {
                self.watch_new_pane(ctx);
            }
        }
        self.settle_switches(ctx);
        self.poll_onboarding();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &helm_window::Frame) {
        if let Some(log) = self.frame_log.as_mut() {
            log.begin_frame(_frame.cpu_seconds());
        }
        #[cfg(target_os = "macos")]
        {
            let fullscreen = ui.ctx().input(|i| i.viewport().fullscreen.unwrap_or(false));
            if self.titlebar_fullscreen != Some(fullscreen) {
                self.titlebar_fullscreen = Some(fullscreen);
                titlebar::sync_fullscreen(_frame, fullscreen);
            }
            if fullscreen {
                // winit only reports the exit at the very end of the transition
                // (windowDidExitFullScreen), after the last resize-driven frame:
                // without a heartbeat no frame ever observes the return to
                // windowed, leaving the accessory hidden and the sidebar toggle
                // under the reappeared traffic lights.
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(500));
            } else {
                titlebar::center_traffic_lights(_frame);
            }
        }
        let preset = theme::apply(
            ui.ctx(),
            self.theme_mode,
            &self.light_theme,
            &self.dark_theme,
        );
        let palette = preset.palette;
        let term_palette = preset.term;
        self.theme_preset = preset;

        let ctx = ui.ctx().clone();
        // Reset every pane's "painted this frame" flag; the render path re-sets it
        // for panes it actually draws (render_pane). A pane left false (background
        // repo/tab, or hidden behind Graph/Preferences) keeps reading into its grid
        // but its reader never repaints the window.
        self.caches.clear_pane_visibility();

        // Before the Preferences gate: update events are drained every frame in
        // all modes (update.md §4/§7).
        self.poll_update_runner(&ctx);
        self.poll_group_refresh();

        // Before the Preferences gate too: a CLI target leaves the page (§4).
        if let Some(target) = url_scheme::take() {
            self.open_projects(Opening::Target(target), &ctx);
        }

        self.reconcile_workflow_runs();

        // Sync triggers on focus regain (M11-6) and on a periodic tick while focused
        // (worktrees.md §4): active even with the Preferences page open — the app keeps
        // living behind the page. The tick is gated on focus because off-focus the
        // focus-regain trigger already covers the user coming back, and an unfocused app
        // should sleep rather than poll.
        let focus_regained = ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(true)))
        });
        let now = ctx.input(|i| i.time);
        let focused = ctx.input(|i| i.focused);
        if focused {
            // Wake the idle-but-focused app so the next tick fires (reactive mode).
            ctx.request_repaint_after(GROUP_POLL_INTERVAL);
        }
        let tick_due = focused && now - self.last_group_poll >= GROUP_POLL_INTERVAL.as_secs_f64();
        if focus_regained || tick_due {
            let membership_changed = self.sync_groups_with_disk();
            if group_probe_due(
                focus_regained,
                membership_changed,
                now - self.last_group_probe,
            ) {
                self.request_group_refresh(&ctx);
            }
            self.last_group_poll = now;
        }

        self.watch_hosts_page(&ctx);

        // PR refresh (pull-requests.md §6): a cold fetch on launch, then a focused
        // tick — same focus rationale as the group sync. Reuses `focus_regained` so
        // coming back to the app refreshes the list. The tick runs from any zone, at
        // the slower background cadence when the cockpit (or the Preferences "Pull
        // Requests" section, which warms the same cache for its source status,
        // pull-requests.md §3) isn't on screen: the sidebar review badge is read from
        // the terminal, so a cache that only refreshes on the cockpit is stale by
        // construction.
        let pr_surface_open = self.central_mode == CentralMode::PullRequests
            || (self.page == Page::Preferences
                && self.preferences_section == PreferencesSection::PullRequests);
        let pr_interval = if pr_surface_open {
            PR_POLL_INTERVAL
        } else {
            PR_BACKGROUND_POLL_INTERVAL
        };
        let pr_roots = self.workspace_project_roots();
        let pr_age = now - self.last_pr_poll;
        let pr_due = focused && pr_age >= pr_interval.as_secs_f64();
        if should_refresh_pr(
            !self.pr_cache.loaded,
            pr_roots != self.last_pr_roots,
            focus_regained,
            pr_age,
            PR_FOCUS_REFRESH_SECS,
        ) || pr_due
        {
            self.last_pr_roots = pr_roots;
            self.refresh_pull_requests(&ctx);
            self.last_pr_poll = now;
        }
        if focused {
            ctx.request_repaint_after(pr_interval);
        }

        // While the Keyboard recorder is armed, the toggle is captured as a combo
        // instead of acting (preferences.md §4).
        let recording_shortcut =
            self.page == Page::Preferences && self.keyboard_prefs.recording.is_some();
        let toggle_preferences = !recording_shortcut
            && self.page != Page::Onboarding
            && action_pressed(&ctx, &self.keymap, Action::TogglePreferences);
        if toggle_preferences {
            self.toggle_preferences_page();
        }
        // The full pages show no other modal; first, for it to have `Esc`.
        if self.page != Page::Main && matches!(self.modal, Some(Modal::Quit)) {
            self.render_modals(ui, palette, &ctx);
        }
        // Full-window Preferences page (preferences.md §2): exclusive active zone —
        // the page replaces the 3 zones and the early return leaves the global
        // shortcuts inert, but destroys nothing: PTYs, git workers and central state
        // stay alive. `Esc` closes (effective on the next frame, the event never
        // reaches the other zones).
        if self.page == Page::Preferences {
            // The early return skips `poll_workers`; drain the PR runner here so the
            // "Pull Requests" section's source status updates and `in_flight` clears.
            self.poll_pr_runner();
            self.render_preferences(ui, palette, &ctx);
            self.sync_browser_views(&ctx);
            if let Some(log) = self.frame_log.as_mut() {
                log.end_frame("prefs");
            }
            return;
        }
        if self.page == Page::Onboarding {
            self.render_onboarding(ui, palette, &ctx);
            if let Some(action) = toast_overlay(&ctx, &palette, &mut self.toasts) {
                self.run_toast_action(action, &ctx);
            }
            self.sync_browser_views(&ctx);
            if let Some(log) = self.frame_log.as_mut() {
                log.end_frame("onboarding");
            }
            return;
        }
        let sidebars_were = self.sidebars;
        let keys = self.handle_keys(&ctx);
        self.poll_workers(&ctx);
        let actions = self.render_page(ui, palette, term_palette, &ctx, keys.toggle_graph);
        if let Some(link) = actions.open_link {
            self.open_link(link, &ctx);
        }
        self.render_modals(ui, palette, &ctx);
        // ⌘O converges here (and no longer upstream): a single site that imports **and**
        // persists — the keyboard import did not rewrite the prefs before M11-5.
        if actions.open_folder || keys.open_dialog {
            if let Some(paths) = rfd::FileDialog::new().pick_folders() {
                self.open_projects(Opening::Folders(paths), &ctx);
            }
        }
        // A folder dropped from Finder onto the empty-state central card imports it
        // like Open Folder. Gated to the empty workspace: with a repo open the
        // terminal owns the file drop (it pastes the path), so the two never compete.
        if self.workspace.is_empty() {
            let dropped: Vec<PathBuf> = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect()
            });
            if !dropped.is_empty() {
                self.open_projects(Opening::Folders(dropped), &ctx);
            }
        }
        // The gear toggles the Preferences page, rendered on the next frame by the
        // exclusive branch at the top of `ui()` (preferences.md §2).
        if actions.toggle_preferences {
            self.toggle_preferences_page();
            ctx.request_repaint();
        }
        if actions.set_up_with_agent {
            self.open_onboarding(&ctx);
        }
        self.flush_persistence(&ctx, sidebars_were);
        // Toasts (git.md §10): above everything, in all modes — a git action error
        // stays visible even outside the Graph view; a toast's action button is
        // carried out here (update.md §6, git.md §4).
        if let Some(action) = toast_overlay(&ctx, &palette, &mut self.toasts) {
            self.run_toast_action(action, &ctx);
        }
        self.finish_browser_import(&ctx);
        self.site_icons.receive(&ctx);
        self.page_shots.receive(&ctx);
        self.sync_browser_views(&ctx);
        if let Some(log) = self.frame_log.as_mut() {
            log.end_frame(match self.central_mode {
                CentralMode::Terminal => "term",
                CentralMode::Graph => "graph",
                CentralMode::Agents => "agents",
                CentralMode::PullRequests => "prs",
            });
        }
    }
}

/// Keyboard reads consumed later in the frame (M17-12).
struct FrameKeys {
    toggle_graph: bool,
    open_dialog: bool,
}

/// Page-render outcomes applied after the modals (M17-12).
struct PageActions {
    open_folder: bool,
    toggle_preferences: bool,
    /// The empty window's offer was taken (specs/onboarding.md §3).
    set_up_with_agent: bool,
    /// A terminal Cmd+click resolved to a link this frame (terminal.md §12),
    /// executed back in `ui()` where `self` is fully borrowed (toasts + editor).
    open_link: Option<LinkClick>,
}

/// A Cmd+clicked terminal link, with the agent card it came from in the Agents mode.
struct LinkClick {
    action: LinkAction,
    agent: Option<usize>,
}

fn rect(area: egui::Rect) -> Rect {
    Rect {
        x: area.min.x,
        y: area.min.y,
        w: area.width(),
        h: area.height(),
    }
}

/// The Dock icon of a bare binary, given at runtime. The
/// `.app` brings the same one: AppKit would only hold 9 MB more for it.
fn dock_icon(is_bundled: bool) -> egui::IconData {
    if is_bundled {
        return egui::IconData::default();
    }
    let png = include_bytes!("../../assets/brand/icons/icon-dock-512.png");
    let icon = image::load_from_memory(png)
        .expect("embedded icon PNG invalid")
        .into_rgba8();
    egui::IconData {
        width: icon.width(),
        height: icon.height(),
        rgba: icon.into_raw(),
    }
}

fn window_options() -> helm_window::Options {
    helm_window::Options {
        app_name: crate::support_dir::support_dir_name().to_owned(),
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 600.0])
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
            .with_icon(dock_icon(crate::support_dir::bundle_path().is_some())),
        geometry_file: crate::support_dir::support_file(WINDOW_GEOMETRY_FILE),
    }
}

/// Pin the event-loop thread (where `update`/rendering runs) to the highest
/// interactive QoS. Without it macOS schedules it at the default class, level
/// with the `claude` children: several streaming agents saturate the cores and
/// deschedule the UI thread mid-frame, the stutter felt while scrolling.
#[cfg(target_os = "macos")]
fn raise_ui_thread_priority() {
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0);
    }
}

/// Window-gesture tools (Swish…) decide "is the cursor on a titlebar?" through
/// the Accessibility API, where the egui-drawn header is plain content: only
/// the native band (MACOS_TITLEBAR_INSET, 28 pt) qualifies. A bottom titlebar
/// accessory grows that AX zone to the full visual header (TITLEBAR_HEIGHT)
/// without changing rendering or mouse routing.
#[cfg(target_os = "macos")]
mod titlebar {
    use objc2::rc::{Allocated, Retained};
    use objc2::{declare_class, msg_send_id, mutability, ClassType, DeclaredClass};
    use objc2_app_kit::{
        NSLayoutAttribute, NSResponder, NSTitlebarAccessoryViewController, NSView, NSWindowButton,
    };
    use objc2_foundation::{MainThreadMarker, NSObject, NSPoint, NSRect, NSSize};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    declare_class!(
        struct PassThroughView;

        unsafe impl ClassType for PassThroughView {
            #[inherits(NSResponder, NSObject)]
            type Super = NSView;
            type Mutability = mutability::MainThreadOnly;
            const NAME: &'static str = "HelmTitlebarPassThroughView";
        }

        impl DeclaredClass for PassThroughView {}

        unsafe impl PassThroughView {
            #[method_id(initWithFrame:)]
            fn init_with_frame(this: Allocated<Self>, frame: NSRect) -> Option<Retained<Self>> {
                let this = this.set_ivars(());
                unsafe { msg_send_id![super(this), initWithFrame: frame] }
            }

            // Mouse-invisible: clicks in the strip keep reaching the egui
            // header below; only the accessibility geometry grows.
            #[method_id(hitTest:)]
            fn hit_test(&self, _point: NSPoint) -> Option<Retained<NSView>> {
                None
            }
        }
    );

    /// Height of the strip below the native 28 pt band, up to the bottom of the
    /// egui-drawn header.
    fn extra_height() -> f64 {
        f64::from(crate::ui::TITLEBAR_HEIGHT - crate::ui::MACOS_TITLEBAR_INSET)
    }

    fn nswindow(source: &impl HasWindowHandle) -> Option<Retained<objc2_app_kit::NSWindow>> {
        let RawWindowHandle::AppKit(appkit) = source.window_handle().ok()?.as_raw() else {
            return None;
        };
        let view = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
        view.window()
    }

    pub(super) fn extend_native_titlebar(frame: &helm_window::Frame) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Some(window) = nswindow(frame) else {
            return;
        };

        let strip = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, extra_height()));
        let accessory: Retained<PassThroughView> =
            unsafe { msg_send_id![mtm.alloc(), initWithFrame: strip] };
        let controller = unsafe { NSTitlebarAccessoryViewController::init(mtm.alloc()) };
        unsafe {
            controller.setView(&accessory);
            controller.setLayoutAttribute(NSLayoutAttribute::Bottom);
            window.addTitlebarAccessoryViewController(&controller);
        }
    }

    /// AppKit lays the lights out for its own 28 pt band, again on every resize.
    pub(super) fn center_traffic_lights(frame: &helm_window::Frame) {
        let Some(window) = nswindow(frame) else {
            return;
        };
        let line = window.frame().size.height - f64::from(crate::ui::TITLE_LINE_Y);
        for kind in [
            NSWindowButton::NSWindowCloseButton,
            NSWindowButton::NSWindowMiniaturizeButton,
            NSWindowButton::NSWindowZoomButton,
        ] {
            let Some(light) = window.standardWindowButton(kind) else {
                continue;
            };
            let Some(band) = (unsafe { light.superview() }) else {
                continue;
            };
            let mut place = light.frame();
            let center = place.origin.y + place.size.height / 2.0;
            let seen = unsafe { band.convertPoint_toView(NSPoint::new(0.0, center), None) };
            let drop = seen.y - line;
            if drop.abs() > 0.5 {
                place.origin.y -= drop;
                unsafe { light.setFrameOrigin(place.origin) };
            }
        }
    }

    /// The fullscreen reveal band (cursor at the top of the screen) includes
    /// titlebar accessories and draws them on the opaque system bar — the strip
    /// must disappear there and come back windowed. AppKit also stretches the
    /// accessory view during the transition, so its height is re-pinned on the
    /// way back.
    pub(super) fn sync_fullscreen(frame: &helm_window::Frame, fullscreen: bool) {
        let Some(window) = nswindow(frame) else {
            return;
        };
        let controllers = unsafe { window.titlebarAccessoryViewControllers() };
        let Some(controller) = (unsafe { controllers.firstObject() }) else {
            return;
        };
        unsafe {
            controller.setHidden(fullscreen);
            if !fullscreen {
                let view = controller.view();
                let width = view.frame().size.width;
                view.setFrameSize(NSSize::new(width, extra_height()));
            }
        }
    }
}

/// Finder and the Dock launch a `.app` with launchd's minimal PATH
/// (`/usr/bin:/bin:/usr/sbin:/sbin`), which omits Homebrew and the user-installed
/// CLIs we shell out to — the AI providers (`claude`, `codex`, `opencode`) and a
/// Homebrew `git`. The login shell is the only place the user's real PATH is
/// defined, so the bundled app adopts it once at startup; a terminal launch
/// already inherits the right PATH and skips this.
#[cfg(target_os = "macos")]
fn import_login_shell_path() {
    // Canonicalized: macOS hands back the exec path with its symlinks intact,
    // and the installed CLI is a symlink into the bundle (see support_dir::bundle_path).
    let in_bundle = std::env::current_exe()
        .map(|exe| exe_in_app_bundle(&exe.canonicalize().unwrap_or(exe)))
        .unwrap_or(false);
    if !in_bundle {
        return;
    }
    if let Some(path) = login_shell_path() {
        std::env::set_var("PATH", path);
    }
}

/// On any failure the inherited PATH stays.
#[cfg(target_os = "macos")]
fn login_shell_path() -> Option<String> {
    let path = crate::terminal::pty::login_shell_output("printf %s \"$PATH\"")?;
    let path = path.trim();
    (!path.is_empty()).then(|| path.to_owned())
}

/// True when the running executable lives inside a `…/Foo.app/…` bundle (Finder /
/// Dock launch) rather than a bare `cargo run` / dev binary.
#[cfg(target_os = "macos")]
fn exe_in_app_bundle(exe: &Path) -> bool {
    exe.ancestors()
        .any(|dir| dir.extension().is_some_and(|ext| ext == "app"))
}

/// `open_url` is the dev/test injection of a startup target (specs/cli.md §5);
/// a bundled launch receives the same URL through the Apple Event handler.
pub fn run(open_url: Option<String>) -> Result<(), helm_window::Error> {
    // Before anything touches the prefs: a second instance would rewrite the
    // whole TOML and erase the running one's workspace (specs/cli.md §6).
    let Some(_instance) = crate::cli::acquire_instance_lock() else {
        if !crate::cli::activate_running_instance() {
            eprintln!("helm: another instance already holds the lock — nothing started");
        }
        return Ok(());
    };
    #[cfg(target_os = "macos")]
    import_login_shell_path();
    #[cfg(target_os = "macos")]
    raise_ui_thread_priority();
    // Installed before the event loop runs: on a cold launch the URL that caused
    // the launch is delivered as soon as the loop starts.
    url_scheme::install_handler();
    if let Some(url) = open_url.as_deref() {
        url_scheme::push_url(url);
    }
    // Control socket (specs/cli.md §9): bound after the instance lock, which has
    // just proved that any socket file left in the support dir is a leftover.
    crate::ipc::server::serve();
    crate::syntax::warm_up();
    if let Ok(helm_exe) = std::env::current_exe() {
        if let Err(err) = crate::claude_plugin::install(&crate::claude_plugin::dir(), &helm_exe) {
            eprintln!("helm: cannot write the Claude plugin: {err}");
        }
    }
    let opencode_plugin = crate::conversation::opencode::plugin::dir();
    if let Err(err) = crate::conversation::opencode::plugin::install(&opencode_plugin) {
        eprintln!("helm: cannot write the opencode plugin: {err}");
    }
    crate::claude_hooks::remove_earlier_files();
    helm_window::run(window_options(), |ctx, frame| {
        #[cfg(target_os = "macos")]
        titlebar::extend_native_titlebar(frame);
        // After NSApplication exists: the authorization prompt needs a
        // running app to attach to.
        crate::notify::install();
        url_scheme::arm(ctx);
        crate::ipc::server::arm(ctx);
        theme::install_fonts(ctx);
        crate::ui::emoji::install(ctx);
        let mut prefs = Prefs::load();
        let earlier_hooked = std::mem::take(&mut prefs.hooked_claude_configs);
        if prefs.purge_missing_repos() || !earlier_hooked.is_empty() {
            if let Err(err) = prefs.save() {
                eprintln!("helm: cannot save purged prefs: {err}");
            }
        }
        let mut app = HelmApp::from_prefs(prefs);
        app.clear_earlier_claude_hooks(&earlier_hooked);
        #[cfg(target_os = "macos")]
        {
            let ctx = ctx.clone();
            app.web_engine =
                crate::browser::webkit::WebKitEngine::attach(frame, move || ctx.request_repaint())
                    .map(|engine| Box::new(engine) as Box<dyn crate::browser::WebEngine>);
        }
        app.prefs_path = crate::persistence::prefs_path();
        app.phone_devices = crate::remote::devices::PairedDevices::load();
        app.browser_library = crate::browser::library::LibraryStore::load();
        app.site_icons = site_icons::SiteIcons::load(ctx);
        app.page_shots = page_shots::PageShots::load(ctx, &app.browser_library.library);
        app.shell_aliases.reload_in_background();
        app.agents_place = onboarding::AgentsPlace::of_user();
        app.conversations = crate::conversation::store::Conversations::new(
            crate::support_dir::support_file(CONVERSATIONS_DIR),
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default(),
        );
        app.conversations.purge_journal();
        app.switches = crate::host::switches::Switches::new(
            app.hosted.clone(),
            crate::host::kept::KeptSessions::of_this_mac(),
        );
        app.find_hosted_sessions(ctx);
        app.workflows = workflow::windowed_runner(ctx);
        crate::ipc::server::arm_sinks(crate::ipc::server::Sinks {
            workflows: app.workflows.clone(),
            conversations: app.conversations.clone(),
            children: app.children.clone(),
            hosted: app.hosted.clone(),
        });
        app.run_group_sync(ctx);
        Box::new(app)
    })
}

/// A chat's image, read from its folder wherever it is: the chat shows what Claude
/// and the user named (conversation.md §14).
fn chat_image_request(
    url: &str,
    scheme: &str,
) -> Option<crate::pull_requests::runner::PrReviewRequest> {
    let path = Path::new(url.strip_prefix(scheme)?);
    Some(crate::pull_requests::runner::PrReviewRequest::LocalImage {
        url: url.to_owned(),
        root: path.parent()?.to_owned(),
        relative: path.file_name()?.to_str()?.to_owned(),
    })
}

#[cfg(test)]
mod tests;
