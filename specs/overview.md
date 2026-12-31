# helm — Specification

## 0. Spec index

| Spec | Contents |
|------|---------|
| `overview.md` (this file) | Objective, scope, 3-zone layout, locked decisions, delivery slices |
| [`architecture.md`](architecture.md) | Modules (DDD), threads, data flow, persistence, dependencies |
| [`testing.md`](testing.md) | Feedback loop: 3 test levels (unit, business e2e, UI e2e egui_kittest) |
| [`terminal.md`](terminal.md) | PTY, emulation, splits, focus, scrollback, palette, per-repo tabs |
| [`git.md`](git.md) | Status, hunk/line staging, diff, commit, branch, refresh |
| [`files.md`](files.md) | Files sidebar, per worktree: worktree tree (ignored dimmed, git tint), read-only viewer |
| [`browser.md`](browser.md) | Browser sidebar: per-worktree tabs, native WebKit view, toolbar, favorites, default server URL |
| [`conflicts.md`](conflicts.md) | In-app 3-zone merge/rebase conflict editor: read stages, take checkboxes, resolve + Continue |
| [`worktrees.md`](worktrees.md) | Worktrees grouped in the sidebar: root resolution, discovery/purge, Delete worktree |
| [`agents.md`](agents.md) | AI agent detection in terminals: sidebar activity badge (states, heuristic, limits) |
| [`pull-requests.md`](pull-requests.md) | Workspace PR cockpit: sidebar entry below Agents, GitHub (`gh`) + Bitbucket Cloud sources, list/detail/checkout |
| [`workflows.md`](workflows.md) | Chained Claude Code steps: global definitions edited in Preferences, `Cmd+P` launch + inputs modal, Stop-hook + end-marker completion, workflow strip |
| [`onboarding.md`](onboarding.md) | First setup by an agent (Claude Code, Codex, opencode) — projects found in the agents' histories, read-only analysis, review before Apply |
| [`preferences.md`](preferences.md) | Full-window Preferences page: left nav + settings cards, Appearance/Git sections |
| [`update.md`](update.md) | Distribution (.app bundle, GitHub releases) + built-in update: check, download, replace, relaunch |
| [`cli.md`](cli.md) | `helm <path>` and the `helm://` scheme: opening a project/worktree from a terminal or another app, single instance |
| [`remote.md`](remote.md) | Phone access on the LAN: follow and drive agents from a phone browser (QR pairing, mirror, composer) |
| [`hosts.md`](hosts.md) | Agent sessions run on another machine over SSH, a VPS or a Mac: the menu, what follows a session, checkpoints between two copies of a worktree |
| [`keybindings.md`](keybindings.md) | Complete shortcut reference |
| [`design-system.md`](design-system.md) | Visual tokens (colors / typography / spacing) + components |

## 1. Objective

A native, high-performance development environment, written in Rust, **macOS
only**, bringing together in a single window:

1. A central **terminal**, with keyboard-driven Ghostty-style pane splits.
2. A **left sidebar**: navigation between git repositories (folders).
3. A **right sidebar**: git state of the active repository, in three sections
   (unstaged / staged / message + commit button).

Aesthetic target: get close to the **Codex Desktop** UI (modern, clean
interface, custom-drawn panels). **Light + dark** themes (default Auto, follows
macOS). Tokens and components: [`design-system.md`](design-system.md).

## 2. Scope

- Single window, 3-zone layout (left / center / right).
- Functional terminal (PTY + emulation) with keyboard splits; **per-repo
  tabs**, each tab being a tree of splits (see [`terminal.md`](terminal.md)).
- List of git repositories **manually added** by the user (**Open Folder**),
  with selection of the active repository.
- Git panel: status, stage/unstage **by file, hunk and line**, diff view,
  message + commit, branch indicator (read-only). Detail and limits:
  [`git.md`](git.md).
- **Post-MVP**: **Git graph & commit detail** (read-only) — a
  "Terminal ⇄ Git Graph" switch in the title bar displays the commit
  graph, its detail (metadata + files) and a commit's diff in full screen
  ([`git.md`](git.md) §9).

