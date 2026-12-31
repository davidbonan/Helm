# helm — Design system

Visual reference derived from **Codex Desktop**. This
document fixes the *tokens* (colors, typography, spacing) and the grammar of the
components. It does **not** describe the function of helm (terminal + git,
see [`overview.md`](overview.md)): the Codex screenshot is a chat UI; we reuse
only its **aesthetic**, mapped onto our 3-zone layout (§7).

> **Provenance of the values.** The **light** theme is *pixel-sampled*
> from the Codex Desktop screenshot (3102×2090, retina @2x → 1 logical pt = 2 px) via PIL
> (`Image.quantize` median-cut + patch averages). The **dark** theme is
> **proposed/derived** (the Codex screenshot is light); revised toward
> a **navy** dominant then **re-anchored by PIL sampling of
> the dark mockup** of the git sidebar (`bg.*` / `border.subtle` — the first
> derivation was too dark).
> The metrics are measured by detecting color transitions
> and glyph heights — values in logical points, **approximate**.

## 1. Color tokens

Semantic colors (no hardcoded hex in the code: reference the token).

| Token              | Light (sampled)       | Dark (proposed)      | Usage |
|--------------------|-----------------------|----------------------|-------|
| `accent`           | `#2E68D3`             | `#4F86E8`            | Primary actions, link/active, Commit button |
| `accent.hover`     | `#4579D8`             | `#6E9CEC`            | Accent hover / pressed |
| `accent.subtle`    | `#EAF0FA`             | `#1E2A40`            | Light background behind an active element |
| `accent.ai`        | `#7C5CE0`             | `#9D8AF8`            | AI / agent affordances (Sparkles notes, "Ask {agent}") — kept distinct from `accent` so review comments and agent prompts don't blur |
| `bg.canvas`        | `#FFFFFF`             | `#19222D`            | Central zone + right sidebar |
| `bg.sidebar`       | `#DDDEE1`             | `#10171F`            | Left sidebar |
| `bg.surface`       | `#EFEFF0`             | `#1C2531`            | Pills, input toolbar |
| `bg.surface.hover` | `#F6F6F6`             | `#232D3B`            | Row / surface hover |
| `border.subtle`    | `#D2D4D9`             | `#29323F`            | Pill borders, separators |
| `border.input`     | `#AAB3C5`             | `#3A4252`            | Input card outline (bluish) |
| `text.primary`     | `#1E2030`             | `#ECECEC`            | Title, strong text, icons |
| `text.secondary`   | `#42454A`             | `#B4B5B8`            | Nav items, labels |
| `text.muted`       | `#67696D`             | `#8A8B8F`            | Section headers, shortcuts, placeholder |
| `state.disabled`   | `#919294`             | `#6A6B6E`            | Inactive send/commit button |
| `git.added`        | `#248E4E`             | `#5BB97E`            | Plus icon (added/untracked) |
| `git.modified`     | `#A6710B`             | `#D6A53A`            | Pencil icon (modified) |
| `git.deleted`      | `#C5352E`             | `#E06C66`            | Minus icon (deleted), destructive intent (unstage all, discard) |
| `git.renamed`      | `#26828E`             | `#5BB6C9`            | Arrow icon (renamed) |
| `git.conflict`     | `#CC4C2E`             | `#E8835C`            | Exclamation icon (conflict), out-of-limit subject counter |

The `git.*` colors only tint **the status icon** and the **hover intent**
of a pill: at rest the action pills stay neutral
(no fill, `border.subtle` + `text.secondary`); on hover, background, border and text
take the intent color (added for Stage, deleted for Unstage/Discard).

