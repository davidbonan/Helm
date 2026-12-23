//! The files sidebar (specs/files.md §2, §3, §5): its header and search field, then
//! one row per entry on show — or per search hit while a query is typed (§3.2) —
//! keyboard moves once a row was clicked or while the field holds focus.

use crate::files::entry_change::{EntryChange, Naming};
use crate::files::file_type::file_type;
use crate::files::parent_of;
use crate::files::search::runner::Ranked;
use crate::files::search::SearchHit;
use crate::files::tint::Tint;
use crate::files::tree::{key_move, EntryRow, RowKind, TreeKey, TreeMove, TreeRow};
use crate::theme::Palette;
use crate::ui::file_list;
use crate::ui::git_panel::{self, GitIntent};
use crate::ui::match_text::{highlighted, MatchStyle};
use crate::ui::search_field::SearchField;
use crate::ui::FileIcon;
use crate::workspace_launcher::WorkspaceOpener;
use std::path::Path;
use std::sync::Arc;

const ROW_HEIGHT: f32 = 26.0;
const ROW_PAD_X: f32 = 10.0;
const INDENT_STEP: f32 = 12.0;
const GLYPH_SIZE: f32 = 14.0;
const GLYPH_GAP: f32 = 4.0;
const NAME_GAP: f32 = 6.0;
const NAME_SIZE: f32 = 13.0;
const DOT_RADIUS: f32 = 3.0;
const DOT_RESERVE: f32 = 12.0;
const NO_FILES_LABEL: &str = "No files";
const SEARCH_BAND_H: f32 = 36.0;
const SEARCH_FIELD_H: f32 = 28.0;
const SEARCH_HINT: &str = "Search files";
const TOGGLE_HIT: f32 = 26.0;
const TOGGLE_GLYPH: f32 = 15.0;
const HIDE_IGNORED_LABEL: &str = "Hide ignored files";
const FOLDER_GAP: f32 = 6.0;
const FOLDER_SIZE: f32 = 12.0;

#[derive(Debug, Default)]
pub struct FileTreeState {
    /// Rows on show — per-frame projection written by the app; `None` until the
    /// worktree's root is read.
    pub rows: Option<Vec<TreeRow>>,
    /// Per-frame projection of the worktree's selected path.
    pub selected: Option<String>,
    /// `↑↓←→ Enter` — armed here by a row click, disarmed by the app when a
    /// terminal takes keyboard focus (files.md §5, git.md §3).
    pub nav_armed: bool,
    /// Path revealed from the git sidebar, scrolled to once its folders are read.
    pub reveal: Option<String>,
    /// The header's search query (files.md §3.2): a blank one shows the tree.
    pub query: String,
    /// Per-frame projection of what the query found; `None` while it is blank.
    pub search: Option<SearchResults>,
    /// The hit `↑↓` point at and `Enter` opens; the first one when unset or gone.
    pub search_cursor: Option<String>,
    /// Per-frame projection of the worktree's toggle: ignored entries left out.
    pub hide_ignored: bool,
    /// One-shot: a new query shows its hits from the top.
    rewind_hits: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchResults {
    /// The worktree is being read.
    Indexing,
    /// The last query ranked, while a newer one may be on its way.
    Ranked(Ranked),
}

/// What a row's right-click menu needs: the worktree root for absolute paths,
/// the installed apps for Reveal.
#[derive(Clone, Copy)]
pub struct TreeMenu<'a> {
    pub root: Option<&'a Path>,
    pub openers: &'a [WorkspaceOpener],
}

