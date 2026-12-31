//! Rendering for the Pull Requests cockpit (pull-requests.md §5/§11). Two states:
//! a **browse** list of the workspace PRs grouped **To review** then **Mine**, and
//! — once a row is opened — a **review** surface: the center area holds the open
//! file's read-only diff, or the PR detail (compact header, author, body, checks,
//! conversation and PR-level Open / Checkout actions) when no file is selected; a
//! changed-files rail on the right carries the file list and the composer (so
//! collapsing the rail from the title bar hides the review apparatus). Pure
//! `fn(&mut egui::Ui, …)`: the app owns the cache, the selection, the fetched
//! detail/diff and the persisted rail width, and consumes the returned intents.

use lucide_icons::Icon;
use std::collections::{BTreeSet, HashMap, HashSet};

use crate::agent_watch::AgentBadge;
use crate::git::commit_detail::CommitFile;
use crate::git::diff::{FileDiff, LineOrigin};
use crate::git::file_tree::{self, TreeRow};
use crate::pull_requests::changed_path::is_test_path;
use crate::pull_requests::minor_changes::MinorChanges;
use crate::pull_requests::model::{
    hunk_snippet, ActionGroup, Checks, InboxHidden, LocalState, PrComment, PrCommit, PrDetail,
    PrRole, PrState, PullRequest, Review, ReviewVerdict, RowAction, SnippetKind, SnippetLine,
    StackRow,
};
use crate::review::{FileComments, ForgeAnchor, ForgeThreads, ReviewIntent};
use crate::theme::{Palette, PILL_SIZE, RADIUS_BUTTON, SECTION_TITLE_SIZE};
use crate::ui::detail::{author_avatar, author_avatar_small, code_band, code_snippet, AVATAR_SIZE};
use crate::ui::diff_view::{
    reply_editor, reply_pill, resolve_pill, BandDisplay, ConversationEdit, DiffLayout, DiffReview,
    DiffViewState, ReplyEdit, EDITOR_BAR_HEIGHT, EDITOR_PAD_X, EDITOR_PAD_Y, EDITOR_RADIUS,
    EDITOR_TEXT_SIZE, REPLY_LABELS,
};
use crate::ui::file_list::{self, file_row, row_separator, FileRow, FileViewMode};
use crate::ui::markdown::{
    markdown, md_image_viewer, DOCUMENT_MEASURE, MD_CODE_SIZE, READING_TEXT_SIZE,
};
use crate::ui::picker::{Choice, PickMany, PickOne, Toggle};
use crate::ui::search_field::SearchField;
use crate::ui::segmented::segmented;
use crate::ui::spinner::Spinner;
use crate::ui::{clickable, paint_icon, with_alpha, SECTION_TOP_MARGIN};

/// Review-surface split bounds: the changed-files rail and the diff each keep a
/// floor; the persisted rail width is clamped between them.
const RAIL_MIN_WIDTH: f32 = 260.0;
const DIFF_MIN_WIDTH: f32 = 420.0;

const DETAIL_HEADER_TITLE_SIZE: f32 = 16.0;
const DETAIL_HEADER_SUBTITLE_SIZE: f32 = 12.5;
const DETAIL_ACTION_HEIGHT: f32 = 30.0;

/// The review surface's full-width header (pull-requests.md §11): identity + actions,
/// the branch/author line, then the tab bar.
const REVIEW_HEADER_ROW1: f32 = 44.0;
const REVIEW_HEADER_ROW2: f32 = 28.0;
const REVIEW_HEADER_ROW3: f32 = 36.0;
const REVIEW_HEADER_HEIGHT: f32 = REVIEW_HEADER_ROW1 + REVIEW_HEADER_ROW2 + REVIEW_HEADER_ROW3;
const SUB_AVATAR: f32 = 18.0;
const VERDICT_ROW_HEIGHT: f32 = 30.0;
const VERDICT_ROW_GAP: f32 = 2.0;
const VERDICT_PAD_X: f32 = 10.0;
const VERDICT_DOT: f32 = 7.0;
const VERDICT_DOT_CORE: f32 = 2.5;
const VERDICT_LABEL_GAP: f32 = 9.0;
const RAIL_REVIEWER_AVATAR: f32 = 28.0;
const RAIL_REVIEWER_NAME_SIZE: f32 = 14.0;
const RAIL_REVIEWER_STATE_SIZE: f32 = 13.0;

/// Files-tab geometry (pull-requests.md §11): the toolbar strip over the diff and
/// the widths of its two controls.
const DIFF_TOOLBAR_HEIGHT: f32 = 42.0;
const COMMIT_SCOPE_W: f32 = 240.0;
const THREAD_NAV_W: f32 = 168.0;

const ROW_HEIGHT: f32 = 72.0;
const GROUP_HEADER_HEIGHT: f32 = 46.0;
const PAD_X: f32 = 16.0;
const PANEL_PAD_X: f32 = 18.0;
const PANEL_PAD_Y: f32 = 14.0;
/// Bound of the Conversation tab's column (§11): the description's lines fill it.
const CONV_COLUMN_MAX: f32 = DOCUMENT_MEASURE + 2.0 * PANEL_PAD_X;
/// The metadata rail of the Conversation tab (§11): it trails the conversation column
/// across the gutter rather than clinging to the pane's right edge, so the two stay one
/// block instead of drifting into two islands on a wide window. It stands down when the
/// conversation would be left below `CONV_COLUMN_MIN`.
const CONV_RAIL_WIDTH: f32 = 300.0;
const CONV_RAIL_GUTTER: f32 = 32.0;
const CONV_COLUMN_MIN: f32 = 520.0;
/// How far into the gutter the conversation's scroll area reaches, so the bar egui
/// floats against its right edge sits clear of the cards — wide enough that the bar
/// expanded on hover (10px, 4px off the edge) still clears them.
const SCROLL_LANE: f32 = 16.0;

const TITLE_SIZE: f32 = 14.0;
const META_SIZE: f32 = 12.0;
const CHIP_SIZE: f32 = 11.5;
const HEADER_SIZE: f32 = 11.0;
const STATE_ICON: f32 = 16.0;
const STATUS_ICON: f32 = 15.0;
const COUNT_BADGE_SIZE: f32 = 11.0;

/// Browse-list page header (pull-requests.md §5): the title + search + controls
/// strip, then the tab bar beneath it.
const PAGE_HEADER_HEIGHT: f32 = 52.0;
const LIST_TABS_HEIGHT: f32 = 38.0;
const PAGE_TITLE_SIZE: f32 = 20.0;
/// Height of the header's outlined controls (search, Filters, Priority, Refresh).
const CTRL_HEIGHT: f32 = 30.0;
const FILTER_BTN_W: f32 = 104.0;
const SORT_BTN_W: f32 = 154.0;
const REFRESH_BTN_W: f32 = 96.0;
const SEARCH_MAX_W: f32 = 340.0;
const TAB_PAD_X: f32 = 12.0;

/// Row geometry for the browse list (pull-requests.md §5). The right-hand data
/// cluster is laid out from the right edge; the title column takes what is left.
const ROW_AVATAR: f32 = 32.0;
const COL_COMMENTS_W: f32 = 50.0;
const MERGE_BTN_W: f32 = 90.0;
const MERGE_BTN_H: f32 = 28.0;
const ROW_ICON_BTN: f32 = 28.0;
const ACTION_PAD_X: f32 = 12.0;
const ACTION_ICON_GAP: f32 = 5.0;
const SPLIT_CHEVRON_W: f32 = 24.0;
const CARD_RADIUS: u8 = 10;
/// The row's reviewer avatars: larger than the review detail's `REVIEWER_AVATAR`,
/// since the list is read at arm's length and a verdict has to register at a glance.
const ROW_REVIEWER_AVATAR: f32 = 28.0;
/// Pitch of the row's reviewer cluster. Its own, not the review detail's tighter
/// `REVIEWER_OVERLAP`: here each avatar also carries a verdict badge on the slice its
/// neighbour laps, so the discs need to stand further apart to stay legible.
const ROW_REVIEWER_STEP: f32 = 24.0;
/// Room the row reserves for the cluster: `REVIEWER_MAX` avatars plus the overflow
/// disc. Fixed, so the clusters line up down the list however many reviewers a row has.
const COL_REVIEWERS_W: f32 = ROW_REVIEWER_AVATAR + 3.0 * ROW_REVIEWER_STEP;
/// Radius of the verdict badge riding a reviewer avatar's top-right corner.
const VERDICT_BADGE_R: f32 = 6.5;
/// Reading measure of the list column: past this the rows stop being scannable, the
/// eye having to travel from a title on the far left to its avatar on the far right.
const LIST_MAX_WIDTH: f32 = 1280.0;
/// A band's rows sit in bordered blocks — one per stack, one for everything loose
/// (pull-requests.md §5) — so a stack reads as a unit rather than as neighbours.
const LIST_BLOCK_RADIUS: u8 = 8;
const LIST_BLOCK_GAP: f32 = 14.0;
const STACK_HEADER_HEIGHT: f32 = 42.0;
/// The row's leading column: the state glyph for a loose PR, the spine and its
/// numbered badge for a stacked one.
const ROW_GUTTER: f32 = 34.0;
const STACK_BADGE: f32 = 19.0;
const ROW_COL_GAP: f32 = 12.0;
const ROW_PAD_R: f32 = 16.0;
const LIST_TITLE_SIZE: f32 = 15.5;
const KEY_SIZE: f32 = 13.0;
/// Half the pitch between a row's title and meta lines.
const ROW_LINE_STEP: f32 = 10.5;
/// Text scale of a row's second line and of the list's chips — its own step, a point
/// over the `CHIP_SIZE` / `COUNT_BADGE_SIZE` the review surface uses: the browse list
/// is scanned at arm's length, not leant into like a diff.
const LIST_META_SIZE: f32 = 13.0;
const LIST_MONO_SIZE: f32 = 12.5;
const REVIEWER_AVATAR: f32 = 22.0;
const REVIEWER_OVERLAP: f32 = 8.0;
const REVIEWER_MAX: usize = 3;

/// Lines of code previewed atop an inline-comment card (pull-requests.md §5).
const INLINE_SNIPPET_LINES: usize = 8;
const COMPOSER_BAR_HEIGHT: f32 = 40.0;
const COMPOSER_PAD_X: f32 = 12.0;
const COMPOSER_PAD_Y: f32 = 10.0;
/// Gutter of a thread's block — the padding its body and its action bar both sit on.
const BLOCK_PAD: i8 = 16;
/// Text scale of the conversation card: the canvas's own 15 / 13.5 / 12.5 steps, a
/// notch above the browse list's metrics — a thread is prose to read, not a table to
/// scan, and the list's 11–12pt ink was not legible at arm's length.
const CONV_TITLE_SIZE: f32 = 17.0;
const CONV_HEADER_HEIGHT: f32 = 30.0;
const CONV_AUTHOR_SIZE: f32 = 14.0;
const CONV_META_SIZE: f32 = 12.5;
const CONV_MONO_SIZE: f32 = 12.5;
/// The resolved block: its summary header, one folded row per thread, the indent those
/// rows and their opened bodies share, and the participants' avatar stack.
const RESOLVED_HEADER_HEIGHT: f32 = 42.0;
const RESOLVED_ROW_HEIGHT: f32 = 62.0;
const RESOLVED_ROW_INDENT: f32 = 36.0;
const RESOLVED_AVATAR: f32 = 20.0;
const RESOLVED_AVATAR_MAX: usize = 3;

/// Vertical rhythm for the comment cards (pull-requests.md §11): one small scale so the
/// conversation and inline threads breathe on the same beat instead of ad-hoc gaps.
const GAP_XS: f32 = 4.0;
const GAP_SM: f32 = 8.0;
/// Air between two file bands in the Files column. The header strip's own rules do
/// the separating, so this is breathing room, not a boundary (pull-requests.md §11).
const BAND_GAP: f32 = 10.0;
const GAP_MD: f32 = 12.0;
const GAP_LG: f32 = 20.0;
/// Between the description, the threads and the composer.
const SECTION_GAP: f32 = 28.0;
/// The row naming the file a thread hangs on.
const THREAD_ANCHOR_HEIGHT: f32 = 38.0;
/// Under it, the folder is left out rather than cut to a few letters.
const MIN_FOLDER_WIDTH: f32 = 60.0;
/// Gap between a comment's avatar gutter and its text column (§11).
const AVATAR_GUTTER_GAP: f32 = 10.0;

const AVATAR_GAP: f32 = 9.0;

/// Which commit band row a click in the review rail targeted (per-commit diff: T5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitSelection {
    /// The "All commits" row — the cumulative three-dot diff.
    All,
    /// A single commit by its full sha — its `commit^..commit` delta.
    Commit(String),
}

/// The PR an agent action is about: a list row, or the one open in the review surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrTarget {
    Row(usize),
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentTask {
    Review,
    AddressComments,
}

/// A request to hand a PR to an agent (pull-requests.md §12). `agent` names one of the
/// table, `None` the configured one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentLaunch {
    pub target: PrTarget,
    pub task: AgentTask,
    pub agent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentAction {
    Launch(AgentLaunch),
    /// Jump to the agent running in the PR's worktree.
    Open(PrTarget),
    EditPrompt,
}

/// What the workspace holds for the listed PRs (pull-requests.md §12).
#[derive(Default)]
pub struct PrWorkspaceView<'a> {
    /// Per PR, in `prs` order.
    pub local: &'a [LocalState],
    /// Agents a review can go to, the configured one first.
    pub review_agents: &'a [String],
}

impl PrWorkspaceView<'_> {
    fn local_of(&self, idx: usize) -> LocalState {
        self.local.get(idx).copied().unwrap_or_default()
    }
}

/// What a click on the cockpit targeted. Collected into one struct and returned
/// each frame; every field is an independent `Option`, mirroring
/// `AgentsPageAction`.
#[derive(Default)]
pub struct PullRequestsPageAction {
    /// A list row was clicked: the app opens it in the review surface.
    pub select: Option<usize>,
    /// **Open in browser** was clicked: the app opens this PR's URL.
    pub open_url: Option<String>,
    /// **Checkout** was clicked in the review surface: the app brings the open
    /// PR's branch up as a worktree (pull-requests.md §7), resolved from the open
    /// review (not a list index, which a concurrent refresh could have shifted).
    pub checkout: bool,
    /// The review surface's **Back** (or `Esc` with no file open) was hit: return
    /// to the list.
    pub back: bool,
    /// The open file's **Close** (or `Esc` over its diff) was hit: drop the file
    /// selection, returning the diff area to its "select a file" placeholder
    /// without leaving the review surface.
    pub close_file: bool,
    /// A changed-file row was clicked in the review rail: load its diff.
    pub select_file: Option<usize>,
    /// **Hide minor changes** was clicked in the rail.
    pub toggle_minor_changes: bool,
    /// A commit band row was clicked: switch the diff range to that commit (or back
    /// to "All commits").
    pub select_commit: Option<CommitSelection>,
    /// An inline-comment card in the center was clicked: open its file (the changed-
    /// file index) and, when known, scroll the diff to its new-side line (§5).
    pub open_inline_comment: Option<(usize, Option<u32>)>,
    /// The rail/diff split was dragged: the app stores and persists the new width.
    pub set_detail_width: Option<f32>,
    /// Flat ⇄ tree view for the changed-files rail. Shared with the Git sidebar
    /// and commit detail via `Prefs.git_file_view`.
    pub set_file_view: Option<FileViewMode>,
    /// Unified ⇄ side-by-side switch of the diff bands, shared with every diff via
    /// `Prefs.diff_layout`.
    pub set_diff_layout: Option<DiffLayout>,
    /// Draft-review actions the embedded diff raised (save / delete a line note,
    /// send to agent) — the app applies them to the PR's draft store (§11).
    pub review_intents: Vec<ReviewIntent>,
    /// **Submit review** in the composer was clicked: the app posts the draft
    /// comments + verdict + summary to the forge (§11).
    pub submit_review: bool,
    /// The list header's **Refresh** button was clicked: re-fetch the workspace PRs.
    pub refresh: bool,
    /// **Merge** was clicked on a ready-to-merge list row: the app merges that PR on
    /// the forge after confirmation (pull-requests.md §5).
    pub merge: Option<usize>,
    /// **Merge** was clicked in the review surface header — the open PR (§11).
    pub merge_open: bool,
    /// **Hide from Inbox** / **Show in Inbox** was picked in a list row's context
    /// menu: the app flips that PR in the persisted set (pull-requests.md §5).
    pub toggle_inbox_hidden: Option<usize>,
    pub agent: Option<AgentAction>,
    /// **Open worktree** on a list row (pull-requests.md §7).
    pub open_worktree: Option<usize>,
}

/// Per-source banners for the browse list (pull-requests.md §5): each forge's
/// one-line unavailability hint (`None` when usable, so the other source still
/// lists), whether the workspace has no recognized-forge repo at all, and whether
/// a fetch is in flight — the latter drives the loader instead of the empty state
/// (the cold cache reads `Absent`/`Absent`, indistinguishable from "no repos").
#[derive(Default)]
pub struct PrSourceHints<'a> {
    pub github: Option<&'a str>,
    pub bitbucket: Option<&'a str>,
    pub no_repos: bool,
    pub loading: bool,
    /// Unix seconds of the last landed fetch, for the header's age note beside
    /// **Refresh**; `None` before the first one.
    pub refreshed_at: Option<i64>,
}

/// Everything the review surface renders for the open PR. The app owns the state;
/// this is the per-frame borrow it hands the view (diff scroll state is `&mut` so
/// the view can record it). Loading/error flags drive the placeholders.
pub struct PrReviewView<'a> {
    pub pr: &'a PullRequest,
    pub detail: Option<&'a PrDetail>,
    /// The forge detail (body/comments/checks/commits) is still in flight — the
    /// center shows a loader rather than the (empty, misleading) detail sections.
    pub detail_loading: bool,
    /// The PR itself is in, its comments (and commits) still on their way — the
    /// conversation card shows a loader under whatever threads it already has.
    pub comments_loading: bool,
    pub detail_error: Option<&'a str>,
    pub files: &'a [CommitFile],
    pub files_loading: bool,
    pub files_error: Option<&'a str>,
    pub selected_file: Option<usize>,
    pub minor_changes: &'a MinorChanges,
    /// The PR's commits (oldest-first) for the rail's commit band; empty until the
    /// detail loads. `selected_commit` is the chosen commit's sha, or `None` for the
    /// cumulative "All commits" range (per-commit diff: T5).
    pub commits: &'a [PrCommit],
    pub selected_commit: Option<&'a str>,
    /// The diff of each changed file, in `files` order — `None` while it is still in
    /// flight. The Files tab stacks them all in one column (pull-requests.md §11).
    pub diffs: Vec<Option<&'a FileDiff>>,
    /// The hunks of each changed file judged minor, in `files` order; empty while the
    /// range on screen is not the one they were judged in.
    pub minor_hunks: Vec<Option<&'a BTreeSet<usize>>>,
    /// Per-file fetch failures, in `files` order: one band reports its own error
    /// while the rest of the column renders.
    pub diff_errors: Vec<Option<&'a str>>,
    /// Local diffs for the current range's files that carry an inline comment, so the
    /// center inline cards render a code preview even when the file isn't open — the
    /// Bitbucket case, which has no forge `diff_hunk` (pull-requests.md §5).
    pub comment_diffs: Vec<&'a FileDiff>,
    /// One-shot file the column must bring into view (a rail click, or opening an
    /// inline comment). Cleared by the view once it has scrolled to that band.
    pub scroll_to_file: &'a mut Option<usize>,
    /// Render state **per file** — a `DiffViewState` caches one file's highlighting
    /// and holds its open editors, and the column draws every file at once.
    pub file_views: &'a mut HashMap<String, DiffViewState>,
    /// The conversation tab's own state (its reply / comment composers).
    pub diff_view: &'a mut DiffViewState,
    /// Comments already posted on the PR, anchored per line (read-only).
    pub existing: &'a ForgeThreads,
    /// The user's in-progress forge review comments for this PR — the `Submit
    /// review` pool, posted to GitHub / Bitbucket (editable in the diff).
    pub draft: &'a FileComments,
    /// The user's in-progress agent notes for this PR — the `Send to …` pool, kept
    /// apart from `draft` so forge comments are never forced through the agent.
    pub agent_notes: &'a FileComments,
    /// The agent CLI label shown on the diff's **Send to …** review pill.
    pub agent: &'a str,
    /// What the workspace holds for this PR (pull-requests.md §12).
    pub local: LocalState,
    /// Composer state (pull-requests.md §11): the chosen verdict and the summary
    /// the view edits in place, plus the in-flight flag and the last post error.
    pub verdict: &'a mut ReviewVerdict,
    pub summary: &'a mut String,
    pub posting: bool,
    pub post_error: Option<&'a str>,
    /// Current user's display name for the conversation composer avatar (§11), or
    /// `None` before the forge identity resolves — then the avatar is a plain dot.
    pub current_user: Option<&'a str>,
    /// Row layout of the diff bands (git.md §4).
    pub diff_layout: DiffLayout,
}

/// What **Hide minor changes** puts away, never something somebody commented.
impl PrReviewView<'_> {
    fn is_minor_file(&self, idx: usize) -> bool {
        self.files.get(idx).is_some_and(|file| {
            self.minor_changes.has_file(&file.path) && !self.is_commented(&file.path)
        })
    }

    fn is_commented(&self, path: &str) -> bool {
        let posted = self.detail.is_some_and(|detail| {
            detail
                .comments
                .iter()
                .any(|c| c.path.as_deref() == Some(path))
        });
        posted || self.draft.contains_key(path) || self.agent_notes.contains_key(path)
    }

    fn minor_hunks_of(&self, idx: usize) -> BTreeSet<usize> {
        let judged = self.minor_hunks.get(idx).copied().flatten();
        let diff = self.diffs.get(idx).copied().flatten();
        let (Some(judged), Some(diff)) = (judged, diff) else {
            return BTreeSet::new();
        };
        let anchors = self.comment_anchors(&diff.path);
        judged
            .iter()
            .copied()
            .filter(|&hunk| {
                diff.hunks.get(hunk).is_some_and(|hunk| {
                    !anchors
                        .iter()
                        .any(|&(old, new)| hunk.holds_anchor(old, new))
                })
            })
            .collect()
    }

    fn comment_anchors(&self, path: &str) -> Vec<ForgeAnchor> {
        let posted = self
            .existing
            .get(path)
            .into_iter()
            .flat_map(|file| file.keys());
        let notes = [self.draft, self.agent_notes]
            .into_iter()
            .filter_map(|pool| pool.get(path))
            .flatten()
            .map(|note| (note.old_lineno, note.new_lineno));
        posted.copied().chain(notes).collect()
    }
}

/// The cockpit page. `review` switches the surface: `None` ⇒ the browse list;
/// `Some` ⇒ the full-width review surface for the open PR (its diff/detail are
/// loaded lazily by the app, shown via placeholders until they land).
#[allow(clippy::too_many_arguments)]
pub fn pull_requests_page(
    ui: &mut egui::Ui,
    palette: &Palette,
    prs: &[PullRequest],
    workspace: &PrWorkspaceView<'_>,
    inbox_hidden: &InboxHidden,
    selected: Option<usize>,
    hints: &PrSourceHints<'_>,
    review: Option<&mut PrReviewView<'_>>,
    rail_width: f32,
    rail_collapsed: bool,
    file_view: FileViewMode,
) -> PullRequestsPageAction {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0, palette.bg_canvas);
    let mut action = PullRequestsPageAction::default();

    match review {
        Some(review) => {
            let slide = back_slide(ui);
            // Mid-slide both surfaces are on their way somewhere: neither answers a
            // click, and the review must not start a second slide out of the first.
            let mut sink = PullRequestsPageAction::default();
            if slide.is_some() {
                // The list is already underneath, at rest: the review uncovers the page
                // it is going home to rather than cutting to it.
                render_list(
                    ui,
                    palette,
                    prs,
                    workspace,
                    inbox_hidden,
                    selected,
                    hints,
                    rect,
                    &mut PullRequestsPageAction::default(),
                );
            }
            let shift = slide.map_or(0.0, |eased| eased * rect.width());
            let surface = rect.translate(egui::vec2(shift, 0.0));
            if shift > 0.0 {
                // Both surfaces sit on `bg_canvas`, so without an edge of its own the
                // review would slide off as a seam nobody can see.
                slide_edge(ui, palette, surface);
            }
            render_review(
                ui,
                palette,
                review,
                surface,
                rail_width,
                rail_collapsed,
                file_view,
                if slide.is_some() {
                    &mut sink
                } else {
                    &mut action
                },
            );
            let requested = slide.is_none() && std::mem::take(&mut action.back);
            action.back = advance_back_slide(ui, slide, requested);
        }
        // The browse list owns the central area like the Agents dashboard.
        None => {
            // Home: nothing is sliding, and a slide left behind by a surface that went
            // away some other way must not fire the next time a PR opens.
            ui.data_mut(|d| d.remove_temp::<f64>(back_slide_id()));
            let body = ui.available_rect_before_wrap();
            render_list(
                ui,
                palette,
                prs,
                workspace,
                inbox_hidden,
                selected,
                hints,
                body,
                &mut action,
            );
        }
    }
    action
}

/// How long the review takes to slide off to the right on its way back to the list.
const BACK_SLIDE_SECS: f64 = 0.22;

fn back_slide_id() -> egui::Id {
    egui::Id::new("pr_back_slide")
}

/// Progress of a running back-slide, eased out — `None` when the review is at rest.
fn back_slide(ui: &egui::Ui) -> Option<f32> {
    let started: f64 = ui.data(|d| d.get_temp(back_slide_id()))?;
    let now = ui.input(|i| i.time);
    let t = (((now - started) / BACK_SLIDE_SECS) as f32).clamp(0.0, 1.0);
    Some(1.0 - (1.0 - t).powi(3))
}

/// Start, keep or land the back-slide. Returns whether the app should leave the review
/// **now** — only once the surface has finished travelling, so the list it lands on is
/// the one that was already showing underneath.
fn advance_back_slide(ui: &egui::Ui, slide: Option<f32>, requested: bool) -> bool {
    match slide {
        Some(eased) if eased >= 1.0 => {
            ui.data_mut(|d| d.remove_temp::<f64>(back_slide_id()));
            true
        }
        Some(_) => {
            ui.ctx().request_repaint();
            false
        }
        None => {
            if requested {
                let now = ui.input(|i| i.time);
                ui.data_mut(|d| d.insert_temp(back_slide_id(), now));
                ui.ctx().request_repaint();
            }
            false
        }
    }
}

/// The leaving surface's left edge: a hairline over a short shadow, so it reads as a
/// panel travelling over the list rather than as a redraw.
fn slide_edge(ui: &egui::Ui, palette: &Palette, surface: egui::Rect) {
    const DEPTH: f32 = 18.0;
    const STEPS: usize = 6;
    let painter = ui.painter();
    let band_w = DEPTH / STEPS as f32;
    for step in 0..STEPS {
        let t = (step as f32 + 1.0) / STEPS as f32;
        let x = surface.left() - DEPTH + band_w * step as f32;
        let band = egui::Rect::from_x_y_ranges(egui::Rangef::new(x, x + band_w), surface.y_range());
        let alpha = (26.0 * t) as u8;
        painter.rect_filled(band, 0, crate::ui::with_alpha(egui::Color32::BLACK, alpha));
    }
    painter.vline(
        surface.left(),
        surface.y_range(),
        egui::Stroke::new(1.0_f32, palette.border_subtle),
    );
}

