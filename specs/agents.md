# helm — AI agent detection (activity badge)

When a CLI agent (Claude Code, Codex, opencode…) runs in a helm
terminal, the left sidebar shows **where each workspace stands** at a glance,
without hooks or configuration on the agent side. Module: `agent_watch` (+
`terminal::activity` for the stamps). Requirement #1: **minimize false
positives** — when in doubt, show nothing.

## 1. Badge states

Per sidebar **worktree row** (max over the panes of **all the row's tabs**,
order `None < Idle < Done < Working < Waiting`). The **project header** carries the
**aggregate** — the max over its worktree rows — **visible when the group is
collapsed** ([`worktrees.md`](worktrees.md) §1):

| State | Rendering | Semantics |
|------|-------|------------|
| `None` | nothing | no agent in the foreground of an entry's pane |
| `Idle` | hollow gray ring | agent present, at rest (nothing to report) |
| `Done` | green dot + faint static halo | the agent finished a work episode the user has not seen |
| `Working` | accent arc spinner | the agent is producing sustained output (it is working) |
| `Waiting` | orange dot + faint static halo | Codex or opencode asked the user something and stands still until answered (§3) |

`Done` is a persistent until-acknowledged **state**, so its indicator is **static**
(no animation): an animated badge in the always-visible sidebar would pin the whole
app at the animation frame rate for as long as the completion lingered, never
letting the app return to idle. Only `Working` — genuine transient activity — animates.

The green one is an **unread completion signal**: it clears on **pane focus**
(active entry + active tab + focused pane + focused window — seeing = acknowledging;
opening a tab acknowledges its focused pane only, a split sibling keeps its green
until it takes the focus; the window
counts as focused only while macOS reports helm **frontmost**, since the focus a
frame last reported goes stale once helm is hidden or napping), on the
**phone showing it** ([`remote.md`](remote.md) §6 `watch`), or on **typing in the pane** (replying = acknowledging). An acknowledged episode
never re-arms the green one; only a **new** work episode can. Use case: send a
prompt, switch workspace — spinner during the turn, green at the end, gray on
returning to the workspace.

## 2. Two-layer detection (1 s poll per live pane)

**Layer A — process gate.** `Pty::foreground_pgid()` (tcgetpgrp via
portable-pty) then macOS probe of the foreground group: `proc_listpgrppids` +
`proc_name` (comm), and argv via sysctl `KERN_PROCARGS2` when comm alone does
not match. Two argv escalations, by installation family:

- **Interpreter** (`node`, `bun`, `deno`, `python`…) — npm/pip agent, comm =
  the interpreter: scan the arguments by **exact path component**
  (`name`, `name-code`, `name-cli`) — a project named `claude-test/` does not
  match.
- **Versioned binary** (any other comm) — Claude Code native installer:
  `~/.local/bin/claude` is a symlink to `versions/<x.y.z>` (file named
  after the version) ⇒ the kernel derives p_comm from the **resolved**
  binary ("2.1.162"); the invoked name survives in **argv[0]** — only its
  exact basename counts, never the arguments (`vim claude` does not match).

argv read failure ⇒ comm-only degradation (fail-safe: less detection,
never more).

**No agent in the foreground ⇒ `None`, whatever comes out of the PTY.** This is
what kills the `cargo build`, vim, htop, animated-prompt false positives.

Watchlist (const, extensible): `claude`, `codex`, `opencode`, `gemini`,
`aider`, `amp`.

**Layer B — activity heuristic.** `PaneActivity` (lock-free atomics,
stamped by the reader thread and the UI thread) distinguishes **spontaneous**
output from typing echo (output ≤ 350 ms after an input = echo), tracks output
episodes (runs) and a rolling byte window.

## 3. State machine (pure, injected clock)

Evaluated at the 1 s tick, per pane (`PaneAgentState::tick`):

```
Working = silence < SILENCE && run ≥ MIN_RUN && recent bytes ≥ MIN_WORK_BYTES
Done    = pending_attention (armed: silence ≥ ATTENTION_SILENCE
          && Working episode observed ≥ ATTENTION_MIN_WORK && unacknowledged)
Idle    = otherwise (agent present)
```