/// The whole sidebar: header with Collapse all and the search field, then the tree
/// or the search hits taking the rest of its height. Returns what this frame's
/// clicks and keys ask for.
pub fn files_sidebar(
    ui: &mut egui::Ui,
    palette: &Palette,
    state: &mut FileTreeState,
    menu: TreeMenu,
) -> Vec<GitIntent> {
    let mut intents = Vec::new();
    let height = git_panel::remaining_height(ui);
    git_panel::card(ui, height, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        git_panel::band(ui, git_panel::HEADER_BAND_H, |ui| {
            git_panel::sidebar_title(ui, palette, "Files");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if git_panel::icon_button(
                    ui,
                    palette,
                    palette.accent,
                    true,
                    "Collapse all",
                    lucide_icons::Icon::ChevronsDownUp,
                ) {
                    intents.push(GitIntent::CollapseAllFolders);
                }
            });
        });
        intents.extend(search_band(ui, palette, state));
        git_panel::card_divider(ui, palette);
        if state.search.is_some() {
            intents.extend(search_hits(ui, palette, state, menu));
        } else {
            intents.extend(file_tree(ui, palette, state, menu));
        }
    });
    intents
}

fn search_id() -> egui::Id {
    egui::Id::new("file_search")
}

fn search_scroll_id() -> egui::Id {
    egui::Id::new("file_search_scroll_to")
}

#[derive(Debug, Clone, Copy)]
enum SearchKey {
    Up,
    Down,
    Enter,
    Escape,
}

/// The field, its keys taken before the text edit sees them: `↑↓` move through the
/// hits, `Enter` opens one, `Esc` clears the query, then gives the focus back.
fn search_band(ui: &mut egui::Ui, palette: &Palette, state: &mut FileTreeState) -> Vec<GitIntent> {
    let focused = ui.memory(|memory| memory.has_focus(search_id()));
    let key = focused.then(|| take_search_key(ui)).flatten();
    let mut intents = match key {
        Some(step @ (SearchKey::Up | SearchKey::Down)) => {
            step_cursor(ui, state, step);
            Vec::new()
        }
        Some(SearchKey::Enter) => {
            cursor_hit(state).map_or_else(Vec::new, |hit| open_hit(&hit.path))
        }
        Some(SearchKey::Escape) => {
            escape_search(ui, state);
            Vec::new()
        }
        None => Vec::new(),
    };
    git_panel::band(ui, SEARCH_BAND_H, |ui| {
        let field_width = ui.available_width() - TOGGLE_HIT - ui.spacing().item_spacing.x;
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(field_width, SEARCH_FIELD_H),
            egui::Sense::hover(),
        );
        let field = SearchField {
            rect,
            id: search_id(),
            hint: SEARCH_HINT,
        };
        let response = field.show(ui, palette, &mut state.query);
        if response.has_focus() {
            lock_search_keys(ui);
        }
        if response.changed() {
            state.search_cursor = None;
            state.rewind_hits = true;
        }
        if ignored_toggle(ui, palette, state.hide_ignored) {
            intents.push(GitIntent::ToggleIgnoredFiles);
        }
    });
    intents
}

/// The eye right of the field (files.md §3.3): crossed out and accented while the
/// ignored entries are hidden. `true` when clicked.
fn ignored_toggle(ui: &mut egui::Ui, palette: &Palette, hidden: bool) -> bool {
    let (rect, response, hovered) =
        crate::ui::clickable(ui, egui::vec2(TOGGLE_HIT, TOGGLE_HIT), true);
    if hovered || hidden {
        let fill = if hidden {
            palette.accent_subtle
        } else {
            palette.bg_surface_hover
        };
        ui.painter()
            .rect_filled(rect, crate::theme::RADIUS_BUTTON, fill);
    }
    let (icon, color) = if hidden {
        (lucide_icons::Icon::EyeOff, palette.accent)
    } else if hovered {
        (lucide_icons::Icon::Eye, palette.accent)
    } else {
        (lucide_icons::Icon::Eye, palette.text_muted)
    };
    crate::ui::paint_icon(ui.painter(), rect.center(), TOGGLE_GLYPH, icon, color);
    let response = response.on_hover_text(HIDE_IGNORED_LABEL);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, hidden, HIDE_IGNORED_LABEL)
    });
    response.clicked()
}

/// Without it egui drops the focus on `Esc` and moves it on the arrows before the
/// band reads them.
fn lock_search_keys(ui: &egui::Ui) {
    ui.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            search_id(),
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
                ..Default::default()
            },
        );
    });
}