/// The review surface (pull-requests.md §11): the center area shows the open
/// file's read-only diff, or the PR detail (compact Back/title/actions header +
/// the author/body/checks/conversation) when no file is selected; a changed-files
/// rail on the **right** — the commit-detail sidebar's place — carries the file
/// list and the composer. The PR-level Open in browser / Checkout actions live in
/// the center detail and disappear with it when a file diff is open. The title-bar
/// toggle collapses the rail, leaving the center full-width.
#[allow(clippy::too_many_arguments)]
fn render_review(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &mut PrReviewView<'_>,
    rect: egui::Rect,
    rail_width: f32,
    rail_collapsed: bool,
    file_view: FileViewMode,
    action: &mut PullRequestsPageAction,
) {
    // An open editor in the column owns `Esc` itself — it rolls that editor back
    // (`diff_view_band`). Read *before* the body renders: by the end of the frame the
    // editor it cancelled is gone, and the same press must not escalate.
    let editing = review.file_views.values().any(|s| s.has_open_editor());

    // A non-finite persisted width (hand-edited prefs) would poison the layout math.
    let rail_width = if rail_width.is_finite() {
        rail_width
    } else {
        RAIL_MIN_WIDTH
    };

    // The surface header spans the full width above both panes, so Back, the PR
    // identity, the review verdict cluster and the tabs stay put whatever the tab
    // shows underneath (pull-requests.md §11).
    let header_rect = rect.with_max_y(rect.top() + REVIEW_HEADER_HEIGHT);
    let tab = review_header(ui, palette, review, header_rect, action);
    let body = egui::Rect::from_x_y_ranges(
        rect.x_range(),
        egui::Rangef::new(header_rect.bottom(), rect.bottom()),
    );

    // The rail *is* the Files tab's list — Conversation gets the full width rather
    // than a file list it has no use for (pull-requests.md §11).
    if rail_collapsed || tab != PrTab::Files {
        review_body(ui, palette, review, body, tab, action);
    } else {
        let rail_w = rail_width.clamp(
            RAIL_MIN_WIDTH,
            (rect.width() - DIFF_MIN_WIDTH).max(RAIL_MIN_WIDTH),
        );
        let split_x = rect.left() + rail_w;
        let rail_rect =
            egui::Rect::from_x_y_ranges(egui::Rangef::new(rect.left(), split_x), body.y_range());
        review_rail(ui, palette, review, rail_rect, file_view, action);

        let center =
            egui::Rect::from_x_y_ranges(egui::Rangef::new(split_x, rect.right()), body.y_range());
        review_body(ui, palette, review, center, tab, action);

        rail_resize_handle(ui, palette, split_x, body, rail_width, action);
    }

    // Over everything the surface just drew, and *before* the `Esc` cascade below: the
    // viewer owns that key while it is up (§11).
    md_image_viewer(ui, palette, rect);

    // Read *after* the body: a composer takes `Esc` for itself and consumes the key
    // (`reply_editor`), so the press that closes a comment field never also drops the
    // file or leaves the review. With nothing to close, `Esc` clears the file
    // selection, then returns to the list (pull-requests.md §11).
    if !editing && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        if review.selected_file.is_some() {
            action.close_file = true;
        } else {
            action.back = true;
        }
    }

    // Same place, same reason: the bands have had their say on whether a rightward
    // swipe was theirs to scroll with.
    if swipe_back(ui) {
        action.back = true;
    }
}

/// How far a trackpad swipe must travel, and how much straighter than tall, before it
/// reads as **go back** rather than as a scroll (pull-requests.md §11).
const SWIPE_BACK_MIN_X: f32 = 64.0;
const SWIPE_BACK_RATIO: f32 = 2.0;
/// Gap that tells two gestures apart. macOS restarts the phase cycle for the momentum
/// that trails a flick (`winit`'s macOS view maps momentum `Began` to `TouchPhase::
/// Started`), so a run beginning within this of the last one ending **continues** it:
/// the coast inherits the run's distance and its verdict, instead of reading as a fresh
/// swipe of its own.
const SWIPE_BACK_GAP: f64 = 0.25;

/// A trackpad swipe accumulated across one `TouchPhase` run. macOS has no navigation-
/// swipe event winit surfaces — its `PanGesture` is iOS-only — but a two-finger swipe
/// arrives as a `MouseWheel` in points carrying a real phase, so a run has a start and
/// an end to measure between.
#[derive(Clone, Copy, Default)]
struct SwipeBack {
    delta: egui::Vec2,
    tracking: bool,
    /// The run is disqualified: it ran under a surface that owns the horizontal axis, or
    /// it has already fired and what is left of it is spent.
    void: bool,
    /// When the last run ended, against `InputState::time`; `None` before the first, so
    /// the very first swipe of a session is not measured against the epoch.
    ended_at: Option<f64>,
}

impl SwipeBack {
    /// Fold one wheel event in. `armed` is false while a scrollable surface owns the
    /// horizontal axis under the pointer. Returns true on the event that carries the run
    /// past the threshold — mid-swipe, not on release: macOS trails a flick with a
    /// momentum run whose end lands a second or more later, and a surface that waits for
    /// it reacts long after the fingers have left the trackpad.
    fn feed(&mut self, phase: egui::TouchPhase, delta: egui::Vec2, armed: bool, now: f64) -> bool {
        match phase {
            egui::TouchPhase::Start => {
                let resumed = self
                    .ended_at
                    .is_some_and(|then| now - then < SWIPE_BACK_GAP);
                if !resumed {
                    *self = SwipeBack {
                        ended_at: self.ended_at,
                        ..Default::default()
                    };
                }
                self.tracking = true;
                self.void |= !armed;
                false
            }
            egui::TouchPhase::Move => {
                if !self.tracking {
                    return false;
                }
                self.delta += delta;
                // A run that wanders onto a scrollable line stops being a gesture.
                self.void |= !armed;
                if self.void || !self.completed() {
                    return false;
                }
                // Spent: the rest of the run, and the momentum that continues it, must
                // not fire a second time.
                self.void = true;
                true
            }
            egui::TouchPhase::End => {
                self.tracking = false;
                self.ended_at = Some(now);
                false
            }
            egui::TouchPhase::Cancel => {
                *self = SwipeBack {
                    tracking: false,
                    void: true,
                    ended_at: self.ended_at,
                    ..Default::default()
                };
                false
            }
        }
    }

    /// A push to the right — egui's positive X reveals content to the left, which is
    /// the direction the list is in — far enough and straight enough.
    fn completed(self) -> bool {
        self.delta.x >= SWIPE_BACK_MIN_X && self.delta.x > self.delta.y.abs() * SWIPE_BACK_RATIO
    }
}

/// Drive the back-swipe recognizer off this frame's wheel events. Only **point** deltas
/// count: a line delta is a mouse wheel, which has no gesture to recognize.
fn swipe_back(ui: &egui::Ui) -> bool {
    let armed = !crate::ui::h_scroll_owns_swipe(ui.ctx());
    let id = egui::Id::new("pr_swipe_back");
    let mut swipe: SwipeBack = ui.data(|d| d.get_temp(id).unwrap_or_default());
    let fired = ui.input(|i| {
        let mut fired = false;
        for event in &i.events {
            if let egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta,
                phase,
                modifiers,
            } = event
            {
                if modifiers.is_none() {
                    fired |= swipe.feed(*phase, *delta, armed, i.time);
                }
            }
        }
        fired
    });
    ui.data_mut(|d| d.insert_temp(id, swipe));
    fired
}

/// Which face of the review surface the center shows (pull-requests.md §11).
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum PrTab {
    /// The PR detail: description, checks, conversation and inline comments.
    #[default]
    Conversation,
    /// The changed files: the rail lists them, the center diffs the selected one.
    Files,
}

impl PrTab {
    const ALL: [PrTab; 2] = [PrTab::Conversation, PrTab::Files];

    fn label(self) -> &'static str {
        match self {
            PrTab::Conversation => "Conversation",
            PrTab::Files => "Files",
        }
    }
}

/// The center pane, dispatched on the open tab.
fn review_body(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &mut PrReviewView<'_>,
    rect: egui::Rect,
    tab: PrTab,
    action: &mut PullRequestsPageAction,
) {
    match tab {
        PrTab::Conversation => {
            ui.painter().rect_filled(rect, 0, palette.bg_canvas);
            // Conversation and rail form one block, **centered in the pane** the way a
            // forge centers its review page: the cards stop a little past the prose
            // measure (a surface three times wider than the text it holds reads as a
            // rendering slip), the rail follows one gutter later, and what a wide window
            // has left over is split between the two sides instead of pooling into a
            // hole between them (§11).
            let column = (rect.width() - CONV_RAIL_GUTTER - CONV_RAIL_WIDTH).min(CONV_COLUMN_MAX);
            let rail = column >= CONV_COLUMN_MIN;
            let block = if rail {
                column + CONV_RAIL_GUTTER + CONV_RAIL_WIDTH
            } else {
                rect.width()
            };
            let left = rect.left() + (rect.width() - block) / 2.0;
            let right = left + if rail { column } else { rect.width() };
            let content =
                egui::Rect::from_x_y_ranges(egui::Rangef::new(left, right), rect.y_range());
            let mut area = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(content)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            review_detail(&mut area, palette, review, content, rail, action);
            if rail {
                let split_x = right + CONV_RAIL_GUTTER;
                let rail_rect = egui::Rect::from_x_y_ranges(
                    egui::Rangef::new(split_x, split_x + CONV_RAIL_WIDTH),
                    rect.y_range(),
                );
                conversation_rail(ui, palette, review, rail_rect, action);
            }
        }
        PrTab::Files => review_diff(ui, palette, review, rect, action),
    }
}

/// Left rail of the **Files** tab: the list filters over the file list. It is the
/// review's only list of changed files — the center diffs whichever row is
/// selected, and the other tabs don't draw the rail at all.
fn review_rail(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &mut PrReviewView<'_>,
    rect: egui::Rect,
    file_view: FileViewMode,
    action: &mut PullRequestsPageAction,
) {
    ui.painter().rect_filled(rect, 0, palette.bg_canvas);
    let inner = egui::Rect::from_x_y_ranges(
        egui::Rangef::new(rect.left() + PANEL_PAD_X, rect.right() - 6.0),
        rect.y_range(),
    );
    let mut panel = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    egui::ScrollArea::vertical()
        .id_salt("pr_review_rail")
        .show(&mut panel, |ui| {
            ui.set_width(ui.available_width());
            ui.add_space(PANEL_PAD_Y);
            let collapse_id = egui::Id::new(("pr_review_dirs", review.pr.url.as_str()));
            let mut collapsed: HashSet<String> =
                ui.data(|d| d.get_temp(collapse_id).unwrap_or_default());
            let viewed_id = egui::Id::new(("pr_review_viewed_files", review.pr.url.as_str()));
            let mut viewed: HashSet<String> =
                ui.data(|d| d.get_temp(viewed_id).unwrap_or_default());
            if let Some(file) = review
                .selected_file
                .and_then(|idx| review.files.get(idx))
                .map(|f| f.path.clone())
            {
                viewed.insert(file);
            }
            let unread_only_id = egui::Id::new(("pr_review_unread_only", review.pr.url.as_str()));
            let mut unread_only: bool = ui.data(|d| d.get_temp(unread_only_id).unwrap_or(false));
            let unread_count = review
                .files
                .iter()
                .filter(|file| !viewed.contains(&file.path))
                .count();
            let hide_tests_id = egui::Id::new(("pr_review_hide_tests", review.pr.url.as_str()));
            let mut hide_tests: bool = ui.data(|d| d.get_temp(hide_tests_id).unwrap_or(false));
            let test_count = review
                .files
                .iter()
                .filter(|file| is_test_path(&file.path))
                .count();
            list_filters(
                ui,
                palette,
                review,
                file_view,
                ListFilters {
                    unread_count,
                    unread_only: &mut unread_only,
                    test_count,
                    hide_tests: &mut hide_tests,
                },
                action,
            );
            ui.add_space(6.0);
            review_file_list(
                ui,
                palette,
                review,
                file_view,
                &HiddenFiles {
                    viewed: unread_only.then_some(&viewed),
                    tests: hide_tests,
                },
                &mut collapsed,
                action,
            );
            ui.data_mut(|d| d.insert_temp(collapse_id, collapsed));
            ui.data_mut(|d| d.insert_temp(viewed_id, viewed));
            ui.data_mut(|d| d.insert_temp(unread_only_id, unread_only));
            ui.data_mut(|d| d.insert_temp(hide_tests_id, hide_tests));
            ui.add_space(PANEL_PAD_Y);
        });
}

/// The PR detail in the **center** area when no file is open (pull-requests.md
/// §11): a compact PR header heads the author block + branch flow + body, then
/// Checks and the conversation-level comments. The PR-level actions live here so
/// a selected file swaps the center to its diff and leaves the rail focused on
/// changed files + review submission.
/// `rail` says the metadata rail is up beside it, so the reviewers, the labels and the
/// checks are named there instead of inside the conversation.
fn review_detail(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &mut PrReviewView<'_>,
    rect: egui::Rect,
    rail: bool,
    action: &mut PullRequestsPageAction,
) {
    // The scroll area reaches *past* the column, into the gutter before the rail: egui
    // floats the bar against its right edge, so a scroll area that stops where the cards
    // stop puts the bar on their border — and expanding it on hover then lands it on the
    // card itself. Carried into the gutter, the bar clears the cards entirely and they
    // keep an even margin on both sides (§11).
    let lane = if rail { SCROLL_LANE } else { 0.0 };
    let inner = egui::Rect::from_x_y_ranges(
        egui::Rangef::new(rect.left() + PANEL_PAD_X, rect.right() + lane),
        rect.y_range(),
    );
    let mut panel = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    egui::ScrollArea::vertical()
        .id_salt("pr_review_detail")
        // Without this the area shrinks to the width of its content, which drags the
        // floating bar back onto the cards' border however far the rect reaches.
        .auto_shrink([false, true])
        .show(&mut panel, |ui| {
            // `markdown` is what holds the prose to its measure (§11).
            ui.set_width(ui.available_width() - PANEL_PAD_X - lane);
            ui.add_space(PANEL_PAD_Y);
            review_meta(ui, palette, review, rail);

            // While the forge detail is in flight, a spinner stands in for the
            // body/checks/conversation rather than their empty shells, which read as
            // "nothing here" instead of "loading".
            if review.detail_loading {
                loading_row(ui, palette, "Loading pull request…");
                ui.add_space(PANEL_PAD_Y);
                return;
            }

            if let Some(error) = review.detail_error {
                ui.add_space(SECTION_TOP_MARGIN);
                ui.label(muted(palette, error));
            }

            if !rail {
                your_review_block(ui, palette, review, action);
                checks_section(ui, palette, review);
                merge_section(ui, palette, action);
            }

            conversation_section(ui, palette, review, action);
            ui.add_space(PANEL_PAD_Y);
        });
}

/// The Conversation tab's metadata rail (pull-requests.md §11): everything *about* the
/// PR — who owes a review, what CI says, its labels — beside the conversation column,
/// so the conversation itself stays one column of cards. No rule between the two: the
/// gutter and the cards' own edges already say where one ends and the other starts.
fn conversation_rail(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &mut PrReviewView<'_>,
    rect: egui::Rect,
    action: &mut PullRequestsPageAction,
) {
    let inner = egui::Rect::from_x_y_ranges(
        egui::Rangef::new(rect.left() + PANEL_PAD_X, rect.right() - PANEL_PAD_X),
        rect.y_range(),
    );
    let mut panel = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    egui::ScrollArea::vertical()
        .id_salt("pr_conversation_rail")
        .show(&mut panel, |ui| {
            ui.set_width(ui.available_width());
            your_review_block(ui, palette, review, action);
            reviewers_section(ui, palette, review.pr);
            checks_section(ui, palette, review);
            if !review.pr.labels.is_empty() {
                band_title(ui, palette, "Labels");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                    for label in &review.pr.labels {
                        neutral_pill(ui, palette, label);
                    }
                });
            }
            merge_section(ui, palette, action);
            ui.add_space(PANEL_PAD_Y);
        });
}

/// The **Checks** section — the forge's check runs, or the PR's rolled-up status while
/// the detail carries no runs. Drawn in the rail, or inline when there is no rail.
fn checks_section(ui: &mut egui::Ui, palette: &Palette, review: &PrReviewView<'_>) {
    let pr = review.pr;
    let checks = review
        .detail
        .map(|d| d.check_runs.as_slice())
        .unwrap_or(&[]);
    if checks.is_empty() && pr.checks == Checks::None {
        return;
    }
    band_title(ui, palette, "Checks");
    if checks.is_empty() {
        status_line(
            ui,
            palette,
            checks_status(palette, pr.checks),
            checks_label(pr.checks),
        );
    } else {
        for run in checks {
            status_line(ui, palette, checks_status(palette, run.status), &run.name);
        }
    }
}

/// The rail's **Reviewers** section (pull-requests.md §11): who was asked to review and
/// where each one stands — a tick once they approved, a cross when they asked for
/// changes, and *Awaiting review* while the review is still owed.
fn reviewers_section(ui: &mut egui::Ui, palette: &Palette, pr: &PullRequest) {
    if pr.reviewers.is_empty() {
        return;
    }
    band_title(ui, palette, "Reviewers");
    for reviewer in &pr.reviewers {
        ui.add_space(GAP_SM);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), RAIL_REVIEWER_AVATAR),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                reviewer_state(ui, palette, reviewer.state);
                ui.add_space(GAP_SM);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let (avatar, _) = ui.allocate_exact_size(
                        egui::Vec2::splat(RAIL_REVIEWER_AVATAR),
                        egui::Sense::hover(),
                    );
                    paint_avatar(
                        ui.painter(),
                        palette,
                        &reviewer.name,
                        avatar.center(),
                        RAIL_REVIEWER_AVATAR,
                        None,
                    );
                    ui.add_space(AVATAR_GAP);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&reviewer.name)
                                .size(RAIL_REVIEWER_NAME_SIZE)
                                .color(palette.text_primary),
                        )
                        .truncate(),
                    );
                });
            },
        );
    }
}

fn reviewer_state(ui: &mut egui::Ui, palette: &Palette, state: Review) {
    let Some((icon, color, label)) = reviewer_verdict(palette, state) else {
        ui.label(
            egui::RichText::new("Awaiting review")
                .size(RAIL_REVIEWER_STATE_SIZE)
                .color(palette.text_muted),
        );
        return;
    };
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(STATUS_ICON, STATUS_ICON), egui::Sense::hover());
    paint_icon(ui.painter(), rect.center(), STATUS_ICON, icon, color);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label));
    response.on_hover_text(label);
}

/// The glyph a rail row carries for a reviewer's verdict — `None` while nothing has
/// been given yet, where the row falls back to naming the wait.
fn reviewer_verdict(
    palette: &Palette,
    state: Review,
) -> Option<(Icon, egui::Color32, &'static str)> {
    match state {
        Review::Approved => Some((Icon::CheckCircle, palette.git_added, "Approved")),
        Review::ChangesRequested => Some((Icon::CircleX, palette.git_deleted, "Changes requested")),
        Review::Pending | Review::None => None,
    }
}

/// Center placeholder while a forge fetch is in flight (pull-requests.md §5): a
/// spinner beside a muted label, mirroring the rail's "Loading changed files…" line.
fn loading_row(ui: &mut egui::Ui, palette: &Palette, label: &str) {
    ui.add_space(SECTION_TOP_MARGIN);
    ui.horizontal(|ui| {
        ui.add(Spinner::new().size(16.0).color(palette.text_muted));
        ui.add_space(8.0);
        ui.label(muted(palette, label));
    });
}

/// One conversation thread: the root comment first, then its replies. Either
/// **PR-level** (no diff anchor) or **line-anchored** (`path` + the new-side line).
/// `index` is the root's position in the fetched comment list — the opaque key the
/// PR-level reply editor is stored under, stable across the Oldest/Newest reversal.
struct ConvThread<'a> {
    index: usize,
    path: Option<&'a str>,
    line: Option<u32>,
    comments: Vec<&'a PrComment>,
}

impl<'a> ConvThread<'a> {
    /// Whether the forge marks the thread resolved — carried on every comment, read
    /// off the root (pull-requests.md §11).
    fn resolved(&self) -> bool {
        self.comments.first().is_some_and(|c| c.resolved)
    }

    /// The thread's forge comment id: the reply target and Bitbucket's resolve handle.
    fn root_id(&self) -> Option<u64> {
        self.comments.iter().find_map(|c| c.id)
    }

    /// GitHub's review-thread node id, the handle `resolveReviewThread` needs.
    fn thread_id(&self) -> Option<String> {
        self.comments.iter().find_map(|c| c.thread_id.clone())
    }

    /// `path:line` for an anchored thread, `None` for a PR-level one.
    fn anchor_label(&self) -> Option<String> {
        let path = self.path?;
        Some(match self.line {
            Some(line) => format!("{path}:{line}"),
            None => path.to_owned(),
        })
    }

    /// Distinct participants, in the order they first spoke — the avatar stack of a
    /// folded row.
    fn participants(&self) -> Vec<&'a str> {
        let mut out: Vec<&str> = Vec::new();
        for c in &self.comments {
            if !out.contains(&c.author.as_str()) {
                out.push(c.author.as_str());
            }
        }
        out
    }

    /// The first non-blank line of the root's body: the folded row's excerpt.
    fn excerpt(&self) -> &'a str {
        self.comments.first().map_or("", |c| {
            c.body
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .unwrap_or("")
        })
    }

    fn last_age(&self, now: i64) -> String {
        self.comments
            .last()
            .map(|c| crate::pull_requests::model::relative_age(&c.created_at, now))
            .unwrap_or_default()
    }
}

/// Groups a PR's fetched comments into threads, oldest-first: first the **PR-level**
/// comments nested by `parent_id` (Bitbucket threads them; GitHub issue comments are
/// flat — id and parent both `None` — so each stays its own single-comment thread),
/// then the **line-anchored** threads, one per (file, anchor) in the order they were
/// first commented on.
fn conversation_threads(detail: Option<&PrDetail>) -> Vec<ConvThread<'_>> {
    let Some(detail) = detail else {
        return Vec::new();
    };
    let mut threads: Vec<ConvThread> = Vec::new();
    let level: Vec<(usize, &PrComment)> = detail
        .comments
        .iter()
        .enumerate()
        .filter(|(_, c)| c.path.is_none())
        .collect();
    let by_id: HashMap<u64, (usize, &PrComment)> = level
        .iter()
        .filter_map(|&(i, c)| c.id.map(|id| (id, (i, c))))
        .collect();
    let root_of = |start: (usize, &'_ PrComment)| -> usize {
        let mut cur = start;
        for _ in 0..level.len() {
            let Some(pid) = cur.1.parent_id else {
                break;
            };
            match by_id.get(&pid) {
                Some(&parent) if parent.0 != cur.0 => cur = parent,
                _ => break,
            }
        }
        cur.0
    };
    let mut roots: Vec<(usize, Vec<(usize, &PrComment)>)> = Vec::new();
    for &(i, c) in &level {
        let root = root_of((i, c));
        match roots.iter_mut().find(|(r, _)| *r == root) {
            Some((_, members)) => members.push((i, c)),
            None => roots.push((root, vec![(i, c)])),
        }
    }
    for (root, members) in &mut roots {
        members.sort_by_key(|(i, _)| (*i != *root, *i));
    }
    threads.extend(roots.into_iter().map(|(root, members)| ConvThread {
        index: root,
        path: None,
        line: None,
        comments: members.into_iter().map(|(_, c)| c).collect(),
    }));

    let inline: Vec<(usize, &PrComment)> = detail
        .comments
        .iter()
        .enumerate()
        .filter(|(_, c)| c.path.is_some() && (c.old_lineno.is_some() || c.new_lineno.is_some()))
        .collect();
    let mut anchors: Vec<(&str, Option<u32>, Option<u32>)> = Vec::new();
    for (_, c) in &inline {
        let anchor = (
            c.path.as_deref().unwrap_or_default(),
            c.old_lineno,
            c.new_lineno,
        );
        if !anchors.contains(&anchor) {
            anchors.push(anchor);
        }
    }
    for (path, old, new) in anchors {
        let members: Vec<(usize, &PrComment)> = inline
            .iter()
            .copied()
            .filter(|(_, c)| {
                c.path.as_deref() == Some(path) && (c.old_lineno, c.new_lineno) == (old, new)
            })
            .collect();
        threads.push(ConvThread {
            index: members.first().map_or(0, |(i, _)| *i),
            path: Some(path),
            line: new,
            comments: members.into_iter().map(|(_, c)| c).collect(),
        });
    }
    threads
}

/// The **Conversation** card in the center detail (pull-requests.md §11, drawn to the
/// `PR Conversation.dc.html` canvas): **one** object carrying the header (comment
/// tally + Oldest|Newest order), the threads that still **need attention**, the
/// resolved ones **folded into a single block**, and the composer at its foot.
/// PR-level comments and line-anchored threads share the card — the review reads
/// "what is still open" once, instead of twice across a Conversation and an Inline
/// comments band.
fn conversation_section(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &mut PrReviewView<'_>,
    action: &mut PullRequestsPageAction,
) {
    // `detail` is a copied-out `'a` reference, so the threads built from it no longer
    // borrow `review` — the reply/composer state under `review.diff_view` can then lend
    // mutably alongside the `comment_diffs` / `files` field borrows.
    let pr = review.pr;
    let current_user = review.current_user;
    let threads = conversation_threads(review.detail);
    let comment_diffs: &[&FileDiff] = &review.comment_diffs;
    let files = review.files;
    let comments_loading = review.comments_loading;
    let agent = review.agent;
    let diff_view = &mut *review.diff_view;
    let total: usize = threads.iter().map(|t| t.comments.len()).sum();
    let now = now_epoch_secs();
    ui.add_space(SECTION_GAP);
    row_separator(ui, palette);
    ui.add_space(GAP_LG);
    let newest_first = conversation_header(ui, palette, pr.url.as_str(), total);
    let (mut open, mut resolved): (Vec<&ConvThread>, Vec<&ConvThread>) =
        threads.iter().partition(|t| !t.resolved());
    if newest_first {
        open.reverse();
        resolved.reverse();
    }
    if !open.is_empty() {
        let address_with = (pr.role == PrRole::Mine).then_some(agent);
        open_threads_head(ui, palette, open.len(), address_with, action);
        for thread in &open {
            open_thread_block(
                ui,
                palette,
                diff_view,
                comment_diffs,
                files,
                pr,
                thread,
                now,
                action,
            );
        }
    }
    if comments_loading {
        loading_row(ui, palette, "Loading comments…");
    }
    if !resolved.is_empty() {
        resolved_group(
            ui,
            palette,
            diff_view,
            comment_diffs,
            files,
            pr,
            &resolved,
            now,
            action,
        );
    }
    conversation_add_block(ui, palette, diff_view, current_user, action);
}

/// The head of the open threads (*Needs attention · 1*). `address_with` names the agent every one of them can be handed to (§12).
fn open_threads_head(
    ui: &mut egui::Ui,
    palette: &Palette,
    count: usize,
    address_with: Option<&str>,
    action: &mut PullRequestsPageAction,
) {
    ui.add_space(GAP_MD);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(format!("Needs attention · {count}"))
                .font(egui::FontId::new(
                    CONV_AUTHOR_SIZE,
                    crate::theme::medium_family(ui.ctx()),
                ))
                .color(palette.text_secondary),
        );
        let Some(agent) = address_with else {
            return;
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = format!("Address {} with {agent}", plural(count, "comment"));
            let style = ActionStyle::AgentFilled;
            let width = action_button_width(ui, &label, style);
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(width, MERGE_BTN_H), egui::Sense::hover());
            if action_button(ui, palette, rect, &label, style, "pr_address_comments").clicked() {
                action.agent = Some(AgentAction::Launch(AgentLaunch {
                    target: PrTarget::Open,
                    task: AgentTask::AddressComments,
                    agent: None,
                }));
            }
        });
    });
    ui.add_space(GAP_SM);
}

/// The shared comment-card surface for the conversation and inline center sections
/// (design-system "Detail card"): a `bg.surface` fill over the `bg.canvas` detail, a
/// subtle border, a 10pt radius and even padding — so a comment reads the same
/// wherever it appears (pull-requests.md §11).
fn comment_frame(palette: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(palette.bg_surface)
        .stroke(egui::Stroke::new(1.0_f32, palette.border_subtle))
        .corner_radius(egui::CornerRadius::same(CARD_RADIUS))
        .inner_margin(egui::Margin::same(12))
}

/// One comment's header line: the author, an optional Author/Reviewer tag, and the
/// relative age pushed to the right edge — rendered in the text column beside the avatar
/// gutter, the shared face for the conversation and inline center cards (§11).
fn comment_meta_line(
    ui: &mut egui::Ui,
    palette: &Palette,
    pr: &PullRequest,
    author: &str,
    created_at: &str,
    now: i64,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP_SM;
        ui.label(
            egui::RichText::new(author)
                .font(egui::FontId::new(
                    CONV_AUTHOR_SIZE,
                    crate::theme::medium_family(ui.ctx()),
                ))
                .color(palette.text_primary),
        );
        if let Some(role) = comment_role(pr, author) {
            neutral_pill(ui, palette, role);
        }
        let age = crate::pull_requests::model::relative_age(created_at, now);
        if !age.is_empty() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(age)
                        .size(CONV_META_SIZE)
                        .color(palette.text_muted),
                );
            });
        }
    });
}