Completion is judged on the **Working episode observed by the ticks**, at
boundaries stamped on the **reader's output timestamps** — not on the tick
clock: a real ~2-3 s turn is only seen by 1-2 ticks and, measured at the
tick, would miss the floor depending on the phase. Two episodes separated by
less than `ATTENTION_SILENCE` merge (tool call) — except an already
**acknowledged** episode: a trailing post-acknowledgment redraw (resize) does
not re-arm an already-seen green. Judged on the episode, **not on the raw
run**: at the end of the turn, the agent's TUI emits trailing redraws (the
prompt coming back, the "esc to interrupt" bar erased) that start a tiny run
again and would disarm a condition sitting on the last run.

| Constant | Value | Against which false positive |
|---|---|---|
| `ECHO_WINDOW_MS` | 350 ms | typing echo / navigation in the agent's TUI |
| `SILENCE_MS` | 2.5 s | sub-second TUI spinner ⇒ true silence = no work |
| `MIN_RUN_MS` | 1 s | one-shot prompt redraw ≠ work |
| `MIN_WORK_BYTES` | 200 B / 2.5 s window | low-rate animated prompt stuck in Working |
| `ATTENTION_MIN_WORK_MS` | 2 s of observed episode | banner / resize redraw ⇒ never green |
| `ATTENTION_SILENCE_MS` | 6 s | silent pause ≤ 6 s mid-turn ⇒ no Working→green flap |

**Told turns.** A pane whose chat hears each turn's end — Codex, on or off its daemon,
and opencode ([`conversation-agents.md`](conversation-agents.md)) — takes its badge from
the chat instead (`PaneAgentState::tick_told`): `Working` while the turn runs, `Waiting`
while a request has stood for 1 s (opencode's `--auto` answers its own within
milliseconds), `Done` as the turn ends, with no silence to wait out; its output says
nothing more, so a silent command no longer turns green and a redraw no longer spins.
A turn worked before the chat opened still turns green. Codex's *Action Required* title
is `Waiting` too. The heuristic comes back while the connection is down. Claude Code
keeps the heuristic.

The 2.5 s / 6 s asymmetry is intentional: the spinner drops back quickly, the
green only arrives after a silence markedly longer than a mid-turn pause.

## 4. Accepted limitations

- **tmux/screen**: an agent inside a multiplexer lives in another session /
  another tty — invisible to the probe (the PTY's foreground is the tmux
  client). Documented, not worked around.
- **Heuristic, not protocol** (all but told turns, §3): no Claude Code hooks nor Codex notify
  (phase C dropped — too invasive). An agent that "thinks" without writing
  anything for ≥ 2.5 s drops back to `Idle`/`Done`; acceptable, agent TUIs
  animate their spinner continuously during tool calls.
- **Fully silent tool call > 6 s**: indistinguishable from a turn ending
  in silence — the green arms mid-turn, the spinner replaces it on output
  resumption, and it re-arms at the true end (nothing is lost).
  Rare in practice (cf. spinners above). A **sustained** banner/redraw
  **≥ 2 s** (`ATTENTION_MIN_WORK_MS` floor) stays indistinguishable from a
  short turn: a trade-off accepted in favor of genuine short turns.
- **macOS only** (libproc probe); other targets ⇒ structural `None`.

## 5. Completion notification & cross-repo view

The badge closes the loop on the active workspace; these two sinks close it
across the rest. Both read the same per-pane `AgentBadge`, so no new detection.

**Native notification on `Working → Done`.** On the rising edge
(`newly_completed`: `now == Done && prev != Done`, one-shot per episode), helm
posts a macOS banner — title *"Claude finished"*, body `repo · branch`
(`notify` module). On the rising edge into `Waiting`, unless the user is on the pane:
*"Codex needs you"*. Gated by a Preferences toggle (*Agents → Agent
notifications*, on by default); clicking the banner is a no-op — focus is the
dashboard's job.

