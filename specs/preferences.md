# helm — Preferences Page

Spec for the full-window **Preferences** page, in the style of **Codex Settings**
(visual reference provided: left nav + card-based content). Replaces the minimal
floating preferences window. Tokens and components: [`design-system.md`](design-system.md)
§4 ; shortcuts: [`keybindings.md`](keybindings.md) §1/§4.

## 1. Intent

- Preferences will host a **growing number of settings**: the surface moves
  from a small floating window to a structured **full-window page** (left nav
  + card-based content), extensible section by section.
- **v1**: the **shell** (page, nav, cards, setting-row grammar) and the
  **migration of the two existing settings** — the theme (design-system §6) and
  the Pull default ([`git.md`](git.md) §10). **No new settings** in v1.
- **Immediate application**: any change takes effect at once and is persisted to
  `prefs.toml` on change — no Save / Cancel button.

## 2. Opening / closing

- `Cmd+,` **toggles** the page: open ⇒ close, closed ⇒ open
  ([`keybindings.md`](keybindings.md) §1).
- The **gear icon** (workspace sidebar footer, design-system §4) opens the page (the `,` badge while holding
  `Cmd` is unchanged, keybindings §5).
- Exit: **← Back to app** row (nav header), `Esc`, or `Cmd+,`.
- The page **covers the whole window** (the 3 zones are no longer rendered)
  but **destroys nothing**: live PTYs, active git workers, central state
  (Terminal/Graph mode, open diff, selections, tabs) **intact** on return.
- Open page = **exclusive active zone** (keybindings §4): the global app
  shortcuts (`Cmd+O`, `Cmd+1..9`, `Cmd+T`, `Cmd+B`, `Cmd+G`,
  `Cmd+Shift+G`…) are **inactive**; only the preferences toggle (`Cmd+,` by
  default) and `Esc` act — except while **recording** a shortcut (§4 Keyboard),
  where both are captured instead.
- `show_preferences` is **not persisted**: the app always reopens on the app.

## 3. Layout

```
┌──────────────┬──────────────────────────────────────────┐
│ ← Back to app│   Appearance                             │
│              │   ┌────────────────────────────────────┐ │
│  ◐ Appearance│   │ Theme                 [Auto|Lt|Dk] │ │
│  ⎇ Git       │   │ Use light, dark, or match…         │ │
│              │   └────────────────────────────────────┘ │
│              │                                          │
│  (fixed nav, │   (scrollable content, stacked cards,    │
│  bg.sidebar) │   bounded width, bg.canvas)              │
└──────────────┴──────────────────────────────────────────┘
```

- **Left nav**: **fixed** width ~240 (non-resizable, no
  persistence), `bg.sidebar`. At the top: the **← Back to app** row. Below: the
  **section items** (Lucide icon + label, "sidebar nav item"
  grammar from design-system §4); active item = `accent.subtle` + `accent`
  text. No category headers as long as the number of sections does not warrant
  them (they will reuse the section-header style from design-system §2); no
  search field in v1 (deferred, §6 — the natural slot is reserved below Back).
- **Content**: `bg.canvas`, vertically scrollable. Section title
  (~24pt, weight 500, `text.primary`), then stacked **setting cards**,
  with **bounded** width (~640pt max) to stay readable full-screen.
- **Setting card** and **setting row**: design-system §4 components —
  a rounded bordered card grouping rows separated by 1px dividers;
  each row = label (`text.primary`) + optional description
  (`text.muted`) on the left, **control** aligned right (segmented, dropdown,
  toggle, field… depending on the setting).

## 4. Sections & settings (v1)

### Appearance

| Setting | Description (UI) | Control | Behavior |
|---------|------------------|----------|--------------|
| **Theme** | Use light, dark, or match your system | Segmented **Auto / Light / Dark** | Immediate application (components re-read tokens, no relayout — design-system §6); persisted (`theme`). |
| **Light theme** | Colors used when the appearance is light | Cards, 3 per row, one per light preset (`theme::PRESETS`, design-system §6): Helm / GitHub Light / Catppuccin Latte / One Light / Tokyo Night Day / Graphite Light. Each shows a miniature of helm in the preset's own colors above its name; the current one has an `accent` border and a check | Choice of the **family** applied when the resolved appearance is light — chrome + terminal + diff syntax together. Immediate application; persisted (`light_theme`). |
| **Dark theme** | Colors used when the appearance is dark | Same cards for the dark presets: Helm / GitHub Dark / Catppuccin Mocha / One Dark / Tokyo Night / Graphite | Same for dark appearance; persisted (`dark_theme`). |