/// One comment: its avatar centered in the thread's gutter (smaller for a reply), the
/// author line and body sharing the column at its right. Returns the avatar's rect.
fn comment_block(
    ui: &mut egui::Ui,
    palette: &Palette,
    pr: &PullRequest,
    c: &PrComment,
    now: i64,
    reply: bool,
) -> egui::Rect {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
        let gutter = egui::Layout::top_down(egui::Align::Center);
        let avatar = ui
            .allocate_ui_with_layout(egui::vec2(AVATAR_SIZE, 0.0), gutter, |ui| {
                ui.set_width(AVATAR_SIZE);
                if reply {
                    author_avatar_small(ui, palette, &c.author)
                } else {
                    author_avatar(ui, palette, &c.author)
                }
            })
            .inner;
        ui.add_space(AVATAR_GUTTER_GAP);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            comment_meta_line(ui, palette, pr, &c.author, &c.created_at, now);
            ui.add_space(GAP_XS);
            markdown(ui, palette, &c.body);
        });
        avatar
    })
    .inner
}

/// A thread's comments: the root, then its replies in the same text column, a line
/// running from each avatar to the next.
fn thread_members(
    ui: &mut egui::Ui,
    palette: &Palette,
    pr: &PullRequest,
    members: &[&PrComment],
    now: i64,
) {
    let mut above: Option<egui::Rect> = None;
    for &comment in members {
        if above.is_some() {
            ui.add_space(GAP_LG);
        }
        let avatar = comment_block(ui, palette, pr, comment, now, above.is_some());
        if let Some(above) = above {
            ui.painter().vline(
                avatar.center().x,
                egui::Rangef::new(above.bottom() + GAP_XS, avatar.top() - GAP_XS),
                egui::Stroke::new(1.5_f32, palette.border_input),
            );
        }
        above = Some(avatar);
    }
}

/// The conversation's head: the title, the comment tally as plain text, and the
/// Oldest|Newest order toggle boxed as one segmented control (persisted per PR, shown
/// only with more than one comment). Returns whether to render newest-first.
fn conversation_header(ui: &mut egui::Ui, palette: &Palette, pr_url: &str, count: usize) -> bool {
    let id = egui::Id::new(("pr_conversation_newest", pr_url));
    let mut newest_first: bool = ui.data(|d| d.get_temp(id).unwrap_or(false));
    let row = egui::vec2(ui.available_width(), CONV_HEADER_HEIGHT);
    let centered = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(row, centered, |ui| {
        ui.spacing_mut().item_spacing.x = GAP_SM;
        ui.label(
            egui::RichText::new("Conversation")
                .font(egui::FontId::new(
                    CONV_TITLE_SIZE,
                    crate::theme::medium_family(ui.ctx()),
                ))
                .color(palette.text_primary),
        );
        ui.label(conv_muted(palette, &plural(count, "comment")));
        if count > 1 {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let order = [(false, "Oldest"), (true, "Newest")];
                if let Some(picked) = segmented(ui, palette, &order, newest_first) {
                    newest_first = picked;
                }
            });
        }
    });
    ui.data_mut(|d| d.insert_temp(id, newest_first));
    newest_first
}

/// The role tag for a conversation comment: "Author" for the PR author, "Reviewer"
/// when the commenter is on the reviewer roster, else none.
fn comment_role(pr: &PullRequest, author: &str) -> Option<&'static str> {
    if author == pr.author {
        Some("Author")
    } else if pr.reviewers.iter().any(|r| r.name == author) {
        Some("Reviewer")
    } else {
        None
    }
}

/// The Reply affordance under every top-level conversation card: a "Reply" pill that
/// swaps to the shared composer. A threaded forge passes the card's id as `parent` so
/// the reply nests under it (Bitbucket); a flat forge passes `None` and the reply
/// posts a new top-level comment (GitHub issue comments don't thread) (§11).
#[allow(clippy::too_many_arguments)]
fn conversation_reply_block(
    ui: &mut egui::Ui,
    palette: &Palette,
    diff_view: &mut DiffViewState,
    index: usize,
    parent: Option<u64>,
    pad: f32,
    action: &mut PullRequestsPageAction,
) {
    if diff_view.conversation_edit() == Some(ConversationEdit::Reply(index)) {
        foot_frame(pad).show(ui, |ui| {
            let width = ui.available_width();
            let (buffer, focus) = diff_view.conversation_fields();
            match reply_editor(ui, palette, buffer, focus, width, &REPLY_LABELS) {
                ReplyEdit::Send => {
                    let body = diff_view.conversation_buffer_mut().trim().to_owned();
                    if !body.is_empty() {
                        action
                            .review_intents
                            .push(ReviewIntent::PostConversationComment { parent, body });
                    }
                    diff_view.cancel_conversation();
                }
                ReplyEdit::Cancel => diff_view.cancel_conversation(),
                ReplyEdit::Idle => {}
            }
        });
    } else {
        let mut clicked = false;
        thread_bar(ui, pad, |ui| clicked = reply_pill(ui, palette));
        if clicked {
            diff_view.open_conversation_reply(index);
        }
    }
}

/// The padded region a thread block's foot gives an open composer — the same gutter its
/// action bar would have used, so the block does not shift when the editor opens.
fn foot_frame(pad: f32) -> egui::Frame {
    egui::Frame::new().inner_margin(egui::Margin::same(pad as i8))
}

/// The conversation composer at the card's foot (pull-requests.md §11): **one object**
/// — the field and its action bar inside a single frame beside the user's avatar —
/// raising `PostConversationComment` with no parent, a new top-level comment on either
/// forge. The **Comment** button only fills with accent once the draft holds non-blank
/// text; blank, it reads as the inert control it is.
fn conversation_add_block(
    ui: &mut egui::Ui,
    palette: &Palette,
    diff_view: &mut DiffViewState,
    current_user: Option<&str>,
    action: &mut PullRequestsPageAction,
) {
    ui.add_space(SECTION_GAP);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
        author_avatar(ui, palette, current_user.unwrap_or(""));
        ui.add_space(AVATAR_GUTTER_GAP);
        raised_frame(palette).show(ui, |ui| {
            // The frame inherits the surrounding horizontal layout, in which the field
            // and its action bar would sit side by side: stack them explicitly.
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                let field_id = ui.id().with("pr_conversation_add");
                // This composer is always on screen, so its `Esc` can't read as
                // "close the editor": egui drops the field's focus, and the key is
                // swallowed there rather than falling through to the surface's
                // cascade and closing the review (pull-requests.md §11).
                if ui.memory(|m| m.had_focus_last_frame(field_id)) {
                    ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                }
                ui.add(
                    egui::TextEdit::multiline(diff_view.conversation_add_buffer_mut())
                        .id(field_id)
                        // The box around field *and* action bar is the outer frame, so the
                        // field brings none of its own — but `TextEdit::margin` is only
                        // honoured on a frame egui builds itself, so the padding has to
                        // ride on this one or the text lands flush against the border.
                        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(
                            COMPOSER_PAD_X as i8,
                            COMPOSER_PAD_Y as i8,
                        )))
                        .desired_rows(3)
                        .desired_width(ui.available_width())
                        .font(egui::FontId::proportional(READING_TEXT_SIZE))
                        .hint_text("Add a comment…"),
                );
                hairline(ui, palette);
                // A fixed-height bar so the right-to-left layout can't claim the scroll
                // area's full remaining height and strand the button at the panel foot.
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), COMPOSER_BAR_HEIGHT),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add_space(COMPOSER_PAD_X);
                        ui.label(conv_muted(palette, "Markdown supported"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_space(COMPOSER_PAD_X);
                            if comment_button(ui, palette, diff_view) {
                                let body =
                                    diff_view.conversation_add_buffer_mut().trim().to_owned();
                                if !body.is_empty() {
                                    action.review_intents.push(
                                        ReviewIntent::PostConversationComment {
                                            parent: None,
                                            body,
                                        },
                                    );
                                    diff_view.conversation_add_buffer_mut().clear();
                                }
                            }
                        });
                    },
                );
            });
        });
    });
}

/// The composer's submit button: solid accent while the draft holds text, a quiet
/// disabled chip while it is blank. Returns whether it was clicked.
fn comment_button(ui: &mut egui::Ui, palette: &Palette, diff_view: &mut DiffViewState) -> bool {
    const HEIGHT: f32 = 30.0;
    let enabled = !diff_view.conversation_add_buffer_mut().trim().is_empty();
    let font = egui::FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(
        "Comment".to_owned(),
        font.clone(),
        egui::Color32::PLACEHOLDER,
    );
    let (rect, response, hovered) =
        clickable(ui, egui::vec2(galley.size().x + 28.0, HEIGHT), enabled);
    let (fill, ink) = match (enabled, hovered) {
        (false, _) => (palette.bg_surface_hover, palette.text_muted),
        (true, true) => (palette.accent_hover, palette.lane_node_text),
        (true, false) => (palette.accent, palette.lane_node_text),
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(RADIUS_BUTTON), fill);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "Comment",
        font,
        ink,
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, "Comment"));
    response.clicked()
}

/// A full-strength 1px rule across the available width. The file list's `row_separator`
/// is alpha'd down for dense rows, which makes it vanish inside a framed input — the bar
/// under a field has to read as a real edge.
fn hairline(ui: &mut egui::Ui, palette: &Palette) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        egui::Stroke::new(1.0_f32, palette.border_subtle),
    );
}

/// The one frame of the conversation, a thread's or the composer's. It carries no
/// padding of its own: both close on a full-bleed hairline and an action bar, so the
/// gutter rides on the body inside rather than on the frame.
fn raised_frame(palette: &Palette) -> egui::Frame {
    comment_frame(palette).inner_margin(egui::Margin::ZERO)
}

/// The foot of a thread block: its controls on a bar of their own, pushed to the block's
/// right gutter under the hairline that closes the body — the grammar the note editor,
/// the reply editor and the inline thread card all wear (§11). `pad` is the block's own
/// gutter; a block whose frame already reserves one passes `0.0`.
fn thread_bar(ui: &mut egui::Ui, pad: f32, content: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), EDITOR_BAR_HEIGHT),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.add_space(pad);
            ui.spacing_mut().item_spacing.x = GAP_SM;
            content(ui);
        },
    );
}

/// `1 comment` / `3 comments` — the tally grammar of the conversation card.
pub(super) fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// A thread that still needs attention (pull-requests.md §11): a raised block inside the
/// conversation card — its `path:line` and the code it hangs on when it is line-anchored,
/// the comments, then the Reply / Resolve controls.
#[allow(clippy::too_many_arguments)]
fn open_thread_block(
    ui: &mut egui::Ui,
    palette: &Palette,
    diff_view: &mut DiffViewState,
    diffs: &[&FileDiff],
    files: &[CommitFile],
    pr: &PullRequest,
    thread: &ConvThread<'_>,
    now: i64,
    action: &mut PullRequestsPageAction,
) {
    raised_frame(palette).show(ui, |ui| {
        // The hairline that closes the body must run edge to edge, so the gutter rides
        // on the body block rather than on the frame — the grammar of the inline thread
        // card and of both editors.
        let body_spacing = ui.spacing().item_spacing;
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            thread_anchor(ui, palette, thread);
            thread_snippet(
                ui,
                palette,
                (diffs, files),
                thread,
                SnippetFit::Band,
                action,
            );
            egui::Frame::new()
                .inner_margin(egui::Margin::same(BLOCK_PAD))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = body_spacing;
                    ui.set_width(ui.available_width());
                    thread_members(ui, palette, pr, &thread.comments, now);
                });
            hairline(ui, palette);
            match thread.root_id() {
                // Line-anchored and posted: the shared Reply + Resolve pair, whose handles
                // are the root's comment id and (GitHub) its review-thread node id.
                Some(root_id) if thread.path.is_some() => center_reply_block(
                    ui,
                    palette,
                    diff_view,
                    root_id,
                    thread.resolved(),
                    thread.thread_id(),
                    BLOCK_PAD as f32,
                    action,
                ),
                // PR-level: Reply only — a conversation comment carries no resolve handle.
                _ => conversation_reply_block(
                    ui,
                    palette,
                    diff_view,
                    thread.index,
                    thread.root_id(),
                    BLOCK_PAD as f32,
                    action,
                ),
            }
        });
    });
    ui.add_space(GAP_MD);
}

/// The head of a line-anchored thread's block: the file and line it hangs on, then the
/// file's folder, elided. Nothing for a thread that hangs on the PR itself.
fn thread_anchor(ui: &mut egui::Ui, palette: &Palette, thread: &ConvThread<'_>) {
    let Some(label) = thread.anchor_label() else {
        return;
    };
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), THREAD_ANCHOR_HEIGHT),
        egui::Sense::hover(),
    );
    let row = rect.shrink2(egui::vec2(f32::from(BLOCK_PAD), 0.0));
    paint_anchor(ui.painter(), palette, &label, row);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &label));
    response.on_hover_text(&label);
}

/// Paints a thread's `path:line` in `row`: the file first, then its folder, elided. Returns
/// where it ends.
fn paint_anchor(painter: &egui::Painter, palette: &Palette, label: &str, row: egui::Rect) -> f32 {
    let paint = |text: &str, color, left: f32| {
        let font = egui::FontId::monospace(CONV_MONO_SIZE);
        let galley = painter.layout_job(elided_job(text, font, color, row.right() - left));
        let right = left + galley.size().x;
        let top = row.center().y - galley.size().y / 2.0;
        painter.galley(egui::pos2(left, top), galley, color);
        right
    };
    let (folder, file) = label.rsplit_once('/').unwrap_or(("", label));
    let file_right = paint(file, palette.text_primary, row.left());
    let folder_left = file_right + GAP_MD;
    if folder.is_empty() || row.right() - folder_left < MIN_FOLDER_WIDTH {
        return file_right;
    }
    paint(folder, palette.text_muted, folder_left)
}

/// How a thread's code sits in what holds it.
#[derive(Clone, Copy)]
enum SnippetFit {
    /// In a frame of its own.
    Framed,
    /// Edge to edge in the thread's block.
    Band,
}

/// The few lines of code a line-anchored thread was left on, and the click that opens
/// the file there (GitHub's own hunk, else a window of the loaded diff). With no snippet
/// to click — Bitbucket, file not loaded — the affordance degrades to a text link.
fn thread_snippet(
    ui: &mut egui::Ui,
    palette: &Palette,
    (diffs, files): (&[&FileDiff], &[CommitFile]),
    thread: &ConvThread<'_>,
    fit: SnippetFit,
    action: &mut PullRequestsPageAction,
) {
    let Some(path) = thread.path else {
        return;
    };
    let open_label = match thread.line {
        Some(line) => format!("Open {path} line {line}"),
        None => format!("Open {path}"),
    };
    let snippet = inline_snippet(diffs, path, thread.line, &thread.comments);
    let open_clicked = if snippet.is_empty() {
        let inset = match fit {
            SnippetFit::Framed => 0,
            SnippetFit::Band => BLOCK_PAD,
        };
        let link = egui::RichText::new(&open_label)
            .size(CONV_META_SIZE)
            .color(palette.accent);
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(inset, 0))
            .show(ui, |ui| {
                ui.add(egui::Label::new(link).sense(egui::Sense::click()))
            })
            .inner
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    } else {
        // The code preview is the "open in diff" target, so the comment text below stays
        // selectable (not buried under a whole-block click sense).
        let code = match fit {
            SnippetFit::Framed => code_snippet(ui, palette, path, &snippet),
            SnippetFit::Band => code_band(ui, palette, path, &snippet),
        };
        let response = code
            .interact(egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &open_label));
        response.clicked()
    };
    if open_clicked {
        if let Some(idx) = files.iter().position(|f| f.path == path) {
            action.open_inline_comment = Some((idx, thread.line));
        }
    }
}

/// The resolved threads folded into **one** block (pull-requests.md §11): a summary
/// header (*N threads · M comments · K files*) over one row per thread — its file and
/// line, an excerpt, its participants and its last activity — each expanding in place to
/// the code, the comments and the Reply / Reopen controls. Resolved work is history: it
/// stays reachable without being what the review reads first.
#[allow(clippy::too_many_arguments)]
fn resolved_group(
    ui: &mut egui::Ui,
    palette: &Palette,
    diff_view: &mut DiffViewState,
    diffs: &[&FileDiff],
    files: &[CommitFile],
    pr: &PullRequest,
    threads: &[&ConvThread<'_>],
    now: i64,
    action: &mut PullRequestsPageAction,
) {
    ui.add_space(GAP_MD);
    let comments: usize = threads.iter().map(|t| t.comments.len()).sum();
    let mut paths: Vec<&str> = Vec::new();
    for thread in threads {
        if let Some(path) = thread.path {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    let mut summary = format!(
        "{} · {}",
        plural(threads.len(), "thread"),
        plural(comments, "comment")
    );
    if !paths.is_empty() {
        summary.push_str(&format!(" · {}", plural(paths.len(), "file")));
    }
    let open_id = egui::Id::new(("pr_resolved_group", pr.url.as_str()));
    let mut open: bool = ui.data(|d| d.get_temp(open_id).unwrap_or(true));
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0_f32, palette.border_subtle))
        .corner_radius(egui::CornerRadius::same(CARD_RADIUS))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            if resolved_group_header(ui, palette, &summary, open) {
                open = !open;
            }
            if !open {
                return;
            }
            let last = threads.len().saturating_sub(1);
            for (i, thread) in threads.iter().enumerate() {
                row_separator(ui, palette);
                let key = thread.root_id();
                let expanded = key.is_some_and(|id| diff_view.is_resolved_expanded(id));
                if resolved_thread_row(ui, palette, thread, now, expanded, i == last) {
                    if let Some(id) = key {
                        diff_view.toggle_resolved(id);
                    }
                }
                if expanded {
                    resolved_thread_body(
                        ui, palette, diff_view, diffs, files, pr, thread, now, action,
                    );
                }
            }
        });
    ui.data_mut(|d| d.insert_temp(open_id, open));
}

/// The resolved block's head: a tick, *Resolved*, the tally of what is folded away, and
/// a Show / Hide chevron. The whole row is the click target; returns whether it was
/// clicked (the caller toggles).
fn resolved_group_header(ui: &mut egui::Ui, palette: &Palette, summary: &str, open: bool) -> bool {
    let (rect, response, hovered) = clickable(
        ui,
        egui::vec2(ui.available_width(), RESOLVED_HEADER_HEIGHT),
        true,
    );
    // Rounded to match the block it heads: all four corners while it *is* the block
    // (folded), only the top two once the rows show below it.
    let radius = if open {
        egui::CornerRadius {
            nw: CARD_RADIUS,
            ne: CARD_RADIUS,
            sw: 0,
            se: 0,
        }
    } else {
        egui::CornerRadius::same(CARD_RADIUS)
    };
    let title_font = egui::FontId::new(CONV_AUTHOR_SIZE, crate::theme::medium_family(ui.ctx()));
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, radius, palette.bg_surface_hover);
    }
    let cy = rect.center().y;
    let mut x = rect.left() + PAD_X;
    paint_icon(
        painter,
        egui::pos2(x + STATUS_ICON / 2.0, cy),
        STATUS_ICON,
        Icon::CheckCircle,
        palette.git_added,
    );
    x += STATUS_ICON + GAP_MD;
    let title = painter.layout_no_wrap("Resolved".to_owned(), title_font, palette.text_primary);
    painter.galley(
        egui::pos2(x, cy - title.size().y / 2.0),
        title.clone(),
        palette.text_primary,
    );
    x += title.size().x + GAP_MD;
    painter.text(
        egui::pos2(x, cy),
        egui::Align2::LEFT_CENTER,
        summary,
        egui::FontId::proportional(CONV_META_SIZE),
        palette.text_muted,
    );
    let chevron_x = rect.right() - PAD_X - STATUS_ICON / 2.0;
    paint_icon(
        painter,
        egui::pos2(chevron_x, cy),
        STATUS_ICON,
        if open {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        },
        palette.text_muted,
    );
    painter.text(
        egui::pos2(chevron_x - STATUS_ICON / 2.0 - GAP_SM, cy),
        egui::Align2::RIGHT_CENTER,
        if open { "Hide" } else { "Show" },
        egui::FontId::proportional(CONV_META_SIZE),
        palette.text_muted,
    );
    let label = format!("Resolved · {summary}");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    response.clicked()
}

/// One folded thread inside the resolved block: `path:line` and its comment tally over a
/// one-line excerpt, with the participants' avatars, the last activity and a chevron on
/// the right. The whole row toggles it open; returns whether it was clicked.
fn resolved_thread_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    thread: &ConvThread<'_>,
    now: i64,
    expanded: bool,
    last: bool,
) -> bool {
    let (rect, response, hovered) = clickable(
        ui,
        egui::vec2(ui.available_width(), RESOLVED_ROW_HEIGHT),
        true,
    );
    // The bottom corners are the block's own, so a hovered last row must not paint over
    // them — unless its body follows below.
    let radius = if last && !expanded {
        egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: CARD_RADIUS,
            se: CARD_RADIUS,
        }
    } else {
        egui::CornerRadius::ZERO
    };
    let anchor = thread
        .anchor_label()
        .unwrap_or_else(|| "Conversation".to_owned());
    let count = plural(thread.comments.len(), "comment");
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, radius, palette.bg_surface_hover);
    }
    // The right-hand cluster is laid out from the right edge; the text column takes what
    // is left, its excerpt elided rather than run under the avatars.
    let chevron_x = rect.right() - PAD_X - STATUS_ICON / 2.0;
    paint_icon(
        painter,
        egui::pos2(chevron_x, rect.center().y),
        STATUS_ICON,
        if expanded {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        },
        palette.text_muted,
    );
    let mut right = chevron_x - STATUS_ICON / 2.0 - GAP_SM;
    let age = thread.last_age(now);
    if !age.is_empty() {
        let galley = painter.layout_no_wrap(
            age,
            egui::FontId::proportional(CONV_META_SIZE),
            palette.text_muted,
        );
        painter.galley(
            egui::pos2(
                right - galley.size().x,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley.clone(),
            palette.text_muted,
        );
        right -= galley.size().x + GAP_MD;
    }
    for who in thread.participants().iter().take(RESOLVED_AVATAR_MAX).rev() {
        right -= RESOLVED_AVATAR / 2.0;
        crate::ui::detail::paint_author_avatar(
            painter,
            palette,
            who,
            egui::pos2(right, rect.center().y),
            RESOLVED_AVATAR,
        );
        right -= RESOLVED_AVATAR / 2.0 + GAP_XS;
    }
    let left = rect.left() + RESOLVED_ROW_INDENT;
    let count_galley = painter.layout_no_wrap(
        count.clone(),
        egui::FontId::proportional(CONV_META_SIZE),
        palette.text_muted,
    );
    let count_height = count_galley.size().y;
    let line = egui::Rect::from_min_max(
        egui::pos2(left, rect.top() + 11.0),
        egui::pos2(
            right - GAP_MD - count_galley.size().x - GAP_MD,
            rect.top() + 11.0 + count_height,
        ),
    );
    let anchor_right = paint_anchor(painter, palette, &anchor, line);
    painter.galley(
        egui::pos2(anchor_right + GAP_MD, line.top()),
        count_galley,
        palette.text_muted,
    );
    let excerpt = thread.excerpt();
    if !excerpt.is_empty() {
        let job = elided_job(
            excerpt,
            egui::FontId::proportional(MD_CODE_SIZE),
            palette.text_secondary,
            (right - GAP_MD - left).max(40.0),
        );
        let galley = painter.layout_job(job);
        let origin = egui::pos2(left, rect.bottom() - 11.0 - galley.size().y);
        painter.galley(origin, galley.clone(), palette.text_secondary);
        crate::ui::emoji::paint_emoji(painter, origin, &galley);
    }
    let label = format!("{anchor} · {count}");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    response.clicked()
}

/// A single line of text elided with an ellipsis rather than wrapped — the excerpt of a
/// folded thread, whose whole point is to stay one row tall.
fn elided_job(
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
    max_width: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    crate::ui::emoji::append_text(
        &mut job,
        text,
        egui::text::TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    job
}

/// A folded thread opened in place: the code it hangs on, its comments, the note that it
/// is resolved, and the Reply / Reopen controls — indented under its row so the block
/// still reads as one list (pull-requests.md §11).
#[allow(clippy::too_many_arguments)]
fn resolved_thread_body(
    ui: &mut egui::Ui,
    palette: &Palette,
    diff_view: &mut DiffViewState,
    diffs: &[&FileDiff],
    files: &[CommitFile],
    pr: &PullRequest,
    thread: &ConvThread<'_>,
    now: i64,
    action: &mut PullRequestsPageAction,
) {
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: RESOLVED_ROW_INDENT as i8,
            right: PAD_X as i8,
            top: 0,
            bottom: 14,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            thread_snippet(
                ui,
                palette,
                (diffs, files),
                thread,
                SnippetFit::Framed,
                action,
            );
            ui.add_space(GAP_SM);
            thread_members(ui, palette, pr, &thread.comments, now);
            ui.add_space(GAP_SM);
            resolved_note(ui, palette, thread, now);
            if let Some(root_id) = thread.root_id() {
                center_reply_block(
                    ui,
                    palette,
                    diff_view,
                    root_id,
                    true,
                    thread.thread_id(),
                    // The row's own frame already reserves the gutter this bar would add.
                    0.0,
                    action,
                );
            }
        });
}

/// The note closing an opened resolved thread. The forges do not tell us **who**
/// resolved it (neither `reviewThread.isResolved` nor Bitbucket's `resolution` reaches
/// the model), so the row states what is known: that it is resolved, and when it was
/// last spoken on.
fn resolved_note(ui: &mut egui::Ui, palette: &Palette, thread: &ConvThread<'_>, now: i64) {
    let age = thread.last_age(now);
    let text = if age.is_empty() {
        "Resolved".to_owned()
    } else {
        format!("Resolved · last reply {age}")
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (icon, _) = ui.allocate_exact_size(egui::vec2(13.0, 13.0), egui::Sense::hover());
        paint_icon(
            ui.painter(),
            icon.center(),
            13.0,
            Icon::Check,
            palette.git_added,
        );
        ui.label(conv_muted(palette, &text));
    });
}

/// The center card's Reply affordance: a "Reply" pill that swaps to the shared
/// reply editor, raising `ReplyToThread` on send (pull-requests.md §11).
#[allow(clippy::too_many_arguments)]
fn center_reply_block(
    ui: &mut egui::Ui,
    palette: &Palette,
    diff_view: &mut DiffViewState,
    reply_id: u64,
    resolved: bool,
    thread_id: Option<String>,
    pad: f32,
    action: &mut PullRequestsPageAction,
) {
    if diff_view.reply_target() == Some(reply_id) {
        foot_frame(pad).show(ui, |ui| {
            let width = ui.available_width();
            let (buffer, focus) = diff_view.reply_fields();
            let edit = reply_editor(ui, palette, buffer, focus, width, &REPLY_LABELS);
            match edit {
                ReplyEdit::Send => {
                    let body = diff_view.reply_buffer_mut().trim().to_owned();
                    if !body.is_empty() {
                        action.review_intents.push(ReviewIntent::ReplyToThread {
                            comment_id: reply_id,
                            body,
                        });
                    }
                    diff_view.cancel_reply();
                }
                ReplyEdit::Cancel => diff_view.cancel_reply(),
                ReplyEdit::Idle => {}
            }
        });
    } else {
        let (mut reply, mut resolve) = (false, false);
        // Laid out right to left, so the pair still reads Reply then Resolve.
        thread_bar(ui, pad, |ui| {
            resolve = resolve_pill(ui, palette, resolved);
            reply = reply_pill(ui, palette);
        });
        if reply {
            diff_view.open_reply(reply_id);
        }
        if resolve {
            action.review_intents.push(ReviewIntent::ResolveThread {
                thread_id,
                comment_id: reply_id,
                resolved: !resolved,
            });
        }
    }
}

/// The few lines of code shown atop an inline-comment card. GitHub carries the hunk
/// on the comment (`diff_hunk`); for Bitbucket (no hunk) fall back to a window of the
/// loaded diff when the comment is on the open file, else nothing (pull-requests.md §5).
fn inline_snippet(
    diffs: &[&FileDiff],
    path: &str,
    new: Option<u32>,
    thread: &[&PrComment],
) -> Vec<SnippetLine> {
    if let Some(hunk) = thread.iter().find_map(|c| c.context.as_deref()) {
        return hunk_snippet(hunk, INLINE_SNIPPET_LINES);
    }
    let Some(new) = new else {
        return Vec::new();
    };
    let Some(diff) = diffs.iter().find(|d| d.path == path) else {
        return Vec::new();
    };
    diff_window_snippet(diff, new).unwrap_or_else(|| source_window_snippet(diff, new))
}