fn take_search_key(ui: &egui::Ui) -> Option<SearchKey> {
    let keys = [
        (egui::Key::ArrowUp, SearchKey::Up),
        (egui::Key::ArrowDown, SearchKey::Down),
        (egui::Key::Enter, SearchKey::Enter),
        (egui::Key::Escape, SearchKey::Escape),
    ];
    ui.input_mut(|input| {
        keys.into_iter()
            .find(|(key, _)| input.consume_key(egui::Modifiers::NONE, *key))
            .map(|(_, search_key)| search_key)
    })
}

fn escape_search(ui: &egui::Ui, state: &mut FileTreeState) {
    if state.query.is_empty() {
        ui.memory_mut(|memory| memory.surrender_focus(search_id()));
    } else {
        state.query.clear();
        state.search_cursor = None;
    }
}

fn ranked_hits(state: &FileTreeState) -> &[SearchHit] {
    match &state.search {
        Some(SearchResults::Ranked(ranked)) => &ranked.hits,
        Some(SearchResults::Indexing) | None => &[],
    }
}

/// The cursor's hit, the first one when the cursor names none on show.
fn cursor_index(state: &FileTreeState) -> Option<usize> {
    let hits = ranked_hits(state);
    if hits.is_empty() {
        return None;
    }
    let cursor = state.search_cursor.as_deref();
    Some(
        hits.iter()
            .position(|hit| Some(hit.path.as_str()) == cursor)
            .unwrap_or(0),
    )
}

fn cursor_hit(state: &FileTreeState) -> Option<&SearchHit> {
    cursor_index(state).map(|index| &ranked_hits(state)[index])
}

fn step_cursor(ui: &egui::Ui, state: &mut FileTreeState, step: SearchKey) {
    let Some(current) = cursor_index(state) else {
        return;
    };
    let hits = ranked_hits(state);
    let next = match step {
        SearchKey::Up => current.saturating_sub(1),
        _ => (current + 1).min(hits.len() - 1),
    };
    let path = hits[next].path.clone();
    file_list::request_row_scroll(ui, search_scroll_id(), path.clone());
    state.search_cursor = Some(path);
}

/// A hit opens in the viewer, revealed in the tree for when the query is cleared.
fn open_hit(path: &str) -> Vec<GitIntent> {
    vec![
        GitIntent::RevealInFiles(path.to_owned()),
        GitIntent::OpenFile(path.to_owned()),
    ]
}

fn search_hits(
    ui: &mut egui::Ui,
    palette: &Palette,
    state: &mut FileTreeState,
    menu: TreeMenu,
) -> Vec<GitIntent> {
    let painter = RowPainter {
        palette,
        selected: None,
        menu,
    };
    let (hits, truncated) = match &state.search {
        Some(SearchResults::Ranked(ranked)) => (&ranked.hits[..], ranked.truncated),
        Some(SearchResults::Indexing) | None => {
            painter.muted(ui, 0, "Searching…");
            return Vec::new();
        }
    };
    if hits.is_empty() {
        painter.muted(ui, 0, "No matching files");
        return Vec::new();
    }
    let cursor = cursor_index(state);
    let rows = hits.len() + usize::from(truncated);
    let height = ui.available_height();
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut area = egui::ScrollArea::vertical()
        .id_salt("file_search")
        .max_height(height)
        .min_scrolled_height(height)
        .auto_shrink([false, false]);
    if std::mem::take(&mut state.rewind_hits) {
        area = area.vertical_scroll_offset(0.0);
    }
    let out = area
        .show_rows(ui, ROW_HEIGHT, rows, |ui, range| {
            scroll_to_requested_hit(ui, hits, range.start);
            let mut out = HitsOutput::default();
            for index in range {
                match hits.get(index) {
                    Some(hit) => painter.hit(ui, hit, cursor == Some(index), &mut out),
                    None => painter.muted(ui, 0, "Search stopped: too many files"),
                }
            }
            out
        })
        .inner;
    let mut intents = Vec::new();
    if let Some(path) = out.opened {
        state.search_cursor = Some(path.clone());
        intents.extend(open_hit(&path));
    }
    intents.extend(out.picked);
    intents
}