### Git

| Setting | Description (UI) | Control | Behavior |
|---------|------------------|----------|--------------|
| **Default pull behavior** | Operation run by the Pull button in the graph toolbar | Dropdown, 4 options: **Fetch All** / **Pull (fast-forward if possible)** / **Pull (fast-forward only)** / **Pull (rebase)** (labels from the `git::sync::PullDefault` domain) | **Same setting** as the radio menu of the Pull split-button ([`git.md`](git.md) §10): both surfaces read/write `pull_default` — a change on one side is reflected on the other; persisted; **never triggers** an operation. |

### Keyboard

Customization of the curated rebindable actions
([`keybindings.md`](keybindings.md) §6). **Restore defaults** action at the top
of the section (resets every binding, inert when nothing deviates), then
**three cards** — Global, Terminal, Git — one **row per action**: label
(`text.primary`) + short description (`text.muted`) on the left, the current
shortcut as a **keycap badge** (e.g. `⇧⌘D`) in the control slot; an unbound
action shows a muted `unbound` placeholder.

- **Recording**: clicking the badge arms the row — the badge turns into
  "Press shortcut…". The next non-modifier keydown is captured with its
  modifiers. While recording: `Esc` **cancels the recording** (does not close
  the page), `Backspace`/`Delete` **unbinds** the action, the preferences
  toggle is captured like any combo (not acted on). Clicking elsewhere cancels.
- **Validation** (keybindings.md §6): a combo without `Cmd`/`Ctrl`/`Alt`, a
  reserved combo (`Cmd+1..9`, `Cmd+Ctrl+1..9`, `Esc`) or a combo already bound
  to another rebindable action is **refused** — the row stays armed and shows
  an inline error (`status.error`) naming the holder ("Already used by
  *Split right*"); a valid capture closes the recording and applies.
- **Row affordances**, visible only when the row deviates from its default:
  **reset** (back to default) and **✕ unbind**. Hover-revealed, like the other
  per-row secondary controls.
- **Immediate application**: the app rebuilds the keymap (routing and `Cmd`
  badges read it at once) and persists on change (`keybindings`, §5) — intents
  pattern, the page never writes prefs itself.

### Terminal

| Setting | Description (UI) | Control | Behavior |
|---------|------------------|----------|--------------|
| **Editor** | IDE opened by a Cmd+click on a file or folder link in the terminal ([`terminal.md`](terminal.md) §12) | Dropdown, 3 options: **VS Code** / **Cursor** / **Zed** (`links::Editor` domain, product names from `label`, default VS Code) | Opens the file (with its line) in the chosen IDE's CLI — `code`/`cursor -g {file}:{line}`, `zed {file}:{line}` — or a folder with the CLI alone (`code {folder}`), spawned detached; a CLI that fails surfaces an error toast naming it (no silent fallback). Persisted on change (`editor`); **never opens** anything by itself. |
| **Shell command** | Run `helm <path>` in a terminal to open a repository or worktree ([`cli.md`](cli.md) §7) | **Install** button when absent, **Replace** when a foreign `helm` holds the path, the install directory as a read-only status when it is ours; outside a bundle, the dev-mode note | Symlinks `/usr/local/bin/helm` to the binary **inside** the bundle, so an in-place update ([`update.md`](update.md) §5) keeps it working. Intent pattern — the page writes no file; the app links and toasts the outcome. A non-writable directory returns the exact `sudo ln -sf …` to run; a real file at that path is never replaced. Nothing persisted (the link on disk is the state). |

### Agents

The **agents table** is the single source of every command helm runs for an AI
action; the actions only **choose an agent** and own their prompt. Every command
and prompt is **free text**, pre-filled so a fresh install works untouched:
nothing is imposed, an alias or a wrapper is as valid as a known CLI. The known
CLIs (**Claude Code**, **Codex**, **opencode** — `agents::Preset`) are only
presets that fill an agent's fields. Top to bottom: the **agents** card, **Set up with an agent** ([`onboarding.md`](onboarding.md)
§3, when one is installed), the
group **Tasks** (cards **Commit message**, **Review** and **Minor changes**), the group
**Notifications** (*Agent notifications*), the group **Chat** (*Open Claude
in Chat* — [`conversation.md`](conversation.md) §14). The page opens folded — one row
per agent, one row per prompt — and details open on a click.