**File-type icons** ([`files.md`](files.md) §3.1) take one `file.*` brand hue per
type group, per **mode** (shared by every preset of that mode, ≥ 3:1 on each
preset's `bg.canvas`):

| Token         | Light     | Dark      | Types |
|---------------|-----------|-----------|-------|
| `file.red`    | `#C4302B` | `#E8615A` | Java, npm, PDF, Ruby, Scala, YAML |
| `file.tan`    | `#8E5B36` | `#DEA584` | Rust, Cargo, `.d.ts` |
| `file.orange` | `#B8521D` | `#EE8650` | Git, HTML, notebook, Svelte, SVG, Swift, TOML, video, XML, Zig |
| `file.yellow` | `#86720A` | `#D7C64A` | archives, env, JavaScript, JSON, license, Python |
| `file.green`  | `#3D7A22` | `#89D056` | C#, CSV, shell, text, Vue |
| `file.cyan`   | `#0A7F9C` | `#3CC0E0` | audio, Go, JSX |
| `file.blue`   | `#2D68B4` | `#6AA3E8` | C, C++, Dart, Docker, Lua, Nix, TSX, TypeScript |
| `file.purple` | `#7A4CB2` | `#B28BDB` | CSS/Less, Elixir, Haskell, headers, images, Kotlin, PHP, Terraform, Wasm |
| `file.pink`   | `#B5325F` | `#F06C98` | GraphQL, Sass |
| `file.gray`   | `#5D6670` | `#A3ADB8` | config, EditorConfig, fonts, lock, log, Makefile, Markdown, README, SQL |

## 2. Typography

- **UI**: macOS system font — SF Pro (`system-ui` / `-apple-system`), drawn **and spaced**
  at its text optical size (opsz 17); regular 400, medium 590.
- **Mono** (terminal, git branch): SF Mono or JetBrains Mono.

| Role                         | Size (~pt)   | Weight  | Notes |
|------------------------------|--------------|---------|-------|
| Central title                | 24           | 500     | "What should we build?" |
| Nav / chat item              | 13           | 400–500 | `text.secondary` |
| Section header               | 11           | 600     | UPPERCASE, letter-spacing +0.04em, `text.muted` |
| Shortcut badge (`⌘1`)        | 12           | 400     | `text.muted`, tabular figures |
| Input placeholder            | 15           | 400     | `text.muted` |
| Pill label                   | 12–13        | 500     | — |
| Terminal                     | 13           | 400     | mono |

*Sizes anchored on the measurement of the title (~22pt cap-height) and a nav item
(~12.5pt); the others are proportional, to be refined on prototype.*

**Emoji** are drawn in color everywhere (system emoji font — Apple Color Emoji —
through CoreText; egui fonts are monochrome): a square of one em painted over the
glyph egui laid out, which is hidden. `U+FE0F` asks for the emoji of a text-default
character (⚠️), `U+FE0E` for the mono glyph. The terminal grid has its own rule
(terminal.md §4).

## 3. Spacing & metrics (logical pt, approx)

| Element                          | Value |
|----------------------------------|--------|
| Default window size              | 1280 × 800 (min 900 × 600) |
| Left sidebar width               | ~330 (≈21 % window) → **helm default: 240** (min 200), resizable |
| Right sidebar width              | **default 320** (min 260), resizable |
| Title bar                        | **48**, full width; contents centered at 24 |
| Row height (nav/chat)            | ~26–28 |
| Sidebar horizontal padding       | ~12–14 |
| Inter-section spacing            | ~16–20 |
| Input card radius                | ~16–18 |
| Pill / button radius             | ~8 |
| Sidebar row hover                | pill (radius 18, or half the row) |
| Island radius / gap              | 14 / 10 |
| Borders                          | 1 px `border.*` |
| Window frame                     | rounded corners + drop shadow; transparent titlebar, the traffic lights centered on the title bar's line |

## 4. Components

- **Cursor** — any **enabled** clickable element (buttons, tabs, rows,
  chips, menu items…) shows the **pointer** cursor (`PointingHand`) on
  hover; disabled ⇒ default cursor. Exceptions: resize handles
  (cursor ↔/↕), text selection zones (the diff's **content** column — where the
  text cursor also announces inline editing, [`git.md`](git.md) §4 — and the
  terminal), and the **git graph rows** — only their ref **chips** show the
  pointer (a tag, without checkout or menu, keeps the default cursor). Inside the
  diff, the **line-number strip** is the pointer exception: clicking it picks the
  line for staging.
- **Islands** — the window's ground is `bg.sidebar`: title bar and left sidebar are drawn
  straight on it, with no rule. The workspace and each right sidebar are **islands**:
  `bg.canvas` fill, 1px `border.subtle` outline, radius 14, 10pt of ground between two of
  them and to the window's right and bottom edges. The workspace touches the left sidebar
  (10pt from the window when it is hidden). Contents too tall for an island are cut at its edge.
- **Floor plan** (empty workspace, [`overview.md`](overview.md) §3) — islands sharing the
  room 67 / 33 both ways; each named at 22pt medium, its shortcut at the right edge, 17pt
  `text.secondary` on the same baseline, a 14pt line below. The pane that opens a folder is
  filled like a primary button, its title 68pt medium in white, smaller in a narrow pane.
- **Sidebar nav item** (Agents, Pull Requests, Open Folder) — icon (16pt) + label
  `text.secondary`, 34pt. Hover = a pill of the ground nudged 8% toward `text.primary`;
  active = a **tab** of the workspace, like the active worktree's row (below), icon and
  label `text.primary`. **Agents** stands level with the workspace's top: open, their top
  borders are one line.
- **Section header** — uppercase `text.muted`, top margin ~16pt. The left sidebar's
  **Projects** header is sentence case, 12pt medium, and carries a **`+` action** aligned right (`text.muted`) that
  triggers **Open Folder** (same action as the shortcut defined in
  [`keybindings.md`](keybindings.md)), preceded by an **eye action** opening a
  picker (§ Picker, *pick many*) that lists **every** project (hidden ones
  included), an eye per row to **show/hide** it ([`worktrees.md`](worktrees.md) §1).
- **Project header** ([`worktrees.md`](worktrees.md) §1) — **non-selectable** row
  at the top of each project, 36pt: a **monogram** tile (24pt, radius 8, two
  medium letters ~10pt in the project hue on the hue washed 16% over the ground),
  then the **project name** (medium, title ink, elided `…`), and a **right-edge cluster** —
  a **`+`** create-worktree button and the **collapse chevron** (`text.muted` →
  `text.primary` on hover), plus the **aggregate agent dot** (below) when
  collapsed. *Reveal in Finder · Copy path · Hide project · Remove from sidebar*
  live on the header's **right-click** menu. Clicking the header toggles
  collapse; it never takes the active `accent.subtle` selection (it is not
  selectable).
- **Project group** — its header and rows stand on the ground, no card; 16pt between two
  projects. The project **hue** is a lane-palette color hashed from the project name,
  never the palette's red.
- **Repository row** (worktree) — a **folder** icon for the **main** worktree / a
  **worktree** (folder-with-git) icon for a **linked** worktree, 14pt in the **project
  hue**, at the shared sidebar indent, a step in under the monogram. The **main** row is
  **single line** — the **branch** as the label (`text.secondary`, elided `…`), folder
  name on hover. A **linked worktree** row
  is **two lines** — the **folder name** as the title (`text.secondary`), the
  **branch** as a dimmer `text.muted` **monospace** caption beneath. 36pt, 46pt on two
  lines; name 13pt, branch 10.5pt. Hover = the nav item's pill; **active** = a **tab** of
  the workspace: `bg.canvas` fill and `border.subtle` outline, holding its open agent list, rounded on the left
  (radius 18), open on the right, joined to the workspace by two 16pt curves, +
  `text.primary`. **Uncommitted changes**: a fully rounded `+N −M` pill
  (green / red halves) at the right edge, its fill the row's ground tinted by the change —
  `git.added` for additions only, `git.deleted` for deletions only, `text.muted` for
  both; a dirty change with no countable lines shows a `git.modified` dot. The
  **shortcut badge** (`⌘1`–`⌘9`, counting rows only — headers skipped) only
  appears while **holding `Cmd`**, aligned right in `text.muted`, as an overlay
  without pushing the layout (see [`keybindings.md`](keybindings.md) §5).
  `text.muted` icon + explanatory tooltip for a **vanished path**.
- **Agent activity dot** (repository row + project-header aggregate —
  [`agents.md`](agents.md)) — on a repository row, **in place of the icon**; on
  the project header, at the right edge of the cluster: `Working`
  = **accent arc spinner** ~11pt `accent`; `Done` = solid dot r 3.5pt `git.added`
  (green, existing token) wrapped in a **fading pulse halo**; `Waiting` = the same dot in
  `git.modified`; `Idle` = **hollow
  ring** r 3.5pt `text.muted`; `None` = nothing. The project **header** carries
  the same dot as an **aggregate** (max over its worktrees), visible when the
  group is collapsed. No dot on a `deleting` row (the deletion spinner takes
  precedence). A11y: suffix in the row label ("· agent working / needs you / done / idle");
  tooltip for all but Idle.
- **Server badge** (repository row + project header — [`git.md`](git.md) §3) — on the
  bottom-right corner of the row's icon or agent dot, cut out of the row's ground
  (r 6.5pt): running = a dot between two waves, `git.added`; failed = an 11pt alert
  triangle, `git.deleted`; otherwise nothing. A folded project wears the max over its
  worktrees (failed first) on its monogram. No badge on a `deleting` row. A11y: suffix in
  the label ("· server running / failed"); a line in the row's tooltip.
- **Input card** — `bg.canvas` background, 1px `border.input` border, radius ~16pt,
  padding ~16pt; **integrated bottom toolbar** (same corners) in `bg.surface`
  containing the pills + mic + send button.
- **Chat** ([`conversation.md`](conversation.md) §14, `ui::chat_view::tones`) —
  hierarchy by type, space and tone; color only informs: accent for links, selection,
  a subagent's activity dot and Send; green / red for line counts and failures; amber for the
  shell and a nearly full context; `git.conflict` for the account. Tones are steps of
  the preset's own `bg.canvas` and `text.primary`: **lift** (the raised surface),
  **bubble**, **sunk** (code), a hairline, **body** and **muted** inks.
  - *Surface* — one: composer, question, permission or plan. 900pt column, lift,
    hairline, no shadow (menus too), radius 22; its text 17pt in, lined up with the feed's.
  - *Sheet* — one, tucked under the surface: 16pt in from its sides, halfway between
    canvas and lift, hairline, top corners 16; 32pt rows, icon then text.
  - *Buttons* — round 30pt on the composer; 32pt pills on a wait: primary fill,
    neutral tint, or text alone.
  - *Menus and lists* — lift, hairline, radius 13; 32pt rows, name then muted detail.
  - *Usage* — the context as a 15.5pt ring and its share; its details 268pt wide, a 4pt
    meter per gauge, amber from 80 %.
  - *Agent logos* (`ui::agent_mark`, `assets/agents/`) — Claude's in its clay
    (`theme::CLAUDE_CLAY`), Codex's and opencode's in `text.primary`: 14pt before the
    model, 15pt pulsing while the agent works, 30pt over a chat's first message, 52pt in an
    empty chat (64 on the phone).
  - *Code block* — sunk, radius 12, its fence's info muted over it. *Inline code* —
    7% text tint, radius 5. *Table* — hairline rows, no frame.
  - *Images* (`ui::gallery`) — hairline, radius 14 (18% of a small one's side): alone
    340×220 at most, several 260×150 each in rows that wrap; the user's against the
    right edge. One that cannot show: a 34pt tile, icon, name and why.
- **Pill / dropdown** — `bg.surface` background, `border.subtle` border, radius ~8pt,
  `text.secondary` label + `text.muted` chevron. Bare **tag** variant (PR labels,
  conversation **Author/Reviewer** role tags) drops the chevron — stays monochrome so
  the `accent.ai` hue is reserved for AI/agent surfaces.
- **Picker** (`ui::picker`) — the one selector of the app. **Trigger**: field
  background, `border.subtle` (hover `border.input`), optional leading icon of the
  current value, label, up-down chevron; open ⇒ `accent.subtle` + `accent` border.
  Regular 36pt (setting rows) or compact 28pt (inline forms, modals). **Pick one**:
  menu rows with optional icon; the current row `accent.subtle` + `accent` medium
  label; opens focused on it, `↑`/`↓` + `Enter` pick; 8+ choices grow
  a **filter** field (`Enter` takes the first match). **Pick many**: eye /
  eye-off per row, off rows `text.muted`, stays open while rows flip.
  **Segments**: bordered group, the chosen segment detached in `accent`; *quiet*
  among status pills (chat's Chat | Terminal): their `border.subtle` outline and
  12pt type, the chosen segment `bg.surface.hover`, no accent; *icons only*: the
  label becomes the tooltip. Right-click
  context menus and popovers stay outside it.
- **Detail card** (PR threads, composer, *Your review* — pull-requests.md §11) —
  `bg.surface` fill + `border.subtle` 1px + radius ~10pt, raised over the `bg.canvas`
  detail, never nested (distinct from the `bg.canvas` Settings card, which sits on a
  `bg.surface` page). The PR's description is prose on the canvas, without a card.
- **Primary button** (Commit / Open Folder…) — `accent` background **darkened**
  (×0.85 in light, ×0.70 in dark — derived `Palette::primary_button_fill`,
  same on hover over `accent.hover`; the shared token stays full color
  elsewhere), white text, radius ~8pt; disabled = `state.disabled`.
- **Destructive button** (confirmation modals — Discard / Delete) — white
  label on `git.deleted` background, on the right of the button row; neutral Cancel
  on the left.
- **Modal** (confirmations, create worktree) — popup colors with **~16pt
  padding** between the border and the content; controls inside (buttons,
  inputs, rows) use a **discreet ~6pt radius** instead of the pill default;
  primary/destructive action on the right, neutral Cancel on the left.
- **Tab bar** (terminal zone) — 41pt, over the central zone's width only, 1px
  `border.subtle` below. One **chip** per tab: 28pt, radius 7, 3pt apart, no divider and
  no accent (the accent marks the focused pane, below). Left to right: **agent dot**
  (most urgent of its panes), 13pt title, **pane count** past one (columns icon + number,
  `text.muted`), close cross. **Active**: `bg.surface.hover` fill (light: the framed
  input's), 1px `border.input`, medium `text.primary`, cross always shown; inactive:
  `text.secondary` without fill, hover `bg.surface` + cross. Being renamed: 1px `accent`.
  Holding Cmd shows `⌘N` in place of the cross, without shifting anything. **+** follows
  the last tab (`text.muted` → `text.primary` on hover). Short of room, inactive tabs
  shrink down to 120pt, then the last ones move to a **menu** (their number + their most
  urgent agent dot) before the **+**; the active tab always stays in the bar.
- **Title bar** — 48pt across the whole window, on the ground, no rule below; shared by
  every view. Every button is a 32pt pill, 13pt text, 15–18pt icons. Left to right:
  traffic lights, workspace toggle, the **context** (project name in medium
  `text.primary`, then worktree or branch in `text.muted`, no icon; the project eliding
  first), the view switch **centered on the window**, the title-bar actions at the right
  edge. Agents shows the wall's pager in the switch's place, Pull Requests nothing; a
  diff, a file or the conflict editor keeps the context alone.
- **Switch Terminal ⇄ Git Graph** (title bar) — segmented control in a frame, 34pt,
  radius 9. **Active** segment: the active tab chip's neutral fill inset 3pt, icon and
  label `text.primary`, never the accent (it shows a view, it is not an action);
  inactive: `text.secondary`, hover `text.primary`. Holding Cmd shows the `⇧⌘G` badge **in place
  of** the target segment's icon and label, without shifting anything
  ([`keybindings.md`](keybindings.md) §5). Toggles the central display
  terminal ⇄ graph ([`git.md`](git.md) §9).
- **Pane title line** (split tab, [`terminal.md`](terminal.md) §5) — 36pt: agent state
  dot, 12.5pt medium title, 1px `border.subtle` rule below. Focused: `accent.subtle`
  fill, 2pt `accent` bar on the left, `text.primary`; others `text.secondary`, no fill.
- **Commit row (graph)** (post-MVP) — lane node (`accent` / `text.secondary` circle)
  + 1px `border.subtle` edges; short hash (mono §2, `text.muted`), summary
  (`text.primary`, elided `…`) — **no author/date column** (author's
  initials in the node, the detail lives in the right sidebar). Branch/tag
  decorations = pills (§ pill above). Selected row: `accent.subtle` background.
  Graph column **bounded** by default (~6 lanes, excess lanes clipped);
  graph ⇄ message boundary **resizable** on drag (cursor ↔, `border.subtle`
  line on hover — [`git.md`](git.md) §9).
- **Graph actions toolbar** (post-MVP) — row of buttons at the top of
  the graph view (above the column headers), aligned left, separated
  from the graph by 1px `border.subtle`: Lucide icon + `text.secondary` label,
  hover `bg.surface.hover`, radius ~8pt. **Pull** = **split-button**: main
  zone (default action) + chevron separated by an internal 1px opening the
  radio menu of the default (§ pill/dropdown). Disabled action = `state.disabled`
  + tooltip; operation in progress = spinner in place of the icon. **Dismissible**
  error banner below the toolbar (`text.primary` on `bg.surface`,
  `border.subtle` border, close cross). ([`git.md`](git.md) §10.)
  *Proposed, to be validated on prototype.*
- **Right sidebars** (files, browser, git) — one **island** each (§ Islands; the browser's
  filled with its worktree's hue), contents inset 12pt, rules edge to edge. Git and Run are two islands of one
  column, sharing one toggle. The ground beside an island is its resize handle. Their
  header band is 40pt: its rule lines up with the tab bar's. Terminals keep ≥ 280pt beside
  them (each sidebar's max width leaves the others' minimum).
- **Title-bar actions** — workspace launcher + Files / Browser / Git toggles (Folder /
  Globe / GitBranch icons, an `accent.subtle` pill while open), at the window's right edge; opening a
  sidebar moves none of them.
- **Workspace sidebar footer** — bottom row of the left sidebar (~44pt), no rule: **Phone** entry on
  the left (only while phone access is on — Smartphone icon + status dot + label,
  [`remote.md`](remote.md)), **Send feedback** (Bug) and **Preferences** (gear, `,`
  badge under it while Cmd is held) icon buttons on the right. Hidden with the sidebar.
- **Git sidebar** — status mode stacks header (branch icon +
  name 13pt, icons), summary (12pt, mono 11pt totals, ratio bar), Unstaged/Staged sized by
  their files (36pt headers, 12pt medium), then the **commit block** pinned at the
  bottom. 1px rules between them and between the two sections; nothing between rows
  ([`git.md`](git.md) §3).
- **Diff ratio bar** — 40×5pt track on the right of the summary: two **touching**
  segments `git.added` / `git.deleted` proportional to the totals **+A** / **−D**
  (minimum readable width for a non-zero side; no change ⇒ empty
  track).
- **File list** (Unstaged/Staged sections of the git sidebar **and**
  commit detail) — **common** style (`ui::file_list`): full-width rows
  ~34pt (**30pt** in the git sidebar) with square corners **touching** (the breathing room lives in the row height — the
  hover highlight fills the whole line), **internal margin ~10pt** (same
  inset as the summary bars — the icon falls at the same x in all lists),
  dimmed 1px separators; colored status icon (~15pt), elided path `…` (folder
  `text.muted`, file `text.primary`),
  stats `+N`/`−N` in fixed columns aligned right (`git.added` /
  `git.deleted`; binary ⇒ no stat — the sidebar hides them on hover in
  favor of the action pills). Hover = `bg.surface.hover`; selection =
  `accent.subtle` (dark) / `bg.surface` (light) + 3pt accent bar on the
  left. **No scrolling on click** (a clicked row is already visible);
  only keyboard navigation ↑/↓ brings the row into the viewport by the shortest
  path, without centering. The git sidebar draws it **compact**: no separators, icon and
  stats flush with the contents (the highlight runs to the sidebar's edges), 12pt path in
  one ink (`text.secondary`), 10pt mono stats without their zeros, deleted files struck
  through.
- **Inline code editor** (diff view, [`git.md`](git.md) §4) — **no frame, no
  toolbar, no button**: the hunk's rows become an editable buffer at **identical**
  metrics (mono 12pt, 17pt line height, same content x offset, same syntax
  colors), so entering it only adds a **caret**. The hunk carries a 3pt `accent`
  bar on the left (same language as a selected file row) and its `+`/`−` sign
  column **dims** on the edited lines; the number gutter is renumbered from the
  laid-out galley. One `text.muted` hint closes the block. The rare
  disk-divergence notice is a single `text.muted` line with two inline links
  (**Reload** / **Overwrite**) — the only controls this editor ever shows.
- **Commit message** (commit block) — one frame raised from the sidebar's ground, 1px
  `border.subtle`, radius 8, text 13pt, hint naming the field, no label above. First
  line 40pt: the **subject**, wrapping up to three lines (it scrolls past them), then
  two 26pt actions on the right, **Generate** (Sparkles, `text.muted`) and **Commit**
  (commit icon, white on the primary button fill, § above, radius 6; **disabled**: the
  same button faded into its ground). The label *Commit N files* and the shortcut show on
  Commit's hover. The **description** opens in the same frame, 100pt under a 1px rule.
  Below the frame, `+ Description` while it is folded and, at the right, *length /
  limit* in `git.conflict`, only past an indicative limit.
- **Run strip** — 40pt header: status dot, **Run** 12pt medium, chevron, command and
  controls on the right; the log sits in an inset well (`bg.canvas`, radius 7, 10pt
  padding).
- **Preferences page** (post-MVP) — **full-window** page in two
  zones ([`preferences.md`](preferences.md)): fixed **left nav** ~240 on
  `bg.sidebar` — **← Back to app** row at the top (arrow icon + `text.secondary`
  label, hover `bg.surface.hover`), then section items
  ("sidebar nav item" grammar above, Lucide icon + label, active =
  `accent.subtle` + `accent` text); **content** on `bg.canvas`, scrollable —
  section title (~24pt, 500, `text.primary`) + stacked settings cards
  (max width ~640pt, gap ~16). *Proposed, to be validated on prototype.*
- **Settings card** (Preferences page) — `bg.canvas` background container, 1px
  `border.subtle` border, radius ~12, internal padding ~16; groups setting
  rows separated by full-width 1px `border.subtle` rules.
- **Setting row** (Preferences page) — min height ~56pt: on the left,
  **label** 13pt weight 500 `text.primary` + optional **description** 12pt
  `text.muted` below; on the right (vertically centered), the **control** —
  segmented (§6), pill/dropdown, toggle, field… depending on the setting.
- **Account badge** (Codex, top-right) — **not reused** in helm
  (transparent macOS titlebar, §3).

## 5. Iconography

Thin linear icons (stroke ~1.5pt), monochrome, aligned on `text.muted`
at rest and `text.primary`/`accent` in the active state. SF Symbols style.

## 6. Theme: mode + presets

- Three modes: **Auto** (default, follows macOS `NSApp.effectiveAppearance`),
  **Light**, **Dark**.
- Persisted preference; all components read the §1 tokens, so the toggle
  only changes a *palette*, not the layout.
- **Theme presets**: the §1 tokens are the **Helm** family
  (default). The `theme::PRESETS` registry embeds other families as light/dark
  pairs — **GitHub**, **Catppuccin** (Latte/Mocha), **One**, **Tokyo
  Night**, **Graphite** (neutral greys, sampled from a T3 Code screenshot; its light
  variant is derived) — each carrying its chrome tokens, its **terminal palette**
  ([`terminal.md`](terminal.md) §9) and its **syntect** theme for syntax
  highlighting (`Palette.syntax`, two-face set — tree-sitter captures read it
  through TextMate scopes): a single choice recolors
  the whole interface consistently. The chrome tokens of the non-Helm families
  are **derived from the official palettes** of each theme (Primer, Catppuccin,
  One Half, folke/tokyonight), mapped onto the §1 grammar.
- **Contrast floors** (WCAG, on `bg.canvas`, `bg.sidebar` and `bg.surface`), tested
  on every preset: `text.primary` 5.5, `text.secondary` 5, `text.muted` 4,
  `state.disabled` 2.25, `accent*` and `git.*` 3; terminal greys and whites (ANSI 7,
  8, 15) 3. An official tint under its floor is shifted in lightness, hue kept. Syntax
  tokens under 3.6 on their theme's background are pulled toward its text color.
- The user chooses **one family per mode** (`light_theme` / `dark_theme`,
  persisted); the resolved appearance (mode + system) selects the variant.
  Unknown id ⇒ **Helm** fallback without rewriting the prefs.
- **Location**: **Preferences** page, Appearance section — mode segmented control
  + Light/Dark theme cards ([`preferences.md`](preferences.md) §4,
  [`keybindings.md`](keybindings.md) §1).

## 7. Mapping to the helm layout

The Codex screenshot shows neither terminal nor git panel; here is how to lay
the aesthetic onto the 3 zones of [`overview.md`](overview.md) §3:

> **Label language**: the entire UI is in **English** — the labels cited
> below are the strings actually rendered.

- **Left sidebar (git repositories)**: Codex sidebar style 1:1 — `bg.sidebar`,
  **Projects** section header, then per project a **non-selectable header** + its
  **worktree rows** ([`worktrees.md`](worktrees.md) §1), active row a tab of the
  workspace (§4), `⌘1..9` badges aligned right **only while holding `Cmd`**.
- **Center (terminal)**: chrome in `bg.canvas`, **tab bar** in the header
  (§4), split separators in 1px `border.subtle`. The **terminal rendering** keeps
  its own palette (background/ANSI), independent of the chrome's light/dark toggle;
  palette defined in [`terminal.md`](terminal.md) §9.
- **Right sidebar (git, two cards)**: inside its block (§4), two cards
  **without border** (§4). **Main card**: header = git-branch icon +
  "Git" + branch chip (mono, §2) + **Discard all** / **Refresh** icons;
  summary bar = "N files changed" + totals **+A** / **−D** (`git.added` /
  `git.deleted`) + ratio bar (§4); **Unstaged (N) / Staged (N)** sections
  collapsible into **two fixed-height blocks** (same height at 0 entries, internal
  scroll; a folded one keeps only its header, the other takes the room; both
  open ⇒ hover separator above Staged, 2px `accent`, drags the split) — **colored** status icon (`git.*`) per file, stats `+N` / `−N`
  aligned right at rest, replaced on hover by the
  **Stage / Unstage / Discard** pills (neutral at rest, tinted to the intent on
  hover); global actions **Stage All / Unstage All** in the section header,
  **Discard all** in the header (all destructive actions — discard
  file/all — go through a **confirmation modal**, git.md §3). **Commit
  message** (§4): Generate and Commit inside its frame. No Commit & Push (git.md §3).