The **watcher thread** detects the edge and posts it, never a frame: a helm in
the background is App Napped within seconds and draws no frame, a hidden one none
at all (measured: the edge reached `Done` on time, the banner never left).

Two backends behind `notify::post`. From the `.app`, **`UserNotifications`**:
the banner carries helm's own bundle identity, the only form the system
attributes to *helm* — listed under its name in System Settings › Notifications
and, decisively, allowlistable in a **Focus mode**, which otherwise suppresses
it outright. `notify::install` runs once at startup (main thread, after
`NSApplication` exists): it requests authorization — system prompt on first
launch, a refusal being the user's answer, not an error — and registers the
presentation delegate, without which macOS drops the banner whenever helm is
frontmost, i.e. the common case, since the agent that just finished runs in one
of helm's own background tabs.

Outside a bundle (`cargo run`, tests) the process has no bundle identifier and
`UNUserNotificationCenter` raises an uncatchable exception, so `install` probes
it once and the fallback stays `osascript -e 'display notification …'` on a
detached thread (the ~100 ms subprocess never blocks the UI). That path needs no
entitlement, but the banner is attributed to **Script Editor** — wrong app, and
no Focus mode can allowlist it as helm. macOS also refuses authorization to a
bundle sitting outside a standard location (*"Notifications are not allowed for
this application"*), so the backend can only be verified from an installed
`.app`, not from a scratch build directory.

**Cross-repo agents dashboard** (`CentralMode::Agents`, in-layout — *not* a
full-window page). Reached from an **Agents entry** under a **Helm** section
label at the top of the left sidebar (mirroring the Projects section above the
repository list) or via `Cmd+Ctrl+0` ([`keybindings.md`](keybindings.md) §1),
shown **once the workspace has a project** — hidden on the
first-launch empty state, where no agent can run; the entry carries the
workspace-wide max badge (orange dot = needs you, accent spinner = working, green dot = a finished turn). Under the
entry, one indented **child row per `Done` agent**, in workspace order, then one per `Waiting` agent, which leaves once answered:
clicking one focuses that pane, and `Cmd+J` ([`keybindings.md`](keybindings.md) §1) focuses the
**first** of them — focusing acknowledges the green, so the row drops and the next press
reaches the following finished agent. Opening it sets
the central area to the dashboard while the **project sidebar stays** (the entry
highlighted); the per-repo git panel is **hidden** (the view is cross-repo).

The dashboard is a **wall of live terminals** (a Claude pane on its chat shows its
chat, [`conversation.md`](conversation.md) §14) — its only view, the title bar carrying
the wall's **pager** (below) in the view switch's place: a
**header strip** listing every running agent as a **chip**, over the mirrored
terminals of the ones picked from it.

The strip is grouped into **one cluster per project**: a **title line** — the project's
name behind a box tinted in the project's hue — the hue its sidebar monogram wears — so the two
read as one project — **over the row of chips** it heads, one per agent running in it.
Clusters follow workspace order, so a project and its worktrees stay adjacent, and they
read apart by **proximity**: chips of one project sit tight, projects sit a hairline apart.
Naming the project once, as a heading rather than as a first item in the row, is what buys
the chips their room. Each carries the agent's **state
indicator** (accent arc spinner / green dot + faint static halo / hollow grey ring) and
then only what tells one of that project's agents from the next, **a line each**: its
worktree's **branch** in mono over the **name of the terminal** it runs in
([`terminal.md`](terminal.md) §4: its pane's own name, else its tab's), quieter — side
by side the two read as one long string, stacked they read as two facts. Where the
project, the branch *and* the tab all match another agent's (a worktree running four
`Claude Code` tabs), the tab takes a **`#n`** in workspace order: nothing else is left to
tell those apart, and the chip and its wall band wear the same number so they cannot
disagree. The agent's **name is not painted**: a strip of identical `Claude`
labels drowns the one thing that identifies a terminal; it rides on the chip's **hover
text** with the project, and on the accessibility label. Clicking a chip **shows** that
agent's terminal on the wall, or
**hides** it when it is already there; a chip whose agent is on the wall is filled
in its project's hue. At most **`MAX_SHOWN` = 4** terminals are shown at once on a
**page** — past that the remaining chips read **disabled** and say so on hover, since a
fifth pane would leave none of them watchable; hiding one, or moving to another page, is
how room is made.