Every command is a shell line; the ones that take a prompt read it from
`$HELM_PROMPT` (never escaped nor echoed). Prompts are templates: `{key}` is
replaced by its value, an unknown key stays as typed.

**Agents** — one folded row per agent (chevron, name, its **Start** command in
muted monospace; a warning icon when undetected), in the order the phone shows
them ([`remote.md`](remote.md) §7.2). A click opens its fields, **one agent at a
time**; each command field says under its label what helm uses it for (*From the
phone*, *Review*, *Commit message*, *Minor changes*), and a muted line recalls the rules. A blank
command turns that use off for the agent.

| Setting | Description (UI) | Control | Behavior |
|---------|------------------|----------|--------------|
| **Name** | — | Single-line field; trash icon on the open row | Names the agent on the phone, in the dropdowns below, on *Send to* / *Ask* and on its tab. Renaming an agent keeps the actions that chose it. |
| **Start** | — | Monospace field, e.g. `claude` | Typed into a login shell in the chosen project: the phone's **+**. Blank, or a blank name ⇒ not offered on the phone. Its program is the first word after any leading `NAME=value` assignments, an alias of the user's shell resolved to its expansion (`cc` → `claude`). When its program is not on the watchlist ([`agents.md`](agents.md) §2), the open agent shows *helm won't detect `<program>` as an agent — the phone won't list it* (`text.muted`, warning icon). |
| **With a prompt** | — | Monospace field, e.g. `claude "$HELM_PROMPT"` | Opens a session on the prompt, typed into a login shell in the worktree (exiting the agent leaves the shell): the review. Blank ⇒ not a choice of **Review**. |
| **Headless** | — | Monospace field, e.g. `claude --model haiku -p "$HELM_PROMPT"` | Non-interactive and meant to be fast: answers the prompt once on stdout and exits, run by the user's shell, login + interactive (PATH and aliases apply); its stdout is the commit message. Blank ⇒ not a choice of **Commit message**. |
| **Judge** | — | Monospace field, e.g. `claude --model sonnet --tools "" -p "$HELM_PROMPT"` | Run like **Headless**, on a model whose judgment holds: a small one puts permissions and calculations away. Its stdout names the minor changes. Blank ⇒ not a choice of **Minor changes**. An agent saved before this command existed takes its preset's when its **Headless** is still the preset's, else its **Headless**. |
| **Add agent** | — | Dropdown closing the card: the presets, then *Empty agent* | Appends the preset, its commands filled, or an empty agent — opened, focused on its name. |

Persisted on change (`agents`). Defaults — the three presets:

| Agent | Start | With a prompt | Headless | Judge |
|-------|-------|---------------|-----------|-------|
| **Claude Code** | `claude` | `claude "$HELM_PROMPT"` | `claude --model haiku -p "$HELM_PROMPT"` | `claude --model sonnet --tools "" -p "$HELM_PROMPT"` |
| **Codex** | `codex` | `codex "$HELM_PROMPT"` | `codex exec "$HELM_PROMPT"` | same as Headless |
| **opencode** | `opencode` | `opencode --prompt "$HELM_PROMPT"` | `opencode run "$HELM_PROMPT"` | same as Headless |

No agent offered hides the phone's **+**.

**Commit message** — the commit card's *Generate commit message*
([`git.md`](git.md) §5).