## 3. Interface layout

The right zone is part of the target layout, but it is **hidden initially**;
it is revealed via the git sidebar action (shortcut in
[`keybindings.md`](keybindings.md)) or its icon in the title bar. The right
sidebars (files, browser, git) are **flush** with the window's edges, under a full-width
title bar holding the project and branch, the view switch and the sidebars' toggles
([`design-system.md`](design-system.md) §4).

```
┌────────────┬───────────────────────────────┬──────────────────────────┐
│  LEFT      │           TERMINAL            │      GIT (3 sections)    │
│  SIDEBAR   │   (center zone, splittable)   │                          │
│            │                               │  ┌────────────────────┐  │
│  Git       │   ┌───────────┬───────────┐   │  │ 1. Unstaged        │  │
│  repos:    │   │  pane A   │  pane B    │   │  │   - file X         │  │
│   • repo-1 │   │           │            │   │  │   - file Y         │  │
│   • repo-2 │   ├───────────┴───────────┤   │  ├────────────────────┤  │
│   • repo-3 │   │        pane C          │   │  │ 2. Staged          │  │
│            │   │                        │   │  │   - file X         │  │
│            │   └────────────────────────┘   │  ├────────────────────┤  │
│            │                               │  │ 3. Commit message  │  │
│            │                               │  │   [____________]   │  │
│            │                               │  │       [ Commit ]   │  │
└────────────┴───────────────────────────────┴──────────────────────────┘
```

The **diff** view (click on a git file) opens as an overlay over the center
zone; its closing and the return to the terminal are defined in
[`keybindings.md`](keybindings.md) (see [`git.md`](git.md) §4).

**No repository**: on first launch (or after removing the last repository), the window
shows its own **floor plan**: each zone where it will stand, named with its current
shortcut — **Projects** in the left sidebar, **Split right**, **Split down**, **Git** and
its three sections, **Run**. The main pane holds the only actions: **Set up with an agent**
in the accent when one is installed ([`onboarding.md`](onboarding.md)), and **Open a
folder**, which takes the accent otherwise; dropping one anywhere in the window does the same. A line that does
not fit its zone is left out; under 600 × 400 of room the main pane takes the whole plan. No
terminal exists until a repository is added; the git toggle, its shortcut and the
workspace launcher (title bar) are off.

### 3.1 Left sidebar — navigation between repositories

- **Adding a repository**: the **Open Folder** action opens a folder (macOS
  dialog, multi-selection possible) and adds it to the list. A **subfolder** of a
  repository opens that repository. **No recursive scan** of a root folder: the user
  adds repositories one by one. The list is **persisted** between sessions
  ([`architecture.md`](architecture.md) §4).
