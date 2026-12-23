# Files — worktree explorer in its own sidebar

Spec for the **files sidebar** (per worktree, like the browser's) and its
read-only file viewer. Backend: `std::fs` + `git2` (ignore rules, status).

## 1. Scope

| In v1 | Out of v1 |
|-------|-----------|
| A **files sidebar** with its own title-bar toggle and `⌘⇧E`, shown per worktree, in Terminal and Graph modes | Tree at a commit in Graph mode |
| Lazy tree of the **active worktree**: every entry but `.git`, gitignored ones dimmed | Filtering the tree itself, content search (grep) |
| **Search field** in the header: fuzzy search of file paths over the whole worktree (§3.2) | Index refreshed while a query stays typed |
| **Hide ignored** toggle next to the field, per worktree (§3.3) | |
| Git status tint on files and their parent folders | Moving an entry to another folder, drag & drop |
| Click a file ⇒ **viewer** in the center zone (overlay, like the diff): click to edit, agent notes (§4.1, §4.2) | Duplicating a folder, undo of a change |
| **Context menu**: new file / folder, rename, duplicate, move to the Trash, path copies, Reveal (§3.4) | Acting on several entries at once |
| Keyboard navigation in the tree, same arming rule as the git file list | Forge (PR) notes in the viewer, insert a path into the terminal |
| Shown, unfolded folders and selection kept **per worktree**, persisted | FS watching (the poll stays the only refresh, [`git.md`](git.md) §7) |

## 2. Sidebar

- A **folder toggle** in the title bar, left of the browser's globe (accent while
  shown), and **Toggle files sidebar** (`⌘⇧E`, [`keybindings.md`](keybindings.md))
  show or hide the files sidebar. It sits between the terminals and the browser
  sidebar ([`browser.md`](browser.md) §3), the git sidebar staying rightmost; any of
  the three can be open with the others.
- Each **worktree has its own toggle**: shown or hidden per worktree, kept across
  launches (§7). Switching worktree shows the other's tree, or none if hidden
  there. Hidden by default.
- Shown in Terminal and **Graph** modes (a file opens in the viewer over the
  graph); hidden, with the git sidebar, in the Agents and PR modes, and while no
  worktree is active.
- Resizable by its left edge, 200 pt at least, the terminals keeping 240 pt; its
  width is kept across launches (280 pt by default).
- **Header**: Folder icon + **Files** title, **Collapse all** icon on the right;
  under them the **search field** (§3.2) and, right of it, the **Hide ignored**
  eye (§3.3). The tree — or the search hits — takes
  the rest of the sidebar's height.
- The git sidebar no longer has tabs: its header is the **Git** title + branch
  chip ([`git.md`](git.md) §3).
- Toggling never closes an open diff or viewer.

## 3. Tree

- **Root**: the active worktree's directory, not shown as a row — its children are
  the first level. A repo/worktree switch shows that worktree's own tree state.
- **Entries**: everything `std::fs::read_dir` returns, dotfiles included, **except
  `.git`** (dir or file). Symlinks listed with a link glyph, **never followed**
  (not expandable, opening one shows its target path). Non-UTF-8 names skipped.
- **Order**: folders first, then files; each group by name, case-insensitive,
  natural order (`file2` before `file10`).
- **Lazy**: a folder is read when first unfolded; at most **2,000** entries per
  folder, then a muted *N more not shown* row.
- **Ignored**: an entry matched by the repo's ignore rules
  (`Repository::is_path_ignored`) renders in `text.muted`; inside an ignored
  folder everything is muted without per-entry checks. An **unversioned** project has
  no ignore rule and no git status: nothing muted, nothing tinted.
- **Git status**: from the status the poll already holds (no extra git call). A
  changed file takes its `git.*` color (modified / added-untracked / conflicted);
  a folder holding any change shows a small dot of the strongest color below it
  (conflict > modified > added). Deleted files are not in the tree.
- **Row**: chevron (folders) · icon · name; indent 12pt per level; hover
  `bg.surface.hover`, selected `accent.subtle`. Long names truncate at the end,
  full relative path in the tooltip.
- **Context menu** (right-click, file or folder): the changes of §3.4, **Copy path**
  (absolute), **Copy relative path**, then **Reveal ›** one row per
  installed app of the workspace launcher, with its icon. Finder selects the
  entry; Cursor/Zed open the worktree with a file as a tab (a folder: the
  worktree only); Terminal/Ghostty start in the entry's folder; GitKraken opens
  the repo.
- **Empty worktree** (only `.git`): *No files*.

### 3.1 File-type icons