| Setting | Description (UI) | Control | Behavior |
|---------|------------------|----------|--------------|
| **Commit message** | Written by the agent's Headless command | Dropdown of the agents that have a **Headless** command (default **Claude Code**) | Persisted by name (`commit_message.agent`). A choice that left the table, or lost its command, shows *Choose an agent* and generation refuses with a toast. |
| **Commit message prompt** | {changes} is the staged files and diff; helm appends the reply format | Folded row tagged *Default* / *Edited*; open: multiline field + **Restore default** once it deviates | `{changes}` ⇒ staged file list + index diff. The reply format (raw message, subject line, optional body) is appended by helm and is **not** editable — the reply is split into subject + description. |

**Review** — the agent the diff's review notes and the PR review surface hand
work to ([`pull-requests.md`](pull-requests.md) §11).

| Setting | Description (UI) | Control | Behavior |
|---------|------------------|----------|--------------|
| **Review** | Opens the agent on your review comments or a pull request | Dropdown of the agents that have a **With a prompt** command (default **Claude Code**) | Persisted by name (`review.agent`); the name labels *Send to {agent}*, *Ask {agent}* and the agent's tab. A choice that left the table, or lost its command, shows *Choose an agent* and the action refuses with a toast. |
| **Review comments prompt** | Send to, Ask on a thread, Address comments: {comments} is the comments, grouped by file | Folded row, as above | Prompt of *Send to {agent}* (your line notes: line, code, note), of a thread's *Ask {agent}* (the posted thread: line, author, comment) and of *Address comments* (every unresolved thread, [`pull-requests.md`](pull-requests.md) §12) — all rendered as one section per file. |
| **Pull request prompt** | Review, Ask on a pull request: {source} {dest} {title} {number} | Folded row, as above | Prompt of *Review* (a list row, *Your review* — [`pull-requests.md`](pull-requests.md) §12) and of the whole-PR *Ask {agent}*; pending agent notes follow it, through the comments prompt. |

**Minor changes** — the PR review's *Hide minor changes*
([`pull-requests.md`](pull-requests.md) §11).

| Setting | Description (UI) | Control | Behavior |
|---------|------------------|----------|--------------|
| **Minor changes** | Found by the agent's Judge command, for Hide minor changes on a pull request | Dropdown of the agents that have a **Judge** command (default **Claude Code**, or the **Commit message** agent when prefs older than the setting have no such agent) | Persisted by name (`minor_changes.agent`). A choice that left the table, or lost its command, shows *Choose an agent* and the filter refuses with a toast. |
| **Minor changes prompt** | {changes} is the changed files and their diff; helm appends the reply format | Folded row, as above | Says what counts as minor. `{changes}` ⇒ one `File: <path>` section per changed file of the part being read, each of its hunks under a `Change: <path>#<n>` label. The reply format (one path or label per line, `NONE` for none) is appended by helm and is **not** editable. |

Intents pattern — the page never writes prefs itself; any edit of the section
raises one `agents_changed`.

### Workflows

Below *Agents* in the nav (Lucide `Workflow`). The structured editor of the global
workflow definitions ([`workflows.md`](workflows.md) §2), an empty state with a
primary **New workflow** until the first one exists:
- **Card header** — `accent.subtle` Workflow tile, name, the chain of step titles
  (`Dev → Review → Compact`), a status chip (`git.added` *Ready*, `git.modified`
  *N warnings*, `git.deleted` *N issues*; hover lists them), chevron. One card open
  at a time; open, the header adds Duplicate and Delete (second click: a
  `git.deleted` *Confirm delete*).
- **Inputs** — one inset row each: `{key}` (mono), label, kind dropdown
  (Text / Long text / Choice list), ↑ ↓ trash; the default field below, or the
  option chips + *Default* dropdown of a Choice list.
- **Steps** — a vertical timeline: a rail of nodes (numbered `accent` for a Prompt,
  `git.modified` hand for a Gate, `git.deleted` ring on an error) joined by a line
  that ends on a `+` node with *Add prompt* / *Add gate*. Each step card: a
  Prompt | Gate segmented toggle (switching keeps the text), the title, ↑ ↓ trash,
  the multiline text, then placeholder chips — inputs in `accent`, built-ins
  muted — that insert `{key}` at the caret. Its validation messages sit in it;
  name, input and no-step messages sit under their own block.