fn scroll_to_requested_hit(ui: &egui::Ui, hits: &[SearchHit], first: usize) {
    let Some(target) = ui.data_mut(|data| data.remove_temp::<String>(search_scroll_id())) else {
        return;
    };
    if let Some(index) = hits.iter().position(|hit| hit.path == target) {
        scroll_to_index(ui, index, first);
    }
}

/// What the hits on show were asked this frame.
#[derive(Default)]
struct HitsOutput {
    opened: Option<String>,
    /// The context menu entry picked.
    picked: Option<GitIntent>,
}

fn file_tree(
    ui: &mut egui::Ui,
    palette: &Palette,
    state: &mut FileTreeState,
    menu: TreeMenu,
) -> Vec<GitIntent> {
    let mut intents = Vec::new();
    let Some(rows) = state.rows.as_deref() else {
        return intents;
    };
    intents.extend(background_menu(ui));
    if rows.is_empty() {
        let painter = RowPainter {
            palette,
            selected: None,
            menu,
        };
        painter.muted(ui, 0, NO_FILES_LABEL);
        return intents;
    }
    scroll_to_revealed(ui, state);
    let focused = hold_focus(ui);
    if let Some(moved) = focused.then(|| keyboard_move(ui, state)).flatten() {
        request_scroll(ui, &moved);
        intents.extend(move_intents(moved));
    }
    let rows = tree_rows(ui, palette, state, menu);
    if let Some(row) = rows.clicked {
        ui.memory_mut(|memory| memory.request_focus(focus_id()));
        state.nav_armed = true;
        intents.extend(click_intents(row));
    }
    intents.extend(rows.picked);
    if !intents.is_empty() {
        ui.ctx().request_repaint();
    }
    intents
}

fn focus_id() -> egui::Id {
    egui::Id::new("file_tree_focus")
}

fn scroll_id() -> egui::Id {
    egui::Id::new("file_tree_scroll_to")
}

/// Keeps the tree's keyboard focus alive across frames — rows scroll out of
/// existence — and its arrows away from egui's focus moves. `true` while held.
fn hold_focus(ui: &mut egui::Ui) -> bool {
    let response = ui.interact(
        ui.available_rect_before_wrap(),
        focus_id(),
        egui::Sense::focusable_noninteractive(),
    );
    if !response.has_focus() {
        return false;
    }
    ui.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            focus_id(),
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        );
    });
    true
}

fn keyboard_move(ui: &egui::Ui, state: &FileTreeState) -> Option<TreeMove> {
    if !state.nav_armed {
        return None;
    }
    let selected = state.selected.as_deref()?;
    let key = pressed_key(ui)?;
    key_move(state.rows.as_deref()?, selected, key)
}

fn pressed_key(ui: &egui::Ui) -> Option<TreeKey> {
    ui.input(|input| {
        input.events.iter().find_map(|event| match event {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if modifiers.is_none() => match key {
                egui::Key::ArrowUp => Some(TreeKey::Up),
                egui::Key::ArrowDown => Some(TreeKey::Down),
                egui::Key::ArrowLeft => Some(TreeKey::Left),
                egui::Key::ArrowRight => Some(TreeKey::Right),
                egui::Key::Enter => Some(TreeKey::Enter),
                _ => None,
            },
            _ => None,
        })
    })
}

/// A move that lands on another row keeps it in view.
fn request_scroll(ui: &egui::Ui, moved: &TreeMove) {
    if let TreeMove::Select(path) | TreeMove::Open(path) = moved {
        file_list::request_row_scroll(ui, scroll_id(), path.clone());
    }
}

/// Waits for the revealed row to be listed; dropped once the selection moves off it.
fn scroll_to_revealed(ui: &egui::Ui, state: &mut FileTreeState) {
    let Some(target) = state.reveal.take() else {
        return;
    };
    if state.selected.as_ref() != Some(&target) {
        return;
    }
    let listed = state
        .rows
        .iter()
        .flatten()
        .any(|row| row.entry().is_some_and(|entry| entry.path == target));
    if listed {
        file_list::request_row_scroll(ui, scroll_id(), target);
    } else {
        state.reveal = Some(target);
    }
}