/// A window of the loaded diff ending at new-side line `anchor`, with the add/delete
/// grammar carried over from the hunk (Bitbucket comments hold no hunk of their own).
/// `None` when no hunk covers the anchor — the comment sits on an unchanged line.
fn diff_window_snippet(diff: &FileDiff, anchor: u32) -> Option<Vec<SnippetLine>> {
    let hunk = diff
        .hunks
        .iter()
        .find(|h| anchor >= h.new_start && anchor < h.new_start + h.new_lines)?;
    let end = hunk
        .lines
        .iter()
        .position(|l| l.new_lineno == Some(anchor))?;
    let start = (end + 1).saturating_sub(INLINE_SNIPPET_LINES);
    Some(
        hunk.lines[start..=end]
            .iter()
            .map(|l| SnippetLine {
                old_no: l.old_lineno,
                new_no: l.new_lineno,
                kind: match l.origin {
                    LineOrigin::Addition => SnippetKind::Added,
                    LineOrigin::Deletion => SnippetKind::Deleted,
                    LineOrigin::Context => SnippetKind::Context,
                },
                text: l.content.trim_end_matches('\n').to_owned(),
            })
            .collect(),
    )
}

/// Neutral context window from the file's new-side source, used when the comment is
/// anchored outside any hunk (no add/delete colour to carry).
fn source_window_snippet(diff: &FileDiff, anchor: u32) -> Vec<SnippetLine> {
    if diff.source_lines.is_empty() {
        return Vec::new();
    }
    let end = (anchor as usize).min(diff.source_lines.len());
    let start = end.saturating_sub(INLINE_SNIPPET_LINES);
    diff.source_lines[start..end]
        .iter()
        .enumerate()
        .map(|(i, text)| SnippetLine {
            old_no: None,
            new_no: Some((start + i + 1) as u32),
            kind: SnippetKind::Context,
            text: text.clone(),
        })
        .collect()
}

/// Full-width header of the review surface (pull-requests.md §11), three stacked
/// rows: Back + title + `#number` + the health cluster + the verdict icon group +
/// **Merge**; then the identity line (state chip, author, branch flow, age); then
/// the Conversation / Files / Commits tabs. Returns the open tab.
fn review_header(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &mut PrReviewView<'_>,
    rect: egui::Rect,
    action: &mut PullRequestsPageAction,
) -> PrTab {
    let pr = review.pr;
    // Same ground as the panes below, like the list header: the tab baseline is the
    // whole separation.
    ui.painter().rect_filled(rect, 0, palette.bg_canvas);
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1.0_f32, palette.border_subtle),
    );

    // ── row 1: identity + actions ────────────────────────────────────────────
    let row1 = egui::Rect::from_x_y_ranges(
        rect.x_range(),
        egui::Rangef::new(rect.top(), rect.top() + REVIEW_HEADER_ROW1),
    );
    let center_y = row1.center().y;
    let back_rect = egui::Rect::from_center_size(
        egui::pos2(
            row1.left() + PANEL_PAD_X + DETAIL_ACTION_HEIGHT / 2.0,
            center_y,
        ),
        egui::vec2(DETAIL_ACTION_HEIGHT, DETAIL_ACTION_HEIGHT),
    );
    if detail_back_button(ui, palette, back_rect) {
        action.back = true;
    }

    // Right-hand cluster, laid out from the right edge.
    let mut x = row1.right() - PANEL_PAD_X;

    // PR-level actions, icon-only at this size.
    for (icon, label, id) in [
        (Icon::GitBranch, "Checkout", "pr_detail_checkout"),
        (
            Icon::ExternalLink,
            "Open in browser",
            "pr_detail_open_browser",
        ),
    ] {
        x -= DETAIL_ACTION_HEIGHT;
        let r = egui::Rect::from_min_size(
            egui::pos2(x, center_y - DETAIL_ACTION_HEIGHT / 2.0),
            egui::vec2(DETAIL_ACTION_HEIGHT, DETAIL_ACTION_HEIGHT),
        );
        if icon_action(ui, palette, r, icon, label, id) {
            match label {
                "Checkout" => action.checkout = true,
                _ => action.open_url = Some(pr.url.clone()),
            }
        }
        x -= GAP_XS;
    }

    // Health cluster: passing checks, unresolved threads, mergeability. A hairline
    // marks it off from the actions — it is read-only, and its icons would otherwise
    // read as three more buttons.
    x -= GAP_MD;
    ui.painter().vline(
        x,
        egui::Rangef::new(center_y - 9.0, center_y + 9.0),
        egui::Stroke::new(1.0_f32, palette.border_subtle),
    );
    x -= GAP_MD;
    x = health_cluster(ui, palette, review, x, center_y);
    x -= GAP_MD;

    let number = format!("#{}", pr.number);
    let number_galley = ui.painter().layout_no_wrap(
        number.clone(),
        egui::FontId::monospace(CHIP_SIZE),
        palette.text_muted,
    );
    x -= number_galley.size().x;
    let number_rect = egui::Rect::from_min_size(
        egui::pos2(x, center_y - number_galley.size().y / 2.0),
        number_galley.size(),
    );
    ui.painter()
        .galley(number_rect.min, number_galley, palette.text_muted);
    detail_label_accessibility(ui, number_rect, "pr_detail_number", number);
    x -= GAP_MD;

    let title_left = back_rect.right() + GAP_MD;
    let title_clip = egui::Rect::from_min_max(
        egui::pos2(title_left, row1.top()),
        egui::pos2(x.max(title_left + 40.0), row1.bottom()),
    );
    cell_text(
        ui,
        &pr.title,
        egui::FontId::new(
            DETAIL_HEADER_TITLE_SIZE,
            crate::theme::medium_family(ui.ctx()),
        ),
        palette.text_primary,
        title_left,
        center_y,
        title_clip.width(),
    );
    detail_label_accessibility(ui, title_clip, "pr_detail_header_title", pr.title.clone());

    // ── row 2: state chip, author, branch flow, age ──────────────────────────
    let row2 = egui::Rect::from_x_y_ranges(
        rect.x_range(),
        egui::Rangef::new(row1.bottom(), row1.bottom() + REVIEW_HEADER_ROW2),
    );
    let sub_y = row2.center().y;
    let (state_label, state_color) = match pr.state {
        PrState::Open => ("Open", palette.git_added),
        PrState::Draft => ("Draft", palette.text_muted),
    };
    let mut sx = state_chip(ui, state_label, state_color, title_left, sub_y);
    sx += GAP_MD;
    paint_avatar(
        ui.painter(),
        palette,
        &pr.author,
        egui::pos2(sx + SUB_AVATAR / 2.0, sub_y),
        SUB_AVATAR,
        None,
    );
    sx += SUB_AVATAR + GAP_XS + 2.0;
    let created = review
        .detail
        .map(|d| crate::pull_requests::model::relative_age(&d.created_at, now_epoch_secs()))
        .filter(|age| !age.is_empty())
        .map(|age| format!(" · {age}"))
        .unwrap_or_default();
    let subtitle = format!(
        "{} · {} → {}{}",
        pr.author, pr.source_branch, pr.dest_branch, created
    );
    cell_text(
        ui,
        &subtitle,
        egui::FontId::proportional(DETAIL_HEADER_SUBTITLE_SIZE),
        palette.text_secondary,
        sx,
        sub_y,
        (row2.right() - PANEL_PAD_X - sx).max(0.0),
    );
    detail_label_accessibility(
        ui,
        egui::Rect::from_min_max(
            egui::pos2(sx, row2.top()),
            egui::pos2(row2.right(), row2.bottom()),
        ),
        "pr_detail_header_subtitle",
        subtitle,
    );

    // ── row 3: tabs ──────────────────────────────────────────────────────────
    let row3 = egui::Rect::from_x_y_ranges(
        rect.x_range(),
        egui::Rangef::new(row2.bottom(), rect.bottom()),
    );
    review_tabs(ui, palette, review, row3, action)
}

/// Small filled state chip ("Open" / "Draft"). Returns its right edge.
fn state_chip(ui: &egui::Ui, label: &str, color: egui::Color32, left: f32, center_y: f32) -> f32 {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::FontId::new(CHIP_SIZE, crate::theme::medium_family(ui.ctx())),
        color,
    );
    let h = CHIP_SIZE + 9.0;
    let chip = egui::Rect::from_min_size(
        egui::pos2(left, center_y - h / 2.0),
        egui::vec2(galley.size().x + 16.0, h),
    );
    ui.painter()
        .rect_filled(chip, h / 2.0, with_alpha(color, 36));
    ui.painter()
        .galley(chip.center() - galley.size() / 2.0, galley, color);
    chip.right()
}

/// Passing checks · unresolved threads · mergeability, right-to-left from `right`.
/// Returns the left edge it reached.
fn health_cluster(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &PrReviewView<'_>,
    right: f32,
    center_y: f32,
) -> f32 {
    let passing = review
        .detail
        .map(|d| {
            d.check_runs
                .iter()
                .filter(|r| r.status == Checks::Passing)
                .count()
        })
        .unwrap_or(0);
    let unresolved = review
        .existing
        .values()
        .flat_map(|anchors| anchors.values())
        .filter(|thread| thread.first().is_some_and(|root| !root.resolved))
        .count();

    let mut items: Vec<(Icon, String, egui::Color32, &'static str)> = Vec::new();
    if passing > 0 {
        items.push((
            Icon::CheckCircle2,
            passing.to_string(),
            palette.git_added,
            "checks passing",
        ));
    }
    if unresolved > 0 {
        items.push((
            Icon::MessageSquare,
            unresolved.to_string(),
            palette.git_modified,
            "unresolved threads",
        ));
    }
    items.push(match review.pr.checks {
        Checks::Failing => (
            Icon::GitMerge,
            String::new(),
            palette.git_deleted,
            "not mergeable",
        ),
        _ => (
            Icon::GitMerge,
            String::new(),
            palette.git_added,
            "mergeable",
        ),
    });

    let mut x = right;
    for (icon, text, color, hint) in items.into_iter().rev() {
        let galley = (!text.is_empty()).then(|| {
            ui.painter()
                .layout_no_wrap(text.clone(), egui::FontId::proportional(META_SIZE), color)
        });
        let text_w = galley.as_ref().map_or(0.0, |g| g.size().x + 4.0);
        x -= STATUS_ICON + text_w;
        paint_icon(
            ui.painter(),
            egui::pos2(x + STATUS_ICON / 2.0, center_y),
            STATUS_ICON,
            icon,
            color,
        );
        if let Some(galley) = galley {
            ui.painter().galley(
                egui::pos2(x + STATUS_ICON + 4.0, center_y - galley.size().y / 2.0),
                galley,
                color,
            );
        }
        let hit = egui::Rect::from_min_size(
            egui::pos2(x, center_y - STATUS_ICON / 2.0),
            egui::vec2(STATUS_ICON + text_w, STATUS_ICON),
        );
        let label = if text.is_empty() {
            hint.to_owned()
        } else {
            format!("{text} {hint}")
        };
        ui.interact(hit, ui.id().with(("pr_health", hint)), egui::Sense::hover())
            .on_hover_text(label.clone())
            .widget_info(move || {
                egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label.clone())
            });
        x -= GAP_SM;
    }
    x
}

/// A square icon-only header action.
fn icon_action(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: egui::Rect,
    icon: Icon,
    label: &str,
    id: impl std::hash::Hash,
) -> bool {
    let response = ui.interact(rect, ui.id().with(id), egui::Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, RADIUS_BUTTON, palette.bg_surface_hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    paint_icon(
        ui.painter(),
        rect.center(),
        STATUS_ICON,
        icon,
        palette.text_secondary,
    );
    let owned = label.to_owned();
    response
        .clone()
        .on_hover_text(owned.clone())
        .widget_info(move || {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, owned.clone())
        });
    response.clicked()
}

/// Conversation / Files / Commits, each with its count. Persisted per PR url in
/// `ui.data`, so switching PRs starts on the conversation again.
fn review_tabs(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &PrReviewView<'_>,
    rect: egui::Rect,
    action: &mut PullRequestsPageAction,
) -> PrTab {
    let id = egui::Id::new(("pr_review_tab", review.pr.url.as_str()));
    let mut tab: PrTab = ui.data(|d| d.get_temp(id).unwrap_or_default());
    // An open file *is* the Files tab — a rail row click drives the center directly,
    // so the two can never disagree about what the center shows.
    if review.selected_file.is_some() {
        tab = PrTab::Files;
    }
    let counts = |t: PrTab| match t {
        PrTab::Conversation => review
            .detail
            .map(|d| d.comments.iter().filter(|c| c.path.is_none()).count())
            .unwrap_or(0),
        PrTab::Files => review.files.len(),
    };

    let mut x = rect.left() + PANEL_PAD_X;
    for candidate in PrTab::ALL {
        let label = candidate.label();
        let active = tab == candidate;
        let galley = ui.painter().layout_no_wrap(
            label.to_owned(),
            egui::FontId::new(
                SECTION_TITLE_SIZE,
                if active {
                    crate::theme::medium_family(ui.ctx())
                } else {
                    egui::FontFamily::Proportional
                },
            ),
            if active {
                palette.text_primary
            } else {
                palette.text_secondary
            },
        );
        let count = counts(candidate);
        let count_w = if count > 0 { 22.0 } else { 0.0 };
        let w = galley.size().x + count_w + 2.0 * TAB_PAD_X;
        let cell =
            egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(w, rect.height()));
        let response = ui.interact(
            cell,
            ui.id().with(("pr_review_tab", label)),
            egui::Sense::click(),
        );
        if response.hovered() && !active {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let center_y = cell.center().y;
        ui.painter().galley(
            egui::pos2(cell.left() + TAB_PAD_X, center_y - galley.size().y / 2.0),
            galley,
            palette.text_primary,
        );
        if count > 0 {
            ui.painter().text(
                egui::pos2(cell.right() - TAB_PAD_X, center_y),
                egui::Align2::RIGHT_CENTER,
                count.to_string(),
                egui::FontId::proportional(META_SIZE),
                palette.text_muted,
            );
        }
        if active {
            ui.painter().hline(
                egui::Rangef::new(cell.left() + 4.0, cell.right() - 4.0),
                cell.bottom() - 1.5,
                egui::Stroke::new(2.0_f32, palette.accent),
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, label.to_owned())
        });
        if response.clicked() {
            tab = candidate;
            // Leaving Files drops the open file, so coming back to the diff is an
            // explicit choice rather than a stale selection (pull-requests.md §11).
            if candidate != PrTab::Files && review.selected_file.is_some() {
                action.close_file = true;
            }
        }
        x += w;
    }
    ui.data_mut(|d| d.insert_temp(id, tab));
    tab
}

fn detail_back_button(ui: &mut egui::Ui, palette: &Palette, rect: egui::Rect) -> bool {
    let response = ui.interact(rect, ui.id().with("pr_detail_back"), egui::Sense::click());
    let fill = if response.hovered() {
        palette.bg_surface_hover
    } else {
        palette.bg_surface
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(RADIUS_BUTTON), fill);
    paint_icon(
        ui.painter(),
        rect.center(),
        STATUS_ICON,
        Icon::ArrowLeft,
        palette.text_secondary,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Back".to_owned())
    });
    response.clicked()
}

fn detail_label_accessibility(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    id: &'static str,
    label: String,
) {
    let response = ui.interact(rect, ui.id().with(id), egui::Sense::hover());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label.clone()));
}

/// What the list filters leave out of the changed files, in the rail and in the
/// column alike: the table of contents and the column never disagree.
struct HiddenFiles<'a> {
    /// The files already opened, under **Unread only**.
    viewed: Option<&'a HashSet<String>>,
    tests: bool,
}

impl HiddenFiles<'_> {
    fn hides(&self, path: &str) -> bool {
        self.viewed.is_some_and(|viewed| viewed.contains(path))
            || (self.tests && is_test_path(path))
    }

    /// Indices of the files left, in list order.
    fn shown_in(&self, review: &PrReviewView<'_>) -> Vec<usize> {
        let hides_minor = review.minor_changes.is_hiding();
        review
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| !self.hides(&file.path))
            .map(|(idx, _)| idx)
            .filter(|&idx| !(hides_minor && review.is_minor_file(idx)))
            .collect()
    }

    fn nothing_shown_message(&self, review: &PrReviewView<'_>) -> &'static str {
        match (self.viewed, self.tests, review.minor_changes.is_hiding()) {
            (Some(_), _, _) => "All files viewed",
            (None, true, true) => "Only tests and minor changes",
            (None, false, true) => "Only minor changes",
            (None, _, false) => "Only test files changed",
        }
    }
}

fn review_file_list(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &PrReviewView<'_>,
    view: FileViewMode,
    hidden: &HiddenFiles<'_>,
    collapsed: &mut HashSet<String>,
    action: &mut PullRequestsPageAction,
) {
    if review.files_loading && review.files.is_empty() {
        ui.label(muted(palette, "Loading changed files…"));
        return;
    }
    if let Some(error) = review.files_error {
        ui.label(muted(palette, error));
        return;
    }
    if review.files.is_empty() {
        ui.label(muted(palette, "No file changes"));
        return;
    }
    let visible = hidden.shown_in(review);
    if visible.is_empty() {
        ui.label(muted(palette, hidden.nothing_shown_message(review)));
        return;
    }
    // Rows abut with hairline separators, matching the commit-detail file list;
    // scoped so the zeroed spacing doesn't bleed into the sections below.
    // `ordered` records the file indices in display order so ↑/↓ can step the
    // selection through exactly what is on screen (flat order, or tree-leaf order).
    let mut ordered: Vec<usize> = Vec::new();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        match view {
            FileViewMode::Flat => {
                for (row_idx, idx) in visible.iter().copied().enumerate() {
                    if row_idx > 0 {
                        row_separator(ui, palette);
                    }
                    ordered.push(idx);
                    let file = &review.files[idx];
                    review_file_row(ui, palette, review, idx, file, &file.path, 0.0, action);
                }
            }
            FileViewMode::Tree => {
                let paths: Vec<&str> = visible
                    .iter()
                    .map(|idx| review.files[*idx].path.as_str())
                    .collect();
                let rows = file_tree::tree_rows(&paths, collapsed);
                let mut toggle: Option<String> = None;
                for row in rows {
                    match row {
                        TreeRow::Dir {
                            name,
                            full_path,
                            depth,
                            collapsed: is_collapsed,
                        } => {
                            let indent = depth as f32 * file_list::TREE_INDENT_STEP;
                            let row = file_list::DirRow {
                                name: &name,
                                indent,
                                collapsed: is_collapsed,
                                density: file_list::RowDensity::Regular,
                            };
                            if file_list::dir_row(ui, palette, &row).clicked() {
                                toggle = Some(full_path);
                            }
                        }
                        TreeRow::File { index, depth } => {
                            let idx = visible[index];
                            ordered.push(idx);
                            let file = &review.files[idx];
                            let indent = depth as f32 * file_list::TREE_INDENT_STEP;
                            review_file_row(
                                ui,
                                palette,
                                review,
                                idx,
                                file,
                                leaf_name(&file.path),
                                indent,
                                action,
                            );
                        }
                    }
                }
                if let Some(dir) = toggle {
                    if !collapsed.remove(&dir) {
                        collapsed.insert(dir);
                    }
                }
            }
        }
    });

    if let Some(target) = file_nav_target(ui, review.selected_file, &ordered) {
        // The keyboard-picked row follows the selection into the viewport; a click
        // never requests a scroll (its row is already visible).
        file_list::request_row_scroll(ui, pr_file_scroll_id(), target);
        action.select_file = Some(target);
    }
}

/// `pr_review_rail`-scoped id under which keyboard navigation parks the row to
/// scroll into view, consumed by the matching row on the next frame.
fn pr_file_scroll_id() -> egui::Id {
    egui::Id::new("pr_review_file_scroll")
}

/// ↑/↓ over the changed-files rail (mirrors the git sidebar): with a file open
/// and no text field capturing keys, step the selection to the previous/next file
/// in display order, wrapping at both ends. Returns the file index to select.
fn file_nav_target(ui: &egui::Ui, selected: Option<usize>, ordered: &[usize]) -> Option<usize> {
    if selected.is_none() || ordered.is_empty() || ui.ctx().egui_wants_keyboard_input() {
        return None;
    }
    let forward = ui.input(|input| {
        input.events.iter().find_map(|event| match event {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if no_modifiers(*modifiers) => match key {
                egui::Key::ArrowDown => Some(true),
                egui::Key::ArrowUp => Some(false),
                _ => None,
            },
            _ => None,
        })
    })?;
    let len = ordered.len();
    let current = selected.and_then(|sel| ordered.iter().position(|&idx| idx == sel));
    let target = match (current, forward) {
        (Some(index), true) => (index + 1) % len,
        (None, true) => 0,
        (Some(0) | None, false) => len - 1,
        (Some(index), false) => index - 1,
    };
    Some(ordered[target])
}

fn no_modifiers(modifiers: egui::Modifiers) -> bool {
    !modifiers.command
        && !modifiers.mac_cmd
        && !modifiers.alt
        && !modifiers.ctrl
        && !modifiers.shift
}

#[allow(clippy::too_many_arguments)]
fn review_file_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &PrReviewView<'_>,
    idx: usize,
    file: &CommitFile,
    display: &str,
    indent: f32,
    action: &mut PullRequestsPageAction,
) {
    let indicators = file_indicators_for(review, &file.path);
    let out = file_row(
        ui,
        palette,
        egui::Sense::click(),
        &FileRow {
            path: display,
            kind: file.kind,
            additions: file.additions,
            deletions: file.deletions,
            selected: review.selected_file == Some(idx),
            stats_hidden_on_hover: false,
            indent,
            trailing_reserved: indicators.reserved_width(),
            density: file_list::RowDensity::Regular,
        },
    );
    paint_file_indicators(
        ui,
        palette,
        out.trailing_rect,
        &file.path,
        indicators,
        review.selected_file == Some(idx),
        out.hovered,
    );
    let response = out.response.on_hover_text(&file.path);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            true,
            review.selected_file == Some(idx),
            &file.path,
        )
    });
    file_list::consume_row_scroll(ui, &response, pr_file_scroll_id(), &idx);
    if response.clicked() {
        action.select_file = Some(idx);
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct FileIndicators {
    forge: bool,
    agent: bool,
}

impl FileIndicators {
    fn reserved_width(self) -> f32 {
        let mut width = 0.0;
        if self.forge {
            width += 16.0;
        }
        if self.agent {
            width += 16.0;
        }
        if width > 0.0 {
            width + 4.0
        } else {
            0.0
        }
    }
}

fn file_indicators_for(review: &PrReviewView<'_>, path: &str) -> FileIndicators {
    FileIndicators {
        forge: review
            .draft
            .get(path)
            .is_some_and(|comments| !comments.is_empty()),
        agent: review
            .agent_notes
            .get(path)
            .is_some_and(|comments| !comments.is_empty()),
    }
}

fn paint_file_indicators(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: egui::Rect,
    path: &str,
    indicators: FileIndicators,
    selected: bool,
    hovered: bool,
) {
    if indicators.reserved_width() <= 0.0 {
        return;
    }
    let mut x = rect.left();
    let y = rect.center().y;
    let active = selected || hovered;
    if indicators.forge {
        x += file_indicator_icon(
            ui,
            palette,
            egui::pos2(x, y),
            Icon::MessageSquarePlus,
            palette.accent,
            active,
            format!("{path}: has review comments"),
        );
    }
    if indicators.agent {
        file_indicator_icon(
            ui,
            palette,
            egui::pos2(x, y),
            Icon::Sparkles,
            palette.accent_ai,
            active,
            format!("{path}: has agent notes"),
        );
    }
}

fn file_indicator_icon(
    ui: &mut egui::Ui,
    palette: &Palette,
    pos: egui::Pos2,
    icon: Icon,
    color: egui::Color32,
    active: bool,
    label: String,
) -> f32 {
    let width = 16.0;
    let rect = egui::Rect::from_center_size(
        egui::pos2(pos.x + width / 2.0, pos.y),
        egui::vec2(width, 18.0),
    );
    let tint = if active { color } else { palette.text_muted };
    paint_icon(ui.painter(), rect.center(), 12.0, icon, tint);
    let response = ui.interact(
        rect,
        ui.id().with(("pr_file_indicator", label.as_str())),
        egui::Sense::hover(),
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label.clone()));
    width
}

/// Author block of the detail (pull-requests.md §11): avatar + name, the
/// `source → dest` branch flow and a right-aligned "Created" age, then a reviewers +
/// labels meta-row and the PR body in a card.
/// `aside` tells it the reviewers already have a card of their own beside the column,
/// so the meta-row drops its cluster rather than naming them twice.
fn review_meta(ui: &mut egui::Ui, palette: &Palette, review: &PrReviewView<'_>, aside: bool) {
    let pr = review.pr;
    // No author block over the body: author, branches and age are already the surface
    // header's second line, and repeating them under the tabs reads as a rendering slip
    // rather than as context (§11).
    meta_row(ui, palette, pr, aside);

    let body = review.detail.map(|d| d.body.trim()).unwrap_or("");
    if !body.is_empty() {
        ui.add_space(10.0);
        markdown(ui, palette, body);
    }
}

/// Reviewers cluster + labels under the author block (pull-requests.md §11). Hidden
/// when the PR carries neither.
fn meta_row(ui: &mut egui::Ui, palette: &Palette, pr: &PullRequest, rail: bool) {
    // With the rail up, both the reviewers and the labels are named there: the row
    // would only repeat it under the author block.
    let (reviewers, labels) = if rail {
        (&[][..], &[][..])
    } else {
        (&pr.reviewers[..], &pr.labels[..])
    };
    if reviewers.is_empty() && labels.is_empty() {
        return;
    }
    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        if !reviewers.is_empty() {
            ui.label(
                egui::RichText::new("Reviewers")
                    .size(META_SIZE)
                    .color(palette.text_muted),
            );
            let shown = reviewers.len().min(REVIEWER_MAX);
            let step = REVIEWER_AVATAR - REVIEWER_OVERLAP;
            let mut width = REVIEWER_AVATAR + step * shown.saturating_sub(1) as f32;
            if reviewers.len() > shown {
                width += 22.0;
            }
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(width, REVIEWER_AVATAR), egui::Sense::hover());
            reviewer_stack(ui, palette, reviewers, rect.x_range(), rect.center().y);
        }
        for label in labels {
            neutral_pill(ui, palette, label);
        }
    });
}

/// A small outlined neutral pill (design-system §4 pill grammar): labels and the
/// conversation role tags. Deliberately monochrome — the `accent.ai` hue stays
/// reserved for AI/agent surfaces (§1).
fn neutral_pill(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    let label = text.to_owned();
    let galley = ui.painter().layout_no_wrap(
        label.clone(),
        egui::FontId::proportional(11.0),
        palette.text_secondary,
    );
    let size = galley.size() + egui::vec2(14.0, 6.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect(
        rect,
        egui::CornerRadius::same(crate::theme::RADIUS_PILL),
        palette.bg_surface,
        egui::Stroke::new(1.0_f32, palette.border_subtle),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        rect.center() - galley.size() / 2.0,
        galley,
        palette.text_secondary,
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label.clone()));
}

/// Wall-clock Unix seconds for humanizing the PR's "Created" age; the model layer
/// stays pure (it takes `now` as an argument).
pub(crate) fn now_epoch_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The Files toolbar's commit scope (per-commit diff: T5). Picking a commit narrows
/// the rail's files and the diff to `commit^..commit`; **All commits** restores the
/// cumulative three-dot range. It is the only place the PR's commits are listed.
fn commits_dropdown(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &PrReviewView<'_>,
    rect: egui::Rect,
    action: &mut PullRequestsPageAction,
) {
    let current = review
        .selected_commit
        .and_then(|sha| review.commits.iter().find(|c| c.sha == sha))
        .map(|c| c.subject.as_str())
        .unwrap_or("All commits");
    let response = ui.interact(rect, ui.id().with("pr_commit_scope"), egui::Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, RADIUS_BUTTON, palette.bg_surface_hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().rect_stroke(
        rect,
        RADIUS_BUTTON,
        egui::Stroke::new(1.0_f32, palette.border_subtle),
        egui::StrokeKind::Inside,
    );
    let center_y = rect.center().y;
    paint_icon(
        ui.painter(),
        egui::pos2(rect.left() + 10.0 + CHIP_SIZE / 2.0, center_y),
        CHIP_SIZE,
        Icon::GitCommit,
        palette.text_muted,
    );
    let count = review.commits.len().to_string();
    let count_w = 10.0 + count.len() as f32 * 7.0 + STATUS_ICON;
    cell_text(
        ui,
        current,
        egui::FontId::proportional(META_SIZE),
        palette.text_secondary,
        rect.left() + 10.0 + CHIP_SIZE + 6.0,
        center_y,
        (rect.width() - 26.0 - CHIP_SIZE - count_w).max(0.0),
    );
    ui.painter().text(
        egui::pos2(rect.right() - 10.0 - STATUS_ICON, center_y),
        egui::Align2::RIGHT_CENTER,
        count,
        egui::FontId::proportional(META_SIZE),
        palette.text_muted,
    );
    paint_icon(
        ui.painter(),
        egui::pos2(rect.right() - 10.0 - STATUS_ICON / 2.0, center_y),
        STATUS_ICON,
        Icon::ChevronDown,
        palette.text_muted,
    );
    let label = current.to_owned();
    response.widget_info(move || {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label.clone())
    });

    egui::Popup::menu(&response)
        .style(crate::theme::menu_style)
        .show(|ui| {
            ui.set_min_width(240.0);
            if ui
                .radio(review.selected_commit.is_none(), "All commits")
                .clicked()
            {
                action.select_commit = Some(CommitSelection::All);
            }
            for commit in review.commits {
                let selected = review.selected_commit == Some(commit.sha.as_str());
                if ui
                    .radio(selected, format!("{}  {}", commit.short, commit.subject))
                    .clicked()
                {
                    action.select_commit = Some(CommitSelection::Commit(commit.sha.clone()));
                }
            }
        });
}