- **Unversioned project**: a folder no repository contains opens as a project with
  its terminals, files, browser and agents, and **no git surface**: no git sidebar
  nor toggle, no Terminal ⇄ Git switch (the header shows the project's name alone),
  no worktree creation, no git command in the palette. The **Run strip** lives in the
  git sidebar, so there is no Run either. `git init` turns it into a regular project,
  a removed `.git` turns it back ([`worktrees.md`](worktrees.md) §4).
- The active repository drives: the `cwd` of new terminal panes **and** the
  content of the right sidebar. Each repository has **its own set of terminal
  tabs** (each tab = a tree of splits), restored when returning to it
  ([`terminal.md`](terminal.md) §1).
- Repository selection via shortcut is defined in
  [`keybindings.md`](keybindings.md); beyond the 9th repository, the user uses
  click/scroll.
- **Removing a repository**: right-click on the row → **Remove from
  sidebar**. The repository
  leaves the persisted list and **all its terminal tabs are closed**
  ([`terminal.md`](terminal.md) §11); the folder on disk is not touched.
- **Worktrees**: an imported folder that is a worktree is resolved to its root
  repository and the sidebar groups the project under a **non-selectable header**
  (the main worktree and linked worktrees as rows below it); see
  [`worktrees.md`](worktrees.md).

### 3.2 Center zone — terminal

Real emulation (PTY + parser), split actions, pane tree, keyboard focus,
closing, resizing, scrollback.
**Tabs**: a **tab bar** sits atop the center zone (above the splits); each
repository has its own set of tabs, the **New Tab** action adds some and the tab
shortcuts are defined in [`keybindings.md`](keybindings.md)
([`terminal.md`](terminal.md) §1, §4). Full spec: [`terminal.md`](terminal.md).

### 3.3 Right sidebar — git (3 sections)

The **branch indicator** (read-only) sits atop the sidebar, above the three
sections ([`git.md`](git.md) §6).

1. **Unstaged**: **Stage** action (by file, by hunk/line via the diff, and
   **Stage All**).
2. **Staged**: **Unstage** action (symmetric) and **Unstage All**.
3. **Commit**: **Summary** / **Description (optional)** fields + **Commit**
   button (disabled if the message is empty or nothing is staged).

A file can appear in **both** sections (partially staged).
The panel reflects the **active repository** and refreshes after an action and
on disk change. State model, diff view, granular staging, branch and edge
cases: [`git.md`](git.md).

## 4. Technical stack — locked decisions

| Domain | Choice | Notes |
|---------|-------|-------|
| **UI** | `egui`, in our own window (`winit`) painted with Metal | 100% Rust, GPU, stable; own renderer to hold as little memory as possible (architecture.md §7). `gpui` (Zed) considered for high fidelity but **dropped from the MVP** (poorly documented/unstable as a dependency). Re-platforming possible later, out of scope. |
| **Terminal — emulation** | `alacritty_terminal` | Grid + VTE parser + scrollback. |
| **Terminal — PTY** | `portable-pty` | PTY + shell opening. |
| **Git** | `git2` (libgit2) | Covers status, index (stage/unstage hunk/line), diff, commit. `gix` dropped (index/commit less ergonomic today). |
| **Git refresh** | git worker | Refresh cadence and rules defined in [`git.md`](git.md) §7. |
| **Persistence** | `serde` + `toml` + `directories` | Preferences (TOML) in Application Support (architecture.md §4). |
| **Concurrency** | `crossbeam-channel` | UI ⇄ worker channels (never block the UI; architecture.md §3). |

Foundation runtime crates: `egui`, `winit`, `git2`, `portable-pty`. Test
tooling (dev-dependencies): `egui_kittest` (headless UI e2e), `tempfile`
(disposable git repos) — see [`testing.md`](testing.md). The other locked crates
are added at their respective milestone.

## 5. Delivery slices

- **Scaffold**: cargo project that builds/runs, specs, README, commands.
- **Window + layout**: 3 empty zones, light/dark themes (design-system),
  dependencies added to `Cargo.toml`.
- **Terminal**: a functional pane (PTY + emulation + rendering).
- **Splits**: pane tree, focus, closing.
- **Left sidebar**: add repository, persisted list, selection by shortcut,
  **terminal space per repository** (restoration on switch).
- **Git (status + commit)**: unstaged/staged sections, stage/unstage by file,
  commit, branch indicator, refresh.
- **Diff & granular staging**: central diff view, stage/unstage by hunk/line
  ([`git.md`](git.md) §4).
- **Polish**: complete shortcuts, Codex visual alignment, empty states,
  **Preferences** window (theme toggle), window/theme persistence.
- **Terminal tabs (MVP core)**: several tabs per repository (each tab = a tree
  of splits), tab bar in the center zone header, creation, selection and closing
  of tabs ([`terminal.md`](terminal.md) §1).
- **Git graph & commit detail**: header switch **Terminal ⇄ Git Graph**;
  **commit graph** (all local refs) in place of the terminal; **commit detail +
  files** in the right sidebar; click on a file ⇒ **full-screen diff**
  (read-only). **Post-MVP** — read-only history ([`git.md`](git.md) §9).