fn move_intents(moved: TreeMove) -> Vec<GitIntent> {
    match moved {
        TreeMove::Select(path) => vec![GitIntent::SelectEntry(path)],
        TreeMove::Open(path) => vec![
            GitIntent::SelectEntry(path.clone()),
            GitIntent::OpenFile(path),
        ],
        TreeMove::Fold(folder) => vec![GitIntent::FoldFolder(folder)],
        TreeMove::Unfold(folder) => vec![GitIntent::UnfoldFolder(folder)],
    }
}

/// A click selects the row, toggles a folder, opens a file.
fn click_intents(row: EntryRow) -> Vec<GitIntent> {
    let select = GitIntent::SelectEntry(row.path.clone());
    let then = match row.kind {
        RowKind::Folder { unfolded: true } => GitIntent::FoldFolder(row.path),
        RowKind::Folder { unfolded: false } => GitIntent::UnfoldFolder(row.path),
        RowKind::File | RowKind::Symlink => GitIntent::OpenFile(row.path),
    };
    vec![select, then]
}

/// What the rows on show were asked this frame.
#[derive(Default)]
struct RowsOutput {
    clicked: Option<EntryRow>,
    /// The context menu entry picked.
    picked: Option<GitIntent>,
}

/// The scrollable rows, only those in view painted.
fn tree_rows(
    ui: &mut egui::Ui,
    palette: &Palette,
    state: &FileTreeState,
    menu: TreeMenu,
) -> RowsOutput {
    let rows = state.rows.as_deref().unwrap_or_default();
    let painter = RowPainter {
        palette,
        selected: state.selected.as_deref(),
        menu,
    };
    let height = ui.available_height();
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .id_salt("file_tree")
        .max_height(height)
        .min_scrolled_height(height)
        .auto_shrink([false, false])
        .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
            scroll_to_requested(ui, rows, range.start);
            let mut out = RowsOutput::default();
            for row in &rows[range] {
                painter.row(ui, row, &mut out);
            }
            out
        })
        .inner
}

/// `ui` holds the rows from `first` on: the requested row is placed by its index,
/// painted or not.
fn scroll_to_requested(ui: &egui::Ui, rows: &[TreeRow], first: usize) {
    let Some(target) = ui.data_mut(|data| data.remove_temp::<String>(scroll_id())) else {
        return;
    };
    if let Some(index) = rows
        .iter()
        .position(|row| row.entry().is_some_and(|entry| entry.path == target))
    {
        scroll_to_index(ui, index, first);
    }
}

/// `ui` holds the rows from `first` on: brings row `index` into view.
fn scroll_to_index(ui: &egui::Ui, index: usize, first: usize) {
    let area = ui.max_rect();
    let top = area.top() + (index as f32 - first as f32) * ROW_HEIGHT;
    let rect = egui::Rect::from_x_y_ranges(area.x_range(), top..=top + ROW_HEIGHT);
    ui.scroll_to_rect(rect, None);
}

fn indent(depth: usize) -> f32 {
    depth as f32 * INDENT_STEP
}

#[derive(Clone, Copy)]
enum Highlight {
    Selected,
    Hovered,
}

struct RowPainter<'a> {
    palette: &'a Palette,
    selected: Option<&'a str>,
    menu: TreeMenu<'a>,
}