The strip is **one row of clusters** and scrolls **sideways** past the window's width, so
its height is the same whether one agent runs or twenty and the wall keeps all the rest. The
scrollbar is floating, so the strip says for itself where it continues: each scrolled edge
**fades into the canvas** rather than cutting a chip flush. And a cluster scrolled past its
own title does not leave its chips anonymous — the title **pins** at the strip's left edge,
on its own line and so clear of the chips passing beneath, until the next cluster's title
takes its place.

The wall is laid out by the **terminal's own split tree**
([`terminal.md`](terminal.md) §5), not by a layout of its own, so it behaves
exactly like a workspace tab: **drag a seam** to resize, **drag a tile's grip**
(top-right, on hover) onto another to re-split on that edge or **swap** on its
centre, and the **focus / resize chords** ([`keybindings.md`](keybindings.md) §2)
drive it — split and close are not routed, a tile mirrors an agent the tree
neither creates nor kills. Showing an agent **splits the roomiest tile across its
longer axis**, so one fills the wall, two sit side by side, and a third and fourth
subdivide the youngest region (the tiles already placed keep their spot, and a wall
the user resized or rearranged keeps its shape). Hiding one gives its room to its
sibling. The composition is **session state**, deliberately not persisted: an agent
key only means something while its pane runs, and the wall drops the tile of an
agent that stopped running. Opening the dashboard **seeds** the wall with the agent
the page selects anyway (Waiting > Working > Done > Idle, ties by workspace order), so the
view never opens on an empty grid; a wall the user then empties **stays** empty for
the rest of the visit, with a hint pointing back at the header.

The wall comes in **`PAGES` = 4** compositions, flipped between by a discreet **pager**
centered in the **title bar**, shown while an agent runs. One small
numbered button per page — the page on screen **filled**,
a page holding terminals **outlined**, an empty one a bare digit, with the count on hover.
A page owns its agents *and* its geometry, so a set-up can be parked whole and come back
exactly as it was left rather than being taken apart to watch something else; the
four-terminal cap is **per page**. Flipping is not a selection of its own: the keyboard
follows the tile the page it opens left focused, and a page that has nothing on it stays
empty until a chip is clicked (the seed only ever fires on the first frame of a visit).
Pages are session state like the walls themselves, and an agent that stops running loses
its tile on **every** page, on screen or parked.

