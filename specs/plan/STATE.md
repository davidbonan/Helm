# Progress state — helm

> **Source of truth for active progress.**
> Conventions and *Definition of Done*: [`README.md`](README.md). Statuses:
> `☐` to do · `◐` in progress · `☑` done+verified · `⊘` blocked · `⏭` deferred.

---

## ◐ Milestone — M-Hosts · a session started on another machine

Spec: [`specs/hosts.md`](../hosts.md) §1–§6, §8, §9.1, §10. Per the user: flip an agent
session to any machine reached over SSH, a VPS or a Mac, before its first message,
everything it needs following. Counter: **11/12**.

- ☑ **HO0 — Real host first.** The ground §4 stands on, observed on the M1.
- ☑ **HO1 — Service.** `helm host serve` / `connect`, launchd in the graphical session,
  requests, output kept, awake while working, install and update. *Tests*: unit, business
  e2e (fake `ssh`).
- ☑ **HO2 — Relay.** `helm host attach`: frames, resize, relayed `HELM_SOCKET`, hooks kept
  while the link is down, dev servers lent, given files. *Tests*: unit, business e2e.
- ☑ **HO3 — Checkpoints.** Take, land, merge, same lines set aside, branch and index,
  unversioned folder. *Tests*: business e2e on real repositories.
- ☑ **HO4 — Project on the host.** First push, config and hooks, linked worktree, ignored
  files by size, a turn's renders back. *Tests*: business e2e.
- ☑ **HO5 — Global setup.** Config dirs, what they point to, state file merge, variables,
  tool files, back at each turn's end, the host's own kept aside. *Tests*: unit, business
  e2e.
- ☑ **HO6 — Readings.** A hosted pane in the watcher, transcript mirrored. *Tests*: unit,
  business e2e.
- ☑ **HO7 — Move at the start.** Command line and variables read from the agent, the pane
  taken once it is up there, left as it was on failure. *Tests*: app, business e2e.
- ☑ **HO8 — Surfaces.** Menu, hosted marks, first-move sheet, project default,
  Preferences › Hosts. *Tests*: UI e2e, headless-verify.
- ☑ **HO10 — Linux hosts.** Static programs in the bundle, Claude Code by its installer, the
  home folder, the post-create script there. *Tests*: unit, business e2e, clippy on Linux in
  CI, headless-verify against a Debian and the real Claude Code (§12).
- ☑ **HO11 — Clearer surfaces.** Plain states, fixes in the Mac's terminal app, *Advanced*
  folded, the menu named and in sight while a session can move. *Tests*: UI e2e, app,
  business e2e, headless captures.
- ◐ **HO9 — Manual check.** On the M1: a render started from the chat, its image back (§12).
  Left: a real project, with the user's own settings.

## ☑ Milestone — M-HostsMove · a running session changes machine

Spec: [`specs/hosts.md`](../hosts.md) §7, §9.2, §9.3. Needs M-Hosts. Counter: **6/6**.

- ☑ **HM1 — Session files.** Transcript, its folder, file history to the host and back. *Tests*: business e2e.
- ☑ **HM2 — At rest.** `--resume` there and back, the chat in one feed. *Tests*: app,
  business e2e.
- ☑ **HM3 — During a turn.** *When this turn ends* / *Now*, background work named first.
  *Tests*: app, UI e2e.
- ☑ **HM4 — Without the host.** *Continue here*, the session left there stopped and set
  aside; tabs of running sessions back at launch. *Tests*: business e2e (link cut).
- ☑ **HM5 — Files on demand.** `PreToolUse` copies what the call names. *Tests*: unit,
  business e2e.
- ☑ **HM6 — Manual check.** A session moved mid-turn, there and back, helm killed then back, the
  host lost: real Claude Code, scripted API, on an M1 and an Ubuntu VPS.

## ☑ Milestone — M-Onboarding · helm set up by an agent

Spec: [`onboarding.md`](../onboarding.md). Counter: **7/7**.

- ☑ **OB1 — Projects found.** Sessions of Claude Code (every config dir), Codex and
  opencode, brought down to projects, the recent ones ticked. *Tests*: unit, business e2e
  (real repository, worktree, database).
- ☑ **OB2 — Agents found.** Installed programs, one agent per Claude account, options of an
  alias dropped, the agent proposed for each project. *Tests*: unit.
- ☑ **OB3 — One analysis.** Read-only command per agent, answer checked, `$PORT`
  conflicts. *Tests*: unit, business e2e (fake agents), a hostile repository on the three
  real ones.
- ☑ **OB4 — Runner.** Three at a time, retry, cancel kills the processes. *Tests*: business
  e2e (fake agents).
- ☑ **OB5 — Page.** Projects, analysis, review; agent select for all rows and for one.
  *Tests*: UI e2e, headless-verify (light, dark).
- ☑ **OB6 — Apply and entry points.** Merge with the settings already there, empty window,
  `Cmd+P`, Preferences. *Tests*: unit, app, UI e2e, headless-verify.
- ☑ **OB7 — Manual check.** The three real agents on five projects of different stacks.

## ☑ Milestone — M-AgentParity · Codex and opencode closer to Claude Code

Specs: [`conversation-agents.md`](../conversation-agents.md) §4–§6 · [`agents.md`](../agents.md) §3, §5.
Counter: **3/3**.

- ☑ **AP1 — Codex.** MCP approvals, subagents, web searches, compactions, images, context,
  prompts taken back. *Tests*: unit on recorded items, e2e on a fake daemon and rollout, canary.
- ☑ **AP2 — opencode.** The user's own commands, compactions, context, `/undo`. *Tests*:
  unit on recorded events, e2e on a fake plugin, node, canary.
- ☑ **AP3 — Needs you.** Badge from the chat's own turns, orange while a request stands,
  banner, `Cmd+J`, phone. *Tests*: unit, watcher e2e, UI e2e; headless captures, simulator.

## ☑ Milestone — M-BackgroundSheet · background tasks under the composer

Specs: [`conversation.md`](../conversation.md) §4.4, §14 · [`design-system.md`](../design-system.md) §4.
Counter: **2/2**.

- ☑ **BS1 — Teammates end.** `TeammateIdle` hook, finished tasks kept apart. *Tests*:
  unit on a recorded session.
- ☑ **BS2 — The sheet.** Tucked under the composer, *done* then *N finished*, failures
  kept. *Tests*: UI e2e; headless captures dark/light.

## ☑ Milestone — M-Memory · a quarter of the memory

Specs: [`architecture.md`](../architecture.md) §7 · [`terminal.md`](../terminal.md) §3.
Counter: **6/6**.

- ☑ **MM1 — Metal renderer.** Window buffers owned by helm, one at rest. *Tests*: unit,
  offscreen pixels within 2/255 of egui's reference renderer, 24 scenes within 3/255 of
  the OpenGL renderer.
- ☑ **MM2 — Fonts and icon.** Fonts mapped from disk, the bundle's own Dock icon. *Tests*:
  unit.
- ☑ **MM3 — Highlighted lines.** One text and its color runs per line, unread copies
  dropped. *Tests*: unit, 87 real files.
- ☑ **MM4 — Terminal history.** Lines cut to their written cells. *Tests*: upstream's
  suite, 1.7 M random steps identical to upstream.
- ☑ **MM5 — Manual check.** On screen: colors, resize with the mouse, a second display.
- ☑ **MM6 — Own window.** `crates/helm-window` replaces eframe, `alacritty_terminal` comes
  from our fork. *Tests*: unit, real window (typing, resize, full screen, Dock, close, ⌘Q,
  geometry restored, commands while hidden).

## ☑ Milestone — M-ServerBadge · the sidebar shows which servers run

Specs: [`git.md`](../git.md) §3 · [`design-system.md`](../design-system.md) §4.
Counter: **1/1**.

- ☑ **SB1 — Server badge.** Running or failed on the worktree row's icon, on the monogram
  of a folded project. *Tests*: unit, in-crate e2e, headless-verify (light, dark).

## ☑ Milestone — M-FirstLaunch · the empty workspace as a floor plan

Spec: [`overview.md`](../overview.md) §3. Counter: **1/1**.

- ☑ **FL1 — Floor plan.** Every zone named in its place, one pane that opens a folder.
  *Tests*: unit, UI e2e, headless-verify (3 sizes, light, dark, folder over).

## ◐ Milestone — M-Hardening · Security audit fixes

Specs: [`update.md`](../update.md) §3, §5 · [`remote.md`](../remote.md) §3 ·
[`worktrees.md`](../worktrees.md) §2 · [`pull-requests.md`](../pull-requests.md) §3.
Counter: **6/8**.

- ☑ **HD1 — Forge credentials.** HTTPS to the forge's hosts only, out of argv.
  *Tests*: unit, audit PoC replayed.
- ☑ **HD2 — Trust prompt.** New repository, every entry point. *Tests*: unit.
- ☑ **HD3 — Paste and links.** Control characters dropped, web schemes only.
  *Tests*: unit, business e2e.
- ☑ **HD4 — Phone server.** TLS, sockets bound to their token, connection caps.
  *Tests*: unit, business e2e, simulator (pair, agents list, terminal).
- ☑ **HD5 — Signed updates.** Developer ID and version checked by the app and
  `install.sh`, release built and published from the maintainer's Mac. *Tests*: unit,
  business e2e, `it` suite under the hardened runtime.
- ☑ **HD6 — Dependencies.** Updated, `cargo audit` every week, Dependabot, pinned actions.
- ◐ **HD7 — Developer ID certificate.** Created; a test build signed, notarized and
  accepted by Gatekeeper. Left: first `scripts/publish-release.sh`, with the next release.
- ☐ **HD8 — Manual check.** iPhone on the LAN: certificate accepted once, page and
  socket up, still accepted the next day.

## ☑ Milestone — M-MinorChanges · a pull request without its minor changes

Specs: [`pull-requests.md`](../pull-requests.md) §11 ·
[`preferences.md`](../preferences.md) §4. Counter: **4/4**.

- ☑ **MF1 — Minor files.** Judged by an agent's Headless command on the first click,
  hidden in the rail and the column; agent and prompt in Preferences. *Tests*: unit,
  business e2e (fake agent), UI e2e, headless-verify.
- ☑ **MF2 — Minor hunks.** Judged with the files, folded in the diff under a row that
  opens them, commented ones kept; *Files changed* title dropped from the rail.
  *Tests*: unit, business e2e (fake agent), UI e2e, headless-verify.
- ☑ **MF3 — Large pull requests.** Mechanical changes put away unread, tests left out,
  the rest read in parallel parts by the agent's new Judge command (Sonnet). *Tests*:
  unit, business e2e (fake agent), UI e2e, one real 848-file pull request.
- ☑ **MF4 — Landing on a file.** A rail click lands at the top of the column while diffs
  are still loading. *Tests*: UI e2e.

## ☑ Milestone — M-BrowserHome · the browser's home, redesigned

Spec: [`specs/browser.md`](../browser.md) §4, §7. Counter: **2/2**.

- ☑ **BH1 — Tab row.** One folder tab on a site and on the start page, Home as a tab
  over a page, slots that keep still on hover. *Tests*: UI e2e, headless-verify.
- ☑ **BH2 — Home.** Pill search with Go, one line of sites, folders without panels,
  imports in More; no tab drawn while none is open. *Tests*: unit, UI e2e,
  headless-verify (4 widths, 3 hues, empty, import done).

## ☑ Milestone — M-PrReading · a pull request that reads as a document

Spec: [`specs/pull-requests.md`](../pull-requests.md) §11. Counter: **2/2**.

- ☑ **PR-R1 — Prose.** One markdown style for chats and documents (PR bodies, comments,
  `.md` previews): hung list markers, task boxes, heading rhythm, quote bar.
  *Tests*: UI e2e.
- ☑ **PR-R2 — Conversation.** Description without a card, one frame per thread, code edge
  to edge, replies in the root's column. *Tests*: UI e2e, headless-verify (light, dark,
  900 / 1700 / 620 wide).

## ☑ Milestone — M-Islands · the workspace and sidebars as islands

Spec: [`specs/design-system.md`](../design-system.md) §4. Counter: **3/3**.

- ☑ **IS1 — Islands.** Workspace, files, browser and git rounded on the window's ground,
  resized from the gap; widths kept across launches. *Tests*: UI e2e.
- ☑ **IS2 — Worktree tab.** The active row joins the workspace; projects without cards,
  nav entries as pills. *Tests*: UI e2e.
- ☑ **IS3 — Title bar.** 28pt pills, 12pt text, context without icons, no rule.
  *Tests*: headless-verify (light, dark, 900 × 600).

## ◐ Milestone — M-AgentChat · Codex and opencode as a chat, transparently

Spec: [`specs/conversation-agents.md`](../conversation-agents.md). Counter: **12/13**.

- ☑ **AG1 — Agent-neutral conversation.** A conversation knows its agent; a wait
  is answered through its agent's channel (hook reply, app-server response, plugin
  command), not only a hook's; availability and labels per agent. Claude unchanged.
  *Tests*: existing suite green, 1 unit per channel (fake).
- ☑ **AG2 — Pane env.** `OSC7577_TOKEN` per pane (token → pane), `TMUX`/`STY`/
  `ZELLIJ*` removed, `OPENCODE_CLI_CONFIG_CONTENT` (inherited value merged,
  `cli.json` `plugins` after helm's). §3. *Tests*: unit.
- ☑ **AG3 — opencode plugin.** `<support>/opencode-plugin/{package.json, tui.js}`
  written when it differs; `hello` / `attach` / family filter / commands. §5.1.
  *Tests*: unit (written file), node (fake `ctx`).
- ☑ **AG4 — opencode connection.** `op: opencode` long-lived on the control socket;
  pane ↔ session; events → entries; history on `attach`; nested opencode dropped.
  §5.1, §5.2. *Tests*: unit (canary fixtures), business e2e (fake plugin).
- ☑ **AG5 — opencode waits + stop.** `permission.asked` / `form.created` → prompts,
  replies, `*.replied` closes, 404 → `choose_failed`; Stop → `interrupt`. §5.3, §5.4.
  *Tests*: unit, business e2e.
- ☑ **AG6 — OSC sniffer.** OSC 7577 picked out of the PTY stream per pane;
  MAC, pid in the pane's tree, `clear` debounce → bind / unbind. §4.1. *Tests*: unit.
- ☑ **AG7 — Codex app-server client.** WebSocket over the daemon's Unix socket,
  `initialize`, `thread/resume` / `read` / `unsubscribe`, reconnect. §4.2.
  *Tests*: unit, business e2e (fake app-server).
- ☑ **AG8 — Codex feed.** Items → entries (text deltas, commands, file changes,
  plan, plan-mode question chips), history on bind. §4.2. *Tests*: unit (fixtures).
- ☑ **AG9 — Codex waits.** Command / file approvals → prompts, `accept` /
  `acceptForSession` / `decline`, `serverRequest/resolved` closes. §4.3.
  *Tests*: unit, business e2e.
- ☑ **AG10 — Codex fallback binding.** `thread/started` → `mcpServerStatus/list`
  `codex_tui` port → listening pid → pane; OSC 7577 wins. §4.1. *Tests*: unit,
  business e2e.
- ☑ **AG11 — Toggle, reasons, canaries.** Chat toggle and disabled reasons for
  Codex / opencode (§4.5, §5.5), Mac and phone; `examples/codex_canary`,
  `examples/opencode_canary` (§6). *Tests*: UI e2e, headless-verify, canaries PASS.
- ☐ **AG12 — Manual check.** Real helm panes: `codex` and `opencode` typed by hand,
  a permission answered on the phone then in the TUI, `/new`, resume, exit.
- ☑ **AG13 — Review fixes.** Codex launch flags, rediscovery and refusal backoff,
  late answers, turn ends once, opencode unread history, start grace, replaced
  agent, no model picker for Codex / opencode. *Tests*: unit, business e2e, UI e2e.

## ☑ Milestone — M-ChatNativeSpike · what each agent's protocol allows

Plan: [`agent-chat-native.md`](agent-chat-native.md) §5. Needs AG12. Counter: **8/8**.

- ☑ NS1 Codex hooks from the env · ☑ NS2 in-process TUI's open rollout · ☑ NS3
  rollout vs app-server · ☑ NS4 `turn/start` / `steer` / `interrupt` / queue ·
  ☑ NS5 two Codex, one thread in two TUIs · ☑ NS6 opencode `session.prompt` ·
  ☑ NS7 opencode route, form cancel, open waits · ☑ NS8 results and decisions.

## ☐ Milestone — M-ChatNativeCore · one command path, capabilities per session

Plan: [`agent-chat-native.md`](agent-chat-native.md) §5. Needs NS8. Counter: **9/10**.

- ☑ NC1 · ☑ NC2 · ☑ NC3 · ⏭ NC4 · ☑ NC5 · ☑ NC6 · ☑ NC7 · ☑ NC8 · ☑ NC9 · ☐ NC10

## ☑ Milestone — M-ChatNativeOpencode · send and stop through opencode's API

Plan: [`agent-chat-native.md`](agent-chat-native.md) §5. Needs NC10. Counter: **12/12**.

- ☑ NO1 · ☑ NO2 · ⏭ NO3 · ⏭ NO4 · ☑ NO5 · ☑ NO6 · ☑ NO7 · ☑ NO8 · ☑ NO9 · ☑ NO10 ·
  ☑ NO11 · ☑ NO12

## ☑ Milestone — M-ChatNativeCodex · send and stop through the app-server

Plan: [`agent-chat-native.md`](agent-chat-native.md) §5. Needs NC10. Counter: **11/11**.

- ☑ NX1 · ☑ NX2 · ☑ NX3 · ☑ NX4 · ☑ NX5 · ☑ NX6 · ☑ NX7 · ☑ NX8 · ☑ NX9 · ☑ NX10 ·
  ☑ NX11

## ☑ Milestone — M-ChatNativeTranscript · Codex without daemon

Plan: [`agent-chat-native.md`](agent-chat-native.md) §5. NS2 holds. Counter: **8/8**.

- ☑ NT1 · ☑ NT2 · ☑ NT3 · ☑ NT4 · ☑ NT5 · ☑ NT6 · ☑ NT7 · ☑ NT8

## ◐ Milestone — M-ChatNativeValidation · matrix on Mac and phone

Plan: [`agent-chat-native.md`](agent-chat-native.md) §5–6. Codex 0.179.0, opencode 2.6.6, macOS 26.6.2. Counter: **9/10** — NV9 (manual workflows) waits for the user, with AG12 and NC10.

- ☑ NV1 · ☑ NV2 · ☑ NV3 · ☑ NV4 · ☑ NV5 · ☑ NV6 · ☑ NV7 · ☑ NV8 · ☐ NV9 · ☑ NV10

## ☑ Milestone — M-Unversioned · open a folder without git

Spec: [`overview.md`](../overview.md) §3.1, [`worktrees.md`](../worktrees.md) §2, §4, §8.
Counter: **3/3**.

- ☑ **UV1 — Import.** Open Folder, `helm <path>` and prefs keep an unversioned folder; a
  subfolder opens its repository; `git init` / removed `.git` followed by the sync.
  *Tests*: unit, business e2e.
- ☑ **UV2 — Files without a repository.** Tree, search, viewer, edits and entry changes
  on the worker. *Tests*: business e2e.
- ☑ **UV3 — No git surface.** Sidebar, toggle, switch, Run, worktree creation, palette.
  *Tests*: UI e2e. *Verified*: headless.

## ☑ Milestone — M-Themes · readable presets, theme cards, Graphite

Spec: [`design-system.md`](../design-system.md) §6. Counter: **3/3**.

- ☑ **TH1 — Contrast floors.** Inks, terminal greys and syntax tokens of every preset;
  lighter tint on a diff's changed words. *Tests*: unit, over `theme::PRESETS`.
- ☑ **TH2 — Theme cards.** `ui::theme_cards` replaces the two Appearance dropdowns.
  *Tests*: UI e2e. *Verified*: real app headless, live switch.
- ☑ **TH3 — Graphite.** Neutral grey family, light + dark, chrome + terminal.

## ☑ Milestone — M-Syntax · tree-sitter highlighting off the UI thread

Spec: [`specs/git.md`](../git.md) §4, [`specs/files.md`](../files.md) §4. Counter: **3/3**.

- ☑ **SY1 — Engine.** `crate::syntax`: tree-sitter (22 grammars, query overrides
  in `syntax/queries/`) + syntect fallback (lines parsed with their `\n`), colors
  from the syntect theme via TextMate scopes, `HighlightJob` worker. *Tests*: unit.
- ☑ **SY2 — Surfaces.** File viewer, diff (per hunk, then both whole files: extended
  context colored), editor + conflict Output (`BufferHighlighter`), conflict
  regions, PR snippets; grammars warmed at launch. *Tests*: unit, UI e2e.
- ☑ **SY3 — Headless check.** `headless-verify` PASS: Rust, Markdown fence, TSX,
  TOML, diff — colored on the opening frame, dark and light.

## ☑ Milestone — M-ChatComposer · Claude Code's `Esc`, `!` and `@` in the chat

Spec: [`specs/conversation.md`](../conversation.md) §12, §13.4, §14. Counter: **7/7**.

- ☑ **CC1 — Esc stops.** The field keeps the focus on `Esc` (`FIELD_KEYS`).
  *Tests*: UI e2e.
- ☑ **CC2 — Shell mode.** `shell::{is_shell_mode, shell_command, shown_command}`,
  `HookEvent::ShellCommand` → `Entry::Shell`, `Conversations::record_shell_command`
  from the Mac's and the phone's send; hint, no list. *Tests*: unit, app, phone e2e, UI e2e.
- ☑ **CC3 — `@` files.** `chat_view::completions` (slash + mentions),
  `draft::{sigil_word_at, complete_word}`, `ChatPane::search_files` (`SearchRunner`).
  *Tests*: unit, app on a real repo, UI e2e.
- ☑ **CC4 — Headless check.** `headless-verify` PASS on the three (chat view, real repo index).
- ☑ **CC5 — Review fixes.** Hits only for the word typed (`Ranked::query`), `!` queued
  while Claude works (§13.4), `Enter` sends on `@`, `Esc` closes the list, `↑`
  recalls `!`, shell command as a code block, phone records only what was typed.
  *Tests*: unit, store, UI e2e.
- ☑ **CC6 — `@` feedback.** The list holds through each letter (last ranking's files
  the word still names), `Enter` completes a file as a command. *Tests*: UI e2e, app.
- ☑ **CC7 — Esc while the terminal is silent.** *Working* follows Claude's own status
  (`PaneReading::ends_turn`), Mac and phone: `Esc` / Stop no longer dropped. *Tests*:
  unit, store, app.

## ☑ Milestone — M-SideBySide · Side-by-side diff toggle

Spec: [`specs/git.md`](../git.md) §4. Counter: **1/1**.

- ☑ **SB1 — Toggle.** `git::side_by_side` rows (intra-line pairs reuse them);
  `DiffLayout` + header icon, `Prefs.diff_layout`, `GitIntent::SetDiffLayout`, PR
  band `set_diff_layout`; per-side cells, gutter-fixed shared horizontal scroll,
  per-side text selection, no inline editor. *Tests*: unit, UI e2e; headless
  light/dark captures.

## ☑ Milestone — M-ChildAgents · `helm spawn --agent codex|opencode`, relayed by helm

Spec: [`specs/cli.md`](../cli.md) §11.1. Counter: **3/3**.

- ☑ **CA1 — Turn's end.** `Feed::turn_end` (completed, interrupted, failed): a turn
  Codex or opencode gave up ends as such. *Tests*: unit, business e2e.
- ☑ **CA2 — Relay.** `child_session::{children, report}`, `Request::{Send, Wait}`,
  `helm send` / `helm wait`, skill + context line. *Tests*: unit, app, business e2e.
- ☑ **CA3 — Real agents.** Codex 0.179.0 and opencode 2.6.6 children report, take a
  further prompt, report again; driven by a real `claude -p` for Codex.

## ☑ Milestone — M-ChildSession · `helm spawn`: a Claude session started by another

Spec: [`specs/cli.md`](../cli.md) §10, §11. Counter: **1/1**.

- ☑ **CS1 — Spawn.** `helm spawn --parent <name> <task>` → `Request::Spawn` → tab in
  the calling pane's worktree (`child_session::{prompt, command}`, `locate_pane`);
  `helm:child-session` skill + context line. *Tests*: unit, app; real `claude -p`
  report received via `SendMessage`.

## ☑ Milestone — M-PhoneLineStats · `+N −M` in the phone's agents menu

Spec: [`specs/conversation.md`](../conversation.md) §9, [`specs/remote.md`](../remote.md) §6.
Counter: **1/1**.

- ☑ **LS1 — Row.** `ExposedPane::line_stats` from the sidebar's dirty cache →
  `agents` `additions`/`deletions`; menu row: branch + stats, recap on a second line.
  *Tests*: app; iOS simulator capture.

## ☑ Milestone — M-PaneToTab · Move a pane to another tab

Spec: [`specs/terminal.md`](../terminal.md) §5. Counter: **3/3**.

- ☑ **PT1 — Domain.** `Workspace::move_pane_to_tab` (`PaneDestination`, `PaneMove`).
  *Tests*: unit.
- ☑ **PT2 — App.** PTY carried before the cache sync, agents-wall slot + selection
  rekeyed, workflow pane locked (toast). *Tests*: app.
- ☑ **PT3 — UI.** Grip on a lone workspace pane (`Grips`), drop on a tab chip / `+`
  with drop highlight. *Tests*: UI e2e; headless check PASS.

## ☑ Milestone — M-AgentSkill · `helm run` taught by the plugin

Spec: [`specs/cli.md`](../cli.md) §10, [`specs/conversation.md`](../conversation.md) §3.
Counter: **1/1**.

- ☑ **AS1 — Context + skill.** `SessionStart` → `additionalContext`
  (`claude_plugin::session_context`), `skills/dev-server/SKILL.md` in the plugin;
  `helm init claude` removed. *Tests*: 3 unit; real `claude -p` with the plugin.

## ☑ Milestone — M-PRActions · Agent actions in the PR cockpit

Spec: [`specs/pull-requests.md`](../pull-requests.md) §5, §7, §11, §12. Per the user:
the cockpit lacked integration with helm — a row hands the PR to the review agent, the
surface shows its actions in place of *Finish review*. Counter: **7/7**.

- ☑ **PA1 — Domain.** `model::{LocalState, RowAction}`,
  `model::render_open_threads`. *Tests*: unit.
- ☑ **PA2 — List row.** Primary action (Review split + menu, Read review / Open agent,
  Address comments, Merge), worktree + agent flags, Open worktree / Open in browser
  icons; `PrWorkspaceView`. *Tests*: UI e2e.
- ☑ **PA3 — Your review.** Rail block in place of the Finish-review popover, Merge in
  the rail, narrow fallback, own-PR rule. *Tests*: UI e2e.
- ☑ **PA4 — Own PR.** *Address N comments with {agent}* on the open-threads head.
  *Tests*: UI e2e.
- ☑ **PA5 — Launch.** Background launch (tab appended; fetch + create without
  activation, post-create in the first pane), agent override, deferred
  open-threads prompt, Open agent, Open worktree from a row, Edit review prompt.
  *Tests*: app.
- ☑ **PA6 — Headless check.** Captures: list, review surface (to review, mine).
- ☑ **PA7 — Inbox follows the row action.** Inbox = PRs whose row offers an action
  (`is_mine_to_act_on` → `RowAction::of`).
- ⏭ **Review all / Fix checks** — single-flight fetch + create + post-create; a check
  carries no log (§10, §12).

## ◐ Milestone — M-ChatBackground · Subagents and background work in the chat

Spec: [`specs/conversation.md`](../conversation.md) §4.1, §4.2, §4.4, §8, §9, §10,
§13.1, §14. Counter: **7/8**.

- ☑ **BG1 — Canary.** `Agent`, background `Bash`, `/loop` scenarios in
  `examples/claude_canary`: 11/11 PASS on Claude Code 2.1.335; §13.1 updated
  (an `Agent` always runs in the background; `SubagentStop` unused).
- ☑ **BG2 — Subagent calls.** `agent_id` calls fold onto their `Agent` row
  (`HookEvent::{SubagentCall, SubagentStart}`, `entry::Subagent`): *N actions* +
  latest call, phone and Mac rows. *Tests*: 1 unit (store), 1 renderer, 1 UI e2e.
- ☑ **BG3 — Task notification.** A `<task-notification>` prompt →
  `Entry::Background` (`HookEvent::TaskNotice`): no user bubble, closes no call,
  releases no wait; phone and Mac rows; transcript read-back of the notifications
  that open a turn. *Tests*: 3 unit (store), 1 transcript, 1 UI e2e.
- ☑ **BG4 — Background tasks.** `conversation::background`, `Feed::{background_work,
  reconcile}`: open on `PostToolUse`, close on notification / `Stop` snapshot /
  resume; the row's *background* tag and running state. *Tests*: 3 unit (store),
  on `tests/fixtures/conversation/hooks/background.jsonl`.
- ☑ **BG5 — Phone strip.** `ToPhone::ChatBackground`, strip at the top of the
  dock, *Waiting on N background tasks*. *Tests*: 1 phone e2e. Simulator: rows,
  waiting line, strip folded; headless Chrome: strip unfolded (AXe taps did not
  reach the simulator).
- ☑ **BG6 — Mac strip.** `ui::chat_view::background_strip`, waiting line.
  *Tests*: 2 UI e2e; headless capture (dark, folded and unfolded).
- ☐ **BG7 — Manual check.** Real app + iPhone: a background shell and agent
  followed to their end from both chats.
- ☑ **BG8 — Review fixes.** A subagent's request keeps its own call and outlives the
  main turn; resumed agents, `TaskStop`, monitors and grouped notices settle at once;
  rows at work never fold; one headline, schedules spelled out, the list scrolls.
  *Tests*: 7 unit (store), 1 unit (schedule), 4 UI e2e; headless capture, phone page in
  headless Chrome. A real background agent's permission: with BG7.

## ◐ Milestone — M-PhoneHome · Agents list of the phone page

Spec: [`specs/remote.md`](../remote.md) §6, §7, §7.2, §7.4. Counter: **1/2**.

- ☑ **PH1 — Flat list.** Mark + *agents* header, project line with its hue dot,
  rows with a state tile, the recap over the branch, floating *New agent* pill.
  `AgentRow::{recap, lane}`, `lane-N` theme tokens, `PaneHandle::osc_title`
  (`terminal::emu::TitleSlot`). *Tests*: 1 phone e2e (title → recap, lane, token).
  Simulator: list captured (dark, light); headless Chrome: the three states, row
  and pill clicks.
- ☐ **PH2 — Manual check.** Real iPhone: taps (AXe taps did not reach the
  simulator), pill above Safari's toolbar, a live *Done*.

## ◐ Milestone — M-DesktopChat · Chat in a pane on the Mac

Spec: [`specs/conversation.md`](../conversation.md) §9, §14, §15. Per the user:
native egui, global *Open Claude in Chat* in Preferences, phone parity, a per-phone
box on the phone. Counter: **18/19**.

- ☑ **DC1 — Toggle + feed.** Pane view (Terminal | Chat), grip icon, `Cmd+Shift+C`,
  palette; Preferences *Open Claude in Chat* + switch on the first `SessionStart`;
  read-only feed (markdown, grouped tool rows, cards, dividers, jump to latest).
  `app::chat_panes`, `ui::chat_view`, `Action::ToggleChat`, `Command::ToggleChat`.
  *Tests*: 4 UI e2e, 3 app, 1 prefs; headless capture (dark).
- ☑ **DC2 — Waiting sheet.** Buttons by style, questions + free answer, note,
  *Answer in terminal*, refusals. `Wait::questions`, `collected_answers`,
  `AnswerRefused::reason`. *Tests*: 2 unit, 5 UI e2e, 1 app; capture (light).
- ☑ **DC3 — Composer.** Send, Stop while working, slash chips, paperclip + drops.
  `typed_commands`. *Tests*: 1 unit, 3 UI e2e, 1 app (message reaches the PTY).
- ☑ **DC4 — Links + images.** Paths / URLs open as a terminal Cmd+click; tool-row
  files; thumbnails + image viewer (`ui::markdown::linked_markdown`,
  `CHAT_FILE_SCHEME`). *Tests*: 3 UI e2e. Thumbnails not captured (app loader).
- ☑ **DC5 — Phone box.** *Open Claude in Chat* in the agents menu, per phone
  (replaces the last-view memory). Simulator: on by default → Chat; off → terminal
  (list and menu); kept across reload; back on → Chat. An agent launched from the
  phone opens on its terminal, then on Chat at its `session_started`. *Tests*:
  2 phone e2e; headless Chrome: launch → Chat, box off → terminal.
  A Claude that exited leaves its chat read only (`chat_meta.writable`, *not
  running* notice), still followed and watched after a reload
  (`Registry::conversation_pane`), its pill named (`ToPhone::Pane`). *Tests*:
  3 phone e2e; simulator: notice, feed kept, reopened, terminal read only.
- ☑ **DC7 — Claude typed by hand.** Preferences *Chat with Claude typed in
  terminals*: helm's hooks merged into each config dir's `settings.json` (`~/.claude`
  + aliases' / agents' `CLAUDE_CONFIG_DIR` + dirs of Claude sessions the watcher
  sees, `Readings::claude_configs`), removed when off (`hooked_claude_configs`
  pref). Claude's exit (`SessionEnd`, not `clear`/`resume`) brings the pane back to
  its terminal (`Conversation::ended`). `claude_hooks::{add_to_config,
  remove_from_config}`, `ShellAliases::claude_config_dirs`, `app::typed_claude`;
  serde_json `preserve_order`. *Tests*: 4 unit (hooks), 1 unit (dirs), 1 unit
  (recorded exit/clear/resume), 3 app (watcher → hooks → off, exit, clear), 1
  prefs. Real Claude: identical handler runs once (project settings +
  `--settings`); dry run on copies of the user's two settings files round-trips.
- ☑ **DC8 — Status line.** Model · effort, permission mode (click/tap =
  `Shift+Tab`), context against the auto-compact window, account badge from
  `CLAUDE_CONFIG_DIR`; Mac row under the composer, phone row above it + Context
  sheet (*Send /compact*). `claude_session::{glance, SessionReader}` (replaces
  `PromptReader`), `claude_status::ClaudeStatus`, `Readings::statuses`,
  `probe::env_vars`, `ui::chat_view::status_line`, `chat_status` message, phone
  tokens `renamed`/`conflict`/`ai`. *Tests*: 5 unit (labels), 5 unit (glance,
  compaction, long tail, settings window, reader), 1 UI e2e, 1 phone e2e (real
  process env → watcher → phone). Simulator: row + sheet captured (dark).
  Model, effort and account from `SessionStart` + settings before the first
  message. *Tests*: unit, app, phone e2e.
- ☑ **DC9 — Review fixes.** Mac composer only while the watcher sees Claude in
  the foreground (`ChatState::claude_running`, else *not running* notice);
  `HELM_SOCKET` in every pane, `helm hook` forwards to it; user settings run
  `hook --typed`, silent under a session launched with helm's file; a dev build
  leaves an installed app's hooks; `helm hook` under two Claude processes sends
  nothing (`probe::claude_ancestors`, `HookCaller`); hooks file rewritten before
  each workflow, review and phone launch (`claude_hooks::reinstall`). *Tests*: 3
  unit (hooks), 1 cli, 1 UI e2e; real binary on a scratch socket: direct
  delivered, nested dropped.
- ☑ **DC10 — User feedback.** `Shift+Enter` breaks the line; TUI-only built-ins
  (bare `/model`, `/help`, `/memory`, `/cost`, `/context`) show the
  terminal (`commands::answers_in_terminal`); model pill → menu typing
  `/model <alias>` (`MODEL_ALIASES`); permission mode dropped (watcher, wire,
  Mac, phone); *typed Claude* description says off removes the hooks. Phone:
  model sheet (`chat_meta.models`), `show_terminal` after such a `send`. Model
  menu as rows (name, description, check: `MODEL_CHOICES`); Mac feed ends on
  *Claude is working…* while the turn runs and waits on nothing.
  *Tests*: 1 unit, 2 UI e2e, 1 UI e2e reworked (model menu), 1 UI e2e (working), 1 phone e2e. Real
  Claude 2.1.335: picker on `/resume`, `/model fable` switches without menu.
- ☑ **DC11 — Resume picker.** `/resume` alone opens helm's picker (Mac card over
  the composer, phone sheet via `sessions`): `conversation::resume::{past_sessions,
  PastSession}`; `/resume <id>` typed. A resumed session without journal reads its
  transcript (`conversation::transcript`); `Conversation::config_dir`. *Tests*: 3
  unit (transcript), 1 unit (sessions), 1 unit (store resume), 3 UI e2e (picker),
  1 phone e2e. Real data: 38 sessions listed in 56 ms (release), titles as
  Claude's picker; a 1 MB transcript → 60 entries; `/resume <id>` resumes at once
  (Claude 2.1.335).