impl RowPainter<'_> {
    fn row(&self, ui: &mut egui::Ui, row: &TreeRow, out: &mut RowsOutput) {
        match row {
            TreeRow::Entry(entry) => self.entry(ui, entry, out),
            TreeRow::More { depth, hidden } => {
                self.muted(ui, *depth, &format!("{hidden} more not shown"));
            }
        }
    }

    fn entry(&self, ui: &mut egui::Ui, entry: &EntryRow, out: &mut RowsOutput) {
        let (rect, response, hovered) =
            crate::ui::clickable(ui, egui::vec2(ui.available_width(), ROW_HEIGHT), true);
        let selected = self.selected == Some(entry.path.as_str());
        let highlight = if selected {
            Some(Highlight::Selected)
        } else {
            hovered.then_some(Highlight::Hovered)
        };
        if let Some(highlight) = highlight {
            self.paint_highlight(ui.painter(), rect, highlight);
        }
        self.paint_content(ui, entry, rect);
        let response = response.on_hover_text(&entry.path);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, &entry.path)
        });
        if response.clicked() {
            out.clicked = Some(entry.clone());
        }
        if let Some(picked) = self.context_menu(&response, &entry.path, entry.kind) {
            out.picked = Some(picked);
        }
    }

    /// A search hit: file icon · name · its folder, muted, the matched chars accented.
    fn hit(&self, ui: &mut egui::Ui, hit: &SearchHit, cursor: bool, out: &mut HitsOutput) {
        let (rect, response, hovered) =
            crate::ui::clickable(ui, egui::vec2(ui.available_width(), ROW_HEIGHT), true);
        let highlight = if cursor {
            Some(Highlight::Selected)
        } else {
            hovered.then_some(Highlight::Hovered)
        };
        if let Some(highlight) = highlight {
            self.paint_highlight(ui.painter(), rect, highlight);
        }
        self.paint_hit(ui, hit, rect);
        let response = response.on_hover_text(&hit.path);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, cursor, &hit.path)
        });
        if response.clicked() {
            out.opened = Some(hit.path.clone());
        }
        if let Some(picked) = self.context_menu(&response, &hit.path, hit_kind(hit)) {
            out.picked = Some(picked);
        }
    }

    fn paint_hit(&self, ui: &egui::Ui, hit: &SearchHit, rect: egui::Rect) {
        let icon_x = rect.left() + ROW_PAD_X;
        let icon_box = egui::Rect::from_center_size(
            egui::pos2(icon_x + GLYPH_SIZE / 2.0, rect.center().y),
            egui::Vec2::splat(GLYPH_SIZE),
        );
        self.file_icon(hit_kind(hit), hit.name(), hit.ignored)
            .paint(ui.painter(), icon_box);
        let name_left = icon_x + GLYPH_SIZE + NAME_GAP;
        let right = rect.right() - ROW_PAD_X;
        let color = if hit.ignored {
            self.palette.text_muted
        } else {
            self.palette.text_primary
        };
        let name = highlighted(
            hit.name(),
            &hit.name_matched,
            MatchStyle {
                font: egui::FontId::proportional(NAME_SIZE),
                color,
                highlight: self.palette.accent,
                max_width: (right - name_left).max(8.0),
            },
        );
        let name = ui.painter().layout_job(name);
        let name_width = name.size().x;
        self.paint_galley(ui, name, egui::pos2(name_left, rect.center().y));
        let folder_left = name_left + name_width + FOLDER_GAP;
        if hit.folder().is_empty() || folder_left >= right {
            return;
        }
        let folder = highlighted(
            hit.folder(),
            &hit.folder_matched,
            MatchStyle {
                font: egui::FontId::proportional(FOLDER_SIZE),
                color: self.palette.text_muted,
                highlight: self.palette.accent,
                max_width: right - folder_left,
            },
        );
        let folder = ui.painter().layout_job(folder);
        self.paint_galley(ui, folder, egui::pos2(folder_left, rect.center().y));
    }

    /// `galley` from `left_center`, vertically centered on it.
    fn paint_galley(&self, ui: &egui::Ui, galley: Arc<egui::Galley>, left_center: egui::Pos2) {
        let top = left_center.y - galley.size().y / 2.0;
        ui.painter().galley(
            egui::pos2(left_center.x, top),
            galley,
            self.palette.text_primary,
        );
    }

    /// Right-click menu (files.md §3.4): what changes the entry around the path copies
    /// and Reveal › one row per installed app.
    fn context_menu(
        &self,
        response: &egui::Response,
        path: &str,
        kind: RowKind,
    ) -> Option<GitIntent> {
        egui::Popup::context_menu(response)
            .style(crate::theme::menu_style)
            .show(|ui| {
                let folder = match kind {
                    RowKind::Folder { .. } => path,
                    RowKind::File | RowKind::Symlink => parent_of(path),
                };
                let mut picked = creation_entries(ui, folder);
                ui.separator();
                if ui.button("Rename…").clicked() {
                    picked = Some(GitIntent::NameEntry(Naming::Rename(path.to_owned())));
                    ui.close();
                }
                if kind == RowKind::File && ui.button("Duplicate").clicked() {
                    let change = EntryChange::DuplicateFile(path.to_owned());
                    picked = Some(GitIntent::ChangeEntry(change));
                    ui.close();
                }
                ui.separator();
                file_list::copy_path_entries(ui, path, self.menu.root);
                picked = picked.or(self.reveal_submenu(ui, path));
                ui.separator();
                if ui.button("Move to Trash").clicked() {
                    let change = EntryChange::Trash(path.to_owned());
                    picked = Some(GitIntent::ChangeEntry(change));
                    ui.close();
                }
                picked
            })
            .and_then(|menu| menu.inner)
    }

    fn reveal_submenu(&self, ui: &mut egui::Ui, path: &str) -> Option<GitIntent> {
        let mut picked = None;
        ui.menu_button("Reveal", |ui| {
            for &opener in self.menu.openers {
                if crate::ui::opener_menu_row(ui, opener).clicked() {
                    picked = Some(GitIntent::RevealEntry {
                        path: path.to_owned(),
                        opener,
                    });
                    ui.close();
                }
            }
        });
        picked
    }

    fn muted(&self, ui: &mut egui::Ui, depth: usize, text: &str) {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), ROW_HEIGHT),
            egui::Sense::hover(),
        );
        let left = rect.left() + ROW_PAD_X + indent(depth) + GLYPH_SIZE + GLYPH_GAP;
        ui.painter().text(
            egui::pos2(left, rect.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            egui::FontId::proportional(NAME_SIZE),
            self.palette.text_muted,
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
    }

    fn paint_highlight(&self, painter: &egui::Painter, rect: egui::Rect, highlight: Highlight) {
        match highlight {
            Highlight::Hovered => {
                painter.rect_filled(rect, 0.0, self.palette.bg_surface_hover);
            }
            Highlight::Selected => {
                painter.rect_filled(rect, 0.0, self.palette.accent_subtle);
                file_list::paint_selection_bar(painter, self.palette, rect);
            }
        }
    }

    /// Chevron (folders) · icon · name truncated at the end · a folder's change dot.
    fn paint_content(&self, ui: &egui::Ui, entry: &EntryRow, rect: egui::Rect) {
        let name_left = self.paint_glyphs(ui.painter(), rect, entry);
        let dot = entry
            .tint
            .filter(|_| matches!(entry.kind, RowKind::Folder { .. }));
        let name_right = rect.right() - ROW_PAD_X - dot.map_or(0.0, |_| DOT_RESERVE);
        let name_rect = egui::Rect::from_x_y_ranges(name_left..=name_right, rect.y_range());
        self.paint_name(ui, entry, name_rect);
        if let Some(tint) = dot {
            let center = egui::pos2(rect.right() - ROW_PAD_X - DOT_RADIUS, rect.center().y);
            ui.painter()
                .circle_filled(center, DOT_RADIUS, tint_color(self.palette, tint));
        }
    }

    /// Returns where the name starts.
    fn paint_glyphs(&self, painter: &egui::Painter, rect: egui::Rect, entry: &EntryRow) -> f32 {
        let y = rect.center().y;
        let chevron_x = rect.left() + ROW_PAD_X + indent(entry.depth);
        let icon_x = chevron_x + GLYPH_SIZE + GLYPH_GAP;
        let chevron = match entry.kind {
            RowKind::Folder { unfolded: true } => Some(lucide_icons::Icon::ChevronDown),
            RowKind::Folder { unfolded: false } => Some(lucide_icons::Icon::ChevronRight),
            RowKind::File | RowKind::Symlink => None,
        };
        if let Some(chevron) = chevron {
            let center = egui::pos2(chevron_x + GLYPH_SIZE / 2.0, y);
            crate::ui::paint_icon(
                painter,
                center,
                GLYPH_SIZE,
                chevron,
                self.palette.text_muted,
            );
        }
        let icon_box = egui::Rect::from_center_size(
            egui::pos2(icon_x + GLYPH_SIZE / 2.0, y),
            egui::Vec2::splat(GLYPH_SIZE),
        );
        self.icon(entry).paint(painter, icon_box);
        icon_x + GLYPH_SIZE + NAME_GAP
    }

    /// A file of a known type shows its type's glyph (files.md §3.1); an ignored
    /// entry keeps its shape, muted.
    fn icon(&self, entry: &EntryRow) -> FileIcon {
        self.file_icon(entry.kind, entry.name(), entry.ignored)
    }

    fn file_icon(&self, kind: RowKind, name: &str, ignored: bool) -> FileIcon {
        let color = if ignored {
            self.palette.text_muted
        } else {
            self.palette.text_secondary
        };
        let lucide = |icon| FileIcon::Lucide { icon, color };
        match kind {
            RowKind::Folder { .. } => lucide(lucide_icons::Icon::Folder),
            RowKind::Symlink => lucide(lucide_icons::Icon::FileSymlink),
            RowKind::File => match file_type(name) {
                None => lucide(lucide_icons::Icon::File),
                Some(kind) => {
                    let color = if ignored {
                        color
                    } else {
                        self.palette.file_type_color(kind)
                    };
                    FileIcon::NerdFont {
                        glyph: kind.glyph(),
                        color,
                    }
                }
            },
        }
    }

    fn paint_name(&self, ui: &egui::Ui, entry: &EntryRow, rect: egui::Rect) {
        let color = self.name_color(entry);
        let mut job = egui::text::LayoutJob::single_section(
            entry.name().to_owned(),
            egui::text::TextFormat::simple(egui::FontId::proportional(NAME_SIZE), color),
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width().max(8.0));
        let galley = ui.painter().layout_job(job);
        let top = rect.center().y - galley.size().y / 2.0;
        ui.painter()
            .galley(egui::pos2(rect.left(), top), galley, color);
    }

    /// A changed file in its `git.*` color, an ignored entry muted (files.md §3).
    fn name_color(&self, entry: &EntryRow) -> egui::Color32 {
        let file_tint = entry
            .tint
            .filter(|_| !matches!(entry.kind, RowKind::Folder { .. }));
        match file_tint {
            Some(tint) => tint_color(self.palette, tint),
            None if entry.ignored => self.palette.text_muted,
            None => self.palette.text_primary,
        }
    }
}