Each tile is a **status band** over its pane, flush and full-bleed — no card frame,
no gap: the band carries the state indicator, `project · branch` (the project first
and firmest — a tile stands alone, so unlike a chip it names its project itself), the tab
with its `#n` where it has one, the state caption (*Working…* / *Needs you* / *Finished Nm ago* / *Idle*) and a discreet
**jump icon** (external-link, clear of the grip's corner), and it wears the
project's hue — firmest on the tile the keyboard drives, lifting under the pointer.

A **finished** turn is the one state worth spotting from across the screen, and a
badge dot is too small to carry it: on `Done` the band **goes green, whole** — it drops
the project's hue for a `git.added` fill far past the hue's own tints (firmer on the
active tile, lifting under the pointer as ever). Its labels flip to ink that holds over
the green — the state dot included, since it is painted in that very color. The repo
still leads the band, so a tile going green does not stop saying whose it is.

The **arrival** gets one beat of motion: the band lifts to a brighter green and settles
over ~0.7 s (a header chip, which keeps its surface, gets a ring out of its dot
instead). It marks the *event*, not the state — the window is bounded, so unlike a
looping pulse it stops booking repaints and lets the app sleep while the green lingers
(the reason the dot itself is static). It is measured from the **rising edge** into
`Done`, never from the last output — the badge only turns green once the silence window
has passed — so a completion the user was not there to see simply never flashes.
The pane below it is the **same terminal widget as the workspace**, mirrored live
and fully interactive (read / scroll the scrollback, type a reply,
`Esc`-as-interrupt). Only the **selected** tile is *active* — the single
`selected_agent` that owns the keyboard focus lock; every other pane recedes behind
the **split-unfocused dim** it applies to itself, so no extra mark is needed on the
wall. Clicking a band or a pane selects that tile; the jump icon **focuses** that
pane in its workspace instead — activates the repo, its tab, sets pane focus,
switches back to the terminal. The selection is a stable `(repo, tab, pane)` triple
that survives the per-frame agent-list rebuild; if its tab/pane closes it is dropped
and the **most urgent** agent re-picked (Waiting > Working > Done > Idle, ties by workspace
order).

Leaving the dashboard: picking any project, or `Esc` — **except** when a mirrored
terminal holds keyboard focus, where `Esc` reaches the agent as an interrupt
(the dashboard stays). Because the page stays `Main`, the regular worker drain
keeps the watch live; viewing the dashboard does **not** acknowledge greens (focus
gating excludes `CentralMode::Agents`).

## 6. Per-worktree agent list (sidebar accordion)

Under each sidebar **worktree row**, the agents running in that worktree — every pane
of every tab whose badge is not `None` — listed as **child rows**, one per agent pane,
in workspace order (tab, then pane: stable, so rows never jump on a state change).

**Disclosure.** A worktree row with at least one agent reveals a small **chevron**
while it is **hovered**, in the gutter left of the row icon — it costs the row no width; a row without agents has none. Clicking it folds/unfolds the list without
selecting the row. **Folded by default**; the open state is **per worktree** and
**persisted** ([`worktrees.md`](worktrees.md) §5). Folded or open, the row keeps its
max badge in place of its icon (§1) and its `+N −M` diffstat at the right edge.

**Agent row.** The open list hangs on a **thread**: a thin line in the project hue
dropping from under the worktree icon, with a rounded branch to each agent ending just
short of its state indicator — no background, the line alone ties the agents to their
worktree. One line, **24 pt**, aligned on the worktree's label column: the
agent's **state indicator** (§1: spinner / green dot / grey ring) then its **recap**,
truncated, the full text on hover; the recap is `text.primary` while the agent works,
`text.secondary` once done, `text.muted` at rest. Nothing else — no agent name, no terminal name, no
elapsed time: the space is the sidebar's scarcest. Clicking it **focuses** that pane
(activates the worktree, its tab and pane, back to the terminal view), which
acknowledges a green like any pane focus (§1).

**Recap** — what the agent is doing, resolved per pane at the 1 s tick:
1. the pane's **OSC title** — Claude Code titles its terminal with the session topic
   (`✳ Fix login redirect`; a braille spinner glyph replaces `✳` while it works): a
   leading status glyph and its space are dropped;
2. otherwise the agent's **display name** (`Codex`).

The **Done** child rows under the Agents entry (§5) carry the same recap instead of
`branch · tab`.

**Last prompt (hover).** For a Claude Code pane, the agent row's hover text adds the
session's last prompt. The link is exact, no guessing: the agent's **pid** (found by the
§2 probe) names `<config>/sessions/<pid>.json`, which gives the session id and its cwd;
the transcript is `<config>/projects/<cwd, non-alphanumerics → '-'>/<session>.jsonl`
(else found by file name among the project folders), and its last `last-prompt` entry
is the prompt. `<config>` is the process's own `CLAUDE_CONFIG_DIR` (read from its
environment), else `~/.claude`. Read on the watcher thread, the transcript's tail only,
again only when its mtime moves. Anything missing or unparsable ⇒ no prompt line
(fail-safe: these are Claude Code's internal files).

## 7. Out of scope for v1

Configurable watchlist in Preferences; agents under tmux; in-app
notification-center history; a *failed* agent state; *needs you* for Claude Code.