Any edit raises one `workflows_changed`; the app persists `prefs.workflows`, which
`Cmd+P › Launch workflow` reads.

### Phone

Below *Workflows* in the nav (Lucide `Smartphone`). Phone access itself starts from
the palette ([`remote.md`](remote.md) §2); this section holds what outlives it.

| Setting | Description (UI) | Control | Behavior |
|---------|------------------|----------|--------------|
| **Start at launch** | Turn phone access on by itself on a Wi-Fi where a phone was paired | Toggle, off by default | Persisted on change (`phone_access_at_launch`); [`remote.md`](remote.md) §3.4. |
| **Paired devices** | Phones that can reach your agents without scanning again | One row per device: name + *Paired <date> · Last seen <relative>* (`text.muted`) + **Revoke** (secondary pill); **Revoke all** pill under the card; empty ⇒ *No paired phone — use Open on phone from the palette* | Revoke drops the device from `phone_devices.toml` and closes its connections ([`remote.md`](remote.md) §3.2). Intent pattern: the page reports, the app revokes. |

### Hosts

Below *Phone* in the nav (Lucide `Server`): the machines agent sessions can move to over
SSH, one card each — [`hosts.md`](hosts.md) §10. Edits persist as they are typed (`hosts`);
*Check again* and *Fix in Terminal* are intents, the app acts.

### Pull Requests

Sources and credentials of the PR cockpit ([`pull-requests.md`](pull-requests.md)
§3). Two cards: **GitHub** (read-only status, `gh` owns the token) and
**Bitbucket** (status + the email/token creds). Opening the section warms the
same cache the cockpit uses, so the status lines show live state; while the
first fetch is in flight they read **Checking…**.

| Setting | Description (UI) | Control | Behavior |
|---------|------------------|----------|--------------|
| **GitHub** | Pull requests are read through the gh CLI | Read-only status line | The last fetch's GitHub status: **Connected** when `gh auth status` succeeds, else the inline hint (*"Install gh and run `gh auth login`"*). No secret is stored — `gh` owns the token. |
| **Bitbucket** | Connection status of the Bitbucket source | Read-only status line | **Connected** when the email + Keychain token authenticate, else the hint (missing creds, *"Bitbucket token invalid or expired"*, unreachable). |
| **Email** | Bitbucket account email used for Basic auth | Full-width text field | The non-secret account email; persisted (`bitbucket_email`). Empty ⇒ the Bitbucket source stays off. |
| **API token** | Stored in the macOS Keychain, never written to disk | Masked field + **Save** button | **Save** writes the token to the Keychain (`security`, service `helm.bitbucket`) and re-fetches; the token never reaches `prefs.toml`. |

### Project

A **project picker** replaces the section title: a title-sized dropdown of every
workspace project (folder names, sidebar order). It opens on the project you're
on (§5) and switches to configure any other without leaving it. With no
repository open the section shows "Open a repository to configure it." Settings
are **personal** (per project root in `prefs.toml`), not checked into the repo —
see [`worktrees.md`](worktrees.md) §6 for the worktree semantics and the
ACE-on-pull rationale.

| Setting | Description (UI) | Control | Behavior |
|---------|------------------|----------|--------------|
| **Worktrees base** | Base folder new worktrees for this project are created under | Full-width path field (hint = default `<root>.worktrees`) + **Choose…** native folder picker | Empty ⇒ default; absolute used verbatim; relative resolved against the root. The create modal previews the resolved destination; a missing base is created on first worktree. Persisted on change (`project_settings`). |
| **Post-create script** | Bash run in the new worktree's terminal right after creation | **Multiline** monospace field, hint `e.g. npm install && cp "$HELM_PROJECT_ROOT/.env" .` | Typed into the new worktree's **first terminal** (live, fire-and-forget) with `HELM_WORKTREE_PATH` / `HELM_WORKTREE_BRANCH` / `HELM_PROJECT_ROOT` / `HELM_SOURCE_BRANCH` exported. Empty/whitespace ⇒ no-op. Persisted on change. |
| **Start sessions on** | A Claude Code session opened in this project goes there at once | Dropdown: *This Mac* (default), then the hosts; the card is there once one is set | [`hosts.md`](hosts.md) §2. Persisted on change. |
| **What goes along** | The next session to go to a host shows it again | **Ask again** pill, once answered | Forgets the answers to the first-move sheet, for every host. |