/// The file-list filters the rail band owns; the minor changes are the review's.
struct ListFilters<'a> {
    unread_count: usize,
    unread_only: &'a mut bool,
    test_count: usize,
    hide_tests: &'a mut bool,
}

/// The head of the rail: the list filters, the list's own view toggle pinned right.
/// How many files there are is the tab's to say, the ± totals the toolbar's.
fn list_filters(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &PrReviewView<'_>,
    view: FileViewMode,
    filters: ListFilters<'_>,
    action: &mut PullRequestsPageAction,
) {
    let unread = FilterChip {
        icon: Icon::EyeOff,
        tally: Tally::Count(filters.unread_count),
        selected: *filters.unread_only,
        label: "Unread only",
        hint: "Unread only".to_owned(),
    };
    let tests = FilterChip {
        icon: Icon::FlaskConical,
        tally: Tally::Count(filters.test_count),
        selected: *filters.hide_tests,
        label: "Hide tests",
        hint: "Hide tests".to_owned(),
    };
    ui.horizontal(|ui| {
        *filters.unread_only ^= filter_chip(ui, palette, &unread);
        *filters.hide_tests ^= filter_chip(ui, palette, &tests);
        action.toggle_minor_changes |= filter_chip(ui, palette, &minor_changes_chip(review));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(target) = file_list::view_toggle(ui, palette, view) {
                action.set_file_view = Some(target);
            }
        });
    });
}

fn minor_changes_chip(review: &PrReviewView<'_>) -> FilterChip {
    let chip = FilterChip {
        icon: Icon::Sparkles,
        tally: Tally::Unknown,
        selected: review.minor_changes.is_hiding(),
        label: HIDE_MINOR_CHANGES,
        hint: HIDE_MINOR_CHANGES.to_owned(),
    };
    match review.minor_changes {
        MinorChanges::Unsorted if review.files.is_empty() => FilterChip {
            tally: Tally::Count(0),
            ..chip
        },
        MinorChanges::Unsorted => chip,
        MinorChanges::Sorting => FilterChip {
            tally: Tally::Pending,
            label: FINDING_MINOR_CHANGES,
            hint: FINDING_MINOR_CHANGES.to_owned(),
            ..chip
        },
        MinorChanges::Sorted { .. } => {
            let (minor, others): (Vec<usize>, Vec<usize>) =
                (0..review.files.len()).partition(|&idx| review.is_minor_file(idx));
            let hunks: usize = others
                .iter()
                .map(|&idx| review.minor_hunks_of(idx).len())
                .sum();
            FilterChip {
                tally: Tally::Count(minor.len() + hunks),
                hint: format!(
                    "{HIDE_MINOR_CHANGES} — {}, {} in other files",
                    plural(minor.len(), "file"),
                    plural(hunks, "change"),
                ),
                ..chip
            }
        }
    }
}

const FINDING_MINOR_CHANGES: &str = "Finding the minor changes…";
const HIDE_MINOR_CHANGES: &str = "Hide minor changes";

/// How much a filter leaves out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tally {
    Count(usize),
    /// Not worked out yet: the click asks for it.
    Unknown,
    Pending,
}

struct FilterChip {
    icon: Icon,
    tally: Tally,
    selected: bool,
    label: &'static str,
    /// Hover text.
    hint: String,
}

/// An icon + count chip filtering the rail's file list. Returns `true` on a click.
fn filter_chip(ui: &mut egui::Ui, palette: &Palette, chip: &FilterChip) -> bool {
    let icon_w = 12.0;
    let gap = 5.0;
    let count_galley = match chip.tally {
        Tally::Count(count) => Some(ui.painter().layout_no_wrap(
            count.to_string(),
            egui::FontId::proportional(11.0),
            egui::Color32::PLACEHOLDER,
        )),
        Tally::Unknown | Tally::Pending => None,
    };
    let count_w = count_galley
        .as_ref()
        .map_or(0.0, |galley| gap + galley.size().x);
    let size = egui::vec2(9.0 + icon_w + count_w + 9.0, 24.0);
    let selected = chip.selected;
    let enabled = match chip.tally {
        Tally::Count(count) => count > 0 || selected,
        Tally::Unknown => true,
        Tally::Pending => false,
    };
    let (rect, response, hovered) = clickable(ui, size, enabled);
    let fill = if selected {
        palette.accent_subtle
    } else if hovered {
        palette.bg_surface_hover
    } else {
        palette.bg_surface
    };
    let stroke = if selected {
        egui::Stroke::new(1.0_f32, with_alpha(palette.accent, 150))
    } else {
        egui::Stroke::new(1.0_f32, palette.border_subtle)
    };
    ui.painter().rect(
        rect,
        egui::CornerRadius::same(RADIUS_BUTTON),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    let content = if selected || hovered {
        palette.accent
    } else if enabled {
        palette.text_secondary
    } else {
        palette.text_muted
    };
    let center_y = rect.center().y;
    let icon_center = egui::pos2(rect.left() + 9.0 + icon_w / 2.0, center_y);
    if chip.tally == Tally::Pending {
        let spinner = egui::Rect::from_center_size(icon_center, egui::Vec2::splat(icon_w + 2.0));
        Spinner::new().color(content).paint_at(ui, spinner);
    } else {
        paint_icon(ui.painter(), icon_center, icon_w, chip.icon, content);
    }
    if let Some(galley) = count_galley {
        let left = icon_center.x + icon_w / 2.0 + gap;
        let top = center_y - galley.size().y / 2.0;
        ui.painter().galley(egui::pos2(left, top), galley, content);
    }
    response.clone().on_hover_text(&chip.hint).widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, selected, chip.label)
    });
    response.clicked()
}

/// Section heading in the commit-detail language: bold primary text, preceded by
/// the standard top margin.
fn band_title(ui: &mut egui::Ui, palette: &Palette, title: &str) {
    ui.add_space(SECTION_TOP_MARGIN);
    ui.label(
        egui::RichText::new(title)
            .size(SECTION_TITLE_SIZE)
            .strong()
            .color(palette.text_primary),
    );
    ui.add_space(6.0);
}

fn verdict_tint(palette: &Palette, verdict: ReviewVerdict) -> egui::Color32 {
    match verdict {
        ReviewVerdict::Comment => palette.accent,
        ReviewVerdict::RequestChanges => palette.git_deleted,
        ReviewVerdict::Approve => palette.git_added,
    }
}

/// **Your review** (pull-requests.md §11): the agent line, the verdict rows, the
/// pending drafts, the summary and Submit — the one place a review leaves the app.
fn your_review_block(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &mut PrReviewView<'_>,
    action: &mut PullRequestsPageAction,
) {
    let drafts = crate::review::count(review.draft);
    let to_review = review.pr.role == PrRole::ToReview;
    if !to_review && drafts == 0 && review.summary.trim().is_empty() {
        return;
    }
    ui.add_space(SECTION_TOP_MARGIN);
    comment_frame(palette)
        .inner_margin(egui::Margin::same(BLOCK_PAD))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new("Your review")
                    .size(SECTION_TITLE_SIZE)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.add_space(GAP_SM);
            if to_review {
                agent_line(ui, palette, review, action);
                ui.add_space(GAP_SM);
            }
            verdict_rows(ui, palette, review.verdict);
            if drafts > 0 {
                drafts_line(ui, palette, review.pr.url.as_str(), drafts);
            }
            ui.add_space(GAP_SM);
            summary_field(ui, palette, review.summary);
            ui.add_space(GAP_SM);
            if let Some(error) = review.post_error {
                ui.label(
                    egui::RichText::new(error)
                        .size(12.0)
                        .color(palette.git_deleted),
                );
                ui.add_space(GAP_XS);
            }
            submit_review_button(ui, palette, review, drafts, action);
        });
}

/// The agent's place in *Your review* (pull-requests.md §12): the launch while the
/// worktree has no agent at work, then where it stands and the way to it.
fn agent_line(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &PrReviewView<'_>,
    action: &mut PullRequestsPageAction,
) {
    let status = match review.local.agent {
        AgentBadge::Working => "reviewing…",
        AgentBadge::Waiting => "needs you",
        AgentBadge::Done => "review ready",
        AgentBadge::Idle | AgentBadge::None => {
            let label = format!("Review with {}", review.agent);
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), DETAIL_ACTION_HEIGHT),
                egui::Sense::hover(),
            );
            let style = ActionStyle::AgentOutline;
            if action_button(ui, palette, rect, &label, style, "pr_review_with_agent").clicked() {
                action.agent = Some(AgentAction::Launch(AgentLaunch {
                    target: PrTarget::Open,
                    task: AgentTask::Review,
                    agent: None,
                }));
            }
            return;
        }
    };
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(format!("{} {status}", review.agent))
                .size(CONV_META_SIZE)
                .color(palette.accent_ai),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = RowAction::OpenAgent.label();
            let width = action_button_width(ui, label, ActionStyle::Neutral);
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(width, MERGE_BTN_H), egui::Sense::hover());
            if action_button(
                ui,
                palette,
                rect,
                label,
                ActionStyle::Neutral,
                "pr_open_agent",
            )
            .clicked()
            {
                action.agent = Some(AgentAction::Open(PrTarget::Open));
            }
        });
    });
}

fn verdict_rows(ui: &mut egui::Ui, palette: &Palette, verdict: &mut ReviewVerdict) {
    let options = [
        (
            ReviewVerdict::Comment,
            "Comment only",
            "Comment-only review",
        ),
        (
            ReviewVerdict::RequestChanges,
            "Request changes",
            "Request changes",
        ),
        (ReviewVerdict::Approve, "Approve", "Approve"),
    ];
    for (option, text, name) in options {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), VERDICT_ROW_HEIGHT),
            egui::Sense::click(),
        );
        let selected = *verdict == option;
        let tint = verdict_tint(palette, option);
        if selected {
            ui.painter()
                .rect_filled(rect, EDITOR_RADIUS, with_alpha(tint, 26));
        } else if response.hovered() {
            ui.painter()
                .rect_filled(rect, EDITOR_RADIUS, palette.bg_surface_hover);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let dot = egui::pos2(rect.left() + VERDICT_PAD_X + VERDICT_DOT, rect.center().y);
        if selected {
            ui.painter().circle_filled(dot, VERDICT_DOT, tint);
            ui.painter()
                .circle_filled(dot, VERDICT_DOT_CORE, palette.lane_node_text);
        } else {
            ui.painter()
                .circle_filled(dot, VERDICT_DOT, palette.bg_canvas);
            ui.painter().circle_stroke(
                dot,
                VERDICT_DOT - 0.5,
                egui::Stroke::new(1.0_f32, palette.border_input),
            );
        }
        let (family, ink) = if selected {
            (crate::theme::medium_family(ui.ctx()), palette.text_primary)
        } else {
            (egui::FontFamily::Proportional, palette.text_secondary)
        };
        ui.painter().text(
            egui::pos2(dot.x + VERDICT_DOT + VERDICT_LABEL_GAP, rect.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            egui::FontId::new(CONV_AUTHOR_SIZE, family),
            ink,
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, selected, name)
        });
        if response.clicked() {
            *verdict = option;
        }
        ui.add_space(VERDICT_ROW_GAP);
    }
}

fn summary_field(ui: &mut egui::Ui, palette: &Palette, summary: &mut String) {
    let field_id = ui.id().with("pr_review_summary");
    let ring = if ui.memory(|m| m.has_focus(field_id)) {
        egui::Stroke::new(1.5_f32, palette.accent)
    } else {
        egui::Stroke::new(1.0_f32, palette.border_input)
    };
    egui::Frame::new()
        .fill(palette.bg_canvas)
        .stroke(ring)
        .corner_radius(egui::CornerRadius::same(EDITOR_RADIUS))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(summary)
                    .id(field_id)
                    // `TextEdit::margin` is ignored on a custom frame: the padding rides on it.
                    .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(
                        EDITOR_PAD_X as i8,
                        EDITOR_PAD_Y as i8,
                    )))
                    .desired_rows(2)
                    .desired_width(ui.available_width())
                    .font(egui::FontId::proportional(EDITOR_TEXT_SIZE))
                    .hint_text("Summary (optional)"),
            );
        });
}

fn drafts_line(ui: &mut egui::Ui, palette: &Palette, pr_url: &str, drafts: usize) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(plural(drafts, "draft comment"))
                .size(CONV_META_SIZE)
                .color(palette.text_secondary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.link("View in Files").clicked() {
                let tab_id = egui::Id::new(("pr_review_tab", pr_url));
                ui.data_mut(|d| d.insert_temp(tab_id, PrTab::Files));
            }
        });
    });
}

fn submit_review_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &PrReviewView<'_>,
    drafts: usize,
    action: &mut PullRequestsPageAction,
) {
    let empty_comment_review = *review.verdict == ReviewVerdict::Comment
        && drafts == 0
        && review.summary.trim().is_empty();
    let label = submit_review_label(
        *review.verdict,
        drafts,
        review.posting,
        empty_comment_review,
    );
    let enabled = !review.posting && !empty_comment_review;
    let size = egui::vec2(ui.available_width(), 32.0);
    let (rect, response, hovered) = clickable(ui, size, enabled);
    let fill = if !enabled {
        palette.state_disabled
    } else if hovered {
        palette.accent_hover
    } else {
        palette.accent
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(RADIUS_BUTTON), fill);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        &label,
        egui::FontId::proportional(13.0),
        palette.lane_node_text,
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label.clone()));
    if response.clicked() {
        action.submit_review = true;
    }
}

/// **Merge** closing the rail, under what says whether it can go (pull-requests.md §11).
fn merge_section(ui: &mut egui::Ui, palette: &Palette, action: &mut PullRequestsPageAction) {
    ui.add_space(SECTION_TOP_MARGIN);
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), DETAIL_ACTION_HEIGHT),
        egui::Sense::hover(),
    );
    if merge_button(ui, palette, rect, "pr_rail_merge") {
        action.merge_open = true;
    }
}

fn submit_review_label(
    verdict: ReviewVerdict,
    count: usize,
    posting: bool,
    empty_comment_review: bool,
) -> String {
    if posting {
        return "Submitting…".to_owned();
    }
    if empty_comment_review {
        return "Nothing to submit".to_owned();
    }
    match verdict {
        ReviewVerdict::Comment => match count {
            0 => "Submit comment".to_owned(),
            1 => "Submit 1 comment".to_owned(),
            n => format!("Submit {n} comments"),
        },
        ReviewVerdict::Approve => match count {
            0 => "Approve".to_owned(),
            1 => "Approve + 1 comment".to_owned(),
            n => format!("Approve + {n} comments"),
        },
        ReviewVerdict::RequestChanges => match count {
            0 => "Request changes".to_owned(),
            1 => "Request changes + 1 comment".to_owned(),
            n => format!("Request changes + {n} comments"),
        },
    }
}

/// The **Files** tab (pull-requests.md §11): every changed file diffed in **one
/// continuous column**, one band per file, in the rail's order. The rail is the
/// column's table of contents — picking a row scrolls to that band. A slim toolbar
/// above it carries the commit scope and the thread navigator.
fn review_diff(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &mut PrReviewView<'_>,
    rect: egui::Rect,
    action: &mut PullRequestsPageAction,
) {
    ui.painter().rect_filled(rect, 0, palette.bg_canvas);
    let toolbar_rect = egui::Rect::from_x_y_ranges(
        rect.x_range(),
        egui::Rangef::new(rect.top(), rect.top() + DIFF_TOOLBAR_HEIGHT),
    );
    diff_toolbar(ui, palette, review, toolbar_rect, action);

    let body = egui::Rect::from_x_y_ranges(
        rect.x_range(),
        egui::Rangef::new(toolbar_rect.bottom(), rect.bottom()),
    );
    let mut area = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(body)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );

    let shown = column_files(&area, review);
    if shown.is_empty() {
        diff_placeholder(&mut area, palette, review);
        return;
    }
    diff_column(&mut area, palette, review, &shown, action);
}

/// The changed files the column draws, in rail order.
fn column_files(ui: &egui::Ui, review: &PrReviewView<'_>) -> Vec<usize> {
    let url = review.pr.url.as_str();
    let unread_only: bool = ui.data(|d| {
        d.get_temp(egui::Id::new(("pr_review_unread_only", url)))
            .unwrap_or(false)
    });
    let hide_tests: bool = ui.data(|d| {
        d.get_temp(egui::Id::new(("pr_review_hide_tests", url)))
            .unwrap_or(false)
    });
    let viewed: HashSet<String> = ui.data(|d| {
        d.get_temp(egui::Id::new(("pr_review_viewed_files", url)))
            .unwrap_or_default()
    });
    let hidden = HiddenFiles {
        viewed: unread_only.then_some(&viewed),
        tests: hide_tests,
    };
    hidden.shown_in(review)
}

/// The column itself: one band per file inside a single vertical scroll.
///
/// Bands whose height is already known and that sit well outside the viewport are
/// **not drawn** — their space is reserved instead. A PR is dozens of files and
/// thousands of rows; laying every one of them out on every frame is what made a
/// continuous view unaffordable before. The measured height is kept per (file,
/// width) so a resize re-measures rather than reserving a stale height.
///
/// A height goes stale out of sight too: a diff lands in a band measured while it was
/// loading. What is on screen holds still when such a band is measured again above it,
/// and the file asked for is held at the top until its surroundings stop moving.
fn diff_column(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &mut PrReviewView<'_>,
    shown: &[usize],
    action: &mut PullRequestsPageAction,
) {
    let url = review.pr.url.to_owned();
    let folded_id = egui::Id::new(("pr_review_folded", url.as_str()));
    let sizes_id = band_sizes_id(&url);
    let mut folded: HashSet<String> = ui.data(|d| d.get_temp(folded_id).unwrap_or_default());
    let mut sizes: HashMap<String, BandSize> =
        ui.data(|d| d.get_temp(sizes_id).unwrap_or_default());
    let mut review_out: Vec<ReviewIntent> = Vec::new();
    let mut resized = false;
    let mut grown_above = 0.0;
    let mut has_revealed = false;

    let column = egui::ScrollArea::vertical()
        .id_salt(("pr_review_column", url.as_str()))
        .auto_shrink([false, false])
        // The bands a scroll passes through change height as they are drawn: an animation
        // would keep heading for where the target was.
        .animated(false)
        .show(ui, |ui| {
            let content_top = ui.cursor().top();
            ui.set_width(ui.available_width());
            ui.add_space(PANEL_PAD_Y);
            let width = ui.available_width();
            // Culling margin: a screenful either side, so scrolling never lands on a
            // band that has not been laid out yet.
            let viewport = ui.clip_rect();
            let visible = viewport.expand2(egui::vec2(0.0, viewport.height()));
            for (position, &idx) in shown.iter().enumerate() {
                let Some(file) = review.files.get(idx) else {
                    continue;
                };
                let path = file.path.clone();
                let folded_hunks = if review.minor_changes.is_hiding() {
                    review.minor_hunks_of(idx)
                } else {
                    BTreeSet::new()
                };
                let top = ui.cursor().top();
                let settled_top = top - grown_above;
                let measured = sizes.get(&path).copied();
                let known = measured
                    .filter(|size| {
                        (size.width - width).abs() < 0.5
                            && size.layout == review.diff_layout
                            && size.folded_hunks == folded_hunks.len()
                    })
                    .map(|size| size.height);
                let offscreen = known.is_some_and(|h| {
                    settled_top > visible.bottom() || settled_top + h < visible.top()
                });
                let band = if offscreen {
                    let height = known.unwrap_or_default();
                    // Not `allocate_space`: the measure already holds the item spacing.
                    ui.add_space(height);
                    egui::Rect::from_min_size(
                        egui::pos2(ui.min_rect().left(), top),
                        egui::vec2(width, height),
                    )
                } else {
                    let mut reveal = None;
                    match (
                        review.diffs.get(idx).copied().flatten(),
                        review.diff_errors.get(idx).copied().flatten(),
                    ) {
                        (Some(diff), _) => {
                            let state = review.file_views.entry(path.clone()).or_default();
                            let out = crate::ui::diff_view::diff_view_band(
                                ui,
                                palette,
                                diff,
                                BandDisplay {
                                    layout: review.diff_layout,
                                    collapsed: folded.contains(&path),
                                    folded_hunks: &folded_hunks,
                                },
                                state,
                                Some(&mut DiffReview {
                                    comments: review.agent_notes,
                                    forge: Some(review.draft),
                                    existing: review.existing,
                                    agent: review.agent,
                                    intents: &mut review_out,
                                    worktree: None,
                                }),
                            );
                            if out.toggled {
                                if !folded.remove(&path) {
                                    folded.insert(path.clone());
                                }
                                sizes.remove(&path);
                            }
                            reveal = out.reveal;
                            if let Some(layout) = out.set_layout {
                                action.set_diff_layout = Some(layout);
                            }
                        }
                        (None, error) => pending_band(ui, palette, file, error),
                    }
                    let height = ui.cursor().top() - top;
                    let size = BandSize {
                        width,
                        layout: review.diff_layout,
                        folded_hunks: folded_hunks.len(),
                        height,
                    };
                    sizes.insert(path.clone(), size);
                    let before = measured.map(|size| size.height);
                    resized |= before.is_none_or(|before| (height - before).abs() > 0.5);
                    if let Some(before) = before {
                        if settled_top + before <= viewport.top() {
                            grown_above += height - before;
                        }
                    }
                    let rect = egui::Rect::from_min_size(
                        egui::pos2(ui.min_rect().left(), top),
                        egui::vec2(width, height),
                    );
                    // A line the conversation asked to reveal: the band's own scroll
                    // area owns the horizontal axis only, so the scroll is ours.
                    if let Some(row) = reveal {
                        ui.scroll_to_rect(row, Some(egui::Align::Center));
                        has_revealed = true;
                        *review.scroll_to_file = None;
                    }
                    rect
                };
                if *review.scroll_to_file == Some(idx) {
                    ui.scroll_to_rect(band, Some(egui::Align::TOP));
                }
                // Each band is an outlined card of its own, so what separates two files
                // is air, not a rule: a hairline against a card's own outline reads as
                // a double border.
                if position + 1 < shown.len() {
                    ui.add_space(BAND_GAP);
                }
            }
            // A file the filters keep out of the column can never be scrolled to:
            // dropping the request beats holding it against a band that will not come.
            if review
                .scroll_to_file
                .is_some_and(|target| !shown.contains(&target))
            {
                *review.scroll_to_file = None;
            }
            ui.add_space(PANEL_PAD_Y);
            content_top
        });

    if let Some(target) = *review.scroll_to_file {
        let offset_before = column.inner_rect.top() - column.inner;
        let is_moving = resized || (column.state.offset.y - offset_before).abs() > 0.5;
        if is_moving {
            redraw_in_place(ui.ctx());
        }
        let is_loading = review.diffs.get(target).copied().flatten().is_none()
            && review.diff_errors.get(target).copied().flatten().is_none();
        if !(is_moving || is_loading) || is_scrolled_by_hand(ui, column.inner_rect) {
            *review.scroll_to_file = None;
        }
    } else if grown_above != 0.0 && !has_revealed {
        let mut state = column.state;
        state.offset.y += grown_above;
        state.store(ui.ctx(), column.id);
        redraw_in_place(ui.ctx());
    }

    action.review_intents.append(&mut review_out);
    ui.data_mut(|d| d.insert_temp(folded_id, folded));
    ui.data_mut(|d| d.insert_temp(sizes_id, sizes));
}

/// Draws the column again before it reaches the screen, so its correction never shows.
fn redraw_in_place(ctx: &egui::Context) {
    ctx.request_discard("the diff column moved");
    ctx.request_repaint();
}

fn is_scrolled_by_hand(ui: &egui::Ui, column: egui::Rect) -> bool {
    ui.rect_contains_pointer(column)
        && ui.input(|i| i.smooth_scroll_delta().y != 0.0 || i.pointer.any_down())
}

/// A band's measured height, and the width, row layout and folded hunks it was
/// measured with: any of them changing makes it stale.
#[derive(Debug, Clone, Copy)]
struct BandSize {
    width: f32,
    layout: DiffLayout,
    folded_hunks: usize,
    height: f32,
}

fn band_sizes_id(pr_url: &str) -> egui::Id {
    egui::Id::new(("pr_review_band_sizes", pr_url))
}

/// Last measured height of `path`'s band in the PR column of `pr_url`.
pub fn measured_band_height(ctx: &egui::Context, pr_url: &str, path: &str) -> Option<f32> {
    ctx.data(|d| {
        d.get_temp::<HashMap<String, BandSize>>(band_sizes_id(pr_url))
            .and_then(|sizes| sizes.get(path).map(|size| size.height))
    })
}

/// A band whose diff has not landed yet (or failed): the file's own header line
/// over the reason, so the column keeps its shape while the fetches trickle in.
fn pending_band(ui: &mut egui::Ui, palette: &Palette, file: &CommitFile, error: Option<&str>) {
    // The same flat header strip a loaded band wears, so a half-loaded column does not
    // read as two kinds of object; only the rows are missing.
    let strip = egui::Frame::new()
        .fill(palette.bg_surface_hover)
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let (icon_rect, _) =
                    ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                paint_icon(
                    ui.painter(),
                    icon_rect.center(),
                    15.0,
                    Icon::FileText,
                    palette.text_secondary,
                );
                ui.label(
                    egui::RichText::new(&file.path)
                        .size(TITLE_SIZE)
                        .color(palette.text_primary),
                );
                ui.label(
                    egui::RichText::new(format!("+{}", file.additions))
                        .size(PILL_SIZE)
                        .monospace()
                        .color(palette.git_added),
                );
                ui.label(
                    egui::RichText::new(format!("−{}", file.deletions))
                        .size(PILL_SIZE)
                        .monospace()
                        .color(palette.git_deleted),
                );
                // A muted line, not a spinner: a column can hold dozens of pending
                // bands, and dozens of animations would repaint the whole app for
                // as long as the fetches trickle in.
                ui.label(muted(palette, error.unwrap_or("Loading diff…")));
            });
        });
    let rule = egui::Stroke::new(1.0_f32, palette.border_subtle);
    let x = strip.response.rect.x_range();
    ui.painter().hline(x, strip.response.rect.top(), rule);
    ui.painter().hline(x, strip.response.rect.bottom(), rule);
}

/// Centered message where the column would be: no changed files at all, or the
/// list itself still loading / failed.
fn diff_placeholder(ui: &mut egui::Ui, palette: &Palette, review: &PrReviewView<'_>) {
    let (message, spinner) = if review.files_loading && review.files.is_empty() {
        ("Loading changed files…", true)
    } else if let Some(error) = review.files_error {
        (error, false)
    } else if review.files.is_empty() {
        ("No file changes", false)
    } else {
        ("No file matches the filters", false)
    };
    ui.add_space(SECTION_TOP_MARGIN * 2.0);
    ui.vertical_centered(|ui| {
        if spinner {
            ui.add(Spinner::new().size(16.0).color(palette.text_muted));
            ui.add_space(GAP_SM);
        }
        ui.label(muted(palette, message));
    });
}