- ☑ **DC12 — Prompt recall.** `↑` / `↓` in the Mac composer walk the feed's
  prompts (`Entry::prompt`, `composer::recall_prompt`), draft stashed and given
  back. *Tests*: 3 UI e2e.
- ☑ **DC13 — Hooks from helm's plugin.** `claude_plugin` (`<support>/claude-plugin`)
  carries every hook beside the mod; no `--settings`, no *Chat with Claude typed in
  terminals*; earlier hooks cleared once (`claude_hooks::clear_earlier_hooks`,
  `app::earlier_claude_hooks`). *Tests*: 3 unit (clearing), 3 unit (plugin), 1 unit
  (nested), workflow / pane e2e reworked. Canary `--via ccp`: 11/11 PASS on Claude
  Code 2.1.336.
- ☑ **DC14 — Long feed.** The Mac feed draws only the blocks in view, the others
  keep their measured height (`feed::BlockHeights`, `markdown::md_images_arriving`).
  *Tests*: 1 UI e2e. Real data: 2 827 entries, 10.5 ms → 0.12 ms a frame (release).
- ☑ **DC15 — Column width held.** A table stays inside the column: the gap between
  its cells is the one counted, floored columns keep their floor and the others share
  the rest (`markdown::md_column_widths`). A block wider than the column no longer
  widens the ones after it (`feed::BlockHeights::show`). *Tests*: 2 UI e2e.
- ☑ **DC17 — Lost prompt recovered.** A turn whose `UserPromptSubmit` hook was killed
  takes its prompt from the transcript. *Tests*: 3 unit (transcript lookup, first text
  + journal, `Stop` before the text).
- ☑ **DC18 — Images sent from the Mac chat.** Each image pasted alone, the rest typed
  once Claude Code shows its tag (`app::chat_typist`); thumbnail in the feed.
  *Tests*: 3 unit, 1 pane e2e (slow fake Claude), UI e2e; by hand on Claude Code 2.1.353.
- ☑ **DC16 — Queued messages.** A prompt typed while Claude works carries the
  running turn's `prompt_id`: held apart (`Feed::queued`), handed over with the
  calls' results or as a turn of its own, dropped when taken back; journal keeps
  `turn`. Mac tray over the composer (Edit, `↑`, Cancel), phone strip
  (`chat_queued`, `withdraw_queued`); keys `conversation::queued::withdraw_keys`.
  *Tests*: 4 unit (recorded `queued.jsonl`), 1 unit keys, 1 unit draft, 3 UI e2e,
  1 phone e2e; headless capture (queued, delivered). Canary 12/12 PASS on Claude
  Code 2.1.340.
- ☑ **DC19 — Chat redesign.** One raised surface (`chat_view::surface`, `tones`):
  one-row composer, one question at a time in its place, the account, model, context
  and Compact in a line under it; action rows with verbs, line counts (`conversation::edit_size`) and
  shared reads; colored code blocks (`ui::code_snippet`); a nested list keeps its
  parent items (`ui::markdown`); images in rows (`ui::gallery`), photos upright
  (`ui::picture`). *Tests*: 6 unit, 13 UI e2e; headless captures dark
  and light.
- ☑ **DC20 — Usage on click.** The context as a ring on the Mac's line, its click
  details the context and the usage limits (`chat_view::usage_button`); a limit on the
  line from 80 % only. *Tests*: 3 UI e2e, headless-verify.
- ☐ **DC6 — Manual check.** Real app + iPhone: auto switch, a live turn answered
  from the Mac chat, links, box on the phone.

## ◐ Milestone — M-Chat · Claude Code as a chat on the phone

Spec: [`specs/conversation.md`](../conversation.md), [`remote.md`](../remote.md) §6–7.
**Redesigned** per the user (no screen or transcript scraping): Claude Code's
hooks injected with `--settings` when an agent's program resolves to `claude`
(aliases included, no setting), answers through `PermissionRequest`; spike
findings in conversation.md §13. CH1, CH2 and CH6's screen path are superseded
by CH9–CH12 (their code goes there). Desktop toggle: later milestone.
Counter: **11/12**.

- ☑ **CH1 — Transcript.** `conversation::transcript` (entries, tool statuses,
  questions, plan, images + isMeta source, hidden tools), `conversation::tail`,
  watcher publishes each Claude pane's `SessionPaths` (transcript, config dir, cwd;
  `WatcherLink::session`). *Tests*: 18 unit (5 anonymized fixtures
  `tests/fixtures/conversation/`) + 2 tail + 1 business e2e (`agent_watch_e2e`).
- ☑ **CH2 — Screen + prompt.** `conversation::screen` (menu, activity, menu key),
  `conversation::prompt` (agreement §5, option styles, decline, closed-loop
  `next_step`), `conversation::tier` (sticky per session). *Tests*: 33 unit (11
  screen, 17 prompt, 5 tier) on 9 anonymized captures
  `tests/fixtures/conversation/screens/` paired with CH1 transcripts.
- ☑ **CH3 — Render.** `conversation::render` (escaped markdown → HTML, links
  inside / outside / URL, thumbnails, code Copy, `data-link` table, sheet head),
  `conversation::commands` (slash commands), `terminal::links::{path_link,
  links_in_text}`. *Tests*: 23 render + 2 commands + 1 links unit.
- ☑ **CH4 — Wire.** `remote::chat` (follow, tail, `chat_*` messages, `choose` /
  `decline` closed loop, `open_chat_link` + `chat_thumb` grants, no size claim),
  `terminal::screen::screen_text`, `Transcript::is_unrecognized`. *Tests*: 6
  business e2e (`chat_e2e`, fake `claude`) + 2 unit.
- ☑ **CH5 — Phone UI.** Terminal | Chat toggle (`#/pane/<id>/chat`, last view per
  phone), feed (tool groups, thumbs + grants, lightbox, code Copy, history paging),
  waiting sheet, composer (activity, Stop, `/` list), tiers, `modified` page token;
  `phone_preview` gains two chat panes. *Tests*: +1 e2e assertion; simulator dark +
  light.
- ☑ **CH6 — Canary.** `examples/claude_canary` (tmux + Haiku, §9: permission,
  question, multi + review tab, plan, `/model`, interrupted, image, links; closed-loop
  answers via `next_step`), `screen` reads the cursor on a multiSelect's `Submit`.
  *Tests*: +2 unit (fixtures `multi_submit`, `multi_review`). *Verify*: 8/8 PASS on
  Claude Code 2.1.333. Follow-up: a question / plan approval reads from the screen
  alone when its call is not written yet (§5; question tabs, drafted plan); canary
  without retry. *Tests*: +14 unit. *Verify*: question / plan / multi PASS, both
  agreed and screen-only paths seen live.
- ☑ **CH5b — Lighter chrome** (per the user, after the mockups). Header, A−/A+ and
  the segmented control give way to a floating pill (badge, project + branch, view
  toggle) whose name opens an agents menu (switch, tier reason, Files); the `/`
  list becomes one row of chips. *Verify*: simulator — chat, terminal, menu,
  agent switch, chips filtered and tapped.
- ☑ **CH5c — First iPhone feedback.** Agents menu grouped by project, tab name
  beside the branch; *Review your answers* submitted from the chat; Chat offered
  before the first message (session file read, transcript followed once written);
  a multiSelect's `Next` row (questions after it) offered like `Submit`;
  chips row dragged by the page itself with the keyboard up. *Verify*: unit + e2e,
  simulator — menu, chips dragged with the keyboard up then tapped.
- ☑ **CH8 — Launch.** `agents::ShellAliases` (login shell `alias` listing, hops),
  `with_claude_hooks` (Start on the phone, With a prompt), `HELM_PANE` in every
  pane, `claude_hooks` (shared `<support>/hooks/claude.json`, `helm hook`,
  `ipc::Request::Hook`); workflows on it (`workflow-event` removed),
  `pty::login_shell_output`. *Tests*: +8 unit, +1 business e2e (`term_pane_e2e`).