The picker and field edits flow through the **intents** pattern (the page never
opens `rfd` itself); the app applies, persists, and drops a project's entry once
its settings are all cleared.

## 5. State & persistence

- **Active section** and the Project picker's **selected project**: **session**
  memory (not persisted); the section defaults to Appearance, and the picker is
  (re)seeded to the active project each time the page opens.
- `prefs.toml` fields: `theme` and `pull_default` (existing) + `light_theme` /
  `dark_theme` (theme families, default `"helm"`; an unknown id falls back to
  Helm at resolution time without rewriting the TOML) + `commit_message` (table
  `agent` + `prompt`) / `review` (table `agent` + `comments_prompt` +
  `pr_prompt`), each key defaulting to its *Agents* default,
  `agent` being the name of a row of `agents` +
  `editor_command` (editor template for the
  terminal's file links, default `"code -g {file}:{line}"`, empty = macOS
  `open` — [`terminal.md`](terminal.md) §12) + `keybindings` (table `action-id = "combo"`,
  e.g. `split-right = "cmd+shift+x"`: **only deviations** from the defaults,
  `""` = unbound, unknown id / unparsable combo ignored at resolution without
  rewriting the TOML — keybindings.md §6) + `bitbucket_email` (Bitbucket account
  email, default empty; the paired token lives in the macOS Keychain, **never**
  in the TOML — [`pull-requests.md`](pull-requests.md) §3) + `pr_detail_width`
  (PR cockpit detail-panel width) + `agents` (array-of-tables `name` +
  `command` + `prompt_command` + `headless_command`, the last two default empty; key absent ⇒ the defaults of *Agents*,
  present — even empty — ⇒ verbatim) + `phone_access_at_launch` (bool, default `false`) + `hosts` (array-of-tables `name` +
  `address` + `lends_keys` + `extra_paths`) + `project_settings` (array-of-tables
  keyed by project `root`: optional `worktree_base`, `post_create`, `starts_on` (a host's
  address) and `large_on_hosts` (by address, the large entries that go along); an entry
  with none is dropped, orphans whose project left the workspace are purged).
- **Legacy agent keys** (`ai_provider`, `ai_instructions`,
  `review_agent_command`, `launch_agents`) are carried into the tables above on
  load, and the file is rewritten without them. Each phone row becomes an agent:
  a bare preset program gets the preset's commands, any other command gets
  `<command> "$HELM_PROMPT"` as its prompt command (what helm typed then) and its
  program's preset headless command, if any. The commit provider and the review CLI then
  choose the agent of the table running the same command, or join the table
  under a free name (`Claude Code 2`); the instructions are inlined in the commit
  prompt. A key already in the new format wins.
- The rendering logic stays as pure `fn(&mut egui::Ui, …)` functions
  driven by a state + **intents** (testing.md §5) — no pref writes
  in the UI, the app applies and persists.

## 6. Extensibility (out of v1 scope)

The grammar (nav + cards + control-slot rows) is designed to
host the following additions **without rework** — each one will come via a
product decision / dedicated milestone:

- **Search settings** field at the top of the nav (filters sections + rows by
  label/description).
- Expected new sections: General, etc.; the **Terminal** section (§4) will
  host the persisted font / size.
- **Category** headers in the nav as the number of sections grows.

## 7. Edge cases

- **No repository open** ⇒ page accessible (settings are independent of the
  workspace); the global empty state reappears on return.
- **Theme change** ⇒ the page itself switches palette immediately.
- **Git operation in progress** ⇒ the page stays usable; changing the Pull
  default during an op runs nothing (a default never triggers execution).
- **Window resize**: fixed nav, fluid content; the minimum
  window width (900, design-system §3) guarantees readability.