/// Toolbar above the diff (pull-requests.md §11): the PR's file and ± tally, then
/// the commit scope, with the unresolved-thread navigator pinned right. The list
/// *filters* stay in the rail, next to the list they filter.
fn diff_toolbar(
    ui: &mut egui::Ui,
    palette: &Palette,
    review: &PrReviewView<'_>,
    rect: egui::Rect,
    action: &mut PullRequestsPageAction,
) {
    ui.painter().rect_filled(rect, 0, palette.bg_surface);
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1.0_f32, palette.border_subtle),
    );
    let center_y = rect.center().y;

    let additions: usize = review.files.iter().map(|f| f.additions).sum();
    let deletions: usize = review.files.iter().map(|f| f.deletions).sum();
    let mut x = rect.left() + PANEL_PAD_X;
    x = cell_text(
        ui,
        &format!("{} files", review.files.len()),
        egui::FontId::proportional(META_SIZE),
        palette.text_secondary,
        x,
        center_y,
        110.0,
    );
    x += GAP_SM;
    x = cell_text(
        ui,
        &format!("+{additions}"),
        egui::FontId::monospace(META_SIZE),
        palette.git_added,
        x,
        center_y,
        70.0,
    );
    x += GAP_SM;
    x = cell_text(
        ui,
        &format!("−{deletions}"),
        egui::FontId::monospace(META_SIZE),
        palette.git_deleted,
        x,
        center_y,
        70.0,
    );

    if !review.commits.is_empty() {
        let scope = egui::Rect::from_min_size(
            egui::pos2(x + GAP_MD, center_y - CTRL_HEIGHT / 2.0),
            egui::vec2(COMMIT_SCOPE_W, CTRL_HEIGHT),
        );
        commits_dropdown(ui, palette, review, scope, action);
    }

    // Thread navigator: steps the selection through the files carrying unresolved
    // threads. One thread needs no navigator — its file row already flags it.
    let threads: Vec<&String> = review.existing.keys().collect();
    if threads.len() < 2 {
        return;
    }
    let nav_id = egui::Id::new(("pr_thread_nav", review.pr.url.as_str()));
    let mut cursor: usize = ui.data(|d| d.get_temp(nav_id).unwrap_or(0));
    cursor = cursor.min(threads.len() - 1);
    let nav = egui::Rect::from_min_size(
        egui::pos2(
            rect.right() - PANEL_PAD_X - THREAD_NAV_W,
            center_y - CTRL_HEIGHT / 2.0,
        ),
        egui::vec2(THREAD_NAV_W, CTRL_HEIGHT),
    );
    ui.painter().rect_stroke(
        nav,
        RADIUS_BUTTON,
        egui::Stroke::new(1.0_f32, palette.border_subtle),
        egui::StrokeKind::Inside,
    );
    paint_icon(
        ui.painter(),
        egui::pos2(nav.left() + 10.0 + CHIP_SIZE / 2.0, center_y),
        CHIP_SIZE,
        Icon::MessageSquare,
        palette.git_modified,
    );
    let label = format!("Thread {} / {}", cursor + 1, threads.len());
    cell_text(
        ui,
        &label,
        egui::FontId::proportional(META_SIZE),
        palette.text_secondary,
        nav.left() + 10.0 + CHIP_SIZE + 6.0,
        center_y,
        THREAD_NAV_W - 70.0,
    );
    let step = |ui: &mut egui::Ui, right: f32, icon, id, delta: isize| -> bool {
        let r = egui::Rect::from_center_size(
            egui::pos2(right, center_y),
            egui::vec2(20.0, CTRL_HEIGHT),
        );
        let hit = ui.interact(r, ui.id().with(id), egui::Sense::click());
        if hit.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        paint_icon(
            ui.painter(),
            r.center(),
            STATUS_ICON,
            icon,
            palette.text_secondary,
        );
        let name = if delta < 0 {
            "Previous thread"
        } else {
            "Next thread"
        };
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
        hit.clicked()
    };
    let n = threads.len();
    let mut jumped = false;
    if step(
        ui,
        nav.right() - 34.0,
        Icon::ChevronUp,
        "pr_thread_prev",
        -1,
    ) {
        cursor = (cursor + n - 1) % n;
        jumped = true;
    }
    if step(
        ui,
        nav.right() - 14.0,
        Icon::ChevronDown,
        "pr_thread_next",
        1,
    ) {
        cursor = (cursor + 1) % n;
        jumped = true;
    }
    if jumped {
        if let Some(idx) = review
            .files
            .iter()
            .position(|file| &file.path == threads[cursor])
        {
            action.select_file = Some(idx);
        }
    }
    ui.data_mut(|d| d.insert_temp(nav_id, cursor));
}

fn rail_resize_handle(
    ui: &mut egui::Ui,
    palette: &Palette,
    x: f32,
    rect: egui::Rect,
    rail_width: f32,
    action: &mut PullRequestsPageAction,
) {
    let handle = egui::Rect::from_x_y_ranges(egui::Rangef::new(x - 3.0, x + 3.0), rect.y_range());
    let resp = ui.interact(handle, ui.id().with("pr_rail_resize"), egui::Sense::drag());
    let active = resp.hovered() || resp.dragged();
    if active {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    ui.painter().vline(
        x,
        if active {
            egui::Rangef::new(rect.top() + 10.0, rect.bottom() - 10.0)
        } else {
            rect.y_range()
        },
        egui::Stroke::new(
            if active { 2.0_f32 } else { 1.0_f32 },
            if active {
                palette.accent
            } else {
                palette.border_subtle
            },
        ),
    );
    if resp.dragged() {
        // The rail sits on the left, so dragging the split right (positive delta)
        // widens it.
        let max = (rect.width() - DIFF_MIN_WIDTH).max(RAIL_MIN_WIDTH);
        action.set_detail_width =
            Some((rail_width + resp.drag_delta().x).clamp(RAIL_MIN_WIDTH, max));
    }
}

#[allow(clippy::too_many_arguments)]
fn render_list(
    ui: &mut egui::Ui,
    palette: &Palette,
    prs: &[PullRequest],
    workspace: &PrWorkspaceView<'_>,
    inbox_hidden: &InboxHidden,
    selected: Option<usize>,
    hints: &PrSourceHints<'_>,
    rect: egui::Rect,
    action: &mut PullRequestsPageAction,
) {
    let state_id = egui::Id::new("pr_list_state");
    let mut state: ListState = ui.data(|d| d.get_temp(state_id).unwrap_or_default());

    let header_h = PAGE_HEADER_HEIGHT + LIST_TABS_HEIGHT;
    let header_rect = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), header_h));
    // The header names how many rows survive the filters, so it needs the count before
    // it draws — and the controls it draws may change the filters again, which is what
    // the second pass below picks up.
    let shown = visible_indices(prs, inbox_hidden, &state).len();
    list_header(
        ui,
        palette,
        header_rect,
        prs,
        inbox_hidden,
        hints,
        shown,
        &mut state,
        action,
    );
    let visible = visible_indices(prs, inbox_hidden, &state);

    let body_rect = egui::Rect::from_x_y_ranges(
        rect.x_range(),
        egui::Rangef::new(rect.top() + header_h, rect.bottom()),
    );
    let mut content = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(body_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    egui::ScrollArea::vertical()
        .id_salt("pr_list")
        .show(&mut content, |ui| {
            ui.set_width(ui.available_width());
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(0, 8))
                .show(ui, |ui| {
                    if let Some(text) = hints.github {
                        hint_banner(ui, palette, "GitHub", text);
                    }
                    if let Some(text) = hints.bitbucket {
                        hint_banner(ui, palette, "Bitbucket", text);
                    }
                    if prs.is_empty() {
                        if hints.loading {
                            loading_state(ui, palette);
                        } else {
                            empty_state(ui, palette, hints);
                        }
                        return;
                    }
                    if visible.is_empty() {
                        filtered_out_state(ui, palette);
                        return;
                    }
                    for group in ActionGroup::ALL {
                        let mut indices: Vec<usize> = visible
                            .iter()
                            .copied()
                            .filter(|&i| ActionGroup::of(&prs[i]) == group)
                            .collect();
                        state.sort.apply(prs, &mut indices);
                        band(
                            ui,
                            palette,
                            group,
                            &indices,
                            prs,
                            workspace,
                            inbox_hidden,
                            selected,
                            &mut state,
                            action,
                        );
                    }
                    list_footer(ui, palette, visible.len());
                });
        });

    ui.data_mut(|d| d.insert_temp(state_id, state));
}

/// Which PRs the current tab, project filter and query leave standing, as indices into
/// `prs`. Tab first — it drives the counts the rest of the header reports.
fn visible_indices(
    prs: &[PullRequest],
    inbox_hidden: &InboxHidden,
    state: &ListState,
) -> Vec<usize> {
    prs.iter()
        .enumerate()
        .filter(|(_, pr)| state.tab.accepts(pr, inbox_hidden))
        .filter(|(_, pr)| !state.hidden_projects.contains(&pr.repo_label))
        .filter(|(_, pr)| crate::pull_requests::model::matches_search(pr, &state.query))
        .map(|(i, _)| i)
        .collect()
}

/// The list runs out rather than trailing off — a quiet line saying so, and how much
/// the filters let through (pull-requests.md §5).
fn list_footer(ui: &mut egui::Ui, palette: &Palette, shown: usize) {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::hover());
    let label = format!("End of list · {}", plural(shown, "pull request"));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        &label,
        egui::FontId::proportional(LIST_META_SIZE),
        palette.text_muted,
    );
    response.widget_info(move || egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &label));
}

/// The reading column the list centers itself in: full width up to `LIST_MAX_WIDTH`,
/// then centered with at least the panel's own gutter on each side.
fn list_column(rect: egui::Rect) -> egui::Rect {
    let width = (rect.width() - 2.0 * PANEL_PAD_X).min(LIST_MAX_WIDTH);
    let left = rect.left() + ((rect.width() - width) / 2.0).max(PANEL_PAD_X);
    egui::Rect::from_min_size(
        egui::pos2(left, rect.top()),
        egui::vec2(width, rect.height()),
    )
}

/// Ordering **within** an actionability band (pull-requests.md §5) — the bands
/// themselves are always in `ActionGroup::ALL` order, which is the real priority.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum ListSort {
    /// Oldest touched first: a PR that has been sitting is the more urgent one.
    #[default]
    Priority,
    /// Most recently touched first.
    Recent,
}

impl ListSort {
    fn label(self) -> &'static str {
        match self {
            ListSort::Priority => "Priority",
            ListSort::Recent => "Recently updated",
        }
    }

    fn apply(self, prs: &[PullRequest], indices: &mut [usize]) {
        indices.sort_by(|&a, &b| {
            let ord = prs[a].updated_at.cmp(&prs[b].updated_at);
            match self {
                ListSort::Priority => ord,
                ListSort::Recent => ord.reverse(),
            }
        });
    }
}

/// Session state of the browse list (pull-requests.md §5): the open tab, the search
/// query, the projects hidden through the **Filters** menu and the in-band ordering.
/// Not persisted — a cockpit reopened later starts on the default view.
#[derive(Clone, Default)]
struct ListState {
    tab: crate::pull_requests::model::ListTab,
    query: String,
    hidden_projects: std::collections::BTreeSet<String>,
    sort: ListSort,
    /// Stacks folded to their header, keyed by `repo · base branch of the stack`
    /// — an index would move under the next refresh.
    collapsed_stacks: std::collections::BTreeSet<String>,
}

/// The list header (pull-requests.md §5): a band carrying the title, the
/// search field, the **Filters** / **Priority** / **Refresh** controls, and the
/// tab bar beneath them.
#[allow(clippy::too_many_arguments)]
fn list_header(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: egui::Rect,
    prs: &[PullRequest],
    inbox_hidden: &InboxHidden,
    hints: &PrSourceHints<'_>,
    shown: usize,
    state: &mut ListState,
    action: &mut PullRequestsPageAction,
) {
    // Same ground as the list it heads — like the Agents dashboard, the tab baseline
    // alone separates them; a raised band would read as a strip glued over the page.
    ui.painter().rect_filled(rect, 0, palette.bg_canvas);
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1.0_f32, palette.border_subtle),
    );

    let top = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), PAGE_HEADER_HEIGHT));
    let center_y = top.center().y;
    let title = ui.painter().layout_no_wrap(
        "Pull Requests".to_owned(),
        egui::FontId::new(PAGE_TITLE_SIZE, crate::theme::medium_family(ui.ctx())),
        palette.text_primary,
    );
    let mut left = top.left() + PANEL_PAD_X;
    let title_w = title.size().x;
    ui.painter().galley(
        egui::pos2(left, center_y - title.size().y / 2.0),
        title,
        palette.text_primary,
    );
    left += title_w + GAP_MD;

    // Controls are laid out from the right edge; what they leave is what the title's
    // tally and then the search field get — in that order, since a narrow window has
    // to drop the field before it drops the count.
    let mut x = top.right() - PANEL_PAD_X;
    let control = |x: &mut f32, w: f32| {
        *x -= w;
        let r = egui::Rect::from_min_size(
            egui::pos2(*x, center_y - CTRL_HEIGHT / 2.0),
            egui::vec2(w, CTRL_HEIGHT),
        );
        *x -= GAP_SM;
        r
    };
    // "Refreshed 2 min ago" only makes sense once a fetch has landed.
    let age = hints.refreshed_at.map(|at| {
        format!(
            "· {}",
            crate::pull_requests::model::age_label(now_epoch_secs() - at)
        )
    });
    let age_w = age.as_deref().map_or(0.0, |text| {
        GAP_XS
            + ui.painter()
                .layout_no_wrap(
                    text.to_owned(),
                    egui::FontId::proportional(COUNT_BADGE_SIZE),
                    palette.text_muted,
                )
                .size()
                .x
    });
    let refresh_rect = control(&mut x, REFRESH_BTN_W + age_w);
    let divider_x = x + GAP_SM / 2.0;
    x -= GAP_SM;
    let sort_rect = control(&mut x, SORT_BTN_W);
    let filter_rect = control(&mut x, FILTER_BTN_W);

    // Refresh is the page's own housekeeping, not a view control — it drops the outline
    // and sits past a divider so the two groups don't read as one row of buttons.
    ui.painter().vline(
        divider_x,
        egui::Rangef::new(center_y - 10.0, center_y + 10.0),
        egui::Stroke::new(1.0_f32, palette.border_subtle),
    );
    if refresh_button(ui, palette, refresh_rect, hints.loading, age.as_deref()) {
        action.refresh = true;
    }
    sort_menu(ui, palette, sort_rect, state);
    filter_menu(ui, palette, filter_rect, prs, state);

    // What the page is holding, next to its name: the whole cache at rest, and what the
    // filters left when they are narrowing it.
    let tally = if shown == prs.len() {
        let drafts = prs.iter().filter(|pr| pr.state == PrState::Draft).count();
        match drafts {
            0 => plural(prs.len(), "open pull request"),
            n => format!("{} open · {}", prs.len(), plural(n, "draft")),
        }
    } else {
        format!("{shown} of {} shown", prs.len())
    };
    let controls_left = x + GAP_SM;
    left = cell_text(
        ui,
        &tally,
        egui::FontId::proportional(CHIP_SIZE),
        palette.text_muted,
        left,
        center_y,
        (controls_left - GAP_MD - left).clamp(0.0, 220.0),
    );

    let search_left = left + GAP_MD;
    let search_right = (x + GAP_SM).min(search_left + SEARCH_MAX_W);
    if search_right - search_left > 80.0 {
        // Matches title, number, author, branch, project through `model::matches_search`.
        SearchField {
            rect: egui::Rect::from_x_y_ranges(
                egui::Rangef::new(search_left, search_right),
                egui::Rangef::new(center_y - CTRL_HEIGHT / 2.0, center_y + CTRL_HEIGHT / 2.0),
            ),
            id: egui::Id::new("pr_search"),
            hint: "Search a PR, an author, a branch…",
        }
        .show(ui, palette, &mut state.query);
    }

    let tabs = egui::Rect::from_x_y_ranges(
        rect.x_range(),
        egui::Rangef::new(rect.top() + PAGE_HEADER_HEIGHT, rect.bottom()),
    );
    tab_bar(ui, palette, tabs, prs, inbox_hidden, state);
}

/// What sits in a header control's leading slot. `Spinner` reserves the same slot
/// as a glyph, so a button doesn't shift when a fetch starts.
enum HeaderIcon {
    Glyph(Icon),
    Spinner,
}

/// A header control: leading slot, label, then whichever of a count pill, a quiet
/// trailing note and a chevron it asked for. Paints itself into `rect` and reports the
/// click.
struct HeaderCtrl<'a> {
    id: &'a str,
    icon: HeaderIcon,
    label: &'a str,
    /// A count pill after the label — how many filters are on.
    badge: Option<usize>,
    /// A quiet run after the label — how long ago the list was refreshed.
    note: Option<&'a str>,
    chevron: bool,
    /// The view controls are outlined so they read as a set; Refresh is not one of
    /// them and stands bare.
    outlined: bool,
}

fn header_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: egui::Rect,
    ctrl: HeaderCtrl<'_>,
) -> egui::Response {
    let response = ui.interact(rect, ui.id().with(ctrl.id), egui::Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, RADIUS_BUTTON, palette.bg_surface_hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if ctrl.outlined {
        ui.painter().rect_stroke(
            rect,
            RADIUS_BUTTON,
            egui::Stroke::new(1.0_f32, palette.border_subtle),
            egui::StrokeKind::Inside,
        );
    }
    let center_y = rect.center().y;
    let mut x = rect.left() + 10.0;
    let icon_center = egui::pos2(x + STATUS_ICON / 2.0, center_y);
    match ctrl.icon {
        HeaderIcon::Glyph(icon) => {
            paint_icon(
                ui.painter(),
                icon_center,
                STATUS_ICON,
                icon,
                palette.text_secondary,
            );
        }
        HeaderIcon::Spinner => {
            Spinner::new()
                .size(STATUS_ICON)
                .color(palette.text_secondary)
                .paint_at(
                    ui,
                    egui::Rect::from_center_size(icon_center, egui::vec2(STATUS_ICON, STATUS_ICON)),
                );
        }
    }
    x += STATUS_ICON + 6.0;
    x = cell_text(
        ui,
        ctrl.label,
        egui::FontId::new(META_SIZE, crate::theme::medium_family(ui.ctx())),
        palette.text_secondary,
        x,
        center_y,
        rect.right() - x,
    );
    if let Some(count) = ctrl.badge {
        x = count_pill(ui, palette, x + GAP_XS + 2.0, center_y, count, true);
    }
    if let Some(note) = ctrl.note {
        cell_text(
            ui,
            note,
            egui::FontId::proportional(COUNT_BADGE_SIZE),
            palette.text_muted,
            x + GAP_XS,
            center_y,
            rect.right() - x,
        );
    }
    if ctrl.chevron {
        paint_icon(
            ui.painter(),
            egui::pos2(rect.right() - 12.0, center_y),
            STATUS_ICON,
            Icon::ChevronDown,
            palette.text_muted,
        );
    }
    let label = ctrl.label.to_owned();
    response.widget_info(move || {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label.clone())
    });
    response
}

/// **Refresh** (pull-requests.md §6) — the icon becomes a spinner while a fetch is in
/// flight, and `note` says how long ago the last one landed.
fn refresh_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: egui::Rect,
    loading: bool,
    note: Option<&str>,
) -> bool {
    let icon = if loading {
        HeaderIcon::Spinner
    } else {
        HeaderIcon::Glyph(Icon::RefreshCw)
    };
    header_button(
        ui,
        palette,
        rect,
        HeaderCtrl {
            id: "pr_refresh",
            icon,
            label: "Refresh",
            badge: None,
            note,
            chevron: false,
            outlined: false,
        },
    )
    .clicked()
}

/// A small count pill — the tab bar's per-tab tally, a band's row count, a stack's
/// size. `accent` tints it as a live figure; otherwise it reads neutral. Returns the x
/// it ended at.
fn count_pill(
    ui: &egui::Ui,
    palette: &Palette,
    left: f32,
    center_y: f32,
    count: usize,
    accent: bool,
) -> f32 {
    let (ink, fill) = if accent {
        (palette.accent, with_alpha(palette.accent, 38))
    } else {
        (palette.text_muted, with_alpha(palette.text_muted, 28))
    };
    let galley = ui.painter().layout_no_wrap(
        count.to_string(),
        egui::FontId::new(
            COUNT_BADGE_SIZE - 1.0,
            crate::theme::medium_family(ui.ctx()),
        ),
        ink,
    );
    let h = COUNT_BADGE_SIZE + 5.0;
    let w = (galley.size().x + 11.0).max(h);
    let pill = egui::Rect::from_min_size(egui::pos2(left, center_y - h / 2.0), egui::vec2(w, h));
    ui.painter().rect_filled(pill, h / 2.0, fill);
    ui.painter()
        .galley(pill.center() - galley.size() / 2.0, galley, ink);
    pill.right()
}

/// **Priority** (pull-requests.md §5): picks the ordering applied *inside* each
/// actionability band.
fn sort_menu(ui: &mut egui::Ui, palette: &Palette, rect: egui::Rect, state: &mut ListState) {
    let response = header_button(
        ui,
        palette,
        rect,
        HeaderCtrl {
            id: "pr_sort",
            icon: HeaderIcon::Glyph(Icon::ArrowUpDown),
            label: state.sort.label(),
            badge: None,
            note: None,
            chevron: true,
            outlined: true,
        },
    );
    let options = [ListSort::Priority, ListSort::Recent];
    let choices = options.map(|option| Choice::new(option.label()));
    let selected = options.iter().position(|option| *option == state.sort);
    if let Some(index) = PickOne::new(&choices, selected).show(&response, palette) {
        state.sort = options[index];
    }
}

/// **Filters** (pull-requests.md §5): one checkbox per workspace project in the
/// list, so a noisy repo can be muted without leaving the cockpit.
fn filter_menu(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: egui::Rect,
    prs: &[PullRequest],
    state: &mut ListState,
) {
    let hidden = state.hidden_projects.len();
    let response = header_button(
        ui,
        palette,
        rect,
        HeaderCtrl {
            id: "pr_filters",
            icon: HeaderIcon::Glyph(Icon::ListFilter),
            label: "Filters",
            badge: (hidden > 0).then_some(hidden),
            note: None,
            chevron: true,
            outlined: true,
        },
    );
    let mut projects: Vec<&str> = prs.iter().map(|p| p.repo_label.as_str()).collect();
    projects.sort_unstable();
    projects.dedup();
    let toggles: Vec<Toggle> = projects
        .iter()
        .map(|project| Toggle {
            label: project,
            on: !state.hidden_projects.contains(*project),
        })
        .collect();
    let Some(index) = PickMany::new(&toggles).show(&response, palette) else {
        return;
    };
    let project = projects[index];
    if !state.hidden_projects.remove(project) {
        state.hidden_projects.insert(project.to_owned());
    }
}

/// The list's tab bar (pull-requests.md §5): four views over the same cache, each
/// carrying its count.
fn tab_bar(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: egui::Rect,
    prs: &[PullRequest],
    inbox_hidden: &InboxHidden,
    state: &mut ListState,
) {
    let mut x = rect.left() + PANEL_PAD_X;
    for tab in crate::pull_requests::model::ListTab::ALL {
        let count = prs
            .iter()
            .filter(|pr| tab.accepts(pr, inbox_hidden))
            .count();
        let label = tab.label();
        let active = state.tab == tab;
        let font = egui::FontId::new(
            SECTION_TITLE_SIZE,
            if active {
                crate::theme::medium_family(ui.ctx())
            } else {
                egui::FontFamily::Proportional
            },
        );
        let galley = ui.painter().layout_no_wrap(
            label.to_owned(),
            font,
            if active {
                palette.text_primary
            } else {
                palette.text_secondary
            },
        );
        let label_w = galley.size().x;
        let w = label_w + 34.0 + 2.0 * TAB_PAD_X;
        let tab_rect =
            egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(w, rect.height()));
        let response = ui.interact(
            tab_rect,
            ui.id().with(("pr_tab", label)),
            egui::Sense::click(),
        );
        if response.hovered() && !active {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let center_y = tab_rect.center().y;
        let text_left = tab_rect.left() + TAB_PAD_X;
        ui.painter().galley(
            egui::pos2(text_left, center_y - galley.size().y / 2.0),
            galley,
            palette.text_primary,
        );
        // The count rides in a pill, tinted on the open tab — a tab that reads "0" is
        // as much of an answer as one that reads "14".
        count_pill(
            ui,
            palette,
            text_left + label_w + GAP_SM,
            center_y,
            count,
            active,
        );
        if active {
            ui.painter().hline(
                egui::Rangef::new(tab_rect.left() + 4.0, tab_rect.right() - 4.0),
                tab_rect.bottom() - 1.5,
                egui::Stroke::new(2.0_f32, palette.accent),
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, label.to_owned())
        });
        if response.clicked() {
            state.tab = tab;
        }
        x += w;
    }
}

/// Shown when the tab / search / project filters leave nothing — distinct from an
/// empty workspace, which `empty_state` covers.
fn filtered_out_state(ui: &mut egui::Ui, palette: &Palette) {
    blank_slate(
        ui,
        palette,
        Icon::FilterX,
        "No pull request matches these filters",
        Some("Clear the search or switch tab to see the rest."),
    );
}

/// The list's centered nothing-here state: a muted glyph, the headline, and an
/// optional line saying what to do about it.
fn blank_slate(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Icon,
    headline: &str,
    hint: Option<&str>,
) {
    ui.add_space(56.0);
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(28.0), egui::Sense::hover());
        paint_icon(ui.painter(), rect.center(), 28.0, icon, palette.text_muted);
        ui.add_space(GAP_SM);
        ui.label(
            egui::RichText::new(headline)
                .size(13.0)
                .color(palette.text_secondary),
        );
        if let Some(hint) = hint {
            ui.add_space(GAP_XS);
            ui.label(
                egui::RichText::new(hint)
                    .size(CHIP_SIZE)
                    .color(palette.text_muted),
            );
        }
    });
}

/// A full-width unavailability banner — a forge tag plus its one-line hint (§3).
fn hint_banner(ui: &mut egui::Ui, palette: &Palette, forge: &str, text: &str) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 40.0), egui::Sense::hover());
    let card = egui::Rect::from_min_max(
        egui::pos2(rect.left() + PAD_X, rect.top() + 4.0),
        egui::pos2(rect.right() - PAD_X, rect.bottom() - 4.0),
    );
    ui.painter().rect_filled(card, 8.0, palette.bg_surface);
    let cy = card.center().y;
    paint_icon(
        ui.painter(),
        egui::pos2(card.left() + 14.0, cy),
        STATUS_ICON,
        Icon::AlertTriangle,
        palette.text_muted,
    );
    ui.painter().text(
        egui::pos2(card.left() + 30.0, cy),
        egui::Align2::LEFT_CENTER,
        format!("{forge}: {text}"),
        egui::FontId::new(META_SIZE, crate::theme::medium_family(ui.ctx())),
        palette.text_secondary,
    );
}

fn empty_state(ui: &mut egui::Ui, palette: &Palette, hints: &PrSourceHints<'_>) {
    if hints.no_repos {
        blank_slate(
            ui,
            palette,
            Icon::FolderGit2,
            "No GitHub or Bitbucket repository in your workspace",
            Some("Add one from the project sidebar to see its pull requests."),
        );
    } else {
        blank_slate(
            ui,
            palette,
            Icon::GitPullRequest,
            "No pull requests",
            Some("Nothing is waiting on you right now."),
        );
    }
}

/// Centered loader for the cold list fetch (pull-requests.md §6): a spinner over a
/// muted label, shown in place of `empty_state` until the first reply lands — the
/// empty cache is otherwise indistinguishable from "no pull requests".
fn loading_state(ui: &mut egui::Ui, palette: &Palette) {
    ui.add_space(48.0);
    ui.vertical_centered(|ui| {
        ui.add(Spinner::new().size(22.0).color(palette.text_muted));
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new("Loading pull requests…")
                .size(13.0)
                .color(palette.text_muted),
        );
    });
}

/// One actionability band of the list (pull-requests.md §5): a colored section header
/// over the band's blocks. Stacked PRs still stay inside their band, so merging a base
/// stays visibly ahead of what it carries.
#[allow(clippy::too_many_arguments)]
fn band(
    ui: &mut egui::Ui,
    palette: &Palette,
    group: ActionGroup,
    indices: &[usize],
    prs: &[PullRequest],
    workspace: &PrWorkspaceView<'_>,
    inbox_hidden: &InboxHidden,
    selected: Option<usize>,
    state: &mut ListState,
    action: &mut PullRequestsPageAction,
) {
    if indices.is_empty() {
        return;
    }
    section_header(ui, palette, group, indices.len());
    for block in crate::pull_requests::model::list_blocks(prs, indices) {
        list_block(
            ui,
            palette,
            prs,
            workspace,
            inbox_hidden,
            group,
            &block,
            selected,
            state,
            action,
        );
        ui.add_space(LIST_BLOCK_GAP);
    }
    ui.add_space(GAP_SM);
}