- A file's icon is the **Nerd Font** glyph of its type (the embedded JetBrains Mono
  Nerd Font, no extra dependency), painted in that type's **brand color** — the
  nvim-web-devicons table: e.g. Rust orange, TypeScript blue, JSON yellow,
  Markdown, TOML, YAML, Dockerfile, shell, images, lock files…
- Lookup order: **exact name** (`Cargo.toml`, `Cargo.lock`, `Dockerfile`,
  `Makefile`, `.gitignore`, `package.json`, `LICENSE`, `README.md`…), then the
  **extension**, case-insensitive (last one; a few doubles like `.d.ts`); unknown ⇒
  the current plain file icon in `text.secondary`.
- Colors are `file.*` theme tokens, one per brand hue shared by its types, readable on `bg.canvas` in **both** modes
  (a light variant where the brand color is too pale on white).
- Folders keep the Lucide folder icon; symlinks keep the link glyph.
- Shown in the **tree** and in the **header** of the viewer and of the diff view
  (status lists, commit detail and PR files keep their git status icon).

### 3.2 Search

- The header's field (*Search files*, search glyph, clear `X` once it holds text)
  searches **file paths** of the active worktree. A blank query shows the tree; any
  other replaces it with a **flat list of hits**, the tree's fold state untouched.
- **Index**: read when a search starts, on the search's own thread, the walk spread
  over every core — every file but `.git` and the **repositories nested** in the
  worktree (a folder holding a `.git`: another worktree, a submodule), symlinks
  listed never followed, at most **50,000** files (then a muted *Search stopped:
  too many files* row), the files git keeps read first so the cut falls on ignored
  ones. Ignored entries are indexed **muted**, except the
  ignored **build folders**, never read: `node_modules`, `target`, `dist`, `build`,
  `out`, `vendor`, `coverage`, `.next`, `.nuxt`, `.svelte-kit`, `.turbo`,
  `.parcel-cache`, `.cache`, `.gradle`, `.venv`, `venv`, `__pycache__`,
  `.pytest_cache`, `.mypy_cache`, `DerivedData`, `pnpm-store`, `@types` — the same
  name not ignored is read. In an **unversioned** project nothing is ignored: the
  build folders are never read, the repositories nested in it are.
  Clearing the query drops the index; the next search reads it afresh (a file
  created meanwhile shows then).
- **Ranking**: the command palette's fuzzy matcher (case-insensitive subsequence,
  word starts and runs rank up). A match inside the **name** ranks before one only
  on the whole path (a typed `/` meets the path's own); then the score, tracked
  before ignored, the shorter path. **200** hits at most. Ranked off the UI thread,
  scored in parallel; a burst of keystrokes ranks only its last query, the previous
  hits staying on show meanwhile. *Searching…* while the index is read, *No
  matching files* when nothing matches.
- **Hit row**: file-type icon (§3.1) · name · its folder in `text.muted`, smaller;
  matched chars in `accent`; tooltip = relative path; same context menu as the tree.
- **Open**: click or `Enter` ⇒ the viewer opens the file (§4) and the tree reveals
  it (unfolded down to it, selected) for when the query is cleared. The query stays.

### 3.3 Hide ignored

- An **eye** icon button right of the search field (tooltip *Hide ignored files*)
  toggles the worktree's ignored entries out of the tree **and** the search hits.
  Hidden: crossed-out eye in `accent` on `accent.subtle`; shown (default): plain eye
  in `text.muted`.
- Tree: an ignored entry is left out with everything below it; a capped folder's
  *N more not shown* still counts them. Search: ignored files leave the hits, the
  index is not re-read.
- Kept **per worktree** (§7).

### 3.4 Changing entries

Right-click a tree row or a search hit:

- **New file…** / **New folder…**: in the folder clicked, or beside the file clicked.
  Right-click below the rows (or in an empty worktree) offers these two alone, at the
  root.
- **Rename…**: the name is pre-filled, selected up to its extension.
- **Duplicate** (files only, not symlinks): `main copy.rs`, then `main copy 2.rs`.
- **Move to Trash**: file or folder, no confirmation — the macOS Trash gives it back;
  a toast names what went.

**Name modal** (new, rename): one field; `Enter` confirms, `Esc` cancels and leaves
the viewer or diff behind it open. A single name: no `/`, `.`, `..` nor `.git`. A name
already taken is refused as typed; a change only of case is allowed.

- Nothing is ever overwritten, a symlink is changed itself, never its target, and
  nothing happens outside the worktree or in its `.git`.
- **After**: a new file is selected and opens in the viewer; a new folder or a copy is
  selected; a renamed entry keeps its unfolded folders, and the open viewer and its agent
  notes follow it; trashing the file on screen closes the viewer. The tree re-lists at
  once; a search still typed reads the worktree again.
- A buffer open on the entry (§4.1) is written first. The change runs on the git
  worker, refused while another git operation runs; a failure toasts its reason.

## 4. Viewer

- Click a file ⇒ the **viewer** opens as an overlay over the center zone, same
  chrome and dismissal as the diff view ([`git.md`](git.md) §4: `Esc` / close
  button returns to the terminal; a repo switch closes it).
- **Header**: file-type icon (§3.1), relative path (dimmed folder, accented name),
  size, git status chip if changed, the notes recap chip (§4.2); on the right the
  **close icon** (`X`, tooltip *Close (Esc)*) — the same icon closes the diff view.
- **Text**: line numbers + syntax highlighting, same engines and fallback as the
  diff ([`git.md`](git.md) §4): the whole file highlighted on a worker thread, the
  frame that opens it waiting up to 12 ms — a file under ~3 000 lines never shows
  plain. Selectable (drag, double/triple click), `Cmd+C`
  copies.
- **Image** (png, jpg, gif, webp, svg): the zoomable preview of the diff view.
- **Other binary**, non-UTF-8, or over **2 MB / 50,000 lines** ([`git.md`](git.md)
  §8): *Binary file* / *File too large to display* + size, nothing else.
- **Live**: while open, the file is re-read on the poll tick when its mtime or
  size changes; scroll position kept. Deleted meanwhile ⇒ *File no longer exists*.
- **Scroll position** kept per file (as the diff).
- Opening a file that is also in Unstaged/Staged still opens the **viewer**, not
  the diff — the diff stays reachable from the git sidebar.

### 4.1 Editing

Same semantics as the WIP diff's inline editor ([`git.md`](git.md) §4), on the
**whole file** instead of a hunk:

- A **click** (press + release, no drag) in the text opens the editor with the
  caret where clicked. A drag still selects.
- The editor is the diff's inline editor widget (syntax colored, own gutter, own
  undo history) spanning the file; the view keeps its scroll.