fn hit_kind(hit: &SearchHit) -> RowKind {
    if hit.symlink {
        RowKind::Symlink
    } else {
        RowKind::File
    }
}

/// New file… / New folder… in `folder`, `""` for the worktree's root.
fn creation_entries(ui: &mut egui::Ui, folder: &str) -> Option<GitIntent> {
    let mut picked = None;
    if ui.button("New file…").clicked() {
        let folder = folder.to_owned();
        picked = Some(GitIntent::NameEntry(Naming::NewFile { folder }));
        ui.close();
    }
    if ui.button("New folder…").clicked() {
        let folder = folder.to_owned();
        picked = Some(GitIntent::NameEntry(Naming::NewFolder { folder }));
        ui.close();
    }
    picked
}

/// Right-click where no row is: creates at the worktree's root. Laid out before the
/// rows, which take the clicks on them.
fn background_menu(ui: &mut egui::Ui) -> Option<GitIntent> {
    let response = ui.interact(
        ui.available_rect_before_wrap(),
        egui::Id::new("file_tree_background"),
        egui::Sense::click(),
    );
    egui::Popup::context_menu(&response)
        .style(crate::theme::menu_style)
        .show(|ui| creation_entries(ui, ""))
        .and_then(|menu| menu.inner)
}

fn tint_color(palette: &Palette, tint: Tint) -> egui::Color32 {
    match tint {
        Tint::Added => palette.git_added,
        Tint::Modified => palette.git_modified,
        Tint::Conflicted => palette.git_conflict,
    }
}