/// One bordered block of a band: a stack under its own header, or the run of PRs that
/// stand alone. Every part of it is a fixed height, so the card is allocated whole and
/// its rows are carved out of it — which is also what lets a row round the corner it
/// sits in.
#[allow(clippy::too_many_arguments)]
fn list_block(
    ui: &mut egui::Ui,
    palette: &Palette,
    prs: &[PullRequest],
    workspace: &PrWorkspaceView<'_>,
    inbox_hidden: &InboxHidden,
    group: ActionGroup,
    block: &crate::pull_requests::model::ListBlock,
    selected: Option<usize>,
    state: &mut ListState,
    action: &mut PullRequestsPageAction,
) {
    use crate::pull_requests::model::ListBlock;

    let stack = match block {
        ListBlock::Stack(stack) => Some(stack),
        ListBlock::Singles(_) => None,
    };
    let key = stack.map(|s| format!("{} · {}", s.repo_label, s.base));
    let collapsed = key
        .as_ref()
        .is_some_and(|key| state.collapsed_stacks.contains(key));
    let rows: Vec<(usize, Option<StackAt<'_>>)> = match block {
        ListBlock::Stack(s) => s
            .rows
            .iter()
            .map(|row| {
                (
                    row.idx,
                    Some(StackAt {
                        row,
                        len: s.rows.len(),
                    }),
                )
            })
            .collect(),
        ListBlock::Singles(idx) => idx.iter().map(|&i| (i, None)).collect(),
    };

    let header_h = if stack.is_some() {
        STACK_HEADER_HEIGHT
    } else {
        0.0
    };
    let shown = if collapsed { 0 } else { rows.len() };
    let height = header_h + ROW_HEIGHT * shown as f32;
    let (strip, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    );
    let card = list_column(strip);
    ui.painter()
        .rect_filled(card, LIST_BLOCK_RADIUS, palette.bg_surface);

    let mut y = card.top();
    if let (Some(stack), Some(key)) = (stack, key) {
        let head = egui::Rect::from_min_size(
            egui::pos2(card.left(), y),
            egui::vec2(card.width(), header_h),
        );
        if stack_header(ui, palette, head, stack, collapsed) && !state.collapsed_stacks.remove(&key)
        {
            state.collapsed_stacks.insert(key);
        }
        y += header_h;
    }
    for (n, (idx, row)) in rows.iter().take(shown).enumerate() {
        let rect = egui::Rect::from_min_size(
            egui::pos2(card.left(), y),
            egui::vec2(card.width(), ROW_HEIGHT),
        );
        pr_row(
            ui,
            palette,
            prs,
            workspace,
            inbox_hidden,
            *idx,
            group,
            selected == Some(*idx),
            *row,
            rect,
            RowCorners {
                top: n == 0 && header_h == 0.0,
                bottom: n + 1 == shown,
            },
            action,
        );
        y += ROW_HEIGHT;
    }
    // The border last, over the row fills, so a hovered row never bleeds through it.
    ui.painter().rect_stroke(
        card,
        LIST_BLOCK_RADIUS,
        egui::Stroke::new(1.0_f32, palette.border_subtle),
        egui::StrokeKind::Inside,
    );
}

/// Which of a block's corners a row has to round — the first and last row carry the
/// card's own radius, everything between is square.
#[derive(Clone, Copy)]
struct RowCorners {
    top: bool,
    bottom: bool,
}

impl RowCorners {
    fn radius(self) -> egui::CornerRadius {
        let r = LIST_BLOCK_RADIUS;
        egui::CornerRadius {
            nw: if self.top { r } else { 0 },
            ne: if self.top { r } else { 0 },
            sw: if self.bottom { r } else { 0 },
            se: if self.bottom { r } else { 0 },
        }
    }
}

/// A stack's header (pull-requests.md §5): what it is, how big, where it lands, and
/// the one instruction that matters — merge it bottom-up. Returns whether the fold
/// chevron was hit.
fn stack_header(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: egui::Rect,
    stack: &crate::pull_requests::model::PrStack,
    collapsed: bool,
) -> bool {
    let response = ui.interact(
        rect,
        ui.id().with(("pr_stack", &stack.repo_label, &stack.base)),
        egui::Sense::click(),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter()
        .rect_filled(rect, 0, with_alpha(palette.accent, 20));
    let center_y = rect.center().y;
    let mut x = rect.left() + PAD_X;
    paint_icon(
        ui.painter(),
        egui::pos2(x + CHIP_SIZE / 2.0, center_y),
        STATUS_ICON,
        Icon::ListTree,
        palette.accent,
    );
    x += STATUS_ICON + GAP_SM;
    x = cell_text(
        ui,
        "STACK",
        egui::FontId::new(HEADER_SIZE + 0.5, crate::theme::medium_family(ui.ctx())),
        palette.accent,
        x,
        center_y,
        rect.width(),
    );
    x = count_pill(ui, palette, x + GAP_SM, center_y, stack.rows.len(), true) + GAP_MD;
    x = cell_text(
        ui,
        &stack.repo_label,
        egui::FontId::monospace(LIST_MONO_SIZE),
        palette.text_muted,
        x,
        center_y,
        220.0,
    ) + GAP_SM;

    let chevron_x = rect.right() - PAD_X - STATUS_ICON / 2.0;
    // The instruction earns its place only on a stack you can actually walk up.
    let hint = if stack.rows.len() > 1 {
        "Merge bottom-up — start at #1"
    } else {
        ""
    };
    let hint_w = ui
        .painter()
        .layout_no_wrap(
            hint.to_owned(),
            egui::FontId::proportional(LIST_META_SIZE),
            palette.text_secondary,
        )
        .size()
        .x;
    let hint_left = chevron_x - STATUS_ICON / 2.0 - GAP_MD - hint_w;
    branch_pill(ui, palette, x, center_y, None, &stack.base, hint_left - x);
    if !hint.is_empty() {
        cell_text(
            ui,
            hint,
            egui::FontId::proportional(LIST_META_SIZE),
            palette.text_secondary,
            hint_left,
            center_y,
            hint_w,
        );
    }
    paint_icon(
        ui.painter(),
        egui::pos2(chevron_x, center_y),
        STATUS_ICON,
        if collapsed {
            Icon::ChevronDown
        } else {
            Icon::ChevronUp
        },
        palette.text_muted,
    );

    let label = format!("Stack · {}", plural(stack.rows.len(), "PR"));
    response.widget_info(move || {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, !collapsed, label.clone())
    });
    response.clicked()
}

/// Icon + color a band wears in its section header.
fn band_style(palette: &Palette, band: ActionGroup) -> (Icon, egui::Color32) {
    match band {
        ActionGroup::WaitingOnMyReview => (Icon::ClipboardCheck, palette.git_modified),
        ActionGroup::ReadyToMerge => (Icon::CheckCircle2, palette.git_added),
        ActionGroup::WaitingOnAuthor => (Icon::Hourglass, palette.text_muted),
        ActionGroup::InReview => (Icon::MessageSquare, palette.text_muted),
    }
}

/// A band's header: its glyph and uppercase label in the band color, its count, then a
/// rule running out to the edge of the column so the band reads as one span.
fn section_header(ui: &mut egui::Ui, palette: &Palette, band: ActionGroup, count: usize) {
    let (strip, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), GROUP_HEADER_HEIGHT),
        egui::Sense::hover(),
    );
    let rect = list_column(strip);
    let (icon, color) = band_style(palette, band);
    let center_y = rect.center().y + 3.0;
    let left = rect.left() + 2.0;
    paint_icon(
        ui.painter(),
        egui::pos2(left + STATUS_ICON / 2.0, center_y),
        STATUS_ICON,
        icon,
        color,
    );
    let label = band.label().to_uppercase();
    let galley = ui.painter().layout_no_wrap(
        label.clone(),
        egui::FontId::new(HEADER_SIZE + 1.0, crate::theme::medium_family(ui.ctx())),
        color,
    );
    let text_left = left + STATUS_ICON + GAP_SM;
    let text_w = galley.size().x;
    ui.painter().galley(
        egui::pos2(text_left, center_y - galley.size().y / 2.0),
        galley,
        color,
    );
    let rule_left = count_pill(
        ui,
        palette,
        text_left + text_w + GAP_SM,
        center_y,
        count,
        false,
    ) + GAP_MD;
    ui.painter().hline(
        egui::Rangef::new(rule_left, rect.right()),
        center_y,
        egui::Stroke::new(1.0_f32, palette.border_subtle),
    );
    response.widget_info(move || {
        egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label.clone())
    });
}

/// Where a row's clusters sit. The author's avatar leads on the left, beside the state
/// glyph — whose PR this is belongs with what it is, not across the row from it. The
/// right edge is laid out backwards from there: the reviewers, the comment tally, the
/// two row icons and the row's primary action (§12), with whatever is left over for
/// the tag flags. The main column takes the rest.
struct RowCols {
    author: f32,
    main: egui::Rangef,
    tags_right: f32,
    comments: egui::Rangef,
    browser: egui::Rect,
    worktree: egui::Rect,
    action: Option<egui::Rect>,
    reviewers_right: f32,
}

fn row_columns(rect: egui::Rect, action_width: Option<f32>) -> RowCols {
    let mut x = rect.right() - ROW_PAD_R;
    let center_y = rect.center().y;
    let reviewers_right = x;
    x -= COL_REVIEWERS_W + ROW_COL_GAP;

    x -= COL_COMMENTS_W;
    let comments = egui::Rangef::new(x, x + COL_COMMENTS_W);
    x -= ROW_COL_GAP;

    let mut icon_slot = || {
        x -= ROW_ICON_BTN;
        egui::Rect::from_min_size(
            egui::pos2(x, center_y - ROW_ICON_BTN / 2.0),
            egui::vec2(ROW_ICON_BTN, ROW_ICON_BTN),
        )
    };
    let browser = icon_slot();
    let worktree = icon_slot();
    x -= ROW_COL_GAP;

    let action = action_width.map(|width| {
        x -= width;
        let btn = egui::Rect::from_min_size(
            egui::pos2(x, center_y - MERGE_BTN_H / 2.0),
            egui::vec2(width, MERGE_BTN_H),
        );
        x -= ROW_COL_GAP;
        btn
    });

    let author = rect.left() + ROW_GUTTER + ROW_AVATAR / 2.0;
    let main_left = rect.left() + ROW_GUTTER + ROW_AVATAR + ROW_COL_GAP;
    RowCols {
        author,
        // The tag cluster is sized by its own content, so the main column only knows
        // it must not run past where the tags may start.
        main: egui::Rangef::new(main_left, x),
        tags_right: x,
        comments,
        browser,
        worktree,
        action,
        reviewers_right,
    }
}

/// A flag a row wears on its right-hand cluster (pull-requests.md §5), in paint order.
/// The mock's row dropped the CI column because Bitbucket never fills it; folding the
/// status in here keeps it for GitHub without giving an always-empty column its width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowTag {
    /// The base of a stack: the one PR in it whose review unblocks the rest.
    ReviewFirst,
    ChangesRequested,
    ChecksFailing,
    ChecksRunning,
    Draft,
    /// How many listed PRs are waiting on this one.
    Blocks(usize),
    /// The Inbox would carry this PR, had the user not taken it out.
    HiddenFromInbox,
    Worktree,
    Reviewing,
    ReviewReady,
    AgentWorking,
    AgentWaiting,
    AgentDone,
}

/// The flags a row wears for what the workspace holds (pull-requests.md §12).
fn local_tags(pr: &PullRequest, local: LocalState) -> Vec<RowTag> {
    let mut tags = Vec::new();
    if local.checked_out {
        tags.push(RowTag::Worktree);
    }
    let to_review = pr.role == PrRole::ToReview;
    match local.agent {
        AgentBadge::Working if to_review => tags.push(RowTag::Reviewing),
        AgentBadge::Working => tags.push(RowTag::AgentWorking),
        AgentBadge::Waiting => tags.push(RowTag::AgentWaiting),
        AgentBadge::Done if to_review => tags.push(RowTag::ReviewReady),
        AgentBadge::Done => tags.push(RowTag::AgentDone),
        AgentBadge::Idle | AgentBadge::None => {}
    }
    tags
}

/// Which flags a row wears. Pure so the composition is unit-testable — the chips
/// themselves are painted, like every other row ornament.
fn row_tags(
    prs: &[PullRequest],
    inbox_hidden: &InboxHidden,
    idx: usize,
    stack_base: bool,
) -> Vec<RowTag> {
    let pr = &prs[idx];
    let mut tags = Vec::new();
    if stack_base {
        tags.push(RowTag::ReviewFirst);
    }
    if pr.review == Review::ChangesRequested {
        tags.push(RowTag::ChangesRequested);
    }
    match pr.checks {
        Checks::Failing => tags.push(RowTag::ChecksFailing),
        Checks::Pending => tags.push(RowTag::ChecksRunning),
        // A green build is not news; an absent one is not a fact.
        Checks::Passing | Checks::None => {}
    }
    if pr.state == PrState::Draft {
        tags.push(RowTag::Draft);
    }
    let blocks = crate::pull_requests::model::blocked_count(prs, idx);
    if blocks > 0 {
        tags.push(RowTag::Blocks(blocks));
    }
    if pr.is_mine_to_act_on() && inbox_hidden.contains(pr) {
        tags.push(RowTag::HiddenFromInbox);
    }
    tags
}

impl RowTag {
    fn label(self) -> String {
        match self {
            RowTag::ReviewFirst => "Review first".to_owned(),
            RowTag::ChangesRequested => "Changes requested".to_owned(),
            RowTag::ChecksFailing => "Checks failing".to_owned(),
            RowTag::ChecksRunning => "Checks running".to_owned(),
            RowTag::Draft => "Draft".to_owned(),
            RowTag::Blocks(n) => format!("blocks {n}"),
            RowTag::HiddenFromInbox => "Hidden from Inbox".to_owned(),
            RowTag::Worktree => "worktree".to_owned(),
            RowTag::Reviewing => "Reviewing…".to_owned(),
            RowTag::ReviewReady => "Review ready".to_owned(),
            RowTag::AgentWorking => "Agent working".to_owned(),
            RowTag::AgentWaiting => "Agent needs you".to_owned(),
            RowTag::AgentDone => "Agent done".to_owned(),
        }
    }

    fn icon(self) -> Option<Icon> {
        match self {
            RowTag::ReviewFirst | RowTag::Draft => None,
            RowTag::ChangesRequested => Some(Icon::AlertCircle),
            RowTag::ChecksFailing => Some(Icon::X),
            RowTag::ChecksRunning => Some(Icon::Clock),
            RowTag::Blocks(_) => Some(Icon::Layers),
            RowTag::HiddenFromInbox => Some(Icon::EyeOff),
            RowTag::Worktree => Some(Icon::GitBranch),
            RowTag::Reviewing | RowTag::AgentWorking | RowTag::AgentWaiting => Some(Icon::Sparkles),
            RowTag::ReviewReady | RowTag::AgentDone => Some(Icon::CheckCircle2),
        }
    }

    fn color(self, palette: &Palette) -> egui::Color32 {
        match self {
            RowTag::ReviewFirst => palette.accent,
            RowTag::ChangesRequested | RowTag::ChecksFailing => palette.git_deleted,
            RowTag::ChecksRunning | RowTag::Blocks(_) => palette.git_modified,
            RowTag::Draft | RowTag::HiddenFromInbox | RowTag::Worktree => palette.text_muted,
            RowTag::Reviewing | RowTag::AgentWorking => palette.accent_ai,
            RowTag::AgentWaiting => palette.git_modified,
            RowTag::ReviewReady | RowTag::AgentDone => palette.git_added,
        }
    }
}

/// A row's right-click menu (pull-requests.md §5): takes the PR out of the Inbox, or
/// brings a hidden one back. Offered only on PRs the Inbox would carry.
fn inbox_context_menu(
    response: &egui::Response,
    hidden: bool,
    idx: usize,
    action: &mut PullRequestsPageAction,
) {
    let label = if hidden {
        "Show in Inbox"
    } else {
        "Hide from Inbox"
    };
    egui::Popup::context_menu(response)
        .style(crate::theme::menu_style)
        .show(|ui| {
            if ui.button(label).clicked() {
                action.toggle_inbox_hidden = Some(idx);
                ui.close();
            }
        });
}

/// One list row (pull-requests.md §5), carved out of its block's card. The gutter
/// carries the state glyph — or, in a stack, the spine and this PR's rank; the main
/// column its ticket key, title and meta line; the right-hand cluster its flags, the
/// comment tally (or the inline **Merge**) and the author avatar.
#[allow(clippy::too_many_arguments)]
fn pr_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    prs: &[PullRequest],
    workspace: &PrWorkspaceView<'_>,
    inbox_hidden: &InboxHidden,
    idx: usize,
    band: ActionGroup,
    selected: bool,
    stack: Option<StackAt<'_>>,
    rect: egui::Rect,
    corners: RowCorners,
    action: &mut PullRequestsPageAction,
) {
    let pr = &prs[idx];
    let response = ui.interact(rect, ui.id().with(("pr_row", idx)), egui::Sense::click());
    let hovered = response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if selected {
        ui.painter()
            .rect_filled(rect, corners.radius(), with_alpha(palette.accent, 28));
        // A bar in the gutter, so the open row stays findable once the wash is scrolled
        // past the pointer.
        ui.painter().vline(
            rect.left() + 1.0,
            rect.y_range(),
            egui::Stroke::new(2.0_f32, palette.accent),
        );
    } else if hovered {
        ui.painter()
            .rect_filled(rect, corners.radius(), palette.bg_surface_hover);
    }
    if !corners.top {
        ui.painter().hline(
            egui::Rangef::new(rect.left(), rect.right()),
            rect.top() - 0.5,
            egui::Stroke::new(1.0_f32, with_alpha(palette.border_subtle, 120)),
        );
    }

    let local = workspace.local_of(idx);
    let primary = RowAction::of(pr, local);
    let cols = row_columns(rect, primary.map(|kind| row_action_width(ui, kind)));
    let center_y = rect.center().y;
    // The two lines read as one block: they sit a fixed step either side of the row's
    // centre, so the room the row gained lands around the pair, not between them.
    let title_y = center_y - ROW_LINE_STEP;
    let meta_y = center_y + ROW_LINE_STEP;
    // A band waiting on its author is informational — its rows read a notch quieter.
    let quiet = band == ActionGroup::WaitingOnAuthor;
    let title_color = if quiet {
        palette.text_secondary
    } else {
        palette.text_title()
    };

    row_gutter(ui, palette, rect, pr, stack);
    paint_avatar(
        ui.painter(),
        palette,
        &pr.author,
        egui::pos2(cols.author, center_y),
        ROW_AVATAR,
        None,
    );

    // The right-hand cluster first: the flags size themselves, and what they leave is
    // the measure the title has to fit in.
    let mut tags = row_tags(prs, inbox_hidden, idx, stack.is_some_and(|s| s.row.n == 1));
    tags.extend(local_tags(pr, local));
    let tags_left = paint_row_tags(ui, palette, &tags, cols.tags_right, center_y);
    let main_right = (tags_left - ROW_COL_GAP).max(cols.main.min);

    // Title line: the ticket the team knows this PR by, then its subject.
    let mut x = cols.main.min;
    if let Some(key) = crate::pull_requests::model::issue_key(pr) {
        x = cell_text(
            ui,
            key,
            egui::FontId::new(KEY_SIZE, crate::theme::medium_family(ui.ctx())),
            palette.accent,
            x,
            title_y,
            main_right - x,
        ) + GAP_SM;
    }
    cell_text(
        ui,
        &pr.title,
        egui::FontId::proportional(LIST_TITLE_SIZE),
        title_color,
        x,
        title_y,
        (main_right - x).max(0.0),
    );

    // Meta line: number, author, age — then the project (a stack names it once, in its
    // own header), the branch flow, what this row hangs off, and the ± tally.
    let age = crate::pull_requests::model::relative_age(&pr.updated_at, now_epoch_secs());
    let age = if age.is_empty() {
        pr.updated_at.clone()
    } else {
        age
    };
    let mut meta = MetaLine {
        x: cols.main.min,
        y: meta_y,
        right: main_right,
    };
    let meta_font = egui::FontId::proportional(LIST_META_SIZE);
    let mono = egui::FontId::monospace(LIST_MONO_SIZE);
    meta.run(
        ui,
        &format!("#{}", pr.number),
        palette.text_muted,
        mono.clone(),
    );
    meta.run(ui, &pr.author, palette.text_secondary, meta_font.clone());
    meta.run(ui, &age, palette.text_muted, meta_font.clone());
    if stack.is_none() {
        meta.run(ui, &pr.repo_label, palette.text_muted, mono.clone());
    }
    if meta.x < meta.right {
        meta.x = branch_pill(
            ui,
            palette,
            meta.x,
            meta.y,
            Some(&pr.source_branch),
            &pr.dest_branch,
            meta.right - meta.x,
        ) + GAP_SM;
    }
    if let Some(off) = stack.and_then(|s| s.row.off_parent) {
        meta.run(ui, &format!("↳ off #{off}"), palette.text_muted, meta_font);
    }
    // The ± tally is GitHub-only (model §4); it rides the meta line rather than holding
    // a column that Bitbucket would always leave blank.
    if let Some((added, deleted)) = pr.diffstat {
        meta.run(ui, &format!("+{added}"), palette.git_added, mono.clone());
        meta.run(ui, &format!("−{deleted}"), palette.git_deleted, mono);
    }

    // Comment tally — Bitbucket-only, so the column stays blank rather than lying with
    // a zero when the forge simply did not say (model §4).
    if let Some(count) = pr.comment_count {
        let ink = if count == 0 {
            with_alpha(palette.text_muted, 120)
        } else {
            palette.text_muted
        };
        let text = count.to_string();
        let galley =
            ui.painter()
                .layout_no_wrap(text, egui::FontId::proportional(LIST_MONO_SIZE), ink);
        ui.painter().galley(
            egui::pos2(
                cols.comments.max - galley.size().x,
                center_y - galley.size().y / 2.0,
            ),
            galley.clone(),
            ink,
        );
        paint_icon(
            ui.painter(),
            egui::pos2(
                cols.comments.max - galley.size().x - GAP_XS - LIST_META_SIZE / 2.0,
                center_y,
            ),
            LIST_META_SIZE,
            Icon::MessageSquare,
            ink,
        );
    }

    if let (Some(kind), Some(btn)) = (primary, cols.action) {
        row_action_button(ui, palette, kind, btn, idx, workspace, action);
    }
    if icon_action(
        ui,
        palette,
        cols.worktree,
        Icon::SquareTerminal,
        "Open worktree",
        ("pr_row_worktree", idx),
    ) {
        action.open_worktree = Some(idx);
    }
    if icon_action(
        ui,
        palette,
        cols.browser,
        Icon::ExternalLink,
        "Open in browser",
        ("pr_row_browser", idx),
    ) {
        action.open_url = Some(pr.url.clone());
    }

    reviewer_cluster(ui, palette, &pr.reviewers, cols.reviewers_right, center_y);

    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, pr.title.clone())
    });
    if response.clicked() {
        action.select = Some(idx);
    }
    if pr.is_mine_to_act_on() {
        inbox_context_menu(&response, inbox_hidden.contains(pr), idx, action);
    }
}

/// A row's meta line, laid out left to right: each run is appended where the last one
/// ended and dropped once the line has reached the tag cluster.
struct MetaLine {
    x: f32,
    y: f32,
    right: f32,
}

impl MetaLine {
    fn run(&mut self, ui: &egui::Ui, text: &str, color: egui::Color32, font: egui::FontId) {
        if self.x < self.right {
            self.x = cell_text(ui, text, font, color, self.x, self.y, self.right - self.x) + GAP_SM;
        }
    }
}

/// The row's leading column: a stacked PR gets the spine running through it and a
/// badge with its rank; a loose one gets the open / draft / changes-requested glyph.
fn row_gutter(
    ui: &egui::Ui,
    palette: &Palette,
    rect: egui::Rect,
    pr: &PullRequest,
    stack: Option<StackAt<'_>>,
) {
    let center = egui::pos2(rect.left() + ROW_GUTTER / 2.0, rect.center().y);
    let Some(stack) = stack else {
        let (icon, color) = match (pr.state, pr.review) {
            (PrState::Draft, _) => (Icon::GitPullRequestDraft, palette.text_muted),
            (PrState::Open, Review::ChangesRequested) => {
                (Icon::GitPullRequest, palette.git_deleted)
            }
            (PrState::Open, _) => (Icon::GitPullRequest, palette.git_added),
        };
        paint_icon(ui.painter(), center, STATE_ICON, icon, color);
        return;
    };
    // The spine spans the chain, not the block: it starts at the base's badge and dies
    // at the top one's, so the run has visible ends.
    let top = if stack.row.n == 1 {
        center.y
    } else {
        rect.top()
    };
    let bottom = if stack.row.n == stack.len {
        center.y
    } else {
        rect.bottom()
    };
    ui.painter().vline(
        center.x,
        egui::Rangef::new(top, bottom),
        egui::Stroke::new(1.0_f32, palette.border_input),
    );
    ui.painter()
        .circle_filled(center, STACK_BADGE / 2.0, palette.bg_surface);
    ui.painter().circle_stroke(
        center,
        STACK_BADGE / 2.0,
        egui::Stroke::new(1.0_f32, palette.border_input),
    );
    ui.painter().text(
        center,
        egui::Align2::CENTER_CENTER,
        stack.row.n.to_string(),
        egui::FontId::new(9.5, crate::theme::medium_family(ui.ctx())),
        palette.text_secondary,
    );
}

/// The assigned reviewers, as an overlapping row of avatars each badged with where it
/// stands (pull-requests.md §5). Past `REVIEWER_MAX` the rest collapse into a `+N`
/// disc. Painted right-aligned at `right`, so the clusters line up down the list.
fn reviewer_cluster(
    ui: &egui::Ui,
    palette: &Palette,
    reviewers: &[crate::pull_requests::model::Reviewer],
    right: f32,
    center_y: f32,
) {
    let ordered = reviewers_by_verdict(reviewers);
    if ordered.is_empty() {
        return;
    }
    let shown = ordered.len().min(REVIEWER_MAX);
    let hidden = ordered.len() - shown;
    let discs = shown + usize::from(hidden > 0);
    let width = ROW_REVIEWER_AVATAR + (discs - 1) as f32 * ROW_REVIEWER_STEP;
    let left = right - width + ROW_REVIEWER_AVATAR / 2.0;
    let at = |i: usize| egui::pos2(left + i as f32 * ROW_REVIEWER_STEP, center_y);
    // Left to right, so each disc laps the one before it the way the canvas draws it.
    // A verdict rings the whole disc as well as badging it: the badge alone was too
    // small a mark to tell an approval from a pending review down a list.
    for (i, reviewer) in ordered[..shown].iter().enumerate() {
        paint_avatar(
            ui.painter(),
            palette,
            &reviewer.name,
            at(i),
            ROW_REVIEWER_AVATAR,
            verdict_color(palette, reviewer.state),
        );
    }
    if hidden > 0 {
        let center = at(shown);
        let r = ROW_REVIEWER_AVATAR / 2.0;
        ui.painter()
            .circle_filled(center, r + 1.5, palette.bg_canvas);
        ui.painter()
            .circle_filled(center, r, with_alpha(palette.text_muted, 46));
        ui.painter().text(
            center,
            egui::Align2::CENTER_CENTER,
            format!("+{hidden}"),
            egui::FontId::new(
                ROW_REVIEWER_AVATAR * 0.42,
                crate::theme::medium_family(ui.ctx()),
            ),
            palette.text_secondary,
        );
    }
    // Badges last, once every disc is down: each sits where its neighbour laps it, and a
    // verdict buried under the next avatar would be a verdict lost.
    for (i, reviewer) in ordered[..shown].iter().enumerate() {
        verdict_badge(ui, palette, reviewer.state, at(i));
    }
}

/// Reviewers with a verdict lead, changes-requested first: past `REVIEWER_MAX` the
/// rest fall behind the `+N` disc, and the one standing in the way is the last thing
/// that may go missing there.
fn reviewers_by_verdict(
    reviewers: &[crate::pull_requests::model::Reviewer],
) -> Vec<&crate::pull_requests::model::Reviewer> {
    let rank = |state: Review| match state {
        Review::ChangesRequested => 0,
        Review::Approved => 1,
        Review::Pending | Review::None => 2,
    };
    let mut ordered: Vec<_> = reviewers.iter().collect();
    ordered.sort_by_key(|reviewer| rank(reviewer.state));
    ordered
}