- ☑ **CH9 — Events → feed.** `conversation::{event, entry, feed, journal, store}`:
  hook inputs → entries (a text before its response's running calls), turn clock,
  journal replayed on resume; `transcript`, `tail`, the watcher's `SessionPaths`
  and the old fixtures removed. *Tests*: unit on `tests/fixtures/conversation/hooks/`
  (feed, clear, resume with / without journal, phone deny).
- ☑ **CH10 — Waits.** `conversation::wait` (buttons, decision JSON), store waits
  released by the terminal's answer / end of turn / killed hook; IPC one thread
  per connection, `Response::Decision`, `helm hook` waits on `PermissionRequest`
  (timeout 86400 s); `screen`, `prompt`, `tier` removed. *Tests*: unit + 8 chat e2e
  (hooks delivered as the socket does).
- ☑ **CH11 — Wire + phone.** `answer`, `chat_activity`, `chat_prompt` of §8;
  questions sheet (toggles + free answer), note form, Stop while working;
  `choose` / `decline` removed; `phone_preview` fed by fake hooks. *Verify*:
  simulator (dark: feed, permission sheet, working) + Chrome touch emulation
  (note form, questions, dark + light; deny + note reached the hook) — AXe taps
  did not reach Safari in that session.
- ☑ **CH12 — Canary.** `examples/claude_canary` on the hooks contract (§10):
  its own socket served by `ipc::serve_on` + helm's delivery and store, the
  canary as hook client (`ipc::request_waiting_at`), `--via <alias>`.
  *Verify*: 8/8 PASS on Claude Code 2.1.334 (`--via cc`, Haiku).
- ☐ **CH7 — Manual check.** iPhone on the LAN: live turn in Chat, permission /
  questions / plan answered by buttons, one answered on the Mac while the phone
  shows it, file + image tapped, Terminal ⇄ Chat.

## ☑ Milestone — M-FilesMenu · Create, rename, duplicate, trash from the files tree

Spec: [`specs/files.md`](../files.md) §3.4. Per the user: the tree's right-click menu
was too poor. Counter: **1/1**.

- ☑ **FM1 — Changes from the context menu.** `files::entry_change`,
  `GitCommand::ChangeEntry` / `GitResult::Entry`, `ui::name_entry_modal`,
  `TreeEdit::Rename`, `review::rename_entry`; `Esc` under a modal no longer closes the
  viewer or the diff. *Tests*: 3 unit, 5 business e2e (`files_e2e`), 4 UI e2e
  (`ui_file_tree`), 4 app.

## ☑ Milestone — M-FilesSearch · Search field in the files sidebar

Spec: [`specs/files.md`](../files.md) §2, §3.2, §5. Per the user: fuzzy on file
names over the whole worktree, flat list; ignored files searchable except the
ignored build folders; an eye toggle hides the ignored entries (tree + search), per
worktree; the search must not lag (multithreaded). Counter: **3/3**.

- ☑ **FSR1 — Search field + hits.** `fuzzy` (out of `command_palette`, subsequence
  pre-reject), `files::search` (index, ranking), `GitCommand::IndexFiles`,
  `ui::search_field` (shared with the PR list), `ui::match_text` (shared with the
  palette), search band + hit list in `ui::file_tree`. *Tests*: 4 unit + 1
  business e2e (`files_e2e`) + 3 UI e2e (`ui_file_tree`) + 1 app; headless check
  `verify-artifacts/20261201_114324_24087/`.
- ☑ **FSR2 — Hide ignored toggle.** `FilesSidebar.hide_ignored` +
  `TreeEdit::ToggleIgnored`, `Listings::rows` takes the sidebar state,
  `SearchQuery`, eye button in the search band. *Tests*: 2 unit + 1 UI e2e +
  persistence round-trip; headless check `verify-artifacts/20261201_122014_1199/`.
- ☑ **FSR3 — Search off the UI thread.** `files::search::runner::SearchRunner`
  (own thread, latest query of a burst), parallel index (`ignore` walk, `git2`
  handle per thread, tracked files first, nested repos skipped), parallel ranking
  (`rayon`, top-200 selection), `pnpm-store` + `@types` added to the build
  folders; `GitCommand::IndexFiles` removed. Monorepo 17k
  tracked: index 3.3 s → 0.4 s, rank 50 ms → 5 ms. *Tests*: +1 unit, e2e fixture
  gains a nested worktree; headless check `verify-artifacts/20261201_135337_54375/`.

## ◐ Milestone — M-PhoneFiles · Files from the phone to the agent, tappable paths

Spec: [`specs/remote.md`](../remote.md) §3.3, §6, §7.5, §7.6, §8–10. Per the user:
paperclip + image paste, stored outside every worktree (cache dir), tappable paths
(files outside the worktree too);
no changes view yet. Counter: **3/4**.

- ☑ **PF1 — Upload route.** `terminal::file_drop` (escape out of `ui::terminal_view`),
  `remote::uploads` (`UploadsFolder`: stored name, 7-day purge, `persistence::cache_dir`),
  `POST /upload` + `PhoneServices.uploads`. *Tests*: 6 unit, 2 business e2e.
- ☑ **PF2 — Phone composer.** Paperclip + file input, image paste, upload chips
  (XHR progress, done, failed in the new `deleted` token, tap dismisses), disabled read
  only. *Verify*: simulator — 2 library photos stored as JPEG and pasted, light theme,
  *Mac out of reach*.
- ☑ **PF3 — Tap a path.** `terminal::links::rows_around`, `PaneHandle::live_cwd`,
  `remote::links` (worktree path vs grant), `Registry::grant`/`granted`, `open_link`/`link`,
  `GET /file?grant=`, tap gesture + `#/pane/<id>/grant/…` + `?line=` highlight; preview
  agents spawn in the worktree. *Tests*: 3 unit, 2 business e2e. *Verify*: simulator —
  tap opens `app.js`, line 40 centered, a sent photo opens by grant.
- ☐ **PF4 — Manual check.** iPhone on the LAN: photo + camera + PDF reach Claude
  Code as `[Image #n]` / path, image paste offered, HEIC arrives as JPEG,
  a tapped `src/x.rs:42` opens at the line, a tapped `/tmp/x.png` opens too.

## ◐ Milestone — M-ProjectCards · Project cards in the sidebar

Spec: [`specs/worktrees.md`](../worktrees.md) §1, §3, [`design-system.md`](../design-system.md) §4,
[`agents.md`](../agents.md) §6. Per the user: mockup E (one card per project), no worktree
count, hue derived from the project name, monogram left to the implementation.
Counter: **1/2**.

- ☑ **PC1 — Cards.** `theme::name_lane` (project, author and site hues share it),
  `Palette::card_*`, cards + monogram + hue-tinted icons and active row, agents hung on a thread in the project hue, diffstat pill in `ui::repo_sidebar`. *Tests*: 1 unit
  reworked; headless capture (dark + light).
- ☐ **PC2 — Manual check.** In the real app: cards, hues stable across reorders and
  launches, drag-and-drop drop line, hover / active fills, agent thread, Cmd badges.

## ◐ Milestone — M-AgentList · Agents under each worktree row

Spec: [`specs/agents.md`](../agents.md) §6, [`worktrees.md`](../worktrees.md) §1, §5.
Per the user: fold-out list per worktree (folded by default, persisted), one line per
agent (state + recap), click focuses the pane; Done rows under Agents show the recap.
Counter: **2/3**.

- ☑ **AL1 — Recap + fold-out list.** `agent_watch::recap`, `AgentEntry.recap`,
  `Workspace` agents-open state + `Project.agents_open`, gutter chevron + agent rows in
  `ui::repo_sidebar`, Done rows show the recap. *Tests*: 3 unit, 3 UI e2e, 1 app;
  headless capture (3 fake agents: folded → unfolded → click focuses tab 2).
- ☑ **AL2 — Last prompt on hover.** `agent_watch::claude_session` (pid → session
  file → transcript, `CLAUDE_CONFIG_DIR` from the process env), read on the watcher
  thread, prompt line in the agent row's hover. *Tests*: 4 unit, 1 business e2e.
- ☐ **AL3 — Manual check.** In the real app: chevron in the gutter, list folds and
  persists across launches, recap follows Claude's topic, click focuses the pane.

## Browser UX review

- ☑ **BUX1 — [Browser UX review](browser-ux-review.md).** Code, native link menu probe, 86 library and 34 UI tests.
- ☑ **BUX2 — Address bar.** Native focus transfer, file labels, narrow toolbar overflow and Cmd+L. Tests: 2 app, 2 UI.
- ☑ **BUX3 — Links, tabs, suggestions, history, website data and downloads.** 93 browser library/app tests, 40 panel tests, native WebKit probe, headless `verify-artifacts/20261221_144036_29264/`.
- ☐ **BUX4 — Manual checks.** Resume an interrupted transfer; remove a disposable site's storage; French WebKit menu.

## ◐ Milestone — M-BrowserLayout · Full window and split

Spec: [`specs/browser.md`](../browser.md) §15–16, [`keybindings.md`](../keybindings.md).
Per the user: whole window under a thin title strip (`Cmd+Shift+Enter` + toolbar),
two tabs side by side (tab menu + drag), nothing kept across launches. Counter: **2/3**.

- ☑ **BL1 — Full window.** `Action::ToggleBrowserFullWindow`, `ui::browser_full_window`
  (morph from the sidebar / floating panel, scrim, lift shadow, title strip + Exit
  keycap). *Tests*: 1 app; headless capture (sidebar → mid-morph → full).
- ☑ **BL2 — Split.** `browser::split`, `ui::browser_split` (cards, ring, divider, right
  drop zone), tab pair in the row + tab menu, partner view placed, `ViewRect.rounds_top`.
  *Tests*: 3 unit, 5 UI e2e, 2 app; headless capture (drop zone → split → narrow sidebar).
- ☐ **BL3 — Manual check.** In the real app: morph, traffic lights clear of the strip,
  two live pages side by side, divider drag, native click switching halves.

## ◐ Milestone — M-BrowserGaps · Browser functional gaps

Spec: [`specs/browser.md`](../browser.md) §2, §4, §12–14. Per the user: page dialogs
on an in-page card, Downloads + shelf, `_blank`/`window.open` in a new tab, failure
page with Run server. Counter: **5/6**.

- ☑ **BG1 — Dialogs.** `browser::dialog`, `PageUi` (`WKUIDelegate`), `ui::browser_dialog`,
  `Cover::Blocked`. *Tests*: 1 freeze unit, 2 UI e2e, 1 app; WebKit probe (confirm →
  prompt → alert answered, title `c=true p=typed`; no snapshot while blocked).
- ☑ **BG2 — File inputs.** Open panel sheet. *Tests*: WebKit probe (sheet attached, ended).
- ☑ **BG3 — Downloads.** `browser::download`, `PageNavigation` policies, `DownloadTracker`,
  `ui::browser_downloads`. *Tests*: 3 unit, 1 UI e2e; WebKit probe (attachment +
  `<a download>` written to Downloads).
- ☑ **BG4 — Popups in tabs.** `WebView::take_opened`, popup on WebKit's configuration,
  `window.close()`. *Tests*: 1 app; WebKit probe (`_blank` noopener, `window.open`
  opener kept, self-close).
- ☑ **BG5 — Failure page.** `browser::load_failure`, `ui::browser_failure_page`, Run
  server. *Tests*: 3 unit, 2 UI e2e; WebKit probe (refused port → `Refused`, cleared on
  next load); headless dark + light `verify-artifacts/20261119_133425_97299/`.
- ☐ **BG6 — Manual check in the real window.** Not done: card over a real page,
  open panel by hand, Run server from the failure page, popup login flow.

---

## ☑ Milestone — M-MdPreview · Markdown preview in the file viewer

Spec: [`specs/files.md`](../files.md) §4.3. Per the user: a `.md` opens on its code,
a switch shows the rendered preview; local + remote images, relative links open in
the viewer, back to Code on another file; then Preview in the WIP diff with the
changed blocks marked. Counter: **2/2**.

- ☑ **MP1 — Code | Preview.** `ui::markdown` (renderer out of `pull_requests_view`,
  `worktree_markdown`, `LOCAL_SCHEME`), `ui::segmented` (shared with the PR order
  toggle), `files::referenced_path`, `file_type::is_markdown`,
  `content::image_bytes`, `PrReviewRequest::LocalImage`, `Image.forge_kind: Option`.
  *Tests*: 3 unit, 5 UI e2e (`ui_file_viewer`); headless dark + light
  `verify-artifacts/20261104_114211_54146/`.
- ☑ **MP2 — Preview in the diff.** `ui::markdown_preview` (shared pane, `MarkdownView`,
  `change_marks`), `MdBlock` from the renderer (offset iter), `FileDiff::new_side_changes`,
  `DiffReview.worktree`. *Tests*: 5 unit, 3 UI e2e (`ui_diff_view`); headless dark +
  light `verify-artifacts/20261104_123305_98759/`.

## ◐ Milestone — M-Workflows · Chained Claude Code steps

Spec: [`specs/workflows.md`](../workflows.md). Per the user: Claude Code only,
global definitions edited in Preferences, Prompt + Gate steps, linear, end marker
`[[STEP_DONE]]`, no permission override, run dies with its tab. Counter: **8/9**.

- ☑ **WF0 — Spike: hooks and injection on real Claude Code.** Claude Code 2.1.317
  in a PTY: `--settings` hooks + user's hooks both fire; `Stop` carries
  `last_assistant_message`; `Notification` `permission_prompt`; env reaches hooks;
  positional prompt survives the trust dialog; paste + `\r` = one message.
  Spec §5, §9 amended.
- ☑ **WF1 — Definitions domain.** `workflow::{definition, template}`: `Workflow`,
  `Input`, `Step`, `Issue` (errors + `/compact`-first warning),
  `Workflow::render` (inputs + `{branch}` `{worktree}` `{repo}`, marker
  instruction appended), `Prefs::workflows`. *Tests*: 7 unit + round trip.
- ☑ **WF2 — Run state machine.** `workflow::run::WorkflowRun` (`start`, `apply` →
  `Effect`), `RunState`, `RunEvent`; duplicate `Stop` deduped by turn
  (`prompt_id`). *Tests*: 8 unit.
- ☑ **WF3 — Hooks + runner.** `workflow::hooks` (settings file on `current_exe`,
  launch command, hook input parse), `workflow::runner::WorkflowRunner` (start,
  deliver/apply off the UI thread, paste + `\r`, banners), `helm workflow-event`,
  `workflow_event` socket op routed before the UI park (`ipc::arm_workflows`);
  `shell_single_quote` moved to `terminal::pty`. *Tests*: 4 unit + 1 CLI unit +
  2 business e2e (fake `claude` in a PTY).
- ☑ **WF4 — Launch.** `Command::LaunchWorkflow` + `Screen::Workflows` (valid
  workflows only), `ui::workflow_launch_modal` (`LaunchForm`), `app::workflow`
  (`launch_workflow` → named tab, `claude` via `run_command` + `RUN_ENV`;
  `reconcile_workflow_runs`: closed tab forgets, exited Claude stops; rekey on
  rename), windowed runner armed on the socket. *Tests*: 1 unit + 3 UI e2e +
  3 app. *Verified*: headless `verify-artifacts/20261103_203915_787/`.
- ☑ **WF5 — Workflow strip.** `ui::workflow_strip` (state, step, gate message,
  Continue / Next step / Stop / Dismiss) above the run's terminal;
  `Continue workflow` · `Next workflow step` · `Stop workflow` in `Cmd+P`;
  `HelmApp::active_pane_key`. *Tests*: 3 UI e2e + 2 app. *Verified*: headless
  `verify-artifacts/20261103_204544_16282/` (gate → stopped, real Claude, no prompt).
- ☑ **WF6 — Preferences editor.** `PreferencesSection::Workflows`,
  `ui::workflow_editor::workflows_section` (folded card per workflow: name,
  inputs incl. options + default, steps Prompt/Gate, ↑ ↓ Remove, Duplicate,
  two-click Delete, `Issue::message` under each card), `workflows_changed` →
  `prefs.workflows`. *Tests*: 4 UI e2e + 1 app. *Verified*: headless
  `verify-artifacts/20261103_205107_23217/`.
- ☑ **WF7 — Verification.** Headless: palette + modal
  `verify-artifacts/20261103_203915_787/`, strip gate → stopped
  `verify-artifacts/20261103_204544_16282/`, editor
  `verify-artifacts/20261103_205107_23217/`. Live chain with **no UI thread**: real
  Claude Code (haiku) → `Stop` hook → `helm workflow-event` → socket → runner →
  paste, 3 steps with a gate, Done in 7.5 s, `{repo}` rendered (`verify-artifacts/wf7_live_20261103_205227/`).
- ☐ **WF8 — Manual check in the real window.** Not done (no screen access here):
  helm hidden/minimized during a step, untrusted folder dialog, *Needs you* and
  *Workflow finished* banners from the `.app`.

---

## ☑ Milestone — M-AgentLinks · Cmd+click links in agent output

Spec: [`specs/terminal.md`](../terminal.md) §12, [`specs/browser.md`](../browser.md) §3.
Per the user: Cmd+click barely worked in agents; URLs open in helm's browser,
folders in the IDE, from the Agents mode after jumping to the worktree. Counter: **1/1**.

- ☑ **AL1 — Agent-shaped links.** `links::link_on_screen` (hard-wrap join,
  soft-only fallback), URL from its scheme, path bounded by brackets/quotes,
  `:line-line`, `LinkAction::Folder` + `folder_argv`; `HelmApp::open_link` →
  `open_in_browser` (new shown tab), `LinkClick.agent` → `focus_agent`.
  *Tests*: 7 unit, 1 business e2e (`links_e2e`), 1 UI e2e (`ui_terminal_view`),
  2 app UI e2e (`browser_sidebar`). Checked on a real Claude Code capture (80 cols).

---

## ☑ Milestone — M-NotifyAway · Completion banners from a backgrounded helm

Spec: [`specs/agents.md`](../agents.md) §1, §5. Per the user: banners went
missing. Counter: **1/1**.

- ☑ **NA1 — Watcher posts, frontmost gates the focus.** `AgentWatcher::spawn(on_change,
  on_completion)`, `Track { panes, focused, alert_on_completion }`, `PaneOrigin`
  per `WatchedPane`; `notify::post_completion`; `probe::helm_is_frontmost`
  (`NSRunningApplication.isActive`). *Tests*: 3 business e2e (`agent_watch_e2e`).
  Not done: check on the installed `.app` (hidden, minimized, behind another app).

---

## ◐ Milestone — M-Browser · Browser sidebar

Spec: [`specs/browser.md`](../browser.md), [`specs/keybindings.md`](../keybindings.md) §4.
Per the user: native engine (WebKit), CEF reachable through the engine port; the
Browser button on fresh shells is the entry point; favorites global, start page,
import from Chrome or Safari (favorites, history, cookies). Then the favorites
page redesign (sidebar, per-project local favorites, site icons, tile menu) and
the toolbar's More menu (find, zoom, viewport). Then, per the user, the browser
leaves the split tree for its own sidebar, and its tab row turns to folder
tabs. Counter: **18/22**.

- ☑ **B1 — Engine port + WebKit adapter.** `browser::{WebEngine, WebView}`,
  `WKWebView` over the content view, persistent default data store, `_blank` in
  place, Web Inspector, `Cmd` chords routed to egui. *Tests*: 7 unit (URL rules);
  in-process probe (load, type `hié`, `Cmd+D` reaches egui / `Cmd+A` stays,
  hide/show focus, back/forward, view removed on drop).
- ☑ **B2 — Pane + offer.** Browser button on plain shells, gone at first
  keystroke; click turns the pane into a page on the Run strip URL else `$PORT`;
  toolbar; view hidden under modals, popups, drags, Preferences, other modes.
  *Tests*: 5 app + 3 UI e2e.
- ☑ **B3 — Headless verification.** Dark + light: offer on fresh + split pane,
  dismissed by typing, page toolbar on `localhost:3000`. Evidence:
  `verify-artifacts/20261015_153042_26059/`.
- ☐ **B4 — Manual check in the real window.** Not done (no screen/accessibility
  permission here): page drawn on the pane, resize/split follow, `_blank` click,
  palette hides the page, Inspect, Open in Chrome, IME by hand, toasts under the page.
- ☑ **B5 — Inspector in the pane, redesigned offer + toolbar.** Each page in its
  own frame view (inspector docks inside it); offer card; address pill, Dev server,
  hard reload. *Tests*: in-process probe (inspector within the pane's frame, follows
  resize); headless `verify-artifacts/20261015_161353_74904/`.
- ☑ **B6 — Favorites, history, import.** `browser::library` (`browser.json`),
  `browser::import::{chrome, safari}` (SQLite copies, CommonCrypto for Chrome's
  cookies, `binarycookies`), cookies into the WebKit store; start page, star,
  suggestions. *Tests*: 6 library + 4 import unit (decrypt vector from `openssl`),
  5 UI e2e, 2 app; parsers run on this Mac's real Chrome profile and binarycookies;
  headless `verify-artifacts/20261015_170003_13582/`.
- ☐ **B7 — Real import by hand.** Not done: Chrome Keychain prompt, Safari with
  and without Full Disk Access, imported cookies keeping a login.
- ☑ **B8 — Ghost offer + `⌘↩`.** Offer redrawn as a faded ghost button (faded border,
  no fill or shadow at rest) with its keycap; `Cmd+Enter` opens the page while the
  shell has the keyboard, inert once the offer is gone. *Tests*: 2 app; headless
  `verify-artifacts/20261016_104437_8611/`.
- ☑ **B9 — Tinted toolbar, iOS pill.** `PageState::tint` (`themeColor`, else
  `underPageBackgroundColor`); bar fades to it, readable ink, no hairline; host
  centered, star on hover, Back/Forward only with history; raised white pill,
  640 pt max, centered; eased progress glow with frames kept while loading.
  *Tests*: UI e2e (Back hidden); headless dark + light:
  `verify-artifacts/20261016_110903_1671/`, `20261016_112631_47977/` (wide bar,
  load sequence). Real pages by hand: not done.
- ☑ **B10 — Toolbar folds on scroll.** `browser::fold::ToolbarFold` (travel
  thresholds); `WKUserScript` + `WKScriptMessageHandler` → `PageState::scroll_y`;
  26 pt bar with the host, unfolds on climb, pointer move, click. *Tests*: 5 unit
  + 1 UI e2e; WebKit probe (scroll_y 0 → 500 → 1200; github.com tint `#1e2327`);
  headless `verify-artifacts/20261016_113942_15448/`. Real scrolling by hand: not done.
- ☑ **B11 — Suggestions card, frozen page.** Suggestions in a card under the pill,
  toolbar colors; `WebView::{request_snapshot, take_snapshot}` (`takeSnapshot` →
  CGImage → RGBA), `browser::freeze::PageFreeze` holds the view up until its
  snapshot is in, drawn under it while suggestions, modals, popups or drags cover
  it. *Tests*: 4 unit + 1 UI e2e; WebKit probe (800×600 at 2×, red top / blue
  bottom, in 1 frame); headless light/dark/start page:
  `verify-artifacts/20261016_120840_92211/`. Real window by hand: not done.
- ☑ **B12 — Tabs in a pane.** `BrowserPane` holds tabs (own view, state, freeze);
  tab row under the toolbar from two tabs (equal shares, else shown titled +
  badges, sideways scroll), `+` in the toolbar; `Cmd+T` / `Cmd+W` on the pane's
  tabs while it has the keyboard; `FreezeStep::Leave` snapshots a view going off
  screen. *Tests*: freeze unit updated, 5 UI e2e, 2 app; WebKit probe (snapshot
  of a hidden view); headless light/dark at 1000 / 620 / 420 / 300 + one tab:
  `verify-artifacts/20261016_171855_45162/`, `verify-artifacts/20261016_171950_48320/`.
  Real window by hand: not done.
- ☑ **B13 — Library sections.** `Favorite::{source, project}`, local favorites
  per project, rename; `browser::sections` (This project, Starred, Frequently
  visited, folder tree per source), filter. *Tests*: 5 sections + library unit.
- ☑ **B14 — Favorites page with sidebar.** Sidebar, section view, narrow picker,
  import banner. *Tests*: 2 UI e2e (filter, narrow picker); headless light/dark
  960 / 460: `verify-artifacts/20261019_094539_73426/`.
- ☑ **B15 — Tiles.** Responsive grid, two-line titles, initial badge, local
  `:port/path`, right-click menu, rename in place, `Cmd`-click background tab.
  *Tests*: 1 url unit, 2 UI e2e (Cmd-click, rename).
- ◐ **B16 — Site icons.** Page reports its icon (`helmIcon` script), `curl` fetch
  once a launch per site, 64 px PNG in `favicons/`, loaded at launch; Chrome
  `Favicons` import; icons on tiles and tab badges. *Tests*: 3 favicons + 1 Chrome
  unit; curl args on github.com (ICO 16+32); headless
  `verify-artifacts/20261019_100158_11948/`. Not done: icon report on real pages
  in WebKit, real Chrome import of icons.
- ☑ **B17 — Toolbar.** Server and star icons, More menu (find, zoom, viewport,
  inspector, Chrome, Copy URL), `+` ending the tab row. *Tests*: 1 UI e2e (`+` in
  row); headless `verify-artifacts/20261019_100158_11948/`.
- ◐ **B18 — Find, zoom, viewport.** Find bar (`findString`), page zoom
  (`pageZoom`, zoom actions + `Cmd+F` rerouted), viewport width centered.
  *Tests*: 1 zoom unit, 3 UI e2e (find, Esc, mobile viewport); headless dark find
  bar + mobile. Not done: find and zoom on a real page in WebKit.
- ☑ **B19 — Browser sidebar.** Pane + offer + `⌘↩` removed; resizable right panel
  between terminals and git sidebar, globe toggle + `⌘⇧B` (rebindable), shown
  state and width persisted; one browser per worktree; page focus held off the
  terminals; `Cmd+W` on the last tab hides the sidebar. *Tests*: 6 app (toggle on
  server URL, star, favorites, import, `Cmd+T`, `Cmd+W`) + prefs restore; headless
  light `verify-artifacts/20261019_154658_54227/` (open, with git, `⌘⇧B` hides).
- ☑ **B20 — Folder tabs.** Shown tab in the page's color, flaring into it; row a
  step toward the ink, hairlines between unshown tabs, hover light inset; spinner
  while loading; find bar moved above the row. *Tests*: suite green; headless
  `verify-artifacts/20261019_164314_89883/` (light, dark, start page, tint + find,
  narrow). Not done: real window (spinner motion, real page colors).
- ☑ **B21 — `Cmd+R` reloads the page.** While the browser has the keyboard, the
  Run binding reloads the shown page instead of the server; `Cmd+Shift+R`
  (fixed) reloads bypassing the cache. *Tests*: 1 app
  (git sidebar stays shut, fails without the route). Not done: real WebKit reload (no fake engine: `Cmd+Shift+R` untested).
- ☑ **B22 — Tab row always shown.** Even a lone tab gets the row and its `×`;
  closing the last tab hides the sidebar and drops its page for a start-page tab
  (toolbar `+` gone). *Tests*: 1 app (`×` of the only tab, reopened on the start
  page); lone-tab-no-row test dropped.
  Not done: dark capture (harness theme not applied), real window by hand.
- ☑ **B23 — Picture in Picture.** More › Picture in Picture floats the browser
  as a free panel over the window (move, 8 grips, min 240×160), bar above it on
  hover (host, reload, Dock); hover over the page reported by injected JS; mode
  and frame per worktree in prefs; `Cmd+F` inert while floating. *Tests*: 5 frame
  units, 1 prefs, 3 app (float, hover bar + Dock, drag); headless
  `verify-artifacts/20261020_102636_575/`. Not done: real window (WebKit view
  placement, JS hover).
- ☑ **B24 — Reorder tabs by drag.** A tab dragged along the row moves, an accent
  line marking its gap; the shown tab stays shown. Drop slot shared with the
  terminal tab bar (`tab_drop::TabDrop`). *Tests*: 3 units, 1 app (drag past the
  new tab). Not done: real window (drag over the native page).

---

## ◐ Milestone — M-SidebarBlocks · Right sidebars as floating blocks

Spec: [`specs/design-system.md`](../design-system.md) §3, §4; [`specs/overview.md`](../overview.md) §3.
Per the user (canvas mockup approved): files, browser and git sidebars become rounded
blocks inset 8 pt from the window edges, reaching the top; their toggles move to the
terminals' title row, left of the blocks; Phone / Feedback / Preferences move to a
footer of the workspace sidebar. Counter: **2/3**.

- ☑ **SB1 — Blocks, title-row actions, footer.** `ui::sidebar_block` (block frame,
  corner masks, shadow), `ui::sidebar_footer` (phone entry, feedback, gear); title
  actions anchored on the terminals' right edge, one title line (26 pt) for switch,
  actions and block headers; compact switch when its labels would run under the
  actions; every block's max width keeps the terminals 280 pt and the others' minimum;
  native page view clips its bottom corners (`ViewRect::bottom_radius`); browser
  default 568 (560 pt block). *Tests*: 3 UI e2e (actions left of the git block +
  header in the title row, footer actions, compact switch); existing suites adapted.
- ☑ **SB2 — Headless verification.** Dark + light at 1440×900: no block, Git, Files +
  Git, Files + Browser + Git — toggles left of the first block, headers on the title
  line, footer at the sidebar's foot. Evidence: `verify-artifacts/20261020_155800_15007/`.
- ☐ **SB3 — Manual check in the real window.** Not done: page's rounded bottom
  corners (layer orientation), window drag in the title band over the block headers,
  resize by a block's edge, PiP undock/dock.

---

## ☑ Milestone — M-WorkspacePolish · Changes sidebar, view switch, pane headers

Spec: [`specs/git.md`](../git.md) §3; [`specs/design-system.md`](../design-system.md) §4, §7;
[`specs/terminal.md`](../terminal.md) §4–5; [`specs/browser.md`](../browser.md) §4, §7–8.
Counter: **9/9**.

- ☑ **WP1 — Changes sidebar.** Sections sized by their files, 28 pt rows, folded
  description, Run folded without a command. *Tests*: 7 UI e2e, 2 app.
- ☑ **WP2 — View switch.** Terminal | Git Graph, active segment filled.
  *Tests*: existing suite adapted.
- ☑ **WP3 — Pane headers.** Title line on each pane of a split tab.
  *Tests*: 1 unit, 2 UI e2e, 1 app. Headless: light + dark, 900×600 to 1920×1080.
- ☑ **WP4 — Mockup review.** Compact file rows, content-sized conflict groups, pane
  margin, narrower switch, Run height kept. *Tests*: 2 UI e2e, 2 app.
- ☑ **WP5 — Title bar.** 48 pt across the window: context, centered switch, actions;
  traffic lights on its line. *Tests*: 2 UI e2e. Lights read from the native frames of a
  running build; no screenshot of them.
- ☑ **WP6 — Mockup measures.** Flush right sidebars (320 pt), text-size SF, git sidebar
  density, commit block, Run folded until launched, darker Graphite sides. *Tests*:
  1 unit, 2 UI e2e, 1 app. Headless: side by side with the mockup, 900×600 to 1920×1080.
- ☑ **WP7 — Commit in the message.** Commit is an icon in the message's frame, the subject
  wraps, counters only past their limit; icons and SF centered on their line, 240 pt
  left sidebar, 36 pt pane titles. *Tests*: 3 UI e2e. Headless: light + dark, side by side.
- ☑ **WP8 — Tabs as chips.** Neutral chips with agent state and pane count, no accent;
  crowded bars shrink, then overflow into a menu. *Tests*: 3 UI e2e. Headless: light +
  dark, crowded, Cmd held.
- ☑ **WP9 — Browser.** The worktree's color around it and on its sidebar row, tabs on
  top, start page of open pages, every favorite under its folder and one search, pictures of the favorites kept.
  *Tests*: 5 unit, 2 app, 3 UI e2e, suite adapted. Headless: side by side with the mockup;
  WebKit pages (pictures) not seen in a running build.

---

## ◐ Milestone — M-FilesSidebar · Files tree in its own sidebar

Spec: [`specs/files.md`](../files.md) §2, §7; [`specs/keybindings.md`](../keybindings.md).
Per the user: the Files tab leaves the git sidebar for its own sidebar, like the
browser's: per-worktree toggle, folder icon in the title bar, left of the browser
(terminals | Files | Browser | Git), shown in Graph mode too. Then, per the user,
a row's right-click menu: path copies, Reveal › installed apps. Counter: **3/4**.

- ☑ **FS1 — Files sidebar.** `files::sidebar::FilesSidebar` (shown + tree) in
  `Prefs.files_sidebars` (reads the old `tab_states`), `files_sidebar_width`; panel
  between the terminals and the browser, folder toggle + `⌘⇧E`
  (`toggle-files-sidebar`); git header back to title + branch chip, no tabs.
  *Tests*: 2 persistence, 4 app (per worktree, `⌘⇧E`, Graph/Agents, no repo),
  1 UI e2e (header + Collapse all); file-tree tests moved over.
- ☑ **FS2 — Headless verification.** Dark + light: toggle order, sidebar shown with
  its tree, order terminals | Files | Browser | Git, per-worktree hide/show, Graph
  mode, `⌘⇧E` hides. Evidence: `verify-artifacts/20261020_151437_16525/`.
- ☑ **FS4 — Row context menu.** Copy path / Copy relative path
  (`file_list::copy_path_entries`), Reveal › `workspace_launcher::reveal_entry`,
  `GitIntent::RevealEntry`; `file_tree::TreeMenu { root, openers }`.
  *Tests*: 2 unit, 2 UI e2e (`ui_file_tree`). Headless: submenu on a folder and a
  file. Evidence: `verify-artifacts/20261103_190704_93648/`. Not done: each app
  actually launched from the real window.
- ☐ **FS3 — Manual check in the real window.** Not done: resize by the edge, width
  kept across launches, with the native browser page beside it.

---

## ☑ Milestone — M-FilesPlus · File-type icons, editable viewer, notes

Spec: [`specs/files.md`](../files.md) §3.1, §4, §4.1, §4.2; [`specs/git.md`](../git.md) §4.
Counter: **6/6**.

- ☑ **FP1 — File-type icons.** `files` domain: name/extension → Nerd Font glyph +
  type; theme tokens per type (dark + light); tree rows, viewer and diff headers.
  *Tests*: unit (lookup order, case, unknown) + UI e2e + headless dark/light.
- ☑ **FP2 — Close icon.** Shared `X` icon button replaces the *Close* pill in the
  diff and viewer headers (tooltip *Close (Esc)*). *Tests*: UI e2e.
- ☑ **FP3 — Viewer editing.** Click opens the whole-file inline editor;
  write on leave via `EditFile`, divergence notice, `Esc` cascade, poll suspended,
  flush on open/switch/send, not-editable checks, measured line cap. *Tests*:
  unit + business e2e (write, diverged) + UI e2e.
- ☑ **FP4 — Viewer notes.** Gutter note button, note editor/card, recap chip;
  shared per-worktree batch with the diff; send clears. *Tests*: UI e2e + app.
- ☑ **FP5 — Verification.** `headless-verify` dark + light on the final code: type
  icons, `X` close (viewer + diff), edit + save / `Esc` drop / `Cmd+E` toast, viewer +
  diff notes → recap chip 2 in both headers → Send clears and opens the agent tab.
  Not done: editor cap 3,000 lines; first frame stalls ~70 ms on large files when the
  editor opens; notes on diff context lines show no card in the viewer and vice versa;
  notes not re-anchored after edits; at 760 px window height the Git list collapses
  to 0 rows.

---

## ☑ Milestone — M-Files · Files tab in the right sidebar

Spec: [`specs/files.md`](../files.md), [`specs/git.md`](../git.md) §3,
[`specs/keybindings.md`](../keybindings.md). Per the user: tree of the whole
worktree (ignored dimmed), read-only viewer, no file action, tab per worktree.
Counter: **6/6**.

- ☑ **F1 — Files domain.** `files` module: `resolve` / `list` moved from
  `remote::files` (phone keeps newest first), tree order (folders first, natural,
  case-insensitive), `.git` / non-UTF-8 skipped, symlink flagged not followed,
  2,000 cap, ignore check, status → tint + folder dot priority. *Tests*: 7 unit +
  3 business e2e (`files_e2e`). Non-UTF-8 skip untested (APFS refuses such names).
- ☑ **F2 — Tabs + persistence.** Git · Files strip in the card header,
  Files header (branch chip + Collapse all), commit card hidden on Files, no tabs
  in Graph mode, `Cmd+Shift+E` (rebindable `toggle-files-tab`); per-worktree
  `Prefs.tab_states` (tab, unfolded, selection). *Tests*: 2 unit (prefs) + 4 UI e2e
  (`ui_git_panel`) + 4 app (kittest page, keys); headless dark + light.
- ☑ **F3 — Tree.** Lazy listing on the git worker, rows (indent, chevron, icon,
  muted ignored, git tint + folder dot), keyboard (`↑↓←→ Enter`, disarm on
  terminal focus), re-list on the poll while visible, selection falls back to the
  parent; `GitIntent::OpenFile` routed to no viewer yet (F4). *Tests*: 13 unit +
  3 business e2e (`files_e2e`) + 7 UI e2e (`ui_file_tree`) + 3 app; headless
  dark + light.
- ☑ **F4 — Viewer.** Overlay over the center zone (diff chrome, `Esc`), text with
  line numbers + syntect, image preview, binary / too-large placeholders, live
  reload on mtime/size change, scroll kept per file; read on the git worker
  (`ReadFile`), diff and viewer replace each other. SVG not previewed (shown as
  text). *Tests*: 6 unit + 2 business e2e (`files_e2e`) + 5 UI e2e
  (`ui_file_viewer`) + 3 app; headless dark + light.
- ☑ **F5 — Verification.** One `headless-verify` run, dark + light, on a real fixture
  (nested, ignored, modified, untracked, symlink, rs, png, binary, > 2 MB, long line):
  Git badge → Files tab → tree tints + dots → viewer (text, `↓`, png, binary,
  too-large) → live edit / delete → `Esc`, Collapse all, Graph (no tabs) and back.
  Gate green. Evidence: `verify-artifacts/20261008_094022_95183/`.
  Not done: SVG not previewed (no SVG renderer dependency); scroll-per-file kept
  but untested; viewer long lines clip and scroll horizontally with the gutter
  (same as the diff).

---

## ☑ Milestone — M-PhoneHide · Hide a project from the phone

Spec: [`specs/remote.md`](../remote.md) §1, §4, §6, §7.4. Per the user: hide /
show a project like the desktop eye, shared with the Mac. Counter: **1/1**.

- ☑ **PH1 — Projects sheet.** `PhoneProject` + `VisibilityRequest` in the
  registry (filters agents and launch targets, survives stale publishes);
  `projects` / `set_project_hidden` messages; UI `apply_phone_visibility_requests`
  via `set_project_hidden` (shared with the sidebar eye); eye button + `#/projects`
  sheet. *Tests*: 3 unit + 1 app + 1 business e2e (`remote_e2e`). Simulator: hide
  drops the project's agents at once.
  Not done: *Done*/backdrop closing not confirmed on the simulator — the launch
  sheet's *Cancel* fails there the same way (history after pairing); to check on an iPhone.

---

## ☑ Milestone — M-InboxHide · Hide a PR from the Inbox

Spec: [`specs/pull-requests.md`](../pull-requests.md) §5. Per the user: take a PR
out of the Inbox, keep it under To review / Mine. Counter: **1/1**.

- ☑ **H1 — Hide from Inbox.** `model::InboxHidden` (persisted,
  `Prefs.pr_inbox_hidden`); `ListTab::accepts` takes it; row right-click
  **Hide from Inbox** / **Show in Inbox** (`toggle_inbox_hidden`); closed PRs
  dropped on a landed fetch (`without_closed`); muted **Hidden from Inbox** row flag
  under the role tabs. *Tests*: 2 model unit + 1 view unit + 1 UI e2e
  (`a_row_hidden_by_right_click_leaves_the_inbox_until_shown_again`).

---

## ☑ Milestone — M-PhoneLease · Phone access that never drops by itself

Spec: [`specs/remote.md`](../remote.md) §2, §3, §3.1, §3.2, §3.4, §5, §6, §8, §9.
Per the user: access never stops by itself; no `.local` name (the Mac may not
advertise it), the URL stays the IP. Counter: **6/6**.

- ☑ **L1 — Followed address.** `remote::address::current_lan`; the accept thread
  closes the sockets of the address left and rebinds on a recorded network.
  *Tests*: 1 business e2e (`remote_e2e`).
- ☑ **L2 — Liveness.** `ping` + WebSocket ping every 3 s; the page drops a socket
  silent for 10 s, the server a phone silent for 10 s. *Tests*: 2 business e2e.
- ☑ **L3 — No stop by the network.** Server unbound off its networks (sleep
  assertion tied to the listener), bound again with no frame; *Start at launch*
  starts it unbound, the UI polling of the gateway is gone; *Open on phone* binds
  a waiting access; the modal says it waits. *Tests*: 4 app + 1 UI e2e.
- ☑ **L4 — New address alert.** Last address kept in `phone_devices.toml`;
  another one posts *Phone access has a new address*. *Tests*: 1 business e2e.
- ☑ **L5 — Lost rotation.** The replaced token opens until a request carries the
  new one, then 30 s; hidden, the page probes nothing. *Tests*: 2 unit (`devices`)
  + 1 business e2e.

Not done: a new IP still needs a rescan (cookie bound to the host) — a static
lease on the router avoids it.

---

## ☑ Milestone — M-PhoneFiles · Open the worktree's files from the phone

Spec: [`specs/remote.md`](../remote.md) §1, §3.3, §6, §7.3, §8, §9. Per the user:
every file of the agent's worktree, not media only. Counter: **3/3**.

- ☑ **PF1 — Files domain + routes.** `remote::files` (resolve inside the worktree,
  list a directory, content type); `http` `Range` + streamed body; `GET /files`,
  `GET /file`; `ExposedPane::worktree`. *Tests*: 1 unit (`http`) + 5 business e2e
  (`remote_e2e`).
- ☑ **PF2 — Phone page.** Files button, files view, viewer, routes.
- ☑ **PF3 — Phone verification.** Simulator (`mobile` skill), dark + light: folder,
  image, video playing, audio, text, HTML sandboxed;
  `verify-artifacts/20261002_phone-files/`. Navigation by taps replayed in Chrome.

Not done: on the simulator an AXe tap reloads the page (seen on `main` too), so the
back button was checked in Chrome only — to confirm on a real iPhone.

---

## ☑ Milestone — M-Emoji · Color emoji everywhere

Spec: [`specs/terminal.md`](../terminal.md) §4,
[`specs/pull-requests.md`](../pull-requests.md) §11. Per the user: emoji drawn as in
Ghostty, in color — the PR view, then the whole app (design-system.md §2).
Counter: **4/4**.

- ☑ **E1 — Emoji domain.** `emoji`: presentation (variation selectors, default
  emoji), CoreText bitmap fitted to a pixel box. *Tests*: 4 unit.
- ☑ **E2 — Grid rendering.** Sprite per cell (texture cached in egui memory), narrow
  emoji spread over the blank cell after it; the selector no longer paints as a
  box. *Tests*: 4 unit + headless capture.
- ☑ **E3 — PR view text.** `ui::emoji`: `append_text` (transparent placeholder,
  selectors dropped) + `paint_emoji`; markdown prose, titles and cells, thread
  excerpts. *Tests*: 2 unit + headless capture.
- ☑ **E4 — Whole app.** `ui::emoji::install`: an egui plugin hides the emoji glyphs
  of every painted text and paints their bitmap. *Tests*: 2 unit + headless
  captures (app, widgets).

Not done: ZWJ sequences, skin tones and flags stay separate glyphs; the phone
mirror is untouched; text on a layer of its own (graph ref chips) and rotated text
keep the mono glyph.

---

## ☑ Milestone — M-Agents · One agents table behind every AI action

Spec: [`specs/preferences.md`](../preferences.md) §4 *Agents* + §5,
[`specs/git.md`](../git.md) §5, [`specs/pull-requests.md`](../pull-requests.md) §11.
Per the user: nothing imposed — every command and prompt is free text, pre-filled
from presets; the agents table is the single source of commands, the commit
message and the review only choose an agent. Counter: **9/9**.

- ☑ **A1 — Agents domain.** `agents`: `Agent` (start / with a prompt / headless
  commands), `Preset`, `CommitMessageSettings` + `CommitMessageRequest`,
  `ReviewSettings`, `fill` templates. *Tests*: 13 unit.
- ☑ **A2 — Prefs + migration.** `agents` / `commit_message` / `review`; legacy
  `ai_provider` / `ai_instructions` / `review_agent_command` / `launch_agents`
  carried into the table, file rewritten. *Tests*: 3 unit.
- ☑ **A3 — Commit message through the shell.** The agent's headless command,
  `$HELM_PROMPT`, startup output cut off by a marker. *Tests*: 8 business e2e
  (`ai_commit_e2e`).
- ☑ **A4 — Review + phone on the table.** One `Pane::typing` for both; agent name
  on *Send to* / *Ask* / tab / toast; no able agent ⇒ toast. *Tests*: app unit updated.
- ☑ **A5 — Preferences › Agents.** Agent blocks, *Add agent* (presets / empty),
  agent dropdowns on Commit message and Review, rename follows, *Restore default*.
  *Tests*: 9 UI e2e.
- ☑ **A7 — Preferences polish.** Tall single-line fields center and inset their
  text; the scroll bar sits on the window's edge, not against the cards.
- ☑ **A8 — One comments prompt.** *Send to* and a thread's *Ask* share
  `comments_prompt`; a posted thread renders like the notes (`review::render_thread`).
- ☑ **A9 — Folded Agents page.** One row per agent and per prompt, opened on a
  click (one agent at a time); groups *Tasks* and *Notifications*.
- ☑ **A6 — Subprocesses in their own session.** `git::cli` spawns under `setsid`:
  an interactive shell no longer stops on helm's controlling terminal.

Not done: detected agents still show their binary name (`Claude`) in the banner
and the dashboard, not the table's name. `codex exec` / `opencode run` /
`opencode --prompt` come from each CLI's `--help`, never run for real.

---

## ☑ Milestone — M-PhoneKeep · Phone pairing that lasts

Spec: [`specs/remote.md`](../remote.md) §2, §3, §7, §8, §9 +
[`specs/preferences.md`](../preferences.md) *Phone*. Per the user: LAN only, plain
HTTP + guards (rotation, two-address alert, revocation), no idle stop, *Start at
launch* off by default, 30-day drop, no device cap. Counter: **8/8**.

- ☑ **K1 — Paired devices domain.** `remote::devices`: pairing code (single use,
  5 min), device token 256-bit + SHA-256, rotation with 30 s grace, 30-day drop,
  `User-Agent` → name, recorded networks, `phone_devices.toml` load/save, port.
  *Tests*: 8 unit (injected clock) + 1 unit (code single use + 5 min).
- ☑ **K2 — Server on paired devices.** `/pair` spends the code, `GET /` rotates,
  cookie `Max-Age`, revoked ⇒ `401` + sockets closed, two-address alert, persisted
  port, no idle stop, phone 401 copy. *Tests*: 4 unit (`access`) + 4 business e2e
  (code single use + alert, rotation, outlives a restart on the same port, revoked
  ⇒ `401` + socket closed). Two-address alert: not covered (loopback has one IP).
- ☑ **K3 — App wiring + pairing modal.** Store owned by the app (lives with access
  off), fresh code per modal open / once spent, alerts → `notify::post`.
  *Tests*: 1 app unit (spent code ⇒ the modal shows a fresh one).
- ☑ **K4 — Preferences › Phone.** *Start at launch* toggle + paired devices,
  Revoke / Revoke all. *Tests*: 3 UI e2e (toggle, per-row Revoke + Revoke all,
  empty state) + 1 persistence.
- ☑ **K5 — Start at launch on the pairing network.** Gateway MAC (`route` / `arp`
  parsing), network recorded at pairing, 30 s check, manual Stop holds it off.
  *Tests*: 3 unit (`route` / `arp` parsing) + 3 app unit (recorded network ⇒ on,
  silent; other network ⇒ off; manual Stop holds off). Real lookup checked once.
- ☑ **K6 — Phone verification.** Simulator (`mobile` skill): pair, reload keeps
  the session, revoked ⇒ not-paired page; a paired phone rescanning lands on its
  agents (no second device). *Tests*: 1 business e2e (rescan) + 1 app unit
  (Revoke row → that device). *Verified*: iOS simulator
  `verify-artifacts/20261001_phone-keep/` (reloads 35 s apart, past the grace);
  headless-verify `verify-artifacts/20261001_102237_7243/` (Phone section, Revoke,
  modal).
- ☑ **K7 — Title bar dot.** Per the user: a discreet dot left of *Open with* while
  access is on (green when a phone is connected, muted otherwise), tooltip naming
  who is connected; `PhoneServer::connected_devices`; faded at rest (45 %), a click
  opens the pairing modal. *Tests*: 1 UI e2e (hidden off, tooltip names the phone,
  click ⇒ modal intent) + business e2e extended (listed while connected, gone
  after). *Verified*: headless-verify `verify-artifacts/20261001_103306_44487/`,
  `verify-artifacts/20261001_103956_59007/` (rest / hover, dark + light),
  `verify-artifacts/20261001_105931_44311/` (8 pt, centered on *Open with*).

---

## ☑ Milestone — M-PhoneLaunch · Launch an agent from the phone

Spec: [`specs/remote.md`](../remote.md) §4, §6, §7.2 +
[`specs/preferences.md`](../preferences.md) *Agents*. Per the user: new tab (not
active), no initial prompt, agent list configurable in Preferences, no worktree
creation. Counter: **3/3**.

- ☑ **PL1 — Agent list pref + Preferences *Agents*.** `launch_agents`
  (`name` + `command`, defaults Claude Code / Codex / opencode, absent ⇒ defaults);
  Preferences section: rows name + command + trash, *Add agent*, watchlist warning.
  *Tests*: 2 unit (detected / offered) + persistence (absent → defaults, cleared
  stays empty, full round-trip) + 3 UI e2e (remove, add + focus, warning).
  *Verified*: headless-verify `verify-artifacts/20260930_183404_67069/`.
- ☑ **PL2 — Launch off the UI thread.** Server spawns the `Pane` (login shell +
  typed command, phone size); registry pending panes + published targets (entries,
  agents); watcher extras; channel → UI adopts as a new non-active tab
  (`Workspace` add-tab-to-entry). *Tests*: unit (registry pending/forget), app unit
  (adoption, entry gone), business e2e (`launch` with no UI frame → listed with its
  badge → `send` reaches; unknown entry/agent → `launch_failed`). *Tests*: 2 unit
  (registry) + 2 app unit + 2 business e2e.
- ☑ **PL3 — Phone page.** `targets` / `launch` / `launched` / `launch_failed`;
  **+** on the *Agents* title (hidden when no agent), sheet project/worktree +
  agent chips + Start, last choice remembered, lands on the new pane.
  *Tests*: 1 unit (entry id exact in JS numbers). *Verified*: iOS simulator
  (`phone_preview` publishes targets), dark + light — sheet, worktree picked, landing
  *Starting…* then Idle + writable, listed after; `verify-artifacts/20260930_1900_phone-launch/`.

---

## ☑ Milestone — M-Phone · Follow and drive agents from a phone on the LAN

Spec: [`specs/remote.md`](../remote.md). Per the user: LAN HTTP + token (new per
start), agents only, mirror with zoom/scroll (no reflow), composer + quick keys,
Mac kept awake, 2 h idle stop, palette-only entry; no terminal creation from the
phone. Counter: **8/8**.

- ☑ **T1 — Agent watch off the UI thread.** Watcher thread owns the per-pane
  `PaneAgentState`, 1 s tick; pgid probe = `dup` of the PTY master fd
  (`tcgetpgrp`); UI registers/unregisters panes, sends the focused pane, reads the
  snapshot. Parity: badges, dashboard, `Cmd+J`, completion notifications.
  *Tests*: 2 business e2e (watcher reads a fake agent with no UI frame; an
  untracked pane leaves the readings) + 1 app unit (live agent → sidebar badge).
  spec §4.
- ☑ **T2 — Screen snapshot + shared key table.** `terminal::screen`: live grid →
  rows of runs (colors via `TermPalette`, dim/inverse folded, bold/italic/underline,
  cursor), `history` pages; `terminal::keys` (domain `Key`/`Mods` + table),
  `ui::terminal_view::key_bytes` adapts egui. *Tests*: 6 + 3 unit (3 moved). spec
  §6, §7.
- ☑ **T3 — Access domain.** `remote::access` (`Token` 128-bit per start,
  constant-time match, `Access` pairing URL / cookie / `Origin` checks, `IdleClock`
  2 h injected), `remote::address` (`getifaddrs`, private IPv4, `en0` first),
  `remote::awake::KeepAwake` (`NSActivityUserInitiated`). *Tests*: 11 unit + 1
  business e2e (`pmset` lists the assertion, gone on drop). spec §3, §5.
- ☑ **T4 — Server.** `remote::server` (`std::net` + `httparse` + `tungstenite`,
  thread per connection, LAN bind, idle + address stop, `KeepAwake` held),
  `remote::http`, `remote::socket` (read timeout ⇄ push ≤ 10/s), `remote::protocol`,
  `remote::registry` (agents only, `writable`); `PaneHandle`, `ReadingsView`.
  Placeholder assets. *Tests*: 4 unit + 3 business e2e (pair → cookie; unpaired →
  401; agents only + `send` reaches the PTY).
- ☑ **T5 — Phone page.** Embedded `index.html`/`app.js`/`app.css` (design-system
  tokens, light/dark): agents list, terminal mirror (`<pre>`, h-scroll, pinch-zoom,
  A−/A+, history paging), composer, quick keys, reconnect on `visibilitychange`,
  *Access stopped* on 401; `screen` carries the palette `fg`/`bg`. *Verified*:
  Chrome iPhone emulation over CDP against a live server — list, mirror, `send` +
  quick key reach the PTY, light + dark shots in `verify-artifacts/20260928-123314-phone-page/`.
- ☑ **T6 — Palette entry + pairing modal.** `Command::{OpenOnPhone,StopPhoneAccess}`;
  `app::phone_access` (start on the LAN, adopt, publish panes at the agent poll,
  self-stop noticed + toast); `ui::phone_access_modal` (QR via `remote::qr`, URL,
  Copy link, warning, device count, Stop). *Tests*: 2 UI e2e + 1 app unit.
  *Verified*: headless-verify `verify-artifacts/20260928_124024_31308/` (real LAN
  bind, port reachable while on, freed after Stop).

- ☑ **Phone page wears helm's theme + redesign.** `theme` message + `<html>` inlined
  tokens (`PageTheme`), live on switch; cards per project (branch over tab, no agent
  name), state pills, input card; quick keys without `1`/`2`/`3`.
  *Tests*: 1 business e2e (first paint + socket theme). *Verified*: iOS simulator
  (`.claude/skills/mobile`, `examples/phone_preview`), dark + light. Dictation =
  keyboard mic (Web Speech absent on the `http://` LAN page, present on loopback).
- ☑ **Phone swipe + keyboard, measured.** Swipe on a full-screen agent: frames at
  display pace while the phone drives, no native scroll in that mode, lines take no
  touch (the replaced target killed the gesture after one frame), glide on release.
  Keyboard: 150 ms pan guard, height transition, growth on `blur`. *Verified*: iOS
  simulator video (AXe tap/drag), Chrome CDP swipe replay on a real Claude Code
  (23 lines sent = 23 moved); feel on a real iPhone still to confirm.

### Next actions (M-Phone)

- ☐ **Live iPhone Safari.** The page was driven in Chrome's iPhone emulation only:
  pair on a real iPhone, follow a Claude Code turn, answer a permission prompt, lock
  the Mac 10 min then resume (spec §8 manual).

---

## ☑ Milestone — M-Palette · `Cmd+P` command palette

Spec: [`specs/keybindings.md`](../keybindings.md) §1, §6. Per the user: curated
commands, fuzzy filter, sub-screens in the same window with a breadcrumb, commands
that do not apply hidden, most used first. Counter: **3/3**.

- ☑ **T1 — Palette + Running servers.** `command_palette` (domain: `Command`,
  `Screen`, navigation, fuzzy `rank`), `ui::command_palette` (render → intents),
  `app::command_palette` (availability, rows, dispatch). `Cmd+P` fixed + reserved.
  **Running servers ›** lists live Run strips across projects, ✕ stops one.
  *Tests*: 8 unit + 6 UI e2e + 3 app unit.
- ☑ **T2 — Commands.** Switch to › · Run / Relaunch / Stop server · Stash changes ·
  Stashes › · Pull / Push / Fetch / Force push… · Checkout branch › · Create
  worktree… · Delete worktree from disk · Open in editor › · Reveal in Finder · Copy
  path · Pull requests › · Agents › · Toggle theme · Send feedback… · What’s new.
  `GitCommand::Refs` read (checkout targets + stashes). Active worktree shown once
  beside the query; row-specific `↵` hint. *Tests*: 2 business e2e + 2 app unit.
- ☑ **T3 — Recent section.** `CommandUsage` (7-day half-life) persisted in
  `prefs.command_usage`; blank query heads the root list with *Recent* (last run +
  most used, ≤ 5) then *Other commands*; a fuzzy tie goes to the recent one.
  *Tests*: 5 unit + 1 UI e2e + 1 app unit. *Verified*: headless shots.

---

## ☑ Milestone — M-Inbox · PR list legibility + Inbox tab

Spec: [`specs/pull-requests.md`](../pull-requests.md) §5. Per the user: rows and
avatars too small to tell the author / an approval at a glance; PRs already approved
shown as still owed; landing tab too noisy. Counter: **3/3**.

- ☑ **T1 — `my_review`.** `PullRequest::my_review` (my own verdict — GitHub
  `latestReviews` by login, Bitbucket participant by uuid; `parse_list` takes
  `me_uuid`). `ActionGroup::of`: `ToReview` + `my_review == Approved` ⇒ **Waiting on
  the author**. *Tests*: 1 model + 1 github + 1 bitbucket unit.
- ☑ **T2 — Inbox tab.** `ListTab::Open` → `Inbox` (default): **Waiting on your
  review** + my PRs **In review** only; the rest under To review / Mine / Drafts.
  *Tests*: 1 model unit + 1 UI e2e (`the_inbox_hides_what_is_not_mine_to_act_on`),
  2 UI e2e retargeted to the role tabs.
- ☑ **T3 — Row legibility.** Row 62→72 pt, title 14.5→15.5, meta 12.5→13, author
  avatar 26→32, reviewer avatars 22→28 (`ROW_REVIEWER_AVATAR`, step 24), verdict
  badge r 5→6.5 + verdict-colored ring, medium-weight initials on every avatar,
  `Palette::avatar_fill` (lane color ×0.68) so the initials read on the disc.
  *Verified*: `gen_pr_list` shot.

---

## ☑ Milestone — M-Jump · `Cmd+J` to the first finished agent

Spec: [`specs/keybindings.md`](../keybindings.md) §1, §5, §6,
[`specs/agents.md`](../agents.md) §5. Per the user: one keystroke to the first green
child row under Agents; no-op when none. Counter: **1/1**.

- ☑ **T1 — Rebindable `focus-finished-agent`.** `Action::FocusFinishedAgent` (Global,
  default `Cmd+J`) → `HelmApp::focus_first_finished_agent` reuses `focus_agent` on the
  first `Done` entry of `caches.agents`; `⌘J` badge on that row alone while Cmd is
  held. *Tests*: 2 app unit + 1 UI e2e (sidebar badge).

---

## ☑ Milestone — M-Word · Intra-line diff highlight

Spec: [`specs/git.md`](../git.md) §4. Per the user: a partly changed line showed one
red row and one green row, nothing pointing at the change itself. Counter: **1/1**.

- ☑ **T1 — Word-level ranges on paired rows.** `git::intraline` pairs a hunk's
  deletions with its additions, aligns them token by token (LCS, affix fallback past
  256 tokens, similarity floor under which nothing is highlighted) and fills over
  frames like the syntax cache; the diff rows paint the changed columns in a stronger
  tint of the row's color.

---

## ☑ Milestone — M-RC3 · Fetched views answer at once

Spec: [`specs/pull-requests.md`](../pull-requests.md) §6, §11. Per the user: a view
showing fetched content (PR detail, changed files, diffs) took a moment to appear.
Survey first: the git diff view already jumps the worker queue and highlights
incrementally; the lag sat in the PR path — a serial chain of forge calls before
anything painted, two serial `git fetch` before any file, a thread per file diff.
Counter: **3/3**.

- ☑ **T1 — Changed files without the round trips.** The list now carries the tips
  the forge listed (`PullRequest::{source_commit,dest_commit}` — `headRefOid` /
  `baseRefOid`, Bitbucket `commit.hash`); `load_pr_files` answers from the repo when
  both are already objects (no network at all), else **one** `git fetch origin
  <head> <dest>` instead of two. *Files*: `src/pull_requests/{model,github,bitbucket,
  runner}.rs`, fixtures. *Tests*: 2 parser asserts + 2 business e2e (no-`origin`
  fixture proves the no-fetch path).
- ☑ **T2 — Detail in two replies, forge calls concurrent.** `PrDetailReply::
  {Partial,Complete}`: the PR body paints as soon as it returns; comments / threads /
  commits are fetched on scoped threads beside it and merged in the complete reply.
  A surface already showing a detail keeps it until `Complete` (no blank on a
  refetch); `PrReview::comments_loading` drives a *Loading comments…* row in the
  conversation card. The per-open `gh auth status` probe is gone. *Files*:
  `src/pull_requests/runner.rs`, `src/app/{mod,render}.rs`,
  `src/ui/pull_requests_view.rs`. *Tests*: 1 UI e2e.
- ☑ **T3 — Bounded diff pool, selected file first.** `PrReviewRunner` serves file
  diffs from a 4-worker pool over a `DiffQueue` (newest batch first, batch order
  kept) via `request_file_diffs`; `ensure_range_diffs` rotates the batch to start at
  the selected file. *Files*: `src/pull_requests/runner.rs`, `src/app/mod.rs`.
  *Tests*: 1 unit (queue order).

## ☑ Milestone — M-RC2 · Review surfaces: one framed object everywhere

Spec: [`specs/pull-requests.md`](../pull-requests.md) §11,
[`specs/keybindings.md`](../keybindings.md) §3. Per the user: send a diff annotation
without the detour, then make every comment surface of the review read the same.
Counter: **4/4**.

- ☑ **T1 — `⌘↩` sends the review batch.** The note editor's bare `Enter` still queues;
  `⌘↩` — and a *Send review* action — validate the note **and** raise `SendToAgent`.
  Agent pool only: a forge note is posted publicly on submit, so it never leaves on a
  keystroke. The sidebar renders before the diff and reads `Cmd+Enter` without
  consuming it, so `git_panel_state.inline_editing` now also covers an open note
  editor — otherwise the same press committed. *Files*: `src/ui/diff_view.rs`,
  `src/app/render.rs`, `specs/{keybindings,pull-requests}.md`. *Tests*: 5 UI e2e.
  Gate green (2090).
- ☑ **T2 — The note editor, framed.** Rebuilt on the reply editor's shape: padded field
  over a hairline and an action bar, focus ring in the pool's color. `bar_button` gains
  a dimmed `shortcut` slot — *Save note* `↩`, *Send review* `⌘↩` — pinned by a unit test
  to `Shortcut::display`. *Files*: `src/ui/diff_view.rs`. *Tests*: 1 unit + label
  updates. Gate green (2091). *Verified*: rendered dark and light, agent and forge.
- ☑ **T3 — Thread cards and the Conversation blocks.** A posted thread is **one** block
  — root, replies on a left rail, hairline, one action bar (*Ask {agent}* left,
  *Reply* / *Resolve* right) — not a card per comment with the controls floating
  underneath. Opening the composer replaces the whole bar in place. The Conversation
  tab's thread blocks and its expanded resolved rows wear the same foot.
  Comment surfaces now clamp to the **visible** width: diff rows are allocated at the
  longest line, which had been pushing the right-edge controls off the viewport.
  *Files*: `src/ui/{diff_view,pull_requests_view}.rs`, `specs/pull-requests.md`.
  *Tests*: 3 UI e2e (the clamp one confirmed failing without the fix). Gate green
  (2093). *Verified*: rendered over a diff that really overflows, dark and light.
- ☑ **T4 — Resolved threads fold.** A resolved thread renders as a single summary row
  (check, tally, elided first line, chevron); clicking it opens the block below, the
  row staying as its head. Fold state shared with the Conversation tab's resolved
  group. *Files*: `src/ui/diff_view.rs`, `specs/pull-requests.md`. *Tests*: 1 UI e2e.
  Gate green (2094). *Verified*: folded and open, dark and light.

### Next actions (M-RC2)
- ☐ **Live PR.** Every render came from fixtures; the surfaces are unverified against a
  real forge thread (no creds/network here).
- ☐ **Blank-note actions.** On an empty note, *Save note* closes without saving and
  *Send review* flushes the rest of the batch — both stay enabled. `Send reply` greys
  itself blank; decide whether these should too.

---

## ☑ Milestone — M-CLI2 · `helm run` over a control socket

Spec: [`specs/cli.md`](../cli.md) §9. Per the user: let an agent working in a
worktree ask helm whether a server is already up there, list the runs, and start
one — then read what that server printed, and have any helm user equip their agent
in one command. Counter: **4/4**.

- ☑ **T1 — Control socket + `helm run` subcommands.** `helm://` cannot answer a
  question, so the app binds `<support dir>/helm.sock` (after the instance lock) and
  serves one JSON line per connection; the socket thread parks each request for the
  UI thread, drained at the top of the frame beside the `helm://` target. CLI gains
  `run status|list|start|stop|relaunch [path] [--json]`, resolving the path itself
  (§3) and exiting **3** when helm is not running. Mutations go through
  `apply_run_intent` — the strip's own path, no arbitrary command in the protocol;
  `start` is a no-op on a live process (`relaunch` restarts).
  *Files*: `src/ipc.rs` (new), `src/cli.rs`, `src/app/mod.rs`, `src/lib.rs`,
  `specs/cli.md`. *Tests*: 5 unit `ipc::tests` (JSON contract, socket round-trip,
  refusal, no listener), 4 unit `cli::tests` (argv, line format), 4 unit
  `app::tests` (list resolution, start/stop of a real PTY, no-op start, refusals).
  Gate green (fmt + clippy `-D warnings` + `cargo test`, the 4 failures in
  `ui_pull_requests_view` predating this work).
  *Unverified*: end to end against a bundled `.app` (checked against `cargo run`,
  i.e. the `helm-dev` support dir).
- ☑ **T2 — `helm run logs`.** The state alone does not say *why* a server died, so
  the socket also serves the strip's viewer: `emu::tail_text` reads the pane's grid
  (scrollback included, trailing blanks dropped, display offset irrelevant —
  `Storage::compute_index` is absolute), and `Response::Logs` carries the entry
  alongside the lines. CLI: `helm run logs [path] [-n N]`, default 40, captured
  output on **stdout alone** so it pipes. A stopped strip answers an empty `lines`
  rather than an error: `stop` drops the pane, and with it the buffer.
  *Files*: `src/terminal/emu.rs`, `src/ipc.rs`, `src/cli.rs`, `src/app/mod.rs`,
  `specs/cli.md`. *Tests*: 1 unit `emu::tests` (tail across the scrollback), 1 unit
  `ipc::tests` (logs round-trip), 1 unit `cli::tests` (`-n`, refused elsewhere),
  1 unit `app::tests` (output of a live PTY, empty buffer after stop).
  Gate green (`cargo test --lib` 941).
  *Verified*: end to end on a dev instance — a `vite`-like script's three lines
  read back through `helm run logs`, `-n 2` truncating to the last two, `--json`
  carrying entry + lines, `2>/dev/null | grep ERROR` clean.
- ☑ **T3 — Review fixes.** Five anomalies found reviewing T1/T2. (a) `exited` threw
  away the code `try_wait` already had: `Pane::exit_code` caches it, `RunEntry`
  carries it, the CLI prints `exited 7`. (b) Log width followed the UI — a run pane
  spawns at 80 columns and is only resized when the strip paints — so `tail_text`
  now rejoins `WRAPLINE` rows and `-n` counts logical lines. (c) That same tail
  allocated the whole 10 000-row scrollback to keep 40 lines; it walks up from the
  bottom and stops. (d) A worktree created outside helm was refused until the
  focus-gated sync noticed it: a miss now runs one `run_group_sync` before
  refusing. (e) A hidden window stops macOS draws, so no frame runs and no answer
  is written — measured; the socket now closes **unanswered** instead of faking a
  refusal, the client's timeout is longer than the app's so the errno never
  surfaces, and both silence and "not running" exit **3** ("do it yourself").
  Also: the path lookup resolves the one worktree instead of building every
  target (a `package.json` read per node project, on the UI thread).
  *Files*: `src/terminal/{emu,pane}.rs`, `src/ipc.rs`, `src/cli.rs`,
  `src/app/mod.rs`, `specs/cli.md`. *Tests*: +2 `emu::tests` (rejoin, inner
  blanks), +1 `ipc::tests` (silence ⇒ `NotAnswering`), +1 `cli::tests` (exit code
  in the line), +2 `app::tests` (code of a dead command, adoption of an outside
  worktree). Gate green (2076).
  *Verified*: dev instance — 121-char line whole out of an 80-column grid,
  `exit_code` 7 in both output forms, hidden app ⇒ exit 3 with a message naming
  the cause then 25 ms once unhidden, `git worktree add` behind helm's back
  answered without touching the app.
  *Known limit*: a hidden helm answers nothing at all (mutations included). The
  real fix would be a shareable run registry (pid + `SharedTerm`) so read-only
  requests never need a frame — not done, deliberately: it duplicates state the
  workspace owns.
- ☑ **T4 — `helm init claude`.** The commands were useless to an agent nobody told
  about them. `agent-instructions.md` (repo root, `include_str!` like the release
  notes) is written to `<CLAUDE_CONFIG_DIR|~/.claude>/HELM.md` — a file helm owns
  alone — and a single `@HELM.md` line is **appended** to that folder's `CLAUDE.md`,
  in append mode so a symlinked memory file is followed, never replaced. Idempotent
  and it says which (`wrote`/`unchanged`, `linked`/`already`). The verb takes a
  target so Codex or opencode cost a match arm, not a syntax.
  *Files*: `agent-instructions.md` (new), `src/cli.rs`, `specs/cli.md` §10.
  *Tests*: 6 unit `cli::tests` (argv, first install, idempotence, append to a
  user-owned file without a trailing newline, refresh of a stale file, the shipped
  text still naming its commands). Gate green (2081).
  *Verified*: dev binary against a throwaway `CLAUDE_CONFIG_DIR` (two runs, user
  content preserved) then on the real config — `~/.claude/HELM.md` written and
  `@HELM.md` linked beside `@RTK.md` / `@LSP.md`.

---

## ☑ Milestone — M-PR9 · Browse list → the Rush design

Spec: [`specs/pull-requests.md`](../pull-requests.md) §5, from the
`Rush Pull Requests` design canvas. Counter: **2/2**.

- ☑ **T1 — Blocks, stacks and the row.** Model: `list_blocks` replaces `stacked_rows`
  (numbered spine + `off #N` instead of the `├`/`└` tree), plus `issue_key` and
  `age_label`; `PrCache.refreshed_at` feeds the header's age note. View: bands hold
  bordered blocks, a stack carries its own foldable header, the row is
  `gutter · main · flags · comments · avatar`, and CI / ± fold into the flags and the
  meta line rather than holding always-blank columns. The **author** avatar leads on
  the left beside the state glyph; the right edge carries the **assigned reviewers** as
  badged overlapping avatars (`reviewers_by_verdict`, `+N` overflow). Header gains its
  tally, the
  search clear, count pills and a bare Refresh; the list is centered on a 1280pt
  measure and closes on a footer.
  *Files*: `src/pull_requests/{model,runner}.rs`, `src/ui/pull_requests_view.rs`,
  `src/app/render.rs`, `specs/pull-requests.md`, `specs/screenshots/`.
  *Tests*: 8 unit rewritten/added (`list_blocks`, `issue_key`, `row_tags`), 5 UI e2e
  added. Gate green (2033). *Verified*: `specs/screenshots/pr-list.png` regenerated,
  dark and light checked.
- ☑ **T2 — Swipe back in the review, and the slide.** A two-finger rightward swipe
  returns to the list (`SwipeBack` over `MouseWheel` in points with a real
  `TouchPhase`: ≥64pt right, twice the vertical, no modifiers). It fires **mid-run**,
  on the event that crosses the threshold — waiting for the release cost 1–2s, the
  length of the momentum tail — and the momentum that trails a flick **continues** the
  run (within 250ms) instead of starting one, so a short flick completes and a spent
  run never fires twice. A horizontally-scrolled surface under the pointer vetoes it
  via the shared `note_h_scroll_room` / `h_scroll_owns_swipe` flag, which the diff
  bands raise. Every exit — gesture, `Esc`, **Back** — now plays a 220ms ease-out slide
  off to the right over the list drawn underneath, and the app leaves the review only
  when it lands. *Files*: `src/ui/{pull_requests_view,mod,diff_view}.rs`,
  `specs/pull-requests.md`. *Tests*: 7 unit on the recognizer + 3 on the flag, 3 UI
  e2e (+ 4 existing back tests now step through the slide). Gate green (2047).
  *Verified*: mid-slide frames rendered off a seeded clock — the parallax that first
  went with the slide left unpainted gaps at the left edge and was dropped.
  *Unverified*: the veto end to end over a real scrolled band (see Next actions).

### Next actions (M-PR9)
- ☐ **Swipe on a real trackpad.** The threshold and the momentum handling were tuned
  from one report of a 1–2s lag, not measured: confirm the gesture now answers at once
  and that ≥64pt is neither too eager nor too far. The scrolled-band veto still has no
  e2e cover (the harness would not move a band's own scroll offset).
- ☐ **Sticky band headers.** The canvas pins a section header while its band scrolls;
  egui's `ScrollArea` has no sticky, so it needs a clamped repaint pass.
- ☐ **Live verification.** Rendered from fixtures only — the real list over a live
  forge is unverified here (no creds/network).

---

## ☑ Milestone — M-PR8 · Continuous Files column + markdown fidelity

Spec: [`specs/pull-requests.md`](../pull-requests.md) §11. Per the user: read a PR's
files **one after the other**, not one at a time — then read its bodies as written,
tables and screenshots included; then see where one file's diff ends. Counter: **4/4**.

**Locked decision** (it *supersedes* M-PR7 T1's master-detail): the Files tab stacks
**every** file's diff in one scroll; the **rail stays** as that column's table of
contents (a row click scrolls to its band); bands are **expanded by default**, each
foldable by its own chevron.

- ☑ **T1 — Continuous column.** `DiffChrome::{Card, Band}` splits `diff_view` into a
  shared `diff_render`: a band drops the card's Close for a **fold chevron**, scrolls
  **horizontal only** (the column owns the vertical axis), never escalates `Esc` to
  closing, and never answers `Cmd+E` (one refusal per press, not one per band on
  screen). It returns a `DiffOutcome` — `reveal` carries the row a `reveal_line` asked
  for, because a scroll target **cannot reach an enclosing** scroll area (egui takes
  both axes' targets whatever it enables, `scroll_area.rs`), so the column scrolls.
  App: `PrReview.file_views` keys `DiffViewState` **by path** (a state holds one
  file's syntax + width caches), `ensure_range_diffs` replaces `ensure_selected_diff`
  and fetches every file of the range, `diff_errors` is per file, and `scroll_to_file`
  is the one-shot the view consumes. `diff_column` culls: a band whose height was
  measured and which sits a screenful away only reserves that height (kept per
  (file, width), so a resize re-measures). The rail's filters gate the column too.
  *Files*: `src/ui/{diff_view,pull_requests_view}.rs`, `src/app/{mod,render}.rs`,
  `specs/pull-requests.md`. *Tests*: 2 UI e2e added (column stacks every diff; the
  chevron folds a band), 5 rewritten (a path is now on screen twice — rail row +
  band header — which is a diff's title, not a second list), 2 app tests rewritten
  around the range fetch. Gate green (2000 tests); `gen_pr_files` shot regenerated
  with a second band.

- ☑ **T2 — Markdown: tables + images** (per the user, on the shipped surface). Two
  defects, one root cause each. **(1)** The parser ran with `ENABLE_STRIKETHROUGH`
  alone, so a GFM table was never a table — the pipes landed in a paragraph and read
  as a wall of text. Now `ENABLE_TABLES | ENABLE_TASKLISTS` too, with `MdTable`
  collected per cell while parsing and `md_table` drawing evenly-shared columns over
  the reading width; each cell's width is **floored** (`set_min_width`), else it
  shrinks to its text and the rows stop lining up under their headers.
  **(2)** `Tag::Image` fell into the `_ => {}` arm: the URL was dropped and only the
  alt text survived. Now the renderer draws the picture — `PrReviewRequest::Image`
  fetches the bytes over `curl` off-thread, the app decodes them (`image`) and loads a
  texture into a URL-keyed cache in egui temp memory, which is also the channel the
  renderer asks through (`md_image_wanted_id`) — no media borrow threaded through the
  three `markdown` call sites. Credentials go only to the forge's own hosts
  (`image_auth`); a `<img src>` in raw HTML is read as well; inside a table cell an
  image reads as its alt / file name.
  *Files*: `src/ui/pull_requests_view.rs`, `src/app/mod.rs`,
  `src/pull_requests/runner.rs`, `specs/pull-requests.md`. *Tests*: 2 unit
  (`html_img`, `image_label`) + 2 UI e2e (table cells are their own labels; an image
  stands in and queues its fetch). Gate green (2006). Verified on the real render:
  `verify-artifacts/shots/pr_detail.png` (regenerated from a temporary fixture, then
  reverted). **Unverified**: the network fetch itself (no creds/network here) — the
  curl path, the auth gating and the decode are exercised by no test.

- ☑ **T3 — Flat band chrome + hunk seam** (per the user, on the shipped surface).
  Two files in the column were told apart by a hairline and 8pt of air, which on two
  walls of code is nothing. **First attempt — rejected by the user**: outlined cards
  with rounded corners and a raised header ("bien trop imposant, les bords arrondis
  sont très moches"). **Shipped instead**: nothing but a **full-bleed header strip** —
  `bg_surface_hover`, square corners, a hairline over and under, edge to edge, 10pt of
  air between bands, no outline anywhere. The seam does the work the box was doing, at
  a fraction of the weight; the icon's rounded tile went with it (the strip is already
  a fill). The pending band wears the same strip.
  The **hunk band is gone too**: no `@@ …` line (every row's gutter already carries the
  numbers, and the trailing context *is* the first row), no fill, no radius — a
  **hairline** with the actions over it, **Extend context left** (where the rows begin)
  and staging right. Extend is now a **quiet inline control**, not an outlined pill: it
  sits on every hunk of every diff, and a bordered button there is furniture between two
  rows of code. A hunk with no actions is the rule alone; the first hunk of a file drops
  even that. All diff surfaces, not just the PR one.
  *Files*: `src/ui/{diff_view,pull_requests_view}.rs`, `specs/git.md`,
  `specs/pull-requests.md`. *Tests*: the 2 column e2e now assert on the **measured band
  height** (`pr_review_band_sizes`) — diff rows are painted, not accessibility nodes, so
  a header-only band is what a folded one is. Gate green (2007).
  *Verified*: `verify-artifacts/shots/{pr_files,git_staging}.png`, both palettes.

- ☑ **T4 — Conversation layout, links, image viewer** (per the user, on the shipped
  surface, over several rounds). **Layout**: cards bounded at ~1200 with the prose at
  its ~900 measure inside them, a ~300 metadata rail (Reviewers · Checks · Labels) one
  ~32 gutter later, the pair **centered** like a forge's review page — anchored to
  opposite edges they read as two islands with a hole between them, which is what the
  user rejected twice. No rule between column and rail, and the author block over the
  body is **gone** (the surface header already names author, branches and age). The
  prose measure needed the galley laid out from the job: handed a bare `LayoutJob`,
  `Label` relayouts it at the `Ui`'s width and the bound is lost.
  **Ink**: body text at `text_primary` with **strong** on the medium face — carried by
  colour, everything not bold sat at `text_secondary` and read as disabled in dark mode.
  **Tables**: columns sized on what their content asks for (floored, capped, an image
  cell asking the image's share) and scaled to the width — evenly shared, a *Step*
  column of digits took the same quarter as the sentence beside it.
  **Esc cascade**: composer → open file → list → cockpit, one step per press, the key
  consumed at each stage. **Links** are clickable where they sit in the prose (hit-test
  on the laid-out galley, one box per wrapped row; the app owns the opening), and
  Bitbucket's `{: data-inline-card='' }` attribute run is stripped. **Images** open
  full-surface with zoom/pan; a Bitbucket repo download is fetched through
  `api.bitbucket.org` (the website host answers **401** — verified by curl).
  **Scroll bar**: the column's scroll area reaches into the gutter *and* is held open —
  `auto_shrink` defaults to `true`, which pulled the floating bar back onto the cards'
  border however far the rect reached. Two earlier fixes missed this and the user had
  to report it three times.
  *Files*: `src/ui/{pull_requests_view,diff_view}.rs`, `src/app/{mod,render}.rs`,
  `src/pull_requests/runner.rs`, `specs/pull-requests.md`. *Tests*: 9 UI e2e added
  (Esc at each stage, rail verdicts, image in a cell, link click, attribute strip,
  viewer open/close, table sizing, scroll-bar clearance — the last two checked
  non-vacant by reverting the fix), 1 unit (Bitbucket download URL). Gate green (2015).
  *Verified*: `verify-artifacts/shots/pr_detail.png`, plus the geometry measured off
  the accessibility tree. **Unverified**: the live Bitbucket image over the network,
  and the feel of zoom/pan on a real trackpad.

### Next actions (M-PR8)
- ☐ **Follow the scroll.** The rail highlights the *picked* file, not the one the
  column is scrolled to; making the highlight track the topmost visible band needs a
  rule for what a scroll does to the selection the toolbar's thread navigator writes.
- ☐ **Live verification.** The column was verified headless (UI e2e + shot); the real
  surface over a live forge PR is unverified here (no creds/network).

---

## ☑ Milestone — M-PR7 · Review surface: master-detail cleanup

Spec: [`specs/pull-requests.md`](../pull-requests.md) §9/§10/§11. A UX pass on the
review surface after M-PR6 shipped it: the changed-files list was drawn **twice on
the same screen** (rail + the centre's continuous bands) and **in every tab**, the
composer floated at the foot of a column it did not belong to, and two controls were
permanently inert. Counter: **6/6**.

**Locked decisions** (they *supersede* M-PR6 T4/T5):
the Files tab is **master-detail** — the rail is the only file list, the centre diffs
the selected row full height; the **Commits tab is cut** (the toolbar's commit-scope
dropdown already does the only thing it did); the composer moves into a **Finish
review popover** in the header; the **Graph ⇄ Files** toggle is removed rather than
shipped disabled.

- ☑ **T1 — Rail confined to Files, master-detail centre.** *(the master-detail half
  is superseded by M-PR8 T1: the centre is a continuous column again, the rail its
  table of contents. The rest of T1 — rail only in Files, no bands duplicating the
  list as a second picker — stands.)* `render_review` draws the
  rail only for `PrTab::Files`; `review_diff` is a toolbar + the ordinary `diff_view`
  card for the selected file (which owns its path/± header and its Close), plus a
  `diff_placeholder` for the nothing-selected / loading / error states. Deleted:
  `diff_file_band`, the bands column, `rail_view_toggle`, `segment_content`, and
  `diff_view_embedded` with its `embedded` plumbing (no caller left).
  *Files*: `src/ui/{diff_view,pull_requests_view}.rs`. *Tests*: 8 UI e2e updated (new `open_files`
  helper) + `gen_pr_files` shot.
- ☑ **T2 — Commits tab cut.** `PrTab` is `Conversation | Files`; `commits_tab` and
  `commit_row` deleted; `commits_dropdown` moved from the rail head into the Files
  toolbar and now takes a caller rect. *Files*: `src/ui/pull_requests_view.rs`.
  *Tests*: `clicking_a_commit_row_selects_that_commit` rewritten against the dropdown.
- ☑ **T3 — Composer → Finish review popover.** `finish_review_button` (outlined,
  badged with the draft count) opens `Popup::from_toggle_button_response` holding the
  verdict group, its caption, the summary field and Submit. The header's standalone
  verdict group and the rail footer are gone, as is `composer_height`. The verdict
  caption is **painted, not added**: a second node named after the verdict would make
  the accessibility tree ambiguous. *Files*: `src/ui/pull_requests_view.rs`.
  *Tests*: 2 UI e2e rewritten.
- ☑ **T4 — Redundancy pass.** One ± tally, in the Files toolbar (`N files +A −B`) —
  the rail band dropped its totals and ratio bar, which a usefully narrow rail could
  not fit anyway. **Hide tests** moved from the diff toolbar to the rail, next to
  **unread only**, as a shared `filter_chip`; both filter `review_file_list`.
  **Collapse all** deleted (the diff card's Close replaces it). The thread navigator
  hides below two threads and now *selects the file* carrying the thread. A hairline
  separates the read-only health cluster from the action icons.
  *Files*: `src/ui/pull_requests_view.rs`. *Tests*: 2 UI e2e rewritten.
- ☑ **T5 — Conversation tab → one conversation card** (`PR Conversation.dc.html`
  design canvas, imported via the `claude_design` MCP). The Conversation band and the
  **Inline comments** band are **one card**: `ConvThread` + `conversation_threads`
  build a single oldest-first thread list (PR-level comments nested by `parent_id`,
  then one thread per (file, anchor)), and `conversation_card` draws the head (title,
  **total** tally, boxed Oldest|Newest), a **Needs attention · N** section of raised
  blocks, the **Resolved** block, then the composer. Resolved threads fold into **one**
  collapsible block: a `N threads · M comments · K files` header over one row per
  thread (`path:line`, tally, elided excerpt, participant avatars, last activity),
  each opening in place to its snippet + comments + *Resolved · last reply …* note +
  Reply/Reopen. Composer rebuilt as a single object (field + *Markdown supported* ·
  **Comment** bar in one frame); the button now reads disabled while the draft is
  blank. Deleted: `inline_comments_section`, `inline_comment_card`,
  `resolved_header_row`, the per-file path headings.
  Deviations from the canvas, and why: **Reopen** keeps the shared `resolve_pill`
  label (the diff overlay uses the same control) instead of the canvas's *Unresolve*;
  the footer's note replaces *Resolved by X* — **no forge payload carries the
  resolver** (GitHub `isResolved` / Bitbucket `resolution` are booleans), and inventing
  one would misattribute; the Reply/Reopen pair stays left-aligned under the note
  rather than pushed right, which would have meant duplicating the shared reply-editor
  branch.
  *Files*: `src/ui/{pull_requests_view,detail}.rs` (`paint_author_avatar` extracted from
  `avatar` for the painted avatar stack), `specs/pull-requests.md` §11.
  *Tests*: 3 UI e2e rewritten (both kinds of thread in one card, the folded block's new
  labels, the loading gate). Real render verified headless via `headless-verify` on a
  7-comment fixture (1 open + 4 resolved threads over 4 files): 15/15 assertions,
  `verify-artifacts/20260805_153011_88881/{1-card,2-expanded,3-folded}.png`.
  Noted in passing (an egui_kittest quirk, not a helm bug): `Node::rect()` returns
  **physical** pixels while `click()` sends the position in points, so a kittest click
  misses by the `pixels_per_point` factor — drive click-based verifications at 1.0.
- ☑ **T5b — Pills and type scale** (per the user, on the shipped surface). The thread
  pills read as neither the canvas's nor the app's buttons: `pill_button` filled
  `bg_surface` at rest, which **disappears** against the raised blocks the redesign puts
  them on, at an 11pt label. Now **outlined** — no fill, `border_input` stroke,
  `text_primary` ink, 12pt **medium** label, 14pt glyph, 28pt tall — the shape the review
  header's *Finish review* / *Checkout* already wear, and the canvas's own outlined
  button. The hover wash to `hover_accent` is kept, so the agent pill keeps its hue.
  Applies to Reply / Resolve / Ask **everywhere** (the diff overlay included): one
  control, one look. Type scale raised to the canvas's steps, since the card's text was
  not legible at arm's length: `MD_TEXT_SIZE` 13.5 → **14**, `MD_CODE_SIZE` 12.5 → **13**
  (so the PR body follows), the snippet 11.5 → **12.5** mono (gutter char width with it),
  and a card-local scale — title **15**, author **13.5**, meta/mono **12.5** — replacing
  the browse list's 11–12pt metrics inside the card; the folded row grew 58 → 62pt to
  hold it. *Files*: `src/ui/{diff_view,detail,pull_requests_view}.rs`.
  *Verified*: gate green (1999), and the real render of the screenshot's own thread —
  `verify-artifacts/20260805_162200_21985/{1-open-thread,2-pill-hover}.png`.
- ☑ **T5c — Editors: padding, frame, concentric radii** (per the user, on the shipped
  surface). Two defects, one root cause each.
  **(1) The composer had no padding**: `TextEdit::margin` is **silently ignored** once a
  custom frame is passed — egui only honours it on a frame it builds itself
  (`text_edit/builder.rs:666`, `frame.unwrap_or_else(|| Frame::new().inner_margin(margin))`)
  — so the text sat flush against the border, above it at the top. The padding now rides on
  the passed frame (`Frame::NONE.inner_margin(…)`), and the bar's own paddings share the
  same `COMPOSER_PAD_X`, so all four sides agree.
  **(2) The reply editor was unstyled**: a bare `TextEdit` with two ~20px icon buttons
  (`✓` / `×`) floating under it. Rebuilt as the same **one framed object** as the composer
  — padded field, a full-strength hairline, an action bar with the *Enter to send* hint and
  **Cancel reply** / **Send reply** (accent-filled, greyed while the draft is blank, 28pt
  tall) — plus a real **focus ring**: the frame's stroke turns accent, read from
  `has_focus` *before* the field is added, since egui's own widget stroke is invisible on a
  frameless field. Hit areas go from ~20pt to 28pt tall.
  Also concentric radii, the reason the nesting read as flat: the card is 10 with 18pt of
  padding, so a block inside it is now **8** (`BLOCK_RADIUS`) and an input inside *that*
  **6** (`EDITOR_RADIUS`) — a nested surface no longer wears its parent's radius. And the
  bar rules use a full-strength `border_subtle` hairline: the list's `row_separator` is
  alpha'd for dense rows and vanished inside a framed input.
  *Files*: `src/ui/{diff_view,pull_requests_view}.rs`. *Tests*: gate green (1999; the
  editor's `Send reply` / `Cancel reply` labels are unchanged, so the 4 e2e driving them
  still pass). *Verified* on the real render, empty and typed:
  `verify-artifacts/20260805_171000_31007c/{1-composer,2-reply-empty,3-reply-typed}.png`.

### Next actions (M-PR7)
- ☐ **Rail path elision.** At a 300px rail, Flat rows still elide the *head* of the
  path (`sr…/DeliveryQueueStore.ts`). Tree view avoids it, but Flat is the default;
  the elision lives in the shared `file_list::file_row`, so changing it touches the
  git panel too.
- ☐ **Graph.** Unchanged from M-PR6: needs a language-aware import graph, not git data.

---

## ☑ Milestone — M-PR6 · PR cockpit → Tour-1 redesign

Spec: [`specs/pull-requests.md`](../pull-requests.md) §5/§10/§11 (reconciled to the
`Pull Request Cockpit.dc.html` design canvas, "Tour 1 — refonte Pull Request").
Rebuilds both cockpit surfaces: the **list** groups by actionability behind a
search + tabs header, and the **review surface** grows a full-width header with a
verdict cluster and Merge, a Conversation/Files/Commits tab bar, a **left** rail and
a continuous multi-file diff. Counter: **8/8**.

**Locked decisions** (they *supersede* M-PR4's, taken against the previous mockup):
**tabs are back** (Open · To review · Mine · Drafts) and so are **search** and the
**Filters / Priority** controls; the list groups by **what a PR waits on**, not by
role; **merging is in-app** (was §10 "opens the browser"); the rail moved
**right → left**. Kept from before: **EN labels** (the canvas is French — label
language stays frozen, design-system §7) and helm's **own palette tokens** (the
canvas carries the Directskills MUI palette, which is a different product).
**Cut, with reasons**: the canvas's **module graph** (no import graph behind it —
the toggle ships with Graph disabled) and its **Merged** tab (the fetch is
open-only, §1).

- ☑ **T1 — Domain: bands, tabs, search, stack flag.** `model::ActionGroup`
  (`WaitingOnMyReview` / `ReadyToMerge` / `WaitingOnAuthor` / `InReview` + `of`,
  first-match-wins), `ListTab` (+`accepts`), `matches_search`, `blocked_count`.
  A **fourth** band beyond the canvas's three: three cannot classify a PR that is
  merely awaiting a verdict without mislabelling it. *Files*:
  `src/pull_requests/model.rs`. *Tests*: 7 unit.
- ☑ **T2 — List → actionability bands.** Header band (title + search +
  Filters/Priority/Refresh), tab bar with counts, colored section headers over
  full-bleed rows, redesigned row (state icon, title + **Blocks N** flag, meta line,
  CI, tallies, avatar), inline **Merge** on ready-to-merge rows. Stacked-PR nesting
  preserved *within* a band. The M-PR4 card/column-table grammar is gone.
  *Files*: `src/ui/pull_requests_view.rs`. *Tests*: 5 UI e2e + `gen_pr_list` shot.
- ☑ **T3 — Row tallies from the forges.** `PullRequest.diffstat` (GitHub
  `additions`/`deletions` on `LIST_FIELDS`) and `comment_count` (Bitbucket
  `comment_count`). Each stays `None` on the forge that cannot serve it cheaply —
  `gh pr list --json comments` would pull every comment *body* of every PR, and a
  Bitbucket ± tally needs a `diffstat` request each. *Files*:
  `src/pull_requests/{model,github,bitbucket}.rs`.
- ☑ **T4 — Review surface: header, tabs, left rail.** Full-width `review_header`
  (Back · title · `#n` · health cluster · Open/Checkout · verdict group · Merge,
  then the identity line, then the tabs) replaces the in-center
  `review_detail_header`; `PrTab` dispatches the center; the rail moved to the left
  with a **Graph ⇄ Files** toggle (Graph disabled) and a compact commit-scope
  dropdown in place of the commit band. The composer's segmented verdict was
  **removed** — the header group is now the single verdict control, so a review
  still leaves the app from exactly one button. *Files*:
  `src/ui/pull_requests_view.rs`, `tests/shots_gen.rs`. *Tests*: 8 UI e2e updated
  to the new structure + `gen_pr_detail` shot.
  **Partly superseded by M-PR7 T2/T3/T4**: no Commits tab, no Graph toggle, and the
  verdict group moved from the header into the Finish-review popover.
- ☑ **T5 — Continuous diff + toolbar.** `diff_view_embedded` (no frame, no file
  header, no Close, horizontal-only scroll) lets a diff stack inside a caller's
  vertical scroll; the Files tab draws a toolbar (files/± tally, thread navigator,
  Hide tests, Collapse all) over a column of file bands with the open file expanded
  inline. Also fixed the *Files changed* band overlapping its chips on a narrow rail.
  *Files*: `src/ui/{diff_view,pull_requests_view}.rs`, `tests/shots_gen.rs`.
  *Tests*: 1 UI e2e + a new `gen_pr_files` shot.
  **Superseded by M-PR7 T1**: the bands duplicated the rail's list on the same
  screen. `diff_view_embedded` and the whole `embedded` mode were removed with them —
  `diff_view.rs` is back to a single card renderer.
- ☑ **T6 — Merge write path.** `github::merge_args` (`gh pr merge --merge`),
  `bitbucket::merge_url`/`merge_body` (`merge_commit`), `PrMergeRequest` +
  `PrPostKind::Merge` on the gated `PrPostRunner`, `Modal::MergePr` confirmation,
  and a success path that drops the merged PR's cached review, leaves the surface
  and re-lists. **No strategy picker**; the **source branch is kept** (helm may hold
  a worktree on it, §7). *Files*: `src/pull_requests/{github,bitbucket,runner}.rs`,
  `src/app/{mod,render}.rs`, `src/ui/pull_requests_view.rs`. *Tests*: 2 unit + 1 UI e2e.

### Next actions (M-PR6)
- ☑ **True simultaneous multi-file diff.** Dropped by M-PR7, **shipped by M-PR8**:
  `DiffViewState` is keyed per path and the Files tab is one continuous column.
- ☐ **Graph segment.** Needs an import graph (language-aware), not git data.

### Blockers / Open questions (M-PR6)
- **Live forge round-trips unverified** for merge (no creds/network here): the arg,
  URL and body builders are unit-tested, the `gh`/`curl` calls are not exercised.

---

## ☑ Milestone — M-Wall · Agents dashboard: the Terminals wall

Spec: [`specs/agents.md`](../agents.md) §5 (+ [`keybindings.md`](../keybindings.md) §2).
The dashboard's second view is no longer a column per worktree: a **header strip** of
chips (one per running agent, with its state indicator) over a **wall** of the mirrored
terminals picked from it — at most 4 — laid out by the terminal's own split tree, so its
seams resize and its tiles rearrange like a workspace tab's. Counter: **6/6**.

- ☑ **T1 — Domain `src/agents_wall.rs`.** `AgentWall<K>` (`MAX_SHOWN = 4`): `show`
  (splits the roomiest tile across its longer axis), `hide`, `toggle`, `retain`,
  `slot_of`/`key_of`, `focused`/`set_focus`, over `terminal::layout::Layout` (now
  `Clone`). Session state, not persisted. *Tests*: 14 unit (tile shapes for 1–4, cap
  refused, freed slot reused, focus handoff, prune).
- ☑ **T2 — View `src/ui/agents_view.rs`.** `AgentsViewMode::Terminals` (serde token
  `columns` kept), `WallView`, `render_terminals` = `agent_chips` (wrapped, scrolling,
  disabled past the cap) + `render_wall` via `terminal_tree`; `wall_tile` = status band
  (indicator, agent, `project · branch`, tab, caption, jump icon clear of the grip's
  corner) over the mirrored pane. `AgentsPageAction` gains `toggle` / `wall_rect` /
  `resize` / `drop`. The whole columns implementation, `TermView`, `AgentRow.stats` and
  `terminal_view_preview` are gone. *Tests*: `tests/it/ui_agents_view.rs` 22 (chips,
  toggle both ways, cap, mirrors, tile geometry, band/jump split, seam drag, grip drop).
- ☑ **T3 — App wiring.** `HelmApp::agents_wall` + `agents_wall_seeded`;
  `sync_agents_wall` (prune to live agents, seed the first frame of a visit, focus
  follows the selection), `toggle_wall_agent`, seam/drop applied to the wall's tree,
  `route_wall_keys` (focus + resize chords only). `Prefs.agents_column_width` dropped.
  *Tests*: `src/app/tests.rs` 4 (seed, emptied wall stays empty until the page is left,
  agent that stops loses its tile, chip toggle moves the selection).
- ☑ **T4 — Spec + README.** `agents.md` §5 rewritten, `keybindings.md` §2 (wall chords),
  README bullet + `specs/screenshots/agents-terminals.png` (regenerated,
  `gen_agents_terminals`).
- ☑ **T5 — Verification.** Gate green (`fmt`, `clippy --all-targets -D warnings`, 1987
  tests). Real app via `headless-verify`: `Cmd+Ctrl+0` → the `List | Terminals` switch,
  Terminals selected, page renders, no-agents empty state —
  `verify-artifacts/20260731_145554_38087/`. A **populated** wall cannot be driven in the
  real app (no agent process in a fixture, `caches.agents` is crate-private): covered by
  the 22 kittest e2e on `agents_page` + the wgpu shot of the real widgets.

### Next actions (M-Wall)
- Done. Deliberately out: persisting which agents are shown (session state by design),
  hover previews for the agents left off the wall, `Cmd+W` as "hide the active tile".
- ☑ **Post-M-Wall — the List view is gone.** The wall is the dashboard's only view: the
  `List | Terminals` switch (`ui::agents_view_switch`), `AgentsViewMode`,
  `Prefs.agents_view` and the whole master-detail cockpit (list cards, right terminal
  panel, `branch_chip`) are removed; the page reserves the titlebar and starts at the
  chip strip. `AgentRow.worktree_id`, which only the old views read, goes with them. `specs/agents.md` §5 + README + `agents-terminals.png` follow;
  `agents-list.png` dropped.
- ☑ **Post-M-Wall — the wall's shot moves.** `gen_agents_wall_frames` renders one frame
  per `WALL_BEATS` entry (empty → 3 tiles → seam dragged) plus the `frames.txt` the
  encoder reads; `specs/screenshots/agents-wall.gif` (1.5 MB) replaces
  `agents-terminals.png` in the README, `gen_agents_terminals` with it. Encoder command
  in `specs/screenshots/README.md`.
- ☑ **Post-M-Wall — the chip strip groups by project.** One **cluster per project**
  (`project_groups`, runs of rows sharing a repo): its title — the sidebar's hue-tinted
  folder box + name — **over** the row of its chips, which drop the repeated project and
  spend the room on **branch over tab**, one label per line. Identical
  project/branch/tab agents take a `#n` in workspace order (`duplicate_ordinals` /
  `tab_label`), worn by both the chip and its wall band. The strip is now **one row**
  scrolling **sideways** (fixed height, `CHIP_STRIP_MAX_ROWS` gone): floating scrollbar,
  scrolled edges fading into the canvas, and the title of the cluster scrolled into
  **pins** at the strip's left edge. `specs/agents.md` §5 follows. *Tests*: 3 new
  `tests/it/ui_agents_view.rs` (18 total) + 2 unit; gate green (`fmt`, `clippy
  --all-targets -D warnings`, 2020 tests).
- ☑ **Post-M-Wall — the wall has four pages.** `AgentWallPages<K>` (`PAGES = 4`) holds
  one `AgentWall` per page + the active index (`active`/`active_mut`, `page`, `open`,
  `counts`, `all_mut`); `HelmApp::agents_wall` becomes it, `sync_agents_wall` prunes
  **every** page and seeds/focuses only the one on screen, `open_wall_page` moves the
  selection onto what the page it opens shows. The view gains a discreet **pager** over
  the chip strip (`wall_pager` / `pager_button`, `WallView.page` + `page_counts`,
  `AgentsPageAction.page`): filled on screen, outlined when the page holds terminals,
  bare when empty. The 4-terminal cap is per page (blocked chip's hover says so).
  `specs/agents.md` §5 follows. *Tests*: 3 unit + 2 `src/app/tests.rs` + 1 kittest
  (19 in `ui_agents_view.rs`); gate green (`fmt`, `clippy --all-targets -D warnings`,
  2070 tests) + `gen_agents_wall_frames` re-rendered.
- ☑ **Post-M-Wall — the pager rides the title row.** Its own 30px row above the strip was
  30px of header for four 20px buttons, over a title band this page leaves empty: the
  pager moves into it (`agents_page` gains `workspace_shown`, `PAGER_ROW_H` gone), header
  157 → 127px. With the workspace sidebar hidden it steps clear of the traffic lights and
  the sidebar toggle — the rule the branch reminder already used, extracted as
  `ui::titlebar_content_inset`. *Tests*: 1 kittest (20 in `ui_agents_view.rs`, the shifted
  pager); gate green (`fmt`, `clippy --all-targets -D warnings`, 2075 tests) +
  `gen_agents_wall_frames` re-rendered.

---

## ☑ Milestone — M-Edit · Edit the file from the diff

Spec: [`specs/git.md`](../git.md) §4 (+ [`keybindings.md`](../keybindings.md) §3,
[`design-system.md`](../design-system.md) §4). A click in the diff content puts a
caret on the line; the buffer reaches the working tree on exit and on idle typing,
with no save control. Counter: **8/8**.

- ☑ **T1 — Spec.** `git.md` §4 (inline editing, section-of-origin staging rule,
  non-editable list, edit mechanism), §7 (diff poll suspended while editing), §8
  (buffer never clobbered by a reload); `keybindings.md` §3/§4/§6;
  `design-system.md` §4 (*Inline code editor*) + cursor rule.
  *Files*: `specs/{git,keybindings,design-system}.md`.
- ☑ **T2 — Domain `src/git/edit.rs`.** `EditError`, `editable`, `write_range`:
  workdir containment, symlink / non-regular / NUL / non-UTF-8 / oversize refusal,
  byte-exact `file[range] == original` precondition, line terminator + final
  newline preserved (`conflict::LineEnding`), atomic temp + `rename` keeping the
  original permissions.
  *Files*: `src/git/edit.rs`, `src/git/mod.rs`. *Tests*: unit (splice, EOL, final
  newline, divergence) + `tests/it/git_edit_e2e.rs` (real repo: CRLF, no final
  newline, divergence refused, symlink, binary, perms kept, oversize).
- ☑ **T3 — Worker command.** `GitCommand::EditFile { path, range, original,
  replacement, stage_after }` (mutation answered by its own `GitResult::Edit`,
  `ResultKind::Edit`, never gated by staleness); `edit::flush` = precondition read
  **before** the write, then `write_range`, then the file-level stage;
  `Landing::{Unstaged, Staged, NotStaged(reason)}`; `on_edit` toasts the landing /
  the failure and re-requests status + open diff. `FileDiff::editable` surfaced by
  `diff::file_diff` so the click needs no disk access.
  *Files*: `src/git/{edit,worker,diff}.rs`, `src/app/{mod,git_session}.rs`. *Tests*:
  `tests/it/git_edit_e2e.rs` (unstaged / staged+stage / precondition lost ⇒ written
  unstaged / anchor lost stages nothing / 2 worker round-trips),
  `tests/it/git_diff_e2e.rs` (`editable` carried), `src/app/tests.rs` (toast +
  refresh).
- ☑ **T4 — Inline editor rendering.** `DiffViewState::inline_edit` +
  `InlineEdit { hunk, range, original, buffer }`; the hunk's rows swapped for a
  `TextEdit` (`Frame::NONE`, `line_height` + `valign: Center` ⇒ same 17 px band,
  `IncrementalHighlighter` for the buffer's colours), accent bar, dimmed `~` sign
  column, gutter renumbered off the laid-out galley. Entry: `row_zone` splits each
  row into **number strip** (the line pick, moved there) and **content** (a plain
  click ⇒ caret at that column, `Cmd+E` on the hovered row); `edit_anchor` widens
  the window with the displayed extended context; `Esc` leaves the editor first.
  *Files*: `src/ui/diff_view.rs`, `tests/shots_gen.rs`. *Tests*:
  `tests/it/ui_diff_view.rs` (caret from a click proven by the typed character,
  non-editable no-op, content x + row band unchanged, `Cmd+E`, `Esc`, number-strip
  pick) + the 4 row-click tests retargeted to the strip (`numbers_x_offset`).
- ☑ **T4b — Review fixes (blockers before T5).** Review of T2/T3/T4 found 9 items;
  the 4 that would corrupt or misdirect a write once T5 wires it, fixed here.
  (1) egui keys the undo history on the widget id, shared by every hunk, so one
  `Cmd+Z` in a freshly opened editor restored the *previous* hunk's buffer (proven:
  `hunk=1 range=4..6 buffer="AAA\ntwo"`) ⇒ `clear_undoer()` when the caret is placed.
  (2) `editable_here` ignored the diff source, so the **Staged** side offered a caret
  on a file present in both sections, seeded from the index blob ⇒ gated on
  `edit::stage_refusal` (now `pub`), the rule the worker already re-checks.
  (3) `reconcile` guarded the selection and the armed hunk modal but not the editor ⇒
  `reconcile_inline_edit` drops it when the path, the anchored lines, or the hunk at
  that index moved. (4) `InlineEdit` carried no path ⇒ added, and a surface that
  stops being writable (file switch ⇒ frozen) leaves the editor.
  Plus, per the user: `Cmd+S` **leaves** the editor like a click elsewhere, and
  leaving on blur is now real (egui surrenders the buffer's focus on any outside
  press) — every exit funnels through `leave_inline_edit`, where T5 hangs the write.
  *Files*: `src/git/{edit,diff}.rs`, `src/ui/diff_view.rs`, `specs/{git,keybindings}.md`.
  *Tests*: `tests/it/ui_diff_view.rs` (fresh undo history, undo still works, `Cmd+S`,
  click outside, reload renumbered / rewritten / other file / untouched, frozen
  surface), `tests/it/git_diff_e2e.rs` (staged side editable only while index ==
  working tree).
- ☑ **T5 — Autosave + guards.** `edit::EditRequest` (path + range + original +
  buffer + `stage_after` + `force`) travels `GitIntent::FlushEdit` → `EditFile` and
  **rides back** on `GitResult::Edit`, so a reply needs no app-side bookkeeping to be
  actionable. `leave_inline_edit` emits the write on every exit (`Esc`, `Cmd+S`, blur,
  another hunk's content, a surface that stops being writable ⇒ file switch) and
  `idle_edit_write` after **800 ms** without a keystroke (`request_repaint_after` makes
  the deadline arrive — **since removed**, see *Next actions*: `Esc` is a rollback), each
  write recorded in `InlineEdit::flushed` so nothing is
  written twice; `edit_written` re-anchors the open editor on what landed. Diff poll
  suspended and `on_edit`'s reload skipped while an editor is open (git.md §7).
  `EditError::Diverged` ⇒ `DiffViewState::diverged` band: *Reload* (drops the buffer,
  re-reads the file) / *Overwrite* (same request, `force`). `GitPanelState.inline_editing`
  disarms `↑`/`↓` and `Cmd+Enter`. `Cmd+E` where no caret can open ⇒
  `GitIntent::EditRefused` ⇒ toast with the reason the app can name (Staged side of a
  file that also has unstaged changes) carrying **Open in editor** — hence
  `ToastAction::{InstallUpdate, OpenInEditor}`, `toast_overlay` returning the deed.
  *Files*: `src/git/{edit,worker}.rs`, `src/ui/{diff_view,git_panel,toast}.rs`,
  `src/app/{render,git_session,keys,mod}.rs`. *Tests*: `src/ui/diff_view.rs` (idle
  deadline, re-anchor, stale reply), `tests/it/ui_diff_view.rs` (12: `Cmd+S` / `Esc` /
  blur / hunk switch write the buffer, an untouched one writes nothing, idle write with
  the editor still open, staged side asks for its stage, *Overwrite* / *Reload*,
  refusal), `tests/it/ui_git_panel.rs` (arrows + `Cmd+Enter` disarmed, each with its
  armed control), `src/app/tests.rs` (poll frozen then resumed, divergence notice).
- ☑ **T6 — Verification.** `headless-verify` on the real app (`Harness::new_eframe`
  + `HelmApp::with_workspace`, real git fixture): *Toggle git sidebar* → unstaged file
  row → plain click in the content column (caret) → type `Z` → `Esc`. The working tree
  reads `alpha\nBRAVOZ\ncharlie\ndelta\n` and the diff comes back with `+ BRAVOZ`
  under its Stage/Discard hunk buttons. **No metric shift**, asserted not just
  captured: the four row rects and the hunk-header rect after the recompose are
  **equal** to the ones read before the caret appeared (the header is also re-checked
  while the buffer is open). Evidence:
  `verify-artifacts/20260730_215242_70904/{1-before,2-typed,3-after}.png`.
  The T5 run additionally proved the idle autosave alone (no exit gesture) landing on
  disk with the editor still open: `verify-artifacts/20260730_211630_99151/`.
- ⏭ **T7 — Deferred.** Whole-file editing (same `write_range`, full range),
  auto-indent on `Enter`, several editors at once, *Save & next hunk*.

### Next actions (M-Edit)
- Milestone closed, and every follow-up it left open is fixed.
- ☑ **`Esc` = rollback** (per the user): the buffer is dropped and nothing is written
  (`cancel_inline_edit`), and the **800 ms idle write is gone** — an open buffer only
  reaches the working tree on an exit that keeps it (`Cmd+S`, click elsewhere, teardown
  flush), which is what makes the rollback exact. Hint: *"Saved when you leave the editor
  · Esc discards"*. `git.md` §4 + `keybindings.md` §3 updated. *Tests*:
  `src/ui/diff_view.rs` (leave writes once, `Esc` drops the buffer and its divergence
  notice, re-anchor), `tests/it/ui_diff_view.rs` (`Esc` writes nothing, an idle pause
  writes nothing, `Cmd+S` still saves). Verified on the real app: caret → `ZZ` → 3 s idle
  (disk untouched) → `Esc` (disk untouched, diff back to `+ BRAVO`) → control `Cmd+S`
  landing `+ QQBRAVO` — `verify-artifacts/20260731_122312_2624/`.
- ☑ The five follow-ups the T4b review left open are fixed (see the two commits after
  T6): **(5)** a hunk that cannot back a buffer (only deletions, or past
  `MAX_EDIT_LINES`) now answers `Cmd+E` with its reason — `CaretOffer` per hunk,
  `EditRefusal` on the intent — instead of a click and a shortcut that did nothing;
  **(6)** the splice addresses the range by byte offset and copies the rest verbatim, so
  a **mixed**-ending file is no longer renormalised whole; **(7)** an emptied buffer
  deletes its range instead of leaving a blank line; **(8)** `editable` judges the bytes
  `file_diff` already read, instead of a second full read of the file on every poll;
  **(9)** the accent bar is painted off the laid-out galley, so it covers the row a
  newline adds on the frame it is typed (verified before/after:
  `verify-artifacts/20260730_221725_36018/`), and `keybindings.md` no longer promises
  word/line selection where the first click opens the buffer.
- ☑ The teardown flush T5 left open: a diff dropped without another render — a
  **keyboard** repo switch (`Cmd+1..9`, `self.diff = None` in `sync_git_session`), a
  worktree open, a failed reload — used to lose up to 800 ms of typing.
  `DiffState::pending_edit` → `GitSession::flush_open_edit` sends `EditFile` **before**
  the old session is parked, so the write still reaches that repo's own worker: the run
  loop applies queued **mutations** even once cancelled, and `Drop` joins the thread
  while one is pending. The fix uncovered a real bug on exactly that path — the
  abandoned-session branch routed `EditFile` through `mutate`, hitting its
  `unreachable!` and killing the worker thread, buffer included; `mutate_with_lock` now
  runs the save itself. *Tests*: `src/app/tests.rs` (two real repos, a switch through
  `sync_git_session`), `tests/it/git_worker_e2e.rs` (`drop_applies_a_queued_inline_save`).
- ☑ An **untracked** file's diff is editable too (it never was: `file_diff` returns early
  through `untracked_file_diff`, which never computed `editable`). Its additions *are*
  the working tree, so it takes a caret like any other working-tree file — `git.md` §4
  now says so. Verified end to end on the real app: caret on a never-staged file,
  `Cmd+S`, `alpha\nbravo!\n` read back off disk, and the recomposed diff returning
  `+ bravo!` still at `+2 −0` —
  `verify-artifacts/20260730_224023_58342/{1-untracked-diff,2-caret-and-save,3-after}.png`.
- Resolved (was noted while verifying T4 as "no click inside the git panel registers"
  in the headless app harness): the panel is **hidden** in a fresh profile — clicking
  *Toggle git sidebar* first makes the file row, the diff and the caret all drivable
  through `Harness::new_eframe` + `HelmApp::with_workspace`. T5 was verified that way
  end to end (autosave landing on disk with no exit gesture).

---

## ☑ Milestone — M-CLI · `helm <path>` from a terminal or another app

Spec: [`specs/cli.md`](../cli.md). One binary, argv-dispatched; the CLI resolves the
path and hands it to the running instance through the `helm://` scheme. Counter: **4/4**.

- ☑ **T1 — CLI mode.** `src/cli.rs`: `parse` (argv ⇒ `Args`), `execute`,
  `resolve_target` (canonicalize → `discover` → refuse bare/non-UTF-8),
  `open_url`/`target_from_url` (+ percent codec), `main.rs` dispatch.
  *Files*: `src/cli.rs`, `src/main.rs`, `src/lib.rs`. *Tests*: 12 unit (parse,
  URL round-trip), 5 business e2e (root / subdir / worktree / bare / non-git).
- ☑ **T2 — URL delivery.** `CFBundleURLTypes` in `scripts/bundle.sh`;
  `app::url_scheme` (kAEGetURL handler on `NSAppleEventManager`, pending buffer +
  repaint); `--open-url` GUI flag; drained at the top of `ui()`.
  *Files*: `scripts/bundle.sh`, `src/app/url_scheme.rs`, `src/app/mod.rs`, `Cargo.toml`.
- ☑ **T3 — Target application.** `app::activate_target`: group import when unknown,
  `reveal_row` (unhide + unfold), `set_active`; app side sets `Page::Main` +
  `CentralMode::Terminal`, persists, toasts on refusal.
  *Files*: `src/app/mod.rs`. *Tests*: 4 business e2e (import / reveal / late worktree /
  refusal leaves the workspace untouched) + 2 in-crate (leaves Preferences for the
  terminal; a refusal moves nothing).
- ☑ **T4 — Single instance + install.** `flock` on `instance.lock` in `app::run`
  (busy ⇒ raise + exit 0); `shell_command_state`/`install_shell_command` and the
  *Preferences › Terminal › Shell command* row.
  *Files*: `src/cli.rs`, `src/app/{mod,render}.rs`, `src/ui/preferences.rs`.

### Next actions (M-CLI)
- **M-CLI complete** (4/4). The `kAEGetURL` delivery path is verified on a
  bundled winit app (throwaway probe, own scheme): the handler installed before
  the event loop survives AppKit's launch and fires cold *and* warm. Remaining
  manual check: the same on **helm's own** bundle (`scripts/bundle.sh`, then
  `helm .` with the app running and stopped) — end to end, toast included.

---

## ☑ Milestone — M-GitHard · Git actions hardening

Spec: [`specs/git.md`](../git.md) + [`specs/conflicts.md`](../conflicts.md) +
[`specs/worktrees.md`](../worktrees.md). Audit of every Git write path (staging,
discard, commit, sync, branch/tag/stash, rebase/conflicts, graph, worktrees, worker
threading, panel/diff UI) followed by an adversarial **review pass** (T0) that
confirmed each finding against the specs, `git log` and the test suite. Goal: **no Git
action acts on a target the user did not point at, and none silently corrupts or drops
work**. Counter: **38/38**.

- ☑ **T0 — Review pass.** 35 findings triaged against specs + history + tests:
  **28 to fix** (8 re-scoped by the review), **4 closed** (T8, T10, T20, T23) plus
  3 nits closed inside T35. Verdicts inlined per task.

### Lot A — cross-repo safety & destructive gating

- ☑ **T1 — Git session keyed by repo identity.** `sync_git_session` gates on the
  workspace **index** (`app/mod.rs:795`) while `Workspace::remove` reassigns `active`
  to the same index now holding another repo (`workspace.rs:645-656`) ⇒ the panel
  reads/writes the removed repo. The reorder path already carries a manual
  `git.index = active` fixup (`render.rs:2456`); `remove` and the 5 s
  `sync_workspace_groups` got none. Keying on `RepoKey` removes the fixup and the
  spurious respawn that drops diff/branch-editor/rebase/conflict state.
  *Files*: `src/app/mod.rs`, `src/app/render.rs`.
- ☑ **T2 — Discard/stash arming cleared on repo switch.** `park_active_session`
  (`mod.rs:766-783`) parks only the commit draft; `Ctrl+Tab` is routed with no modal
  gate (`keys.rs:307`) so an armed confirm re-renders and fires into the **new**
  session (`git_panel.rs:1524`). Worst case `DiscardTarget::All` ⇒ unconditional
  `DiscardAll` on the wrong repo. Scope: clear `pending_discard`, `pending_stash`,
  `marked_files`, `selection_anchor`, `selected_file`; **collapsed-dirs sets are not
  worth parking** (review). *Files*: `src/app/mod.rs`, `src/ui/git_panel.rs`.
- ☑ **T3 — Destructive modals + graph menu dropped on repo switch.** Modals carry a
  name/oid and resolve `self.git` at confirm time (`render.rs:2674-2760`). `ForcePush`
  carries **no branch at all** ⇒ force-pushes the new repo's current branch; `DeleteBranch`/
  `DeleteTag`/`AbortOp` act by name. Oid-addressed `DropStash`/`ResetHard` degrade to a
  clean "not found" — not part of the fix. Chip menu is global egui state
  (`graph_view.rs:746`, `:931`). Cheapest: stamp the modal with its `RepoKey`.
  *Files*: `src/app/mod.rs`, `src/app/render.rs`, `src/ui/graph_view.rs`.
- ☑ **T4 — Inherited diff carries no staging affordance.** The render path destructures
  `DiffState` without `inherited` (`render.rs:1206`), which is read only in the two
  error handlers (`git_session.rs:575`, `:752`); the header shows file A while
  `overlay_or_command` joins the intent to `path` = B (`keys.rs:52-70`). The window is a
  full sequential-worker round-trip, so it is clickable. Keep rendering the frozen
  content, suppress the granular intents. *Files*: `src/app/render.rs`,
  `src/app/keys.rs`, `src/app/git_session.rs`.
- ☑ **T5 — Discard-hunk confirmation invalidated by a diff reload.** The modal stores
  `{path, hunk}` (`render.rs:2152`) while the 1 s poll swaps `loaded`
  (`git_session.rs:227`). `DiffViewState::reconcile` already has the equivalent guard
  one level down (`diff_view.rs:184`, banner `:797`). Minimal fix: drop a pending
  `Modal::DiscardHunk` when `adopt` replaces `loaded` for that path — no content
  re-matching. *Files*: `src/app/git_session.rs`, `src/app/render.rs`.
- ☑ **T6 — Reset refused mid-operation + `ORIG_HEAD`.** ⚠ **re-scoped**: the rebase
  scenario is unreachable — a conflicted rebase detaches HEAD and the "Reset `<branch>`
  to here" section is only built for a named HEAD (`graph_view.rs:686`, `:1352`). What
  is reachable: **merge / cherry-pick / revert** conflicts keep HEAD on a branch, and a
  libgit2 Mixed/Hard reset then wipes `MERGE_HEAD`+`MERGE_MSG` (measured; Soft is
  refused by libgit2 itself) ⇒ `git merge --abort` dead. Plus libgit2 never writes
  `ORIG_HEAD` (recovery still possible via the HEAD reflog). Gate on `repo.state()` in
  `branch::reset`, matching `commit.rs:2` / `sync.rs:154`.
  *Files*: `src/git/branch.rs`, `src/ui/graph_view.rs`, `src/app/render.rs`.
- ☑ **T7 — Worktree delete warns about ignored files.** ⚠ **re-scoped**: the current
  behaviour matches two locked decisions — `worktrees.md:207` ("clean ⇒ immediate
  deletion, no confirmation") and `git.md:64` ("ignored files: not listed") — and
  mirrors `git worktree remove`. But `prune(working_tree(true))` → `rmdir_r` takes the
  `.env` with it, and the post-create-script flow (`worktrees.md:195`) makes that the
  normal case. Fix = surface it (count ignored, warn/confirm), **not** treat clean as
  dirty. *Files*: `src/git/worktree.rs`, `src/ui/repo_sidebar.rs`.
- ⏭ **T8 — AI rebase backup ref + outcome verification.** Closed, then moot: the
  feature was removed in v3.3.0.
- ☑ **T9 — Bulk ops never abort half-way, and a failed mutation never leaks into the
  next commit.** 🔴 most severe of the lot. A plain nested clone is reported as one
  untracked entry `vendor/` — `nested_in_workdir` only collects `repo.worktrees()`
  (`worktree.rs:140`) so neither filter catches it. Measured: `index.add_path("vendor/")`
  ⇒ `stage_all` `?`-exits (`stage.rs:91`) before `index.write()` (`:109`);
  `remove_file("vendor/")` ⇒ `discard_all` `?`-exits (`discard.rs:43`) before the
  restore checkout (`:60`), after having already deleted the untracked files it walked.
  Then the corruption vector: the worker holds one long-lived `Repository`
  (`worker.rs:513`) and `fresh_index`'s `index.read(false)` is a no-op because the
  on-disk index never changed (`stage.rs:11`) ⇒ `commit`'s `write_tree` ships the
  in-memory phantom entries (measured). Fix = collect errors instead of `?` in both
  loops **and** make `fresh_index` re-read unconditionally.
  *Files*: `src/git/stage.rs`, `src/git/discard.rs`.
- ⏭ **T10 — Conflicted rows read-only.** Closed as invalid: `git_panel.rs:2020` returns
  **before** the Stage/Discard pill block on `entry.kind == Conflicted` (not on
  `repo.state()`), conflicted entries are excluded from `openable_files` (`:1834`), and
  `stage_all`/`discard_all` skip `CONFLICTED`. The genuine residue is tracked as T36.

### Lot B — Git correctness

- ☑ **T11 — Hunk/line staging keeps raw bytes.** Reproduced: latin-1 line → index blob
  `… 63 EF BF BD 64 …`, `apply` returns `Ok`, silent corruption; libgit2 does not flag
  the delta binary so the Stage-hunk/Stage-lines pills reach it.
  `diff.rs:432` `from_utf8_lossy` → `stage.rs:410` `body.push_str`. ⚠ **fix re-shaped**:
  `content` is display-only elsewhere (`diff_view.rs`, `syntax_highlight.rs`,
  `pull_requests_view.rs`), and adding `raw: Vec<u8>` to `DiffLine` would double a cache
  holding up to `MAX_DIFF_BYTES` per entry — instead re-derive the raw line bytes from
  `git2::Patch` inside the staging path and return `Vec<u8>` from `render_hunk_patch`
  (`from_buffer` already takes `&[u8]`). Must land with T12 so line indices stay
  aligned. *Files*: `src/git/diff.rs`, `src/git/stage.rs`.
- ☑ **T12 — `*_EOFNL` are markers, not lines.** Worse than filed: 2 of the 3 shapes make
  granular staging **fail outright** (`invalid patch hunk at line 9`), so every hunk
  touching the tail of a no-final-newline file is unstageable. `line_origin`
  (`diff.rs:469`) types the marker as real content, `push_line` then emits it twice, and
  `+N −M` is off by one (`diff_view.rs:548`). The test
  `line_origin_maps_eofnl_variants_to_base_kinds` (`diff.rs:480`) **asserts the bug** and
  must flip. One-line fix verified: `None` for the three variants ⇒ all 3 shapes apply
  with byte-identical blobs. *Files*: `src/git/diff.rs`, `src/git/stage.rs`.
- ⏭ **T13 — Commit/amend honour signing (+ hooks).** Deferred (D-2026-07-21): the fix
  hinges on routing the commit write through the `git` CLI, which blocks the sequential
  worker on slow hooks and collides with the 120 s SIGKILL (T32); revisit as its own
  decision. ⚠ **re-scoped**: the "rebase and
  cherry-pick already run hooks" premise is **false** — measured with `core.hooksPath`,
  only `git commit` runs `pre-commit`/`commit-msg`; the comment at `sync.rs:219`
  claiming otherwise is wrong and should be fixed with this task. **Signing is a real
  inconsistency**: cherry-pick/rebase do invoke gpg under `commit.gpgsign=true`, while
  `commit.rs:31` never does (= `proposals.md` P20, itself flagged "correctness bug, not
  a feature" — this task *is* its promotion). Risks to weigh before routing the write
  through the CLI: a slow hook blocks the sequential worker (`worker.rs:505`) and gets
  SIGKILLed at 120 s (`cli.rs:9`, see T32); `Stdio::null()` + `GIT_TERMINAL_PROMPT=0`
  block TTY pinentry; `architecture.md:53,152` list commit under `git2`. Verified safe:
  `amend_message` maps cleanly to `git commit --amend --only -m` (tree/author preserved,
  committer refreshed, unrelated staged files untouched). Keep the libgit2 pre-flight
  guards so `git_commit_e2e` stays green; `message_prettify` is cosmetic (only the
  missing trailing `\n`). *Files*: `src/git/commit.rs`, `src/git/cli.rs`, `src/git/sync.rs`.
- ☑ **T14 — Pull (ff) does not rebase.** Verified on git 2.55: with `pull.rebase=true`,
  `git pull --ff` rebases and rewrites the local oid. `sync.rs:621` emits `--ff` for the
  entry `git.md:707` names "Pull (fast-forward if possible)" and makes the default
  (`:723`) ⇒ the default button silently rewrites history. `--ff-only` is unaffected.
  One line: `--no-rebase --ff`. *Files*: `src/git/sync.rs`.
- ☑ **T15 — `--force-with-lease` pinned to the displayed oid.** The bare lease
  (`sync.rs:531`) compares against a remote-tracking ref that helm itself refreshes
  every 10 s (`worker.rs:886`) ⇒ it can never refuse; `SyncError::StaleInfo` and its
  toast (`graph_toolbar.rs:930`) were designed for a refusal that never fires, and
  `git.md:748` states the contract it breaks. The snapshot carries `upstream_oid`,
  the modal is armed with it (`Modal::ForcePush { branch, remote, lease }`) and
  `force_push` emits `--force-with-lease=refs/heads/<branch>:<lease>`; it also refuses
  when HEAD left the armed branch. `git.md` §10 rewritten to state the pinned contract.
  *Files*: `src/git/sync.rs`, `src/git/worker.rs`, `src/app/git_session.rs`,
  `src/app/mod.rs`, `src/app/render.rs`, `src/ui/graph_toolbar.rs`, `specs/git.md`.
- ☑ **T16 — Interactive reword targets its own commit.** Reproduced: `pick` + independent
  `exec git commit --amend -F` (`sync.rs:414`); the pick conflicts, the user follows
  git's own `--skip` hint (and `sync.rs:391` explicitly designs for continuing from the
  terminal) ⇒ the message lands on the replayed onto-branch commit, "Successfully
  rebased". Fixed: the `exec` is guarded on the original message
  (`test "$(git log -1 --format=%B)" = "$(git log -1 --format=%B <oid>)"`) — mismatch ⇒
  stderr note + non-zero exit, the rebase stops instead of rewording the commit below.
  `git.md` §9 states the guard. *Files*: `src/git/sync.rs`, `specs/git.md`.
- ☑ **T17 — Push tag fully qualified.** ⚠ **downgraded to consistency**: git *refuses*
  the ambiguous refspec (`src refspec v9 matches more than one`), so the remote is never
  wrongly written — only a confusing toast, plus a very narrow race if the tag is
  deleted between click and execution. `push_tag` now emits `refs/tags/{name}`, symmetric
  with `delete_remote_tag`; `git.md` §9 states the qualified form. *Files*:
  `src/git/sync.rs`, `specs/git.md`.

### Lot C — fidelity

- ☑ **T18 — Renames diff and count as renames.** `source_diff` keeps its single-path
  pathspec on the fast path and, only when the delta comes back unpaired
  (`Untracked`/`Added`), re-diffs with `status::rename_old_path`'s old path in the
  pathspec then `find_similar` — the old side has to be *in* the diff before it can be
  paired. `hunk_line_bytes` shares `source_diff`, so both stay on the same hunk
  sequence. `status::find_renames` gains `for_untracked` (what libgit2's own status pass
  sets), fixing `+<whole file> −0` on an unstaged rename. Fallout fixed in the same
  breath: the filtered patch of a rename target absent from the index now carries
  `similarity index` + `rename from`/`rename to` instead of `new file mode`, which
  libgit2 applies as a `RENAMED` delta (a `/dev/null` header rejected the hunk's context
  lines). Tests: 2 diff e2e + 2 status e2e + 2 stage e2e. A **pure** rename now shows
  *No changes* (0 hunks, 0/0) like `git diff` does. *Files*: `src/git/diff.rs`,
  `src/git/status.rs`, `src/git/stage.rs`.
- ☑ **T19 — Symlinks staged by `symlink_metadata`.** `.exists()` follows the link
  (`stage.rs:20`) ⇒ repointing a symlink at a not-yet-created target stages its
  **deletion**; `stage_all` is immune (it switches on the delta status), so per-file
  Stage and Stage All disagree on the same row. Nothing in specs/tests covers symlinks.
  *Files*: `src/git/stage.rs`.
- ⏭ **T20 — Submodules.** Closed: acknowledged backlog item `proposals.md:203` ("**P29 —
  Submodule status** — niche; only if a target repo needs it"). `exclude_submodules(true)`
  is consistent across `is_dirty` and `work_statuses` (`status.rs:209`, `:222`) so no
  write path can act on a submodule — invisibility only, no corruption. Action: one line
  in `git.md` §2 next to "Ignored files: not listed", pointing at P29.
- ☑ **T21 — Conflict resolve preserves line endings.** `parse_regions` iterates
  `text.lines()` (`conflict.rs:304`, drops `\r`), `compose_string` rejoins on `"\n"` and
  force-appends `'\n'` (`conflict_view.rs:354`) while `conflicts.md:156` says "Save
  writes the buffer verbatim". Compounded: `resolve_file` uses `std::fs::write`
  (`conflict.rs:119`), bypassing git's smudge filters, so an `eol=crlf` repo is
  normalized too. No test locks LF normalization. Detect the terminator from the
  ours/theirs blob at reconstruction and re-apply at compose time.
  *Files*: `src/git/conflict.rs`, `src/ui/conflict_view.rs`.
- ☑ **T22 — `resolve_file_side` reads a fresh index.** Only index access in the module
  that skips the refresh (`conflict.rs:144` vs `:58`, `:87`, `:116`, `:152`), violating
  the invariant documented at `stage.rs:6-10`. Window bounded by the 1 s poll; can write
  a stale side's blob over a file already resolved in a terminal pane. Take
  `stage::fresh_index` once at `:144` and drop the second open at `:152`.
  *Files*: `src/git/conflict.rs`.
- ⏭ **T23 — Conflict markers block Continue.** Closed: `conflicts.md:72-74` locks the
  behaviour verbatim ("**Mark All Resolved** — stages every conflicted file **as-is**
  … without opening the editor"), the code matches exactly (`git_panel.rs:445`), the
  *editor* path is guarded as specified (`conflict_view.rs:349`), and core git behaves
  the same. If anything changes it is the spec (a marker warning in §2), not the code.
- ☑ **T24 — Disk-divergence notice wired.** `flag_disk_divergence`
  (`conflict_view.rs:255`) has **zero callers** ⇒ `whole_override` is dead code
  (`:1449`, `:1469`) and `conflicts.md:178-181` (present tense, reinforced by the §7
  fallback row `:208`) is unimplemented; `on_conflicts` never reads the working-tree
  file (`git_session.rs:685`) and `resolve_file` overwrites it unconditionally ⇒ edits
  made in a terminal pane are lost on Save. Compare disk vs reconstruction where the
  editor adopts. *Files*: `src/ui/conflict_view.rs`, `src/app/git_session.rs`.
- ☑ **T25 — Line selection anchored on content.** `reconcile` (`diff_view.rs:184-205`)
  validates only bounds + origin, so a reload that keeps the hunk shape but changes the
  content silently retargets the selection **and leaves `stale` false** — against
  `git.md:306-308` ("report if a selection no longer applies"). Reached from the 1 s
  poll; `stage_lines` then re-derives the diff from disk (`stage.rs:251`). The four
  `reconcile_*` tests (`diff_view.rs:2942`) only cover out-of-range/became-context.
  Storing the lines' content hash is enough — no selection-model change.
  *Files*: `src/ui/diff_view.rs`.
- ☑ **T26 — Scoped stash of a rename passes both sides.** The row menu sends the single
  displayed path (`git_panel.rs:1670`) and `entry_path` reports a rename's **new** path
  only ⇒ `stash_paths` never sees the old side (`stash.rs:100-133`). Unstaged rename is
  the worse case: after Stash the old file is missing from disk with nothing recording
  it; staged rename leaves a staged `D <old>`. `git.md:60-62` requires renames to act on
  **both paths** (it enumerates Stage/Unstage/Discard, not Stash). Expand inside
  `stash_paths` via `status::rename_old_path` so every caller is covered.
  *Files*: `src/git/stash.rs`.
- ☑ **T27 — Partial staging keeps the exec bit.** `new file mode 100644` hardcoded
  (`stage.rs:349`); needs a *partial* selection on an untracked file (`apply_filtered`
  short-circuits to `stage()` when the selection covers the whole add, `:256`). Stat the
  worktree file and pass the mode in. *Files*: `src/git/stage.rs`.

### Lot D — flow & robustness

- ☑ **T28 — Sidebar pills greyed during a sync op.** ⚠ **re-scoped**: refusing (not
  queueing) is spec-locked — `git.md:502-504` ("staging, commits and sync ops are
  **refused** meanwhile") — and the refusal *is* surfaced as a toast
  (`git_session.rs:525`). The defect is only that the sidebar keeps offering pills that
  are guaranteed to fail during a long sync op. Project `sync.busy()` into
  `GitPanelState` like `mutation_busy`; **do not queue**.
  *Files*: `src/ui/git_panel.rs`, `src/app/render.rs`, `src/app/git_session.rs`.
- ☑ **T29 — `MutationLock` per repo, not per session.** `git_session.rs:328` mints a new
  lock per spawn and `SyncRunner` has no `Drop` — its thread is deliberately left
  running (`worker.rs:797`): an unjoined run races the fresh `MutationLock` of the
  session reopened on the same repo. Keying the lock by `RepoKey` closes the hole.
  *Files*: `src/app/mod.rs`, `src/app/git_session.rs`.
- ☑ **T30 — Checkout auto-stash.** ⚠ **re-scoped, 4 sub-claims:** (a) the *remote chip*
  no-op is **invalid** — `merge_local_remote` (`graph/mod.rs:217`) drops a remote entry
  sitting on the same commit, so a surviving chip is always a real move; the reachable
  no-op is the **tag menu** ("a tag is always checkout-eligible", `graph_view.rs:518`)
  with HEAD already detached on that tag ⇒ stash taken, never popped. (b) no success
  toast (`git_session.rs:492`) — minor, mitigated by the toolbar Pop button and the
  graph stash rows. (c) `is_dirty` lacks the `nested_in_workdir` filter
  (`status.rs:207` vs `:257`) — only reachable with a *relative* worktree base
  (`worktree.rs:181`, `worktrees.md:190`), then every checkout stashes a tree the panel
  calls clean. (d) `set_target` moves the local ref **before** `checkout_reference` can
  fail (`branch.rs:76-81`), and also moves a branch checked out in another worktree
  (git2 does not enforce the CLI guard). *Files*: `src/git/branch.rs`, `src/git/tag.rs`,
  `src/git/status.rs`, `src/app/git_session.rs`.
- ☑ **T31 — Superseded command side effects.** ⚠ **re-scoped**: the panic watchdog is
  dropped — 0 `unwrap`/`expect`/raw indexing outside `#[cfg(test)]` across `src/git/*.rs`,
  so it would be defensive code for a case with no trigger. Kept: a `Commit` reply
  superseded by a later mutation skips `panel.subject.clear()` (`git_session.rs:503`) ⇒
  the committed message stays in the composer (same shape for the branch/tag editor,
  `:515`); run command-scoped side effects **before** the `carries_state` gate. Minor
  companion: an abandoned session's mutation refused by the lock is dropped with no
  possible toast (`worker.rs:528`). *Files*: `src/app/git_session.rs`, `src/git/worker.rs`.
- ☑ **T32 — Network ops are not SIGKILLed at 120 s.** `DEFAULT_TIMEOUT` (`cli.rs:9`)
  reaches every sync op (`sync.rs:658` → `run_with_env` → `run_program_with_timeout`).
  No spec or commit documents the value (`git log -S DEFAULT_TIMEOUT` → only the
  initial squash). Also `git.md:686` states "never a
  hung prompt" but only `GIT_TERMINAL_PROMPT=0` + null stdin are set (`cli.rs:101`): a
  configured `GIT_ASKPASS`/`SSH_ASKPASS`/`core.askPass` still spawns a GUI helper and
  burns the full timeout. (The `GIT_DIR` half is dropped — no path launches helm from a
  git subprocess.) *Files*: `src/git/cli.rs`, `src/git/sync.rs`.
- ☑ **T33 — Diff view render cost.** ⚠ **re-scoped by measurement**: `can_extend` is
  quadratic but **not** the binding constraint — 50 hunks (the busiest single-file diff
  in the last 50 commits) costs 62 µs/frame, 200 hunks 0.77 ms; only generated files
  near `MAX_DIFF_LINES` reach the ms range, where the non-virtualised row loop already
  co-dominates. Keep the trivial hoist, drop the urgency. Real: `display_rows` is
  rebuilt every frame purely for a `max_chars` width measure (`diff_view.rs:844`, O(all
  lines) + `chars().count()`), and `ScrollArea::both()` has no `id_salt` (`:855`) so the
  offset is reused when switching files. *Files*: `src/ui/diff_view.rs`.
- ☑ **T34 — `workspace_dirty_stats` off the UI thread.** ⚠ **re-framed**: not the render
  path — the three sites are discrete events (sidebar Remove `render.rs:2420`, ⌘O
  `mod.rs:3606`, Finder drop `:3630`); the recurring path was already moved to
  `GroupRefreshRunner` ("the full diff per dirty repo froze the frame here",
  `mod.rs:1157`). Still a full `is_dirty` + `load_repo` walk of **every** workspace repo
  on the UI thread per event. Reuse `workspace_probes` + `GroupRefreshRunner::request`
  and delete `workspace_dirty_stats`/`workspace_branches` (the only other caller is the
  headless test seam). *Files*: `src/app/mod.rs`, `src/app/render.rs`.
- ☑ **T35 — Nits batch (6 kept, 3 closed).** Kept: `forge.rs:47` host matched
  case-sensitively ⇒ `git@GitHub.com:o/r` silently loses Create-PR **and** the PR
  cockpit; `graph_view.rs:1061` selects the row under an expanded chip overlay
  (`response.clicked()` without the `hover_lock` guard its right-click twin has at
  `:1145`); `render.rs:2216` nulls `conflict_editor` even when `request_sync` refused,
  **and** bypasses the editor's unsaved-work confirmation (`conflict_view.rs:174`);
  stale "resolve from the terminal" copy contradicting `git.md:726` and `conflicts.md`
  (`graph_toolbar.rs:289`, `commit.rs:4`, `:48` — 3 assertions at
  `graph_toolbar.rs:859` move with it); tag editor validates with `valid_branch_name`
  instead of `Tag::name_is_valid` (`graph_view.rs:1861`, cosmetic); shift-click anchor
  left stale by a right-click (`git_panel.rs:1988` vs `range_select` `:1785`).
  **Closed**: `fetch --all` prune (⏭ `git.md:701` names the command verbatim; the only
  decided prune is pull's `RemoteBranchGone`, D-2026-06-16) · branch delete `-D` wording
  (⏭ the modal already says "its commits stay in the reflog", `graph_view.rs:1671`, and
  `git.md:548-562` never specifies a merged check) · `.git/helm-rebase` litter (⏭ the
  lifecycle is stated in code, `sync.rs:366`, and every run wipes it first).
- ⏭ **T36 — Conflicted entry outside an operation is a dead end.** Deferred
  (D-2026-07-21): the answer is a spec change, to be taken with the other spec edits
  (T20, T23). Surfaced by T0 while
  closing T10: after a conflicting `stash pop` (or a merge run from a terminal pane)
  `repo.state()` is `Clean` while the file is `CONFLICTED`, so `op_in_progress` is false
  and `render.rs:714` nulls `self.conflict_editor` every frame ⇒ clicking the row does
  nothing and no banner explains why. `conflicts.md:42` scopes the editor to
  `state() != Clean`, so this is a **spec gap**, not a regression: decide between opening
  the editor for a stateless conflict or showing an explicit banner, then fold the answer
  back into `conflicts.md`. *Files*: `specs/conflicts.md`, `src/app/render.rs`,
  `src/ui/git_panel.rs`.

- ☑ **T37 — Branch review, 13 fixes.** Full read of the milestone's diff (adversarially
  verified before applying; each fix carries a test proven to fail without it).
  *Conflicts* (`git/conflict.rs`): the merge stages now gate `resolve_file` (a path
  resolved elsewhere is refused, not overwritten) · the resolution is written after an
  **unlink** and a `120000` entry comes back as a **symlink** (a write in place followed
  the old link out of the repo) · deletion via `symlink_metadata`, `Path::exists` left a
  dangling link behind · taking a side re-applies **that side's** exec bit · a conflicted
  **gitlink** leaves the rail instead of failing every other file · the divergence notice
  compares **normalised** regions (git's merge-style worktree vs the diff3
  reconstruction, whose hunks keep the sides' common edges) — it used to fire on every
  untouched file. *Staging* (`git/stage.rs`, `git/diff.rs`): symlinks fall back to
  whole-file stage/unstage · the hunk patch header carries the **index entry's mode**
  (staging a hunk dropped the exec bit) · a reverse patch emits the old side first
  (`apply` rejected mixed runs) · untracked hunk bytes go through the **ODB** so
  `text=auto` / clean filters apply. *Sync* (`git/sync.rs`): the network budget is read
  past the `-c` pairs (the background fetch was on the 120 s budget) · branch pushes and
  the remote delete use `refs/heads/<branch>` (a same-named tag made the refspec
  ambiguous) · the reword guard reads both messages with `--no-show-signature`
  (`log.showSignature=true` refused every reword). *UI*: the frozen working-tree surface
  keeps its scroll salt (`ui/diff_view.rs`) · a line pick is fingerprinted on its
  **origin** too (same text flipped side staged the opposite) · the file row's context
  menu greys its mutating entries while a command runs (`ui/git_panel.rs`) · the
  force-push lease is armed through `armed_force_push` (`app/render.rs`, testable).
  Spec edits folded in: `git.md` §2/§4/§8/§9/§10, `conflicts.md` §5/§7/§8.

### Next actions (M-GitHard)
- **Milestone complete**: Lot A (T1–T10), Lot B (T11–T17), Lot C (T18–T27), Lot D
  (T28–T35), T37 (branch review), all ☑/⏭.
- T13 ⏭ (decision pending: route the commit write through the `git` CLI, with the
  worker-blocking and timeout risks above) — it promotes `proposals.md` P20.
- T20 / T23 / T36 are spec edits, not code: fold them in when touching their spec.

---

## ☑ Milestone — M-Amend · Amend HEAD's commit message

Spec: [`specs/git.md`](../git.md) §9 (commit detail) + §1 (decided write). In-place
**reword of `HEAD`** from the commit detail panel: double-click the message block ⇒
inline editor (subject + description, prefilled) with **Amend** / **Cancel**.
Message-only (tree + author preserved, committer refreshed); HEAD-only; blocked mid
merge/rebase. Counter: **1/1**.

- ☑ **T1 — Amend.** Domain `commit::amend_message` (`Commit::amend`; guards clean
  state + non-empty message + existing `HEAD`); `GitCommand::AmendMessage(String)`
  routed through `send_then_reload_graph`; `select_head_after_amend` one-shot
  re-selects the new `HEAD` in `on_graph` (oid changes on reword). UI:
  `commit_detail::message_block` double-click → editor (egui temp keyed by oid) →
  `GitIntent::AmendMessage`. Tests: 3 domain (reword / preserve / blank) + 4 UI e2e
  (open-prefilled / emit / cancel / read-only-off-HEAD).
  *Files*: `src/git/commit.rs`, `src/git/worker.rs`, `src/app/git_session.rs`,
  `src/app/render.rs`, `src/ui/commit_detail.rs`, `src/ui/git_panel.rs`,
  `src/app/keys.rs`, `src/ui/mod.rs`.

---

## ☑ Milestone — M-PR5 · PR detail → mockup parity

Spec: [`specs/pull-requests.md`](../pull-requests.md) §4/§11 +
[`design-system.md`](../design-system.md) §4. Brought the **PR detail**
(center, no file open) up to the sent mockup: a **carded** layout (author block /
meta-row / description card / conversation cards), **reviewers + labels + role
pills**, a **Created … ago** age and an **Oldest/Newest** conversation toggle.
Locked decisions: **labels = GitHub-only** (Bitbucket Cloud has no PR labels →
empty); **linked issue / conversation filter / reactions = cut** (no backing — the
Jira key already leads the title); reviewers wired from the existing
`PullRequest.reviewers` (GitHub-populated, **BB empty in v1**). Counter: **8/8**.

- ☑ **T1 — Reviewers cluster + role pills.** Detail meta-row reuses
  `reviewer_stack` (allocated rect → painter); `comment_role` derives **Author** /
  **Reviewer** neutral tags on conversation cards (never `accent.ai`).
  *Files*: `src/ui/pull_requests_view.rs`.
- ☑ **T2 — Labels (GitHub fetch).** `PullRequest.labels: Vec<String>`; GitHub
  `LIST_FIELDS += labels`, `parse_pr` maps `o["labels"][].name`; Bitbucket empty.
  Rendered as neutral pills in the meta-row (`neutral_pill`, §4 pill grammar), row
  hidden when reviewers + labels both empty.
- ☑ **T3 — Created date.** `PrDetail.created_at`; GitHub `DETAIL_FIELDS +=
  createdAt`, Bitbucket `created_on`. `model::relative_age` (pure, `now` injected)
  renders "Created … ago", right-aligned in the author row. (The list *Updated*
  column was later widened + humanized the same way — M-PR4 T2.)
- ☑ **T4 — Carded detail layout.** Author block + right-aligned Created age, a
  reviewers + labels meta-row, the **body in a `bg.surface` card**, conversation
  **comment cards** (1px `border.subtle` + radius `CARD_RADIUS`). **Token nitpicks
  needed no code change** — heading casing (band titles are 13pt strong primary, not
  the sidebar uppercase-muted header), body contrast, `#number` chip cursor and the
  verdict segmented fill already match §4/the mockup; documented the detail card in
  `design-system.md` §4.
- ☑ **T5 — Conversation sort.** `conversation_header` carries an **Oldest|Newest**
  toggle (`ui.data_temp` per PR url), shown with >1 comment; reverses the
  oldest-first list. Filter / reactions / linked-issue **cut**.
- ☑ **T6 — Body render fix.** `\r` stripped from body + comment text in both parsers
  (`github::parse_detail`, `bitbucket::parse_body`/`parse_comments`). The mockup's
  stray leading `·` was its own sample data (the header's `author · src → dest` is
  intentional), not a render leak.
- ☑ **T7 — Spec + STATE + verify.** Folded into `pull-requests.md` §4
  (`labels`/`created_at`) + §11 (layout), `design-system.md` §4 (tag variant + detail
  card); counter recomputed; `gen_pr_detail` screenshot reviewed (cards, meta-row,
  role tags, Created age, sort toggle all present).

### Next actions (M-PR5)
- Done. Bitbucket reviewers now wired (M-PR4 T2); labels stay GitHub-only.

**Post-milestone polish** (live-render gaps the mockup screenshots surfaced):
- ☑ **Markdown bodies + readability.** Description, conversation cards and inline-comment
  threads were leaking raw markdown (`## …`, `**…**`, `` `…` ``) and, once rendered via
  `egui_commonmark`, read too dense. Replaced by an in-house renderer
  (`pull_requests_view::markdown`, on `pulldown-cmark` — already in the tree via
  `egui_commonmark`) that builds `LayoutJob`s carrying controlled size (`MD_TEXT_SIZE`),
  intra-line leading (`MD_LINE_HEIGHT`) and **letter-spacing** (`MD_LETTER_SPACING`) —
  none of which `egui_commonmark` 0.23's plain `RichText` output can set. Handles
  headings, bold/italic/strike/inline-code, bullet + ordered lists, block quotes and
  fenced code blocks; `pulldown-cmark` keeps `cookie_name` / `upsertInDatabase` from
  italicizing on intraword underscores. The `CommonMarkCache` plumbing is gone.
- ☑ **Reply on every conversation card.** Was Bitbucket-only (the pill needed a forge
  `id`); GitHub conversation comments (`github::parse_detail` → `id: None`) had none.
  `ConversationEdit::Reply` now keys by **conversation index** (stable across the
  Oldest/Newest reversal) and `conversation_reply_block` takes the optional `parent`:
  threaded forges nest via `parent: Some(id)`, flat (GitHub) posts a new top-level
  comment (`parent: None`). Spec §11 updated.
- ☑ **Reply + composer restyle (mockup parity).** The Reply affordance is now a quiet
  neutral pill (`reply_pill` → `pill_button` with a message-square glyph), and the
  standalone "Add a comment" pill became an **always-visible composer bar** at the foot
  of the band — avatar, input field bound to `DiffViewState::conversation_add_buffer`,
  and a filled-accent **Comment** button, raising the same parent-less
  `PostConversationComment`. The button is right-anchored (`right_to_left` so the field
  can't push it off the band) and reads solid accent throughout, only submitting once
  the draft is non-blank. No paperclip/emoji icons (no backend → dead decoration).
  `ConversationEdit::Add` / `open_conversation_add` dropped.
- ☑ **Composer avatar = real current user.** The composer avatar shows the signed-in
  user's initials, resolved per forge from the PR runner's identity pass: GitHub via
  `gh api user --jq '.name // .login'` (`github::current_name_args`), Bitbucket via
  `display_name`/`nickname` off the `/2.0/user` reply
  (`bitbucket::parse_current_user_display_name`). `PrReply` carries `github_name` /
  `bitbucket_name` (only `Some` on the first reply that resolves identity); the app
  keeps them in `HelmApp::pr_user_github` / `pr_user_bitbucket` and feeds the one
  matching `pr.forge_kind` into `PrReviewView::current_user`. `None` ⇒ the plain dot.
- ☑ **Loaders for list + detail fetches.** Cold list/refresh showed nothing (the cache
  reads `Absent`/`Absent` before the first reply ⇒ the misleading "No repository" empty
  state); detail opened to empty body/checks/conversation shells reading as "nothing
  here". Browse list now takes a `PrSourceHints::loading` (`!cache.loaded ||
  runner.busy()`): the refresh icon becomes a spinner and the body shows a centered
  "Loading pull requests…" instead of the empty state. Review center takes
  `PrReviewView::detail_loading` (`detail.is_none() && detail_error.is_none()`): a
  spinner + "Loading pull request…" stands in for the detail sections. Mirrors the
  existing `files_loading`/`diff_loading` rail placeholders.
- ☑ **Comment-card overhaul + code snippets + resolved threads.** Every comment card
  (overlay, center inline, conversation) now carries the **avatar + author** in
  `text.primary` (no more per-author hue), an **Author/Reviewer** role tag, a relative
  **age** (`model::relative_age`), **threaded replies indented**, a **selectable** markdown
  body (the card no longer swallows clicks — the snippet is the open target), and a
  **multi-row composer**. Code-anchored cards embed a **few-line code snippet**
  (`detail::code_snippet`): a numbered gutter + `+`/`-`/space signs tinted green/red/neutral.
  Source: GitHub `diff_hunk` → `model::hunk_snippet` (kept to the `INLINE_SNIPPET_LINES`
  tail ending at the anchor); Bitbucket (no hunk) windows the loaded diff, else nothing.
  **Resolve/Reopen** toggle on inline threads → `ReviewIntent::ResolveThread`: GitHub via a
  GraphQL `reviewThreads` join (`databaseId → (PRRT node id, isResolved)`,
  `apply_thread_resolution`) + `resolve/unresolveReviewThread` mutation on the node id;
  Bitbucket via `POST …/comments/{id}/resolve` (resolve) / `DELETE` (reopen, 204).
  `PrComment`/`ThreadComment` gained `created_at` / `resolved` / `thread_id`. *Files*:
  `src/pull_requests/{model,github,bitbucket,runner}.rs`, `src/app/mod.rs`, `src/review.rs`,
  `src/ui/{detail,pull_requests_view,diff_view}.rs`. *Tests*: domain (`hunk_snippet`,
  `relative_age`), I/O (`parse_review_threads`/`apply_thread_resolution`/`resolve_thread_args`,
  BB resolution parse + `resolve_comment_url`), UI e2e (snippet open target, resolve pill →
  `ResolveThread`). **Live forge round-trips unverified** (no creds/network here).
- ☑ **Conversation replies nest by `parent_id`.** The center Conversation band listed
  every `path.is_none()` comment as a flat top-level card, ignoring `parent_id` — so a
  Bitbucket conversation reply stood as its own card. `conversation_section` now groups
  comments into threads by walking the `parent_id` chain (GitHub stays flat: id/parent
  both None ⇒ one comment per thread), rendering the root then its replies **indented**
  with **one Reply affordance per thread** (nesting under the root id). *Files*:
  `src/ui/pull_requests_view.rs`. *Test*: `conversation_reply_nests_under_its_parent`.
- ☑ **Inline-comment code preview on the conversation page.** Bitbucket inline comments
  carry no forge `diff_hunk`, and the conversation page has no file open, so the center
  inline cards showed only the bare "Open …" link. `poll_pr_review` now prefetches the
  local diff of every commented file lacking a hunk (`ensure_comment_diffs`, deduped via
  `PrReview.comment_diff_requests`), and the view passes the current-range diffs
  (`PrReviewView.comment_diffs`) so `inline_snippet` windows `source_lines` for any
  commented file — not just the open one. *Files*: `src/app/mod.rs`, `src/app/render.rs`,
  `src/ui/pull_requests_view.rs`. *Test*: `inline_comment_card_windows_comment_diff_when_no_hunk`.
- ☑ **Accordion resolved threads + richer snippets.** Resolved threads (center inline +
  conversation) collapse to a one-line **"Resolved · N comments"** summary row (tick +
  chevron), re-opening on click — per-thread expand state in `DiffViewState.expanded_resolved`
  (keyed by the root comment id; `is_resolved_expanded`/`toggle_resolved`); no forge/parser
  change. Snippets gained **syntax highlighting** (`detail::code_snippet` highlights the code
  via `syntax_highlight::highlight_buffer` from the file path; the `+`/`-` sign keeps its kind
  colour) and more context: `INLINE_SNIPPET_LINES` 4→8, and the Bitbucket fallback now windows
  the loaded diff's **hunk** (`diff_window_snippet`, colored add/delete) instead of flat
  `source_lines` when a hunk covers the anchor. *Files*: `src/ui/{detail,pull_requests_view,diff_view}.rs`.
  *Test*: `resolved_inline_thread_collapses_and_reopens_on_click`.
- ☑ **Unified comment-card grammar (conversation + inline + overlay).** The three comment
  surfaces shared no visual language; they now wear one **Detail card** grammar (`bg.surface`
  + `border.subtle` + 10pt radius + 12pt padding) via `comment_frame`. A thread renders as a
  single card — root at full weight, replies a notch in under a left **thread-rail** with a
  lighter avatar (`detail::author_avatar_small`, 20pt) — through the shared `thread_members` /
  `comment_meta_row` helpers; the **age** moved to the card's right edge, and the Reply/Resolve
  controls moved **inside** the card foot. Spacing unified on a `GAP_XS/SM/MD` (4/8/12) scale,
  the Oldest|Newest toggle became a real **segmented control** (`order_segment`, `accent.subtle`
  active), and the diff-overlay `thread_card` dropped its tinted-pill+left-edge look for the same
  card. *Files*: `src/ui/{detail,pull_requests_view,diff_view}.rs`. No new test (covered by the
  existing 30 PR-view render/label tests).
- ☑ **Comment-card readability polish.** Screenshot review showed the grammar was correct but
  still read flat. Each comment now lays out as an **avatar gutter + text column** (`comment_block`
  / `comment_meta_line`): the body aligns under the author instead of sliding back under the
  avatar, and replies nest by a wider gutter under a `border.input` thread-rail on the root
  avatar's centre. The conversation **composer** (`conversation_add_block`) is a quiet single-line
  field (surface fixed to `bg.surface` via `extreme_bg_color`) with a compact Comment button below
  it. The whole detail (overview, description, checks, comment threads) spans the full panel
  width. Section headers reach **parity** — both *Conversation* and *Inline comments* carry a
  `count_chip`; comment **age** brightened to `text.secondary`; author avatars desaturated a touch
  (`detail::muted_lane`). *Files*: `src/ui/{detail,pull_requests_view}.rs`. Verified headlessly
  (31 PR-view render/label tests + a one-off wgpu screenshot, since removed).

### Blockers / Open questions (M-PR5)
- **Bitbucket reviewers**: resolved in M-PR4 T2 (`fields=+values.participants` on the
  list query → parsed from `participants`). **Labels** stay GitHub-only — Bitbucket
  Cloud has no PR labels (genuinely absent, nothing to fetch).
- **List *Updated* column**: resolved in M-PR4 T2 — humanized via `model::relative_age`
  after the column was widened.

---

## ☑ Milestone — M-PR4 · PR list redesign (full-width table)

Spec: [`specs/pull-requests.md`](../pull-requests.md) §5 (reconciled to a mockup).
Turns the browse list from compact two-line rows into a **full-width column
table** per role group, in English. Locked design decisions: **EN** labels, **no
tabs** (the two role groups are the only split), **full-width list** (master →
detail, unchanged §11 surface), header = **title + Refresh** only (no global
search / notifications / theme / `+`), **no filters / sort**; each group is a
**rounded card** (section title + count above it, hairline row separators);
**Status = a plain colored label** (state + review decision) — no pill, CI checks
live in the §11 detail (matched to the sent mockup). Counter: **2/2**.

- ☑ **T1 — Browse list → carded column table.** `render_list` gains a page header
  (`Pull Requests` title + Refresh button → `PullRequestsPageAction.refresh`);
  each group renders a **card** (reserved backdrop shape + `border.subtle` stroke)
  holding a column-header row + table rows with hairline separators. Per-section
  columns — **To review**: Title (+ branch) · Project · Author · Reviewer ·
  Status · Updated · ›; **Mine**: Title (+ branch) · Project · Reviewers · Status
  · Updated · ›. Cell helpers: `columns` (per-role x-ranges), `paint_avatar` /
  `reviewer_stack` (overlapping initials avatars + `+N`, ring tinted by reviewer
  state), `pr_status` (state/review → colored label). *Files*:
  `src/ui/pull_requests_view.rs`, `src/app/render.rs`. *Tests*: PR-cockpit UI e2e
  (groups, rows, select + Refresh intents); `headless-verify` (`shots_gen::gen_pr_list`).
- ☑ **T2 — Calibration + relative age + BB reviewers (feedback).** `columns` now
  caps Title (`TITLE_MIN_W`/`TITLE_MAX_W`) and spreads the fixed data columns with
  an even computed gap to the right edge (was right-anchored → Title hogged all
  slack on wide windows); widened **Updated** (46→96) and humanized it via
  `model::relative_age(updated_at, now)` (falls back to raw on unparseable input).
  Bitbucket reviewers now populate: `role_filtered_url` adds `fields=+values.participants`,
  `parse_pr` reads the roster + per-reviewer decision from `participants`
  (`aggregate_review` collapses it for the Status column). *Files*:
  `src/ui/pull_requests_view.rs`, `src/pull_requests/bitbucket.rs`. *Tests*:
  `bitbucket::parse_list_reads_reviewers_and_review_from_participants`; wide
  `gen_pr_list` shot reviewed.

### Next actions (M-PR4)
- Done. Proceed to M-PR5 (PR detail parity) when ready.

### Blockers / Open questions (M-PR4)
- none.

---

## ☑ Milestone — M-PR3 · PR review: cache & richer reviewing

Spec: [`specs/pull-requests.md`](../pull-requests.md) §5/§6/§11. Makes the cockpit
navigation instant (per-PR cache + diff cache), adds a **per-commit** view,
surfaces **inline comments in the center with code context**, and lifts the §10
limits on **inline replies** and **conversation comments** (add + reply).
Counter: **9/9** — complete, pending review + merge of the `m-pr` worktree branch.

- ☑ **T1 — Per-PR review cache.** Replace `pr_review: Option<PrReview>` with a
  bounded (~8) `HashMap<PrReviewKey, PrReview>` + the active key; `open_pr_review`
  adopts a cached entry **without re-running the runners** (instant), else builds
  + fetches. Preserve per PR: `draft`, `agent_notes`, `summary`, `verdict`,
  `selected_file`, `diff_view`, `detail`, `files`. Re-open re-fetches only when the
  entry is older than ~60 s, swapping on arrival without touching drafts. Pure
  `LruOrder<PrReviewKey>` helper (touch/evict) kept out of the rendering layer.
  *Files*: `src/app/mod.rs`, a small pure LRU module. *Tests*: unit on the LRU;
  UI e2e — PR A → open file → PR B → back to A shows no spinner, drafts intact.
- ☑ **T2 — Diff cache within a PR.** `PrReview.diffs: HashMap<(Oid,Oid,String),
  FileDiff>` instead of the single `diff`/`diff_path` slot (key includes base/head
  — required by T5); `ensure_selected_diff` fetches on miss only, the poll handler
  warms the cache even when the user has switched away. *Files*: `src/app/mod.rs`,
  `src/app/render.rs`. *Tests*: in-crate app — A→B→A across cached files fires no
  fetch; a cache miss fires exactly one.
- ☑ **T3 — Throttle the focus-regained list refetch.** Pure predicate
  `should_refresh_pr(cold, repos_changed, focus_regained, age, min_age)` gates the
  `focus_regained` branch by a 30 s min age on `last_pr_poll`; cold / repos_changed
  fire unconditionally and the periodic 60 s tick is kept at the call site. *Files*:
  `src/app/mod.rs`. *Tests*: unit on the predicate.
- ☑ **T4 — Commits in the detail fetch.** `PrCommit { sha, short, subject, author }`
  + `PrDetail.commits` (oldest-first). GitHub: `commits` added to `DETAIL_FIELDS` +
  `parse_commit` (oid→7-char short, `messageHeadline`, first author name/login).
  Bitbucket: paginated `commits_url` + `parse_commits` (hash, first message line,
  `display_name`/raw), reversed to oldest-first in the runner. *Files*:
  `src/pull_requests/model.rs`, `github.rs`, `bitbucket.rs`, `runner.rs`. *Tests*:
  unit on both fixtures.
- ☑ **T5 — Per-commit diff.** Commit band in the rail (above Files changed);
  selecting a commit recomputes files+diff over `commit^..commit` (explicit
  base/head), "All commits" = the current three-dot diff. Reuses
  `pr_changed_files`/`pr_file_diff` with other oids (local after `fetch
  pull/N/head`); `selected_commit` state in `PrReview`; a files request taking
  explicit base/head. *Files*: `runner.rs`, `mod.rs`, `pull_requests_view.rs`.
  *Tests*: business e2e (single-commit delta on a throwaway repo); UI e2e (band +
  selection).
- ☑ **T6 — Inline comments in the center, with code context (read).** `PrComment`
  gains `context: Option<String>` (GitHub `diff_hunk` from the already-fetched
  comments payload — no extra request; Bitbucket: window derived from the loaded
  `FileDiff`, else `None`). A new **Inline comments** section in the center detail,
  grouped per file: each card = a small monochrome code snippet over the thread;
  clicking opens the file at that line (`select_pr_file` + scroll). The diff overlay
  stays. *Files*: `model.rs` (`context` + `forge_threads`/parse), `github.rs`
  (capture `diff_hunk`), `bitbucket.rs` (fallback), `pull_requests_view.rs`.
  *Tests*: unit on `diff_hunk` parse; UI e2e — inline card with snippet in the
  center, click emits `select_file`.
- ☑ **T7 — Reply to an inline comment (write).** Thread `id` plumbed to the cards
  (`review::ThreadComment` gains `id`); a reply editor on **both** renders (diff
  overlay **and** T6 center card). Post: GitHub `POST pulls/{n}/comments/{id}/
  replies`; Bitbucket `{content.raw, parent:{id}}`. Detail refetches on success.
  *Files*: `review.rs`, `model.rs`, `github.rs`, `bitbucket.rs`, `runner.rs`,
  `mod.rs`, `diff_view.rs`/`pull_requests_view.rs`. *Tests*: unit on reply builders;
  UI e2e emits the reply intent from both places.
- ☑ **T8 — Conversation comments: add + reply (write).** Standalone composer in the
  Conversation section + reply on top-level cards. GitHub `POST issues/{n}/comments`;
  Bitbucket `POST .../comments` (no inline, `parent` for the reply). `ReviewIntent::
  PostConversationComment { parent: Option<u64>, body }` unifies add (`None`) and
  card reply (`Some(id)`); the runner gained `PrPostKind::Conversation` +
  `request_conversation`/`post_conversation`, reusing the §11 success-refetch path.
  *Files*: `review.rs`, `github.rs`, `bitbucket.rs`, `runner.rs`, `mod.rs`,
  `diff_view.rs`, `pull_requests_view.rs`. *Tests*: unit on `issue_comment_args`; UI
  e2e add (`conversation_composer_emits_post_conversation_comment`) + reply
  (`conversation_card_reply_emits_nested_post_conversation_comment`).
- ☑ **T9 — Spec + STATE + verify.** Folded M-PR3 into `pull-requests.md`: §4 model
  (`PrComment.context`, `PrCommit`, `PrDetail.commits`), §5 (inline-context cards +
  per-commit view in the center), §6 (bounded per-PR review cache + per-file diff
  cache → instant revisit; focus-regained 30 s throttle), §10 (replies &
  conversation comments lifted out of scope), §11 (M-PR3 block: per-commit view,
  inline comments in center, thread reply, conversation add/reply) + §9 test
  catalogue. `headless-verify` PASS — the review detail (inline-context card,
  Conversation composer + replies, commit band) renders and the conversation-card
  reply emits a nested `PostConversationComment`.

### Next actions (M-PR3)
- **Review then merge** the `m-pr` worktree branch into `main` (the milestone loop
  does not merge/push — user's call).

### Blockers / Open questions (M-PR3)
- none. Note: T7/T8 extend the frozen §10/§11 scope — fold into §11 in T9. Cache
  diff key (T2) must include `(base,head)` or the per-commit view (T5) serves a
  stale diff; T6/T7/T8 can share one `PrCommentRunner` (reply inline, reply/add
  conversation) + the success refetch.

---

## ☑ Milestone — M-PR2 · In-app PR review (diff · line comments · submit · Ask Claude)

Spec: [`specs/pull-requests.md`](../pull-requests.md) §11. Turns the read-only
detail panel into a **diff-centric review surface**: PR diff without cloning,
in-diff line comments, **Submit review** (Comment / Approve / Request changes) on
GitHub **and** Bitbucket Cloud, and **Ask Claude** on an existing thread. Reuses
the M-RC review engine (`review.rs`, `ui::diff_view`). Counter: **8/8** — complete,
pending review + merge of the `m-pr` worktree branch.

- ☑ **T1 — PR diff producer (domain).** `git::diff::pr_changed_files` +
  `pr_file_diff` over the three-dot `merge-base(base,head)..head` range (I/O-free).
  *Files*: `src/git/diff.rs`. *Tests*: business e2e on a throwaway repo (delta +
  three-dot isolation).
- ☑ **T2 — Wire PR detail fetch.** Base/head resolution in the matched workspace
  repo; changed-files + per-file diff as gated requests on the detail runner path.
  *Files*: `src/app/*`, `src/pull_requests/runner.rs`.
- ☑ **T3 — Detail panel → diff-centric.** Rail of changed files + lazy diff via
  `ui::diff_view`; header keeps Open / Checkout. *Files*:
  `src/ui/pull_requests_view.rs`, `src/app/{mod,render}.rs`.
- ☑ **T4 — Inline existing comments.** Posted threads overlay the diff anchored at
  their line, read-only, via `review::ForgeThreads`. *Files*: `src/review.rs`,
  `src/ui/diff_view.rs`.
- ☑ **T5 — Draft + post review (write).** Footer composer (verdict + summary +
  Submit (N)); `model::draft_comments` flattens the draft store; gated
  `PrPostRunner` posts GitHub `…/reviews` (`gh api --input -`) and Bitbucket inline
  comments + `approve`/`request-changes` (`curl`, Keychain auth); success resets
  the draft and refetches. *Files*: `src/pull_requests/{model,github,bitbucket,
  runner}.rs`, `src/ui/{pull_requests_view,diff_view}.rs`, `src/app/{mod,render}.rs`.
  *Tests*: builder units + 2 business e2e (GitHub payload, Bitbucket bodies/URLs) +
  UI e2e (Submit emits the intent).
- ☑ **T6 — Ask Claude on a thread.** `ReviewIntent::AskAgentOnThread { file, line }`
  from a per-thread **Ask {agent}** pill; the app builds the prompt from that
  thread and launches the agent in the PR worktree (shared `launch_pr_agent`).
  *Files*: `src/review.rs`, `src/ui/diff_view.rs`, `src/app/mod.rs`. *Tests*: UI
  e2e (pill emits the anchored intent).
- ☑ **T7 — Spec + STATE + verify.** `specs/pull-requests.md` §11 (+ §4/§5/§9/§10
  reconciled); this block; full `cargo fmt` + `clippy --all-targets -D warnings` +
  `cargo test` green.

### ☑ Review-surface fix pass (post-T7)
- ☑ **Rail in commit-detail language.** `review_rail` mirrors `ui::commit_detail`:
  author avatar + name + `source → dest`, PR body, a **Files changed** band (count
  chip + ±totals + ratio bar), file rows with separators, bold section titles.
  *Files*: `src/ui/pull_requests_view.rs`.
- ☑ **Conversation = top-level only.** The rail's Conversation lists comments with
  no `path`/`line`; inline ones stay anchored in the diff (`ForgeThreads`).
  *Files*: `src/ui/pull_requests_view.rs`. *Tests*: UI e2e (inline author absent
  from the rail).
- ☑ **Header clears the global buttons.** PR cockpit reserves `TITLEBAR_HEIGHT`
  like the other central modes. *Files*: `src/app/render.rs`.
- ☑ **Ask Claude on a worktree-less branch.** `PendingPrAsk` defers the prompt
  across checkout + create, then `resume_pending_pr_ask` launches the agent in a
  new tab once the worktree is live and any post-create script is consumed.
  *Files*: `src/app/{mod,render}.rs`.

### ☑ Review-surface fix pass v2 (user feedback)
- ☑ **Rail moved to the RIGHT, collapsible.** `render_review` now fills the main
  area with the diff and puts the changed-files rail on the right (commit-detail's
  place); a header toggle (`PanelRightClose`/`Open`) collapses it, persisted as
  `Prefs::pr_rail_collapsed`. Resize handle drag inverted (drag left widens).
  *Files*: `src/ui/pull_requests_view.rs`, `src/app/{mod,render}.rs`,
  `src/persistence.rs`. *Tests*: UI e2e (toggle intent; collapsed hides files).
- ☑ **Per-line icon back to hover-only.** Reverted `DiffReview.always_comment`;
  the gutter button paints on hover only, as before. *Files*: `src/ui/diff_view.rs`,
  `src/ui/pull_requests_view.rs`, `src/app/render.rs`.
- ☑ **Comment affordance reads as a comment.** Gutter icon `Sparkles` → 
  `MessageSquarePlus`; the Sparkles now marks only the separate Send-to-agent pill,
  so the per-line action no longer reads as "AI". *Files*: `src/ui/diff_view.rs`.

### ☑ Review-surface fix pass v3 (user feedback)
- ☑ **Header less prominent, on canvas.** `review_header` paints on
  `palette.bg_canvas` (was `bg_sidebar`); PR title `14.5` → `13.5`.
  *Files*: `src/ui/pull_requests_view.rs`.
- ☑ **Rail = commit-detail background, hideable like the git sidebar.** `review_rail`
  + `review_composer` on `bg_canvas` (was `bg_sidebar`), matching `commit_detail`.
  In the PR cockpit the standard git toggle is suppressed, so **⌘G** now flips
  `pr_rail_collapsed` (alongside the header toggle). *Files*:
  `src/ui/pull_requests_view.rs`, `src/app/render.rs`.
- ☑ **Both per-line affordances.** The hover gutter now shows **two** icons:
  `MessageSquarePlus` (slot 0 → forge draft comment) and `Sparkles` (slot 1 →
  `ReviewIntent::AskAgentOnLine` → `ask_claude_on_line` → `launch_pr_agent`, quoting
  the line). PR review only (`DiffReview.line_agent`); working-tree/commit diffs keep
  the single comment icon. *Files*: `src/review.rs`, `src/ui/diff_view.rs`,
  `src/app/mod.rs`, `src/ui/pull_requests_view.rs`. *Tests*: UI e2e
  (`clicking_the_line_sparkles_emits_ask_agent_on_line`).

### ☑ Review-surface fix pass v4 (user feedback)
- ☑ **Gutter note icon is surface-aware.** Working-tree / commit diffs show the
  `Sparkles` (AI) glyph (the note only feeds the agent); the PR diff shows
  `MessageSquarePlus` (the note is a **forge review comment**, posted to GitHub /
  Bitbucket via *Submit review (N)*, and also batchable to the agent via *Send to
  {agent}*). Picked from `DiffSurface::forge_review()`. *Files*: `src/ui/diff_view.rs`.
- ☑ **Per-line direct agent launch dropped — PR notes batch like the others.** The
  PR diff no longer has a second `Sparkles` button that launches the agent on one
  line; its gutter is the single note button, recording a draft comment handed off
  as a batch via *Send to {agent}*. Removed `ReviewIntent::AskAgentOnLine`,
  `DiffSurface::line_agent`/`claude_button`/`AskLineAgent`, `ask_claude_on_line`,
  `line_agent_prompt`. The existing-thread *Ask {agent}* pill (`AskAgentOnThread`)
  is unchanged. *Files*: `src/review.rs`, `src/ui/diff_view.rs`, `src/app/mod.rs`.
  *Tests*: UI e2e (`pr_surface_note_button_records_a_draft_comment`).

### ☑ Review-surface fix pass v5 (user feedback)
- ☑ **PR diff has two separate note pools.** A forge pool (`PrReview.draft` →
  `MessageSquarePlus`, slot 0 → *Submit review (N)* → GitHub / Bitbucket) and an
  agent pool (`PrReview.agent_notes` → `Sparkles`, slot 1 → *Send to {agent}* recap
  + whole-PR *Ask Claude*), kept apart so forge review comments are never forced
  through the agent. New `review::ReviewPool { Agent, Forge }` tags
  `SaveComment`/`DeleteComment`; `DiffReview` gained `forge: Option<&FileComments>`,
  `DiffViewState.active_comment` a pool key, `comment_block`/`save_note`/
  `open_inline_editor` a `pool` arg; `apply_pr_review_intents` routes by pool and
  `ask_claude_on_pr` now reads `agent_notes` (not the forge draft). Working-tree /
  commit diffs keep the single agent `Sparkles` pool (`forge: None`). *Files*:
  `src/review.rs`, `src/ui/diff_view.rs`, `src/app/mod.rs`, `src/app/render.rs`,
  `src/ui/pull_requests_view.rs`, `specs/pull-requests.md`. *Tests*: UI e2e
  (`pr_forge_button_records_a_forge_pool_comment`,
  `pr_agent_button_records_an_agent_pool_note`).

### ☑ Review-surface fix pass v6 (user feedback)
- ☑ **Rail toggle moved to the title bar.** The changed-files rail collapse button
  now lives in `top_right_actions` (the slot the suppressed git toggle vacates in a
  Helm central mode), same `sidebar_toggle` glyph + ⌘G shortcut as the other
  sidebars. `root_layout`/`top_right_actions` thread `pr_rail_collapsed` +
  `&mut pr_toggle_rail`; the in-view header toggle and `PullRequestsPageAction::toggle_rail`
  are gone. *Files*: `src/ui/mod.rs`, `src/app/render.rs`, `src/ui/pull_requests_view.rs`.
- ☑ **Full-width header band removed.** `review_header` + `rail_toggle_button`
  deleted; the diff now fills the whole surface. Later passes moved Back, the PR
  title and PR-level actions into the center detail, leaving rail collapse scoped
  to the changed-files list + composer. *Files*: `src/ui/pull_requests_view.rs`.
  *Tests*: UI e2e (collapsed rail hides files; toggle-intent test dropped).
- ☑ **Homogeneous button radius.** New `theme::RADIUS_BUTTON = 4` (matches the git
  sidebar commit button); the PR back / action / verdict / Submit buttons drop their
  hardcoded `6.0`. *Files*: `src/theme.rs`, `src/ui/pull_requests_view.rs`.

### ☑ Review-surface fix pass v7 (user feedback)
- ☑ **No file is force-opened; Close ≠ Back.** The review surface opens with **no
  file selected** (the "select a file" placeholder) instead of auto-selecting the
  first changed file. The diff's **Close** (and `Esc` over the diff) now clears the
  selection back to that placeholder **without leaving the surface**, distinct from
  **Back** (which still returns to the list). New
  `PullRequestsPageAction::close_file` + `App::close_pr_file`; dropped the
  auto-select in `poll_pr_review`. *Files*: `src/ui/pull_requests_view.rs`,
  `src/app/mod.rs`, `src/app/render.rs`, `specs/pull-requests.md`. *Tests*: UI e2e
  (`closing_the_open_file_emits_close_not_back`).

### ☑ Review-surface fix pass v8 (user feedback)
- ☑ **PR detail moved to the center; rail kept lean.** With no file open the center
  area now hosts the PR **detail** (author + `source → dest`, body, Checks,
  conversation) instead of an empty placeholder; the right rail keeps only the PR
  heading + actions (Back / Open / Checkout), the **Files changed** band + file
  list and the composer. Selecting a file still swaps the center to its diff. Pure
  view re-layout (new `review_detail`), no app/state change. *Files*:
  `src/ui/pull_requests_view.rs`, `specs/pull-requests.md`. *Tests*: UI e2e updated
  (`detail_conversation_lists_only_top_level_comments`,
  `collapsed_rail_hides_the_changed_files_but_keeps_the_center_area`).

### ☑ Review-surface fix pass v9 (user feedback)
- ☑ **Back + title moved to the center; rail header dropped.** The center detail
  now leads with a **Back** control and the PR **title**; the rail's old header row
  (Back + PR state icon + `#number` + title) is gone, so the sidebar gains vertical
  space for the Files changed band + file list + composer. Back lives in the detail
  (a diff's **Close** returns there). Pure view re-layout — `review_detail` gained
  the header + an `action` param. *Files*:
  `src/ui/pull_requests_view.rs`, `specs/pull-requests.md`. *Tests*: covered by the
  existing PR-cockpit UI e2e (Back/Open/Checkout still resolve).

### ☑ Review-surface fix pass v7 (user feedback)
- ☑ **Rail reaches the window top like a real side panel.** `render_review` now
  receives the full-height central rect; the rail frame (its divider + background)
  spans to the title strip while the diff/detail and the rail's scroll content inset
  past `TITLEBAR_HEIGHT` (where the floating toggle/feedback/prefs icons sit). The
  browse list keeps its inset body. *Files*: `src/ui/pull_requests_view.rs`.

### ☑ Comment-card restyle (user feedback)
- ☑ **Three distinct comment identities, compact, below the line.** The diff's
  per-line comment surfaces share one tinted-card-with-left-edge grammar in three
  inks: forge review draft = `accent` (MessageSquarePlus), agent note = new
  `accent.ai` violet (Sparkles), fetched PR thread = neutral `text.muted` (avatar +
  author). The inline composer dropped its card+header wrapper back to a bare field
  + compact Delete/validate footer; the saved note card dropped its title +
  right-anchored `Lnn`, and comment blocks are no longer indented to the code column
  — the body now flows left-aligned directly under its line. New
  `theme::Palette.accent_ai` (+ every preset); `pool_style`/`comment_block` lost
  their `agent` arg. *Files*: `src/theme.rs`, `src/ui/diff_view.rs`,
  `specs/design-system.md`. *Tests*: existing diff_view + PR-view UI e2e (a11y labels
  unchanged); on-demand shot `gen_pr_review_comments` (`tests/shots_gen.rs`).

### ☑ PR review polish pass (user feedback)
- ☑ **Rail file list plugged into Flat ⇄ Tree.** PR changed files reuse
  `Prefs.git_file_view`, `file_list::view_toggle` and `git::file_tree` with
  session-only collapsed directories. *Files*: `src/ui/pull_requests_view.rs`,
  `src/app/render.rs`.
- ☑ **Composer is a true segmented control.** Comment / Approve / Request changes
  render as one segmented control; the primary button label names the submitted
  action and disables empty Comment reviews. *Files*: `src/ui/pull_requests_view.rs`.
- ☑ **Review signals are calmer per file.** Viewed state moved to an icon-only
  unread filter chip in the Files changed header; rows keep only muted forge-draft
  and agent-note icons with no counts. Existing-thread Ask action moved inside the
  thread card. *Files*: `src/ui/{pull_requests_view,diff_view}.rs`. *Tests*: PR
  rail UI e2e + diff thread intent e2e.
- ☑ **PR-level actions live in the center detail.** Open in browser / Checkout
  moved out of the rail and only appear when no file diff is open.
- ☑ **Center detail header compacted.** The PR detail now starts with a full-width
  header: Back on the left, title + `author · source → dest`, compact
  Open-in-browser / Checkout actions on the right, and a `#number` chip.

### Next actions (M-PR2)
- **Review then merge** the `m-pr` worktree branch into `main` (the milestone loop
  does not merge/push — user's call).

### Blockers / Open questions (M-PR2)
- none

---

## ☑ Milestone — M-PR · Pull Requests cockpit

Spec: [`specs/pull-requests.md`](../pull-requests.md). Entry below Agents listing
my PRs + PRs to review, from GitHub (`gh`) and Bitbucket Cloud, scoped to the
workspace repos. Counter: **9/9** — complete, pending review + merge of the
`m-pr` worktree branch.

- ☑ **PR1 — Domain model.** `pull_requests::model`: `PullRequest`, `PrRole`,
  `PrState`, `Checks`, `Review`, `Reviewer`, `PrDetail`. Reuse
  `git::forge::{Forge, parse_remote}`. *Files*: `src/pull_requests/model.rs`,
  `src/lib.rs`. *Tests*: unit on role/dedupe-by-`(forge,number)` helpers.
- ☑ **PR2 — GitHub source (pure).** `pull_requests::github`: `gh` arg builders
  (`pr list/view/checkout`, `api user`) + I/O-free `parse_list`/`parse_detail`
  over `--json` fixtures; `gh auth status` availability probe shape. *Files*:
  `src/pull_requests/github.rs`, `tests/fixtures/`. *Tests*: unit on captured
  JSON (open/draft, checks, review, reviewers).
- ☑ **PR3 — Bitbucket source (pure).** `pull_requests::bitbucket`: Cloud `2.0`
  URL builders + Basic-auth header + I/O-free `parse_list`/`parse_detail`.
  Keychain creds via `security` CLI (service `helm.bitbucket`); `bitbucket_email`
  in `Prefs`. *Files*: `src/pull_requests/bitbucket.rs`,
  `src/pull_requests/creds.rs`, `src/persistence.rs`. *Tests*: unit on JSON
  fixtures + URL/header builders.
- ☑ **PR4 — PrRunner + cache.** Detached one-shot runner (architecture §3
  contract: one reply/request, `in_flight`, drain+repaint each frame); fans
  per-`Forge` queries, classifies roles vs cached identity → `Vec<PullRequest>`
  + per-source status; app cache + refresh cadence (entry / manual / ~60 s
  focused tick). *Files*: `src/pull_requests/runner.rs`, `src/app/*`. *Tests*:
  business e2e on command/URL construction (no live network).
- ☑ **PR5 — Sidebar entry + central mode.** `Pull Requests` row below Agents
  (`Icon::GitPullRequest`), To-review count badge; `CentralMode::PullRequests`
  (sidebar stays, git panel hides); `SidebarAction.open_pull_requests`. **No
  keyboard shortcut.** *Files*: `src/ui/repo_sidebar.rs`, `src/ui/mod.rs`,
  `src/app/{mod,render}.rs`. *Tests*: UI e2e (entry renders, click sets mode).
- ☑ **PR6 — Cockpit page.** `ui::pull_requests_view::pull_requests_page`: two-pane
  (list grouped To review / Mine + detail panel: description, checks, reviewers,
  read-only comments; actions Open in browser / Checkout), resizable split
  `Prefs.pr_detail_width`. *Files*: `src/ui/pull_requests_view.rs`, `src/ui/mod.rs`,
  `src/persistence.rs`, `src/app/{mod,render}.rs`.
  *Tests*: UI e2e on a fixture list (groups, rows, select, action intents).
- ☑ **PR7 — Checkout = worktree.** If a worktree already sits on the PR source
  branch ⇒ activate that row (no git write); else fetch the branch (GitHub
  `pull/<n>/head`, Bitbucket `origin/<source>`) and create a worktree on it via
  `git::worktree::CreateRunner`, then activate it. *Files*:
  `src/pull_requests/runner.rs` (`CheckoutRunner` + `fetch_refspec`/`match_pr_root`/
  `matching_worktree`), `src/app/{mod,render}.rs`; reuse `src/git/worktree.rs`.
  *Tests*: unit on fetch-ref/argv build + existing-worktree match.
- ☑ **PR8 — Preferences section.** Preferences → **Pull Requests**: Bitbucket
  email field + Save token (Keychain), GitHub/Bitbucket `gh` status lines from the
  PR cache (section-open tick warms it); persist `bitbucket_email`,
  `pr_detail_width`. *Files*: `src/ui/preferences.rs`, `src/app/{mod,render}.rs`,
  `specs/preferences.md`. *Tests*: UI e2e on the section (nav opens it, statuses
  surface, email change + Save intents).
- ☑ **PR9 — End-to-end verify.** `headless-verify` on a fixture cockpit: To
  review / Mine groups + rows, the selection's detail (description, checks,
  reviewers, comments) and the Open-in-browser / Checkout actions all render and
  route their intents. Demonstrable milestone scenario (DoD).

- ☑ **Hardening — branch review pass.** Resilience + correctness fixes across the
  PR feature: per-source `Option<Vec<PullRequest>>` reply so a transient GitHub or
  Bitbucket failure keeps last-good rows + flags `PrCache.stale` (never blanks the
  cockpit); Bitbucket token off `curl` argv (stdin `--config -`) + connect/max
  timeouts + page-follow `next` pagination; `Esc` on a loaded PR diff no longer
  discards the draft; PR runner drained on the Preferences page; checkout from the
  review surface targets `review.pr`; selection reconciled after refresh; cockpit
  surfaces §5 empty / source-unavailable banners; rail-width NaN clamp; re-query on
  workspace repo-set change. *Files*: `src/pull_requests/{runner,bitbucket}.rs`,
  `src/ui/pull_requests_view.rs`, `src/app/{mod,render}.rs`. *Tests*: `PrCache`
  apply resilience units + the existing PR/UI suites. **Dropped:** GitHub
  team-requested reviews → To-review (per-repo `gh` role queries already cover
  direct requests; team expansion deferred).

### Next actions
- **Review then merge** the `m-pr` worktree branch into `main` (the milestone
  loop does not merge/push — user's call). Next milestone afterwards.

### Blockers
- none

### Open questions
- none

---

## Completed milestone — ☑ M-RC · In-diff code review → Send to Claude

In-diff annotation flow (no review "mode"): each diff line carries a borderless
**note (✦) icon** beside its stage `+`; clicking it opens an **inline editor**
(Enter / click-outside validates, Shift+Enter newline; ✕ deletes the comment, ✓
validates), a saved note shows as a **clickable card** (click re-opens its
editor) → annotate across multiple files (comments accumulate per repo). The
header **recap chip (✦ N)** opens a **popover** listing every note grouped by file
(each shows its truncated code anchor, edits in place, deletes) with a
right-anchored **✦ Send to {agent}** footer that opens a **new terminal tab**
running
`claude "<prompt>"` in the active worktree (prompt = aggregated
file/line/code/note) and **clears** the repo's comments (the tab is the only
signal). Works on **both** Git WIP and Commit Détail (every line annotable).
Locked: multi-file accumulation (app-level store), **dedicated** pref
`review_agent_command` (default `claude`), launch in a **new tab**.
In-memory only except `review_agent_command` (persisted). Counter: **8/8**.

- ☑ **RC1 — Domain + prompt.** `review::{LineComment, build_review_prompt}` —
  pure markdown grouped by file (BTreeMap), line-ref `new_lineno` else
  `old_lineno`, code + note. *Files*: `src/review.rs`, `src/lib.rs`. *Tests*:
  unit (grouping order, line-ref fallback, multi-file aggregation).
- ☑ **RC2 — Pref `review_agent_command`.** Scalar in `Prefs` before
  `keybindings`, `#[serde(default = "…")]` → `"claude"`; Preferences AI card row
  (reuse `run_command_row` singleline, persist via `action.ai_changed`). *Files*:
  `src/persistence.rs`, `src/ui/preferences.rs`, `src/app/render.rs`. *Tests*:
  round-trip (default/empty/custom) + UI e2e on the row.
- ☑ **RC3 — Review domain store.** `review::{FileComments, add_comment,
  delete_comment, count, ReviewIntent}` — pure store helpers (upsert by line,
  delete+purge empty file, total count). *Files*: `src/review.rs`. *Tests*: unit
  on add/delete/purge/count. (HelmApp/DiffViewState/DiffReview wiring folded into
  RC4 — those private fields only become live with RC4's rendering.)
- ☑ **RC4 — diff_view rendering + wiring (no review "mode").** Introduces
  `HelmApp.review: HashMap<RepoKey, FileComments>` + `apply_review_intent`
  (save/delete; `SendToAgent` no-op stub → RC5), `DiffViewState.{active_comment,
  popover_edit, popover_buffer, note_focus}` (+ `clear()`), `struct
  DiffReview<'a> { comments, agent, intents }` 8th param of `diff_view()` as
  `Option<&mut DiffReview>` (both call-sites; `None` at the test sites). Each
  diff line carries a per-line note (✦) icon beside its stage `+` (gutter widened
  via `LINE_ACTION_W`/`LINE_ACTION_GAP`); click → `DiffLineAction::OpenComment`
  (incl. read-only lines). `diff_line` returns `Option<DiffLineAction>`; rows
  allocate height before the clip check. Per-line loop renders an inline
  `note_editor` (Enter validates, Shift+Enter newline via `input_mut` event
  filtering; ✕/✓ icons under the field) or a saved-note `note_card` (clickable →
  re-opens its editor); `note_focus` one-shot autofocus. Header: recap chip
  (✦ N) → `CloseOnClickOutside` popover (per-file notes, each edit-in-place +
  delete, `Send to {agent}` footer). First `Esc` cancels editor/popover-edit.
  *Files*: `src/app/mod.rs`, `src/ui/diff_view.rs`, `src/app/render.rs`. *Tests*:
  UI e2e (click ✦ → type → Validate → `SaveComment`; chip → popover lists notes,
  delete, `Send to {agent}` → `SendToAgent`).
- ☑ **RC5 — Apply + spawn.** `apply_review_intent::SendToAgent` →
  `send_review_to_agent(ctx)`: build prompt (`build_review_prompt`) → `add_tab`
  → pre-insert the agent pane under `(run_key, new_tab_id)` at the fresh tab's
  focus `PaneId` (render's `or_insert_with` then a no-op) → rename tab to the
  agent command → **clear the repo's comments** (`self.review.remove(&key)`) →
  `central_mode = Terminal`, `diff = None`. `open_agent_terminal` spawns an
  **interactive login shell** with the prompt exported (`HELM_REVIEW_PROMPT`)
  then feeds `pty::agent_invocation` (`{program} "$HELM_REVIEW_PROMPT"`): the
  agent runs as a **shell job**, so Ctrl+C / exit drops back to a usable prompt
  instead of a dead pane. *Files*: `src/app/{mod,render}.rs`,
  `src/terminal/pty.rs`. *Tests*: unit on the fed invocation; in-crate e2e
  (seeded comments → `send_review_to_agent` adds an active tab carrying a `Live`
  agent pane + flips central mode, clears diff).
- ☑ **RC6 — End-to-end verify.** `headless-verify`: review WIP + Commit Détail,
  multi-file, Send opens a new tab with a live pane (stub agent in test).
  Demonstrable milestone scenario (DoD).

### Next actions (M-RC)
- **M-RC complete** (6/6). Review the worktree branch `m-rc`, then merge into
  `main`.

### Open questions (M-RC)
- none — Send now clears the repo's comments automatically (opening the tab is
  the only signal); the standalone Clear control was dropped.