- **Leaving writes**: click outside the text or `Cmd+S` writes the buffer if it
  changed, through the diff's write path (byte-exact precondition on the whole
  file; divergence ⇒ the **Reload** / **Overwrite** notice). `Esc` drops the
  buffer, nothing written; a second `Esc` closes the viewer. No idle write.
- Opening another file, a diff, switching repo or sending a review **writes** an
  open buffer first (as the diff does).
- While the editor is open the live re-read (§4) is suspended; it resumes on exit.
- **Not editable** (click does nothing): any placeholder state (binary, too
  large, image, missing, unreadable, symlink), a file the process cannot write, or
  a file above the **editable line cap**: **3,000 lines** (measured: a keystroke
  frame takes ~6 ms there, ~17 ms at the initial 10,000-line target).

### 4.2 Agent notes

Same notes as the WIP diff ([`pull-requests.md`](pull-requests.md) §11, agent pool
only):

- Hovering a line shows the **note** button next to its number; click ⇒ the note
  editor under the line (`Enter` *Save note* queues it, `Cmd+Enter` saves and
  sends the batch, `Shift+Enter` newline, `Esc` cancels). A saved note shows as a
  card under its line; clicking it edits it.
- Anchor: the working-tree line number + its text, as a WIP diff note on an added /
  context line — so viewer and diff notes are **one batch per worktree**: the
  recap chip (viewer and diff headers) lists both, and *Send to {agent}* sends
  them together, then clears the batch.
- Notes are hidden while the editor is open; line numbers are not re-anchored
  after an edit (same limit as the diff).
- `Esc` cascade in the viewer: editor → note editor → close.

### 4.3 Markdown preview

- A markdown file (`.md`, `.markdown`, `.mdx`, whatever icon its name earns) with
  lines shows a **Code | Preview** segmented control in the header, left of the
  notes recap. It opens on **Code**; another file opens on Code again, a live
  re-read of the same file keeps the mode.
- **Preview** renders the file with the PR bodies' markdown renderer
  ([`pull-requests.md`](pull-requests.md) §11): headings, emphasis, lists, quotes,
  GFM tables and task lists, code blocks, images (click ⇒ zoomable viewer, which
  owns `Esc` while up). Vertical scroll of its own; no editor, no notes.
- **Relative targets** resolve from the file's folder, a leading `/` from the
  worktree root; one climbing out of the worktree stays as written.
  - Link into the worktree ⇒ that file opens in the viewer (Code). Bare `#anchor`
    ⇒ nothing. Any other URL ⇒ the browser, as in a PR.
  - Image in the worktree ⇒ read from disk (viewer image cap); remote image ⇒
    fetched **without** forge credentials; SVG unsupported (placeholder).