/// The color a reviewer's verdict paints — `None` while they have not ruled, so an
/// undecided reviewer wears no ring and no badge (an empty mark would read as a verdict).
fn verdict_color(palette: &Palette, state: Review) -> Option<egui::Color32> {
    match state {
        Review::Approved => Some(palette.git_added),
        Review::ChangesRequested => Some(palette.git_deleted),
        Review::Pending | Review::None => None,
    }
}

/// The small disc on a reviewer avatar's top-right saying where they stand.
fn verdict_badge(ui: &egui::Ui, palette: &Palette, state: Review, center: egui::Pos2) {
    let Some(color) = verdict_color(palette, state) else {
        return;
    };
    let icon = match state {
        Review::ChangesRequested => Icon::Minus,
        _ => Icon::Check,
    };
    let offset = ROW_REVIEWER_AVATAR / 2.0 * std::f32::consts::FRAC_1_SQRT_2;
    let at = center + egui::vec2(offset, -offset);
    ui.painter()
        .circle_filled(at, VERDICT_BADGE_R + 1.2, palette.bg_canvas);
    ui.painter().circle_filled(at, VERDICT_BADGE_R, color);
    paint_icon(
        ui.painter(),
        at,
        VERDICT_BADGE_R * 2.0,
        icon,
        egui::Color32::WHITE,
    );
}

/// Where a row sits in its stack — its rank, and how long the chain is, which is what
/// tells the spine where to stop.
#[derive(Clone, Copy)]
struct StackAt<'a> {
    row: &'a StackRow,
    len: usize,
}

/// Paint the row's flags right-aligned at `right`, in `RowTag` order. Returns the x
/// the leftmost one starts at, which is where the title column has to stop.
fn paint_row_tags(
    ui: &egui::Ui,
    palette: &Palette,
    tags: &[RowTag],
    right: f32,
    center_y: f32,
) -> f32 {
    let mut left = right;
    for tag in tags.iter().rev() {
        let w = tag_chip(ui, palette, *tag, left, center_y);
        left -= w + GAP_XS + 2.0;
    }
    left
}

/// One flag chip — a tinted pill in the flag's own color. Painted right-aligned at
/// `right`; returns its width.
fn tag_chip(ui: &egui::Ui, palette: &Palette, tag: RowTag, right: f32, center_y: f32) -> f32 {
    let color = tag.color(palette);
    let galley = ui.painter().layout_no_wrap(
        tag.label(),
        egui::FontId::new(LIST_MONO_SIZE - 1.0, crate::theme::medium_family(ui.ctx())),
        color,
    );
    let icon = tag.icon();
    let icon_w = if icon.is_some() {
        LIST_META_SIZE + 3.0
    } else {
        0.0
    };
    let h = LIST_MONO_SIZE + 8.0;
    let w = galley.size().x + icon_w + 14.0;
    let chip =
        egui::Rect::from_min_size(egui::pos2(right - w, center_y - h / 2.0), egui::vec2(w, h));
    ui.painter()
        .rect_filled(chip, RADIUS_BUTTON, with_alpha(color, 34));
    ui.painter().rect_stroke(
        chip,
        RADIUS_BUTTON,
        egui::Stroke::new(1.0_f32, with_alpha(color, 90)),
        egui::StrokeKind::Inside,
    );
    let mut x = chip.left() + 7.0;
    if let Some(icon) = icon {
        paint_icon(
            ui.painter(),
            egui::pos2(x + LIST_META_SIZE / 2.0, center_y),
            LIST_META_SIZE,
            icon,
            color,
        );
        x += icon_w;
    }
    ui.painter().galley(
        egui::pos2(x, center_y - galley.size().y / 2.0),
        galley,
        color,
    );
    w
}

/// The branch flow as one chip — `head → base`, or just `→ base` when the head is
/// understood (a stack header names where the whole chain lands). The head takes the
/// truncation, since the base is the short, load-bearing half. Returns its right edge.
fn branch_pill(
    ui: &egui::Ui,
    palette: &Palette,
    left: f32,
    center_y: f32,
    head: Option<&str>,
    base: &str,
    max_w: f32,
) -> f32 {
    if max_w < 40.0 {
        return left;
    }
    let font = egui::FontId::monospace(LIST_MONO_SIZE);
    let base_galley =
        ui.painter()
            .layout_no_wrap(base.to_owned(), font.clone(), palette.text_secondary);
    let arrow_w = LIST_META_SIZE + 4.0;
    let fixed = base_galley.size().x + arrow_w + 14.0;
    let head_galley = head.map(|head| {
        let mut job = egui::text::LayoutJob::single_section(
            head.to_owned(),
            egui::TextFormat::simple(font, palette.text_muted),
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width((max_w - fixed).max(24.0));
        ui.painter().layout_job(job)
    });
    let h = LIST_MONO_SIZE + 8.0;
    let w = fixed + head_galley.as_ref().map_or(0.0, |g| g.size().x);
    let chip = egui::Rect::from_min_size(egui::pos2(left, center_y - h / 2.0), egui::vec2(w, h));
    ui.painter()
        .rect_filled(chip, RADIUS_BUTTON, with_alpha(palette.text_muted, 26));
    let mut x = chip.left() + 7.0;
    if let Some(galley) = head_galley {
        let width = galley.size().x;
        ui.painter().galley(
            egui::pos2(x, center_y - galley.size().y / 2.0),
            galley,
            palette.text_muted,
        );
        x += width;
    }
    paint_icon(
        ui.painter(),
        egui::pos2(x + arrow_w / 2.0, center_y),
        LIST_META_SIZE,
        Icon::ArrowRight,
        palette.text_muted,
    );
    x += arrow_w;
    ui.painter().galley(
        egui::pos2(x, center_y - base_galley.size().y / 2.0),
        base_galley,
        palette.text_secondary,
    );
    chip.right()
}

fn action_font(ui: &egui::Ui) -> egui::FontId {
    egui::FontId::new(CHIP_SIZE, crate::theme::medium_family(ui.ctx()))
}

fn action_content_width(ui: &egui::Ui, label: &str, style: ActionStyle) -> f32 {
    let text = ui
        .painter()
        .layout_no_wrap(label.to_owned(), action_font(ui), egui::Color32::WHITE)
        .size()
        .x;
    let icon = match style {
        ActionStyle::Neutral => 0.0,
        ActionStyle::AgentOutline | ActionStyle::AgentFilled => CHIP_SIZE + ACTION_ICON_GAP,
    };
    icon + text
}

fn action_button_width(ui: &egui::Ui, label: &str, style: ActionStyle) -> f32 {
    2.0 * ACTION_PAD_X + action_content_width(ui, label, style)
}

fn row_action_width(ui: &egui::Ui, kind: RowAction) -> f32 {
    if kind == RowAction::Merge {
        return MERGE_BTN_W;
    }
    let chevron = if kind == RowAction::Review {
        SPLIT_CHEVRON_W
    } else {
        0.0
    };
    action_button_width(ui, kind.label(), ActionStyle::of(kind)) + chevron
}

/// How an action reads: an agent launch is outlined in the agent hue, a result waiting
/// to be read is filled with it, and a plain jump stays neutral.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ActionStyle {
    AgentOutline,
    AgentFilled,
    Neutral,
}

impl ActionStyle {
    fn of(kind: RowAction) -> ActionStyle {
        match kind {
            RowAction::Review | RowAction::AddressComments => ActionStyle::AgentOutline,
            RowAction::ReadReview => ActionStyle::AgentFilled,
            RowAction::OpenAgent | RowAction::Merge => ActionStyle::Neutral,
        }
    }
}

fn action_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: egui::Rect,
    label: &str,
    style: ActionStyle,
    id: impl std::hash::Hash,
) -> egui::Response {
    let response = ui.interact(rect, ui.id().with(id), egui::Sense::click());
    let hovered = response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (fill, border, ink) = match style {
        ActionStyle::AgentFilled => (
            Some(with_alpha(
                palette.accent_ai,
                if hovered { 230 } else { 255 },
            )),
            palette.accent_ai,
            palette.lane_node_text,
        ),
        ActionStyle::AgentOutline => (
            hovered.then(|| with_alpha(palette.accent_ai, 34)),
            with_alpha(palette.accent_ai, 150),
            palette.accent_ai,
        ),
        ActionStyle::Neutral => (
            hovered.then_some(palette.bg_surface_hover),
            palette.border_subtle,
            palette.text_primary,
        ),
    };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, RADIUS_BUTTON, fill);
    }
    ui.painter().rect_stroke(
        rect,
        RADIUS_BUTTON,
        egui::Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    paint_action_label(ui, rect, label, style, ink);
    let name = label.to_owned();
    response.widget_info(move || {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name.clone())
    });
    response
}

fn paint_action_label(
    ui: &egui::Ui,
    rect: egui::Rect,
    label: &str,
    style: ActionStyle,
    ink: egui::Color32,
) {
    let center_y = rect.center().y;
    let mut x = rect.center().x - action_content_width(ui, label, style) / 2.0;
    if style != ActionStyle::Neutral {
        paint_icon(
            ui.painter(),
            egui::pos2(x + CHIP_SIZE / 2.0, center_y),
            CHIP_SIZE,
            Icon::Sparkles,
            ink,
        );
        x += CHIP_SIZE + ACTION_ICON_GAP;
    }
    ui.painter().text(
        egui::pos2(x, center_y),
        egui::Align2::LEFT_CENTER,
        label,
        action_font(ui),
        ink,
    );
}

/// The row's primary action (pull-requests.md §12).
fn row_action_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    kind: RowAction,
    rect: egui::Rect,
    idx: usize,
    workspace: &PrWorkspaceView<'_>,
    action: &mut PullRequestsPageAction,
) {
    let target = PrTarget::Row(idx);
    match kind {
        RowAction::Merge => {
            if merge_button(ui, palette, rect, ("pr_row_merge", idx)) {
                action.merge = Some(idx);
            }
        }
        RowAction::Review => review_split_button(ui, palette, rect, idx, workspace, action),
        RowAction::AddressComments => {
            let id = ("pr_row_address", idx);
            if action_button(ui, palette, rect, kind.label(), ActionStyle::of(kind), id).clicked() {
                action.agent = Some(AgentAction::Launch(AgentLaunch {
                    target,
                    task: AgentTask::AddressComments,
                    agent: None,
                }));
            }
        }
        RowAction::ReadReview | RowAction::OpenAgent => {
            let id = ("pr_row_open_agent", idx);
            if action_button(ui, palette, rect, kind.label(), ActionStyle::of(kind), id).clicked() {
                action.agent = Some(AgentAction::Open(target));
            }
        }
    }
}

/// **Review**: the button launches the configured agent, the chevron holds the
/// exceptions (pull-requests.md §12).
fn review_split_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: egui::Rect,
    idx: usize,
    workspace: &PrWorkspaceView<'_>,
    action: &mut PullRequestsPageAction,
) {
    let review = |agent: Option<String>| {
        AgentAction::Launch(AgentLaunch {
            target: PrTarget::Row(idx),
            task: AgentTask::Review,
            agent,
        })
    };
    let split_x = rect.right() - SPLIT_CHEVRON_W;
    let main_rect = egui::Rect::from_min_max(rect.min, egui::pos2(split_x, rect.bottom()));
    let chevron_rect = egui::Rect::from_min_max(egui::pos2(split_x, rect.top()), rect.max);
    let main = ui.interact(
        main_rect,
        ui.id().with(("pr_row_review", idx)),
        egui::Sense::click(),
    );
    let chevron = ui.interact(
        chevron_rect,
        ui.id().with(("pr_row_review_menu", idx)),
        egui::Sense::click(),
    );
    let outer = egui::CornerRadius::same(RADIUS_BUTTON);
    let halves = [
        (
            &main,
            egui::CornerRadius {
                ne: 0,
                se: 0,
                ..outer
            },
        ),
        (
            &chevron,
            egui::CornerRadius {
                nw: 0,
                sw: 0,
                ..outer
            },
        ),
    ];
    for (half, corners) in halves {
        if half.hovered() {
            ui.painter()
                .rect_filled(half.rect, corners, with_alpha(palette.accent_ai, 34));
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
    let outline = egui::Stroke::new(1.0_f32, with_alpha(palette.accent_ai, 150));
    ui.painter()
        .rect_stroke(rect, outer, outline, egui::StrokeKind::Inside);
    ui.painter()
        .vline(split_x, rect.y_range().shrink(1.0), outline);
    let label = RowAction::Review.label();
    paint_action_label(
        ui,
        main_rect,
        label,
        ActionStyle::AgentOutline,
        palette.accent_ai,
    );
    paint_icon(
        ui.painter(),
        chevron_rect.center(),
        CHIP_SIZE,
        Icon::ChevronDown,
        palette.accent_ai,
    );
    main.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    chevron.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "More review options")
    });
    if main.clicked() {
        action.agent = Some(review(None));
    }
    egui::Popup::menu(&chevron)
        .style(crate::theme::menu_style)
        .show(|ui| {
            ui.label(
                egui::RichText::new("Review with")
                    .size(HEADER_SIZE)
                    .color(palette.text_muted),
            );
            for name in workspace.review_agents {
                if ui.button(name).clicked() {
                    action.agent = Some(review(Some(name.clone())));
                }
            }
            ui.separator();
            if ui.button("Edit review prompt…").clicked() {
                action.agent = Some(AgentAction::EditPrompt);
            }
        });
}

/// Confirmation before merging on the forge (pull-requests.md §5). Merging is
/// outward-facing and not undoable from helm, so it follows the modal contract:
/// the primary action on the right, Cancel / `Esc` to dismiss.
pub fn merge_modal(
    ui: &mut egui::Ui,
    palette: &Palette,
    pr: &PullRequest,
    out: &mut crate::ui::repo_sidebar::DeleteModalAction,
) {
    let modal = egui::Modal::new(egui::Id::new("pr_merge_modal"))
        .frame(crate::ui::modal_frame(ui.style()))
        .show(ui.ctx(), |ui| {
            crate::ui::modal_controls_style(ui);
            ui.set_width(320.0);
            ui.label(egui::RichText::new(format!("Merge #{}?", pr.number)).strong());
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!(
                    "{} merges {} into {} on {}. The source branch is kept.",
                    pr.repo_label,
                    pr.source_branch,
                    pr.dest_branch,
                    match pr.forge_kind {
                        crate::pull_requests::model::ForgeKind::GitHub => "GitHub",
                        crate::pull_requests::model::ForgeKind::Bitbucket => "Bitbucket",
                    },
                ))
                .color(palette.text_secondary),
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    out.dismiss = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Merge").clicked() {
                        out.confirm = true;
                    }
                });
            });
            if crate::ui::modal_confirm_pressed(ui) {
                out.confirm = true;
            }
        });
    if modal.should_close() {
        out.dismiss = true;
    }
}

/// The filled **Merge** button — inline on a ready-to-merge row, and in the review
/// surface header (pull-requests.md §5/§11).
fn merge_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: egui::Rect,
    id: impl std::hash::Hash,
) -> bool {
    let response = ui.interact(rect, ui.id().with(id), egui::Sense::click());
    let fill = if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        palette.accent_hover
    } else {
        palette.accent
    };
    ui.painter().rect_filled(rect, RADIUS_BUTTON, fill);
    let center_y = rect.center().y;
    let left = rect.center().x - action_content_width(ui, "Merge", ActionStyle::AgentFilled) / 2.0;
    paint_icon(
        ui.painter(),
        egui::pos2(left + CHIP_SIZE / 2.0, center_y),
        CHIP_SIZE,
        Icon::GitMerge,
        egui::Color32::WHITE,
    );
    ui.painter().text(
        egui::pos2(left + CHIP_SIZE + ACTION_ICON_GAP, center_y),
        egui::Align2::LEFT_CENTER,
        "Merge",
        egui::FontId::new(CHIP_SIZE, crate::theme::medium_family(ui.ctx())),
        egui::Color32::WHITE,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Merge"));
    response.clicked()
}

/// Left-aligned, vertically-centered text truncated to a column width. Returns the
/// x the text actually ended at, so a caller can butt the next run against it.
fn cell_text(
    ui: &egui::Ui,
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
    left: f32,
    center_y: f32,
    max_w: f32,
) -> f32 {
    let mut job = egui::text::LayoutJob::default();
    crate::ui::emoji::append_text(&mut job, text, egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(0.0));
    let galley = ui.painter().layout_job(job);
    let width = galley.size().x;
    let origin = egui::pos2(left, center_y - galley.size().y / 2.0);
    ui.painter().galley(origin, galley.clone(), color);
    crate::ui::emoji::paint_emoji(ui.painter(), origin, &galley);
    left + width
}

/// A small initials avatar on a name-derived color, with a `bg_canvas` separator
/// halo (so overlapping avatars in a stack stay distinct) and an optional review
/// ring (approved / changes-requested).
fn paint_avatar(
    painter: &egui::Painter,
    palette: &Palette,
    name: &str,
    center: egui::Pos2,
    diameter: f32,
    ring: Option<egui::Color32>,
) {
    let r = diameter / 2.0;
    painter.circle_filled(center, r + 1.5, palette.bg_canvas);
    painter.circle_filled(center, r, palette.avatar_fill(name));
    let text = crate::ui::graph_view::initials(name);
    if !text.is_empty() {
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::new(diameter * 0.42, crate::theme::medium_family(painter.ctx())),
            palette.lane_node_text,
        );
    }
    if let Some(color) = ring {
        painter.circle_stroke(center, r, egui::Stroke::new(2.0_f32, color));
    }
}

/// Overlapping reviewer avatars (capped at `REVIEWER_MAX`, the rest a `+N` tally),
/// each ringed by its review state.
fn reviewer_stack(
    ui: &egui::Ui,
    palette: &Palette,
    reviewers: &[crate::pull_requests::model::Reviewer],
    col: egui::Rangef,
    center_y: f32,
) {
    if reviewers.is_empty() {
        return;
    }
    let step = REVIEWER_AVATAR - REVIEWER_OVERLAP;
    let shown = reviewers.len().min(REVIEWER_MAX);
    let mut cx = col.min + REVIEWER_AVATAR / 2.0;
    for reviewer in &reviewers[..shown] {
        paint_avatar(
            ui.painter(),
            palette,
            &reviewer.name,
            egui::pos2(cx, center_y),
            REVIEWER_AVATAR,
            verdict_color(palette, reviewer.state),
        );
        cx += step;
    }
    if reviewers.len() > shown {
        ui.painter().text(
            egui::pos2(cx - step + REVIEWER_AVATAR / 2.0 + 5.0, center_y),
            egui::Align2::LEFT_CENTER,
            format!("+{}", reviewers.len() - shown),
            egui::FontId::proportional(11.0),
            palette.text_muted,
        );
    }
}

fn checks_status(palette: &Palette, checks: Checks) -> Option<(Icon, egui::Color32)> {
    match checks {
        Checks::Passing => Some((Icon::Check, palette.git_added)),
        Checks::Failing => Some((Icon::X, palette.git_deleted)),
        Checks::Pending => Some((Icon::Clock, palette.text_muted)),
        Checks::None => None,
    }
}

fn status_line(
    ui: &mut egui::Ui,
    palette: &Palette,
    status: Option<(Icon, egui::Color32)>,
    text: &str,
) {
    ui.horizontal(|ui| {
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(STATUS_ICON, STATUS_ICON), egui::Sense::hover());
        if let Some((icon, color)) = status {
            paint_icon(ui.painter(), rect.center(), STATUS_ICON, icon, color);
        }
        ui.label(
            egui::RichText::new(text)
                .size(12.5)
                .color(palette.text_secondary),
        );
    });
}

fn muted(palette: &Palette, text: &str) -> egui::RichText {
    egui::RichText::new(text)
        .size(12.0)
        .color(palette.text_muted)
}

/// `muted` at the conversation card's own scale — the card reads a notch larger than the
/// browse list around it (§11).
fn conv_muted(palette: &Palette, text: &str) -> egui::RichText {
    egui::RichText::new(text)
        .size(CONV_META_SIZE)
        .color(palette.text_muted)
}

fn leaf_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

fn checks_label(checks: Checks) -> &'static str {
    match checks {
        Checks::Passing => "All checks passing",
        Checks::Failing => "Some checks failing",
        Checks::Pending => "Checks pending",
        Checks::None => "No checks",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pull_requests::model::{ForgeKind, PrRole};

    fn tagged(state: PrState, review: Review, checks: Checks) -> PullRequest {
        PullRequest {
            forge_kind: ForgeKind::GitHub,
            repo_label: "acme/web".to_owned(),
            number: 1,
            title: "A change".to_owned(),
            role: PrRole::ToReview,
            state,
            author: "mira".to_owned(),
            source_branch: "feature".to_owned(),
            dest_branch: "main".to_owned(),
            source_commit: String::new(),
            dest_commit: String::new(),
            url: String::new(),
            updated_at: String::new(),
            checks,
            review,
            my_review: Review::None,
            reviewers: Vec::new(),
            labels: Vec::new(),
            diffstat: None,
            comment_count: None,
        }
    }

    #[test]
    fn a_row_taken_out_of_the_inbox_says_so() {
        let prs = vec![tagged(PrState::Open, Review::Pending, Checks::Passing)];
        let mut inbox_hidden = InboxHidden::default();
        inbox_hidden.toggle(&prs[0]);
        assert_eq!(
            row_tags(&prs, &inbox_hidden, 0, false),
            [RowTag::HiddenFromInbox]
        );
    }

    #[test]
    fn a_settled_row_wears_no_flags() {
        let prs = vec![tagged(PrState::Open, Review::Pending, Checks::Passing)];
        assert!(row_tags(&prs, &InboxHidden::default(), 0, false).is_empty());
        // Nor does an absent CI invent one.
        let prs = vec![tagged(PrState::Open, Review::Pending, Checks::None)];
        assert!(row_tags(&prs, &InboxHidden::default(), 0, false).is_empty());
    }

    #[test]
    fn a_row_wears_every_flag_that_applies_in_order() {
        let prs = vec![tagged(
            PrState::Draft,
            Review::ChangesRequested,
            Checks::Failing,
        )];
        assert_eq!(
            row_tags(&prs, &InboxHidden::default(), 0, true),
            [
                RowTag::ReviewFirst,
                RowTag::ChangesRequested,
                RowTag::ChecksFailing,
                RowTag::Draft,
            ]
        );
    }

    #[test]
    fn the_blocks_flag_counts_the_prs_stacked_on_this_one() {
        let mut base = tagged(PrState::Open, Review::Pending, Checks::None);
        base.source_branch = "a".to_owned();
        let mut child = tagged(PrState::Open, Review::Pending, Checks::None);
        child.number = 2;
        child.dest_branch = "a".to_owned();
        let prs = vec![base, child];
        assert_eq!(
            row_tags(&prs, &InboxHidden::default(), 0, false),
            [RowTag::Blocks(1)]
        );
        assert!(row_tags(&prs, &InboxHidden::default(), 1, false).is_empty());
    }

    #[test]
    fn a_running_build_flags_itself_apart_from_a_failing_one() {
        let prs = vec![tagged(PrState::Open, Review::Pending, Checks::Pending)];
        assert_eq!(
            row_tags(&prs, &InboxHidden::default(), 0, false),
            [RowTag::ChecksRunning]
        );
    }

    #[test]
    fn a_checked_out_pr_wears_its_worktree_then_what_its_agent_is_doing() {
        let to_review = tagged(PrState::Open, Review::Pending, Checks::None);
        let reviewing = LocalState {
            checked_out: true,
            agent: AgentBadge::Working,
        };
        assert_eq!(
            local_tags(&to_review, reviewing),
            [RowTag::Worktree, RowTag::Reviewing]
        );
        let mine = PullRequest {
            role: PrRole::Mine,
            ..to_review
        };
        let done = LocalState {
            checked_out: true,
            agent: AgentBadge::Done,
        };
        assert_eq!(
            local_tags(&mine, done),
            [RowTag::Worktree, RowTag::AgentDone]
        );
    }

    /// Play a whole run — start, the moves, release — at `t`, and say whether it fired.
    fn swipe(moves: &[(f32, f32)], armed: bool, t: f64, state: &mut SwipeBack) -> bool {
        let mut fired = state.feed(egui::TouchPhase::Start, egui::Vec2::ZERO, armed, t);
        for &(x, y) in moves {
            fired |= state.feed(egui::TouchPhase::Move, egui::vec2(x, y), armed, t);
        }
        fired | state.feed(egui::TouchPhase::End, egui::Vec2::ZERO, armed, t)
    }

    #[test]
    fn a_swipe_right_goes_back_only_once_it_is_long_enough() {
        let mut state = SwipeBack::default();
        assert!(!swipe(&[(20.0, 0.0), (20.0, 0.0)], true, 1.0, &mut state));
        assert!(swipe(&[(40.0, 2.0), (40.0, -2.0)], true, 2.0, &mut state));
    }

    #[test]
    fn a_swipe_left_or_a_vertical_scroll_is_not_a_back() {
        let mut state = SwipeBack::default();
        // Leftward: that direction reveals content to the right, not the list.
        assert!(!swipe(&[(-90.0, 0.0)], true, 1.0, &mut state));
        // Mostly vertical, even though it drifts 70pt sideways.
        assert!(!swipe(&[(70.0, 200.0)], true, 2.0, &mut state));
    }

    #[test]
    fn a_swipe_a_scrolled_diff_owns_never_goes_back() {
        let mut state = SwipeBack::default();
        assert!(!swipe(&[(90.0, 0.0)], false, 1.0, &mut state));
        // Nor does a run that only wanders onto one halfway through.
        let mut fired = state.feed(egui::TouchPhase::Start, egui::Vec2::ZERO, true, 2.0);
        fired |= state.feed(egui::TouchPhase::Move, egui::vec2(50.0, 0.0), true, 2.0);
        fired |= state.feed(egui::TouchPhase::Move, egui::vec2(50.0, 0.0), false, 2.0);
        fired |= state.feed(egui::TouchPhase::End, egui::Vec2::ZERO, true, 2.0);
        assert!(!fired);
    }

    #[test]
    fn the_momentum_trailing_a_flick_does_not_swipe_again() {
        // macOS replays start/move/end for the coast after the fingers lift; it
        // continues the gesture that is already spent rather than firing a second one.
        let mut state = SwipeBack::default();
        assert!(swipe(&[(90.0, 0.0)], true, 1.0, &mut state));
        assert!(!swipe(
            &[(300.0, 0.0)],
            true,
            1.0 + SWIPE_BACK_GAP / 2.0,
            &mut state
        ));
        // A deliberate second swipe, after a human-sized pause, still works.
        assert!(swipe(&[(90.0, 0.0)], true, 3.0, &mut state));
    }

    #[test]
    fn a_flick_completes_on_the_momentum_that_carries_it() {
        // Fingers barely travel before they lift; the coast is the rest of that same
        // gesture, not a new one that has to clear the threshold on its own.
        let mut state = SwipeBack::default();
        assert!(!swipe(&[(20.0, 0.0)], true, 1.0, &mut state));
        assert!(swipe(
            &[(50.0, 0.0)],
            true,
            1.0 + SWIPE_BACK_GAP / 2.0,
            &mut state
        ));
    }

    #[test]
    fn a_swipe_fires_while_the_fingers_are_still_down() {
        // Waiting for the release would hang the surface on the momentum tail, which
        // ends a second or more after the gesture reads as unmistakable.
        let mut state = SwipeBack::default();
        assert!(!state.feed(egui::TouchPhase::Start, egui::Vec2::ZERO, true, 1.0));
        assert!(state.feed(egui::TouchPhase::Move, egui::vec2(70.0, 0.0), true, 1.0));
    }

    #[test]
    fn a_release_with_no_run_behind_it_fires_nothing() {
        let mut state = SwipeBack::default();
        assert!(!state.feed(egui::TouchPhase::End, egui::vec2(200.0, 0.0), true, 1.0));
    }

    #[test]
    fn the_reviewer_cluster_leads_with_the_verdicts() {
        let reviewer = |name: &str, state| crate::pull_requests::model::Reviewer {
            name: name.to_owned(),
            state,
        };
        let reviewers = vec![
            reviewer("pending", Review::Pending),
            reviewer("approved", Review::Approved),
            reviewer("unasked", Review::None),
            reviewer("blocked", Review::ChangesRequested),
        ];
        // Only three discs fit; the one standing in the way must not be the fourth.
        assert_eq!(
            reviewers_by_verdict(&reviewers)
                .iter()
                .map(|r| r.name.as_str())
                .collect::<Vec<_>>(),
            ["blocked", "approved", "pending", "unasked"]
        );
    }
}