- Switching to Preview writes an open editor buffer first (§4.1).
- **In the diff view** ([`git.md`](git.md) §4, WIP and commit diffs, not the PR
  bands): the same switch on a markdown file with a new side. Preview renders the
  **whole new side** (`source_lines`), no hunk controls, and marks the margin:
  a `git.modified` bar beside a block with a new line or a removal inside (or a
  rewrite right before it), a `git.added` bar beside a block every line of which
  is new, a `git.deleted` notch on the seam where lines went away between two
  untouched blocks; hovering a mark names it. Blocks are the layout's leaves
  (paragraph, heading, list item, table, code block), so the marks follow git's
  line diff as Code shows it. Another file opens on Code; a reload keeps Preview.
  Images still come from the worktree on disk (a staged or commit side may differ).

## 5. Keyboard

Armed by a click on a tree row, **disarmed** when a terminal regains focus — same
rule as the git file list ([`git.md`](git.md) §3).

| Key | Action |
|-----|--------|
| `↑` / `↓` | Previous / next visible row (no wrap); on a file, opens it in the viewer |
| `→` | Unfold a folder; on an unfolded one, go to its first child |
| `←` | Fold a folder; on a child, go to its parent |
| `Enter` | Toggle a folder / open a file |

While the search field holds focus (§3.2) — `Esc` and the arrows are kept from
egui's focus moves:

| Key | Action |
|-----|--------|
| `↑` / `↓` | Previous / next hit (no wrap); a new query points at the first one |
| `Enter` | Opens the hit pointed at |
| `Esc` | Clears the query; on an empty field, leaves it (the next `Esc` reaches the viewer) |

## 6. Refresh

- No FS watcher. On each status poll tick ([`git.md`](git.md) §7), **only while the
  files sidebar is visible**, the unfolded folders are re-listed in the worker (gated
  like status: a tick is skipped while the previous listing runs). Added/removed
  entries appear without touching fold state or selection.
- A selected entry that disappears moves the selection to its parent.

## 7. Persistence

Per worktree, in `Prefs.files_sidebars` keyed by worktree path (as the `$PORT`
overrides): shown, set of unfolded folders (relative paths), selected path, ignored
entries hidden (§3.3). Missing
paths on reload are dropped silently. Default: hidden, everything folded. The
sidebar width is global (`files_sidebar_width`). The former `tab_states` table is
read back for its folders and selection; its `tab` is dropped, so a worktree that
was on Files starts hidden.

## 8. Architecture

- **Domain** `files` (lib, no egui): `resolve` / `list` currently in
  `remote::files` move here and gain a sort order (newest first for the phone,
  folders-first natural for the tree); ignore check and status-to-tint mapping
  are pure functions over `git2` / the status model. `files::search` indexes
  (parallel walk, `ignore` + one `git2` handle per thread) and ranks (`rayon`) for
  §3.2 over the shared `fuzzy` matcher; `files::search::runner` runs both on the
  search's own thread.
- **UI** `ui::file_tree` (tree rendering + keyboard) and `ui::file_viewer`
  (reuses the diff view's highlighter, image preview and overlay chrome).
- Listing and file reads run on the git worker, the search on its own thread, never
  on the UI thread.

## 9. Tests

| Level | Covers |
|-------|--------|
| Unit | Sort (folders first, natural, case-insensitive); status → folder dot priority; `.git` and non-UTF-8 skipped; 2,000 cap |
| Business e2e | Real repo: ignored entry flagged, untracked/modified tints, symlink not followed, re-list picks up a new file |
| Unit (search) | Name match before path match; a typed `/` across folder and name; tracked before ignored on a tie |
| Business e2e (search) | Real repo: ignored build folder and nested repository skipped, other ignored files indexed muted, symlink not followed |
| Business e2e (changes) | Never overwrites; case-only rename; duplicate numbering; `../` and `.git` refused; names refused in the modal |
| UI e2e (changes) | Menu entries per row kind, root menu below the rows; app: new file opens selected, rename carries viewer + notes, open buffer written before the move, `Esc` keeps the viewer |
| Unit (hide ignored) | Hidden ignored entry takes its subtree out of the rows; ignored files left out of the hits |
| UI e2e (kittest) | The eye hides then shows the ignored entries; query shows hits in place of the tree; `↓` + `Enter` open the hit revealed; `Esc` clears then leaves the field; app: a query indexes on the search thread, a cleared one drops it |
| UI e2e (kittest) | Toggle and `⌘⇧E` show/hide per worktree; Graph mode keeps it, Agents mode hides it; header Collapse all; unfold + click opens viewer with content; `↑/↓/←/→` navigation; binary/too-large placeholders; markdown Code ⇄ Preview, worktree link opens the file |
