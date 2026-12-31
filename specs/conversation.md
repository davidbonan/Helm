# helm — Conversation view (Claude Code as a chat, on the phone and the Mac)

On the phone, a Claude Code agent reads as a **conversation**: the user's messages
as bubbles, Claude's answers as rendered markdown, its actions as compact rows,
and the question it waits on as **buttons**. The terminal mirror
([`remote.md`](remote.md) §7) stays one tap away: same process, same session —
switching view changes nothing on the Mac. Modules: `conversation` (domain:
session events, feed, waits, rendering) + `remote::chat` (one phone following one
pane). Codex and opencode get the same chat through their own channels:
[`conversation-agents.md`](conversation-agents.md).

## 1. Principle — Claude Code's hooks, nothing scraped

Claude Code keeps running **as a normal interactive TUI** in its pane. helm adds
**one plugin**, loaded by every Claude Code run in a pane (§3), and learns
everything from Claude Code's **documented hooks** (code.claude.com, *Hooks
reference*) — but the suggested next prompt, which no hook reports: the same
plugin's mod forwards it from `prompt.suggest` (§14):

| Need | Hook |
|------|------|
| which pane runs which session; `/clear`, `/resume`, compaction | `SessionStart` (`source`), `SessionEnd`, `PreCompact`, `PostCompact` |
| the user's messages | `UserPromptSubmit` (`prompt`) |
| Claude's text, including between tool calls | `MessageDisplay` (`message_id`, `index`, `delta`, `final`) |
| tool calls and their outcome | `PreToolUse` (`tool_use_id`, `tool_input`), `PostToolUse` (`tool_response`), `PostToolUseFailure` (`error`, `is_interrupt`) |
| what Claude waits on, **and the answer** | `PermissionRequest` — a blocking hook whose output decides: permission, `AskUserQuestion`, `ExitPlanMode` (§5) |
| the turn ended | `Stop` (`last_assistant_message`) |
| a subagent's calls, apart from the main thread's | `agent_id` on its tool hooks; `SubagentStart` (`agent_id`, `agent_type`) |
| background work: what started, what ended, what still runs (§4.4) | `PostToolUse` (`tool_response`), the task notification Claude Code submits as a `UserPromptSubmit`, `TeammateIdle` (`agent_id`), `Stop` (`background_tasks`, `session_crons`) |

helm never reads the TUI's screen, never sends arrow keys to answer a menu, never
parses the transcript JSONL (*"internal to Claude Code and changes between
versions"* — Claude Code docs, *Sessions*). Typing into the pane stays only for
what the user types themselves: the composer's message and Stop (`Esc`).

**Transparent switching.** While a `PermissionRequest` hook waits, the TUI shows
its own dialog at the same time (§13): whichever answers first wins — the phone
through the hook, or the Mac through the dialog. Nothing is locked, nothing is
mirrored by guesswork.

## 2. Scope

| In | Out (§12) |
|----|-----------|
| Every Claude Code run in a pane: launched by helm, a workflow, or typed by hand (`claude`, an alias, a wrapper) (§3) | Agents other than Claude Code, Codex and opencode ([`conversation-agents.md`](conversation-agents.md)), a Claude Code outside helm: terminal only |
| The whole conversation of the sessions helm launched or resumed (journal, else Claude's transcript, §4.3) | Subagent threads, the context Claude Code injects |
| Buttons for a permission, an `AskUserQuestion` (incl. multiSelect and a free answer), a plan approval | Other menus (`/model`, `/config`, MCP elicitation…): the terminal |
| Composer: send, stop, paperclip ([`remote.md`](remote.md) §7.5), slash commands of the worktree | Editing or deleting a message, rewinding |
| Tapping a file, an image or a URL in the chat | Tool outputs (command output, file contents): the terminal shows them |
| Background work — shells, agents, scheduled prompts: what runs, what ended (§4.4) | Stopping a background task, reading its output |
| Phone, and a pane on the Mac (§14) | — |

## 3. Launch — helm's plugin

**One plugin, in every pane.** helm writes a Claude Code plugin,
`<support>/claude-plugin/` (`claude_plugin`), and every pane it spawns (a shell, an agent, a
workflow's tab) puts its folder first in `CLAUDE_CODE_PLUGIN_DIRS`, the user's
own folders after it. A second, tiny one beside it carries the usage limits (§15). Any Claude Code started in the pane loads it, however it
was started — `claude`, an alias (`cc`, `ccp`), a wrapper, a script — and
whatever its config dir (§13.2): no setting, no option typed, no command
rewritten, nothing written to a Claude config dir. A Claude Code started outside
helm does not have the variable and loads nothing.

**Its hooks.** `hooks/hooks.json` declares helm's binary for every hook of §1
plus the workflow ones ([`workflows.md`](workflows.md) §6), beside the mod's
`modules` (§14): `helm hook`, reading the hook's JSON on stdin (its event in
`hook_event_name`) and forwarding it on the control socket with `HELM_PANE` and
`HELM_WORKFLOW_RUN` when set. Written at startup when its content differs: a
session reads it as it starts. A hook exits `0` fast, except `PermissionRequest`
(§5), whose `timeout` the plugin raises to a day. The user's own settings and
hooks are untouched — the plugin's add to them.

**Its context and skill.** `helm hook` answers `SessionStart` with one line of
context, and the plugin ships the `helm:dev-server` skill: how an agent drives the
worktree's Run server ([`cli.md`](cli.md) §10).

**Which pane.** Every pane helm spawns exports `HELM_PANE=<pane id>` and
`HELM_SOCKET=<its app's control socket>`; Claude's hooks inherit them (§13). A hook
event names its pane by the first, its session by `session_id`; `helm hook`, of
whichever build, forwards to the second, so the app that owns the pane hears it.

**Only the pane's own session.** `helm hook` walks its parent processes up to the
helm app: under two Claude Code processes it is the hook of a `claude -p` that
another session ran from a tool, and sends nothing — the pane's conversation stays
its own.

**Clearing the earlier hooks.** Earlier builds gave helm's sessions
`--settings '<support>/hooks/claude.json'` and, with *Chat with Claude typed in
terminals* on, merged `'<helm>' hook --typed` into the user settings of the
Claude config dirs listed in the prefs (`hooked_claude_configs`). Once, at
startup, helm takes its handlers out of each of those `settings.json` (the
groups, events and `hooks` they leave empty with them; a file that is not a JSON
object is left alone, its error a toast; none is tried again), deletes
`<support>/hooks/` (`claude.json`, the former mod folder) and drops the two
prefs. A dev build leaves an installed app's handlers to it. `helm hook` still
accepts `--typed`, and ignores it.

A pane whose Claude Code does not load the plugin (`CLAUDE_CODE_PLUGIN_DIRS`
overwritten by the user's shell rc) never sends `SessionStart`: its chat is
unavailable (§6).

## 4. Events → feed

### 4.1 Entries

Per session, events build an ordered list of **entries**:

| Event | Entry |
|-------|-------|
| `UserPromptSubmit` | **User** message: `prompt` (markdown), without the `<pasted_content id="…">` tags Claude Code wraps each paste in. Claude Code turns a pasted image path into an `[Image #n]` tag and no hook carries the path: the images helm pasted into the pane since the last prompt (phone uploads) fill the tags in order, as thumbnails; a tag left over (an image pasted on the Mac) is a placeholder tile |
| `MessageDisplay` | **Assistant** message, keyed by `message_id`: `delta`s appended in `index` order, `final` closes it. A new message goes **before the calls still pending at the end of the feed**: its response's `PreToolUse` fires before it shows, and no later response starts while they run (the entries after it move down and are sent again) |
| `UserPromptSubmit` whose `prompt_id` is a turn's already seen | **Queued** message (§4.2), not yet an entry; closes no call |
| `UserPromptSubmit` whose `prompt` is a task notification (§4.4) | **Background** entry, never a user message; it closes no call and releases no wait (§5): the user typed nothing |
| `PreToolUse` | **Tool** call, `pending`, keyed by `tool_use_id` |
| `PostToolUse` | closes it: **done** |
| `PostToolUseFailure` | closes it: **error** (`error`), or **interrupted** when `is_interrupt` |
| `PreToolUse` / `PostToolUse` / `PostToolUseFailure` with an `agent_id` | a **subagent's** call: no entry, counted on its `Agent` row (below) |
| `PermissionRequest` answered `deny` by helm | closes the pending call of that tool: **declined** |
| a typed `UserPromptSubmit` / `Stop` / `SessionEnd` with calls still pending | closes them: **not run** (declined or interrupted in the terminal — no hook says which) |
| `PostCompact` | **Compacted** divider |
| `SessionStart` `source: resume` | the session's journal replayed (§4.3), else its transcript read back, else an *Earlier messages are in the terminal* divider |
| `SessionStart` `source: clear` | new session: the feed resets (`chat_reset`) |

Tool rows show the tool name + a **subject** from `tool_input`:

| Tool | Subject | Detail line |
|------|---------|-------------|
| `Bash` | its `description`, else the command's first line | the command (monospace) |
| `Read` / `Edit` / `Write` / `NotebookEdit` | the path, relative to the cwd (`~/…` outside, `…/<last two>` when long) | — |
| `Grep` / `Glob` | the pattern | — |
| `WebFetch` / `WebSearch` | the URL / the query | — |
| `Task` / `Agent` | its `description` | — |
| `Monitor` | its `description`, else the command's first line | — |
| `TaskStop` | what the task it ends does, else its id | — |
| any other | its first string input | — |

**A subagent's calls** fold onto the `Agent` row that launched it: *N actions*,
and while the subagent runs its latest call underneath (tool name + subject).
`SubagentStart` binds its `agent_id` to the oldest pending `Agent` call that has
no subagent yet; the call's result settles it (`tool_response.agentId`, and
`totalToolUseCount` as the count). A call whose `agent_id` is bound to no row (a
subagent launched by a subagent) is not shown. A subagent's `PermissionRequest`
is a prompt of its own, beside the main thread's (§5).

Special calls:
- `AskUserQuestion` → **Questions** entry from `tool_input.questions` (header,
  text, options, `multiSelect`); closed by `tool_response.answers`, or *Skipped*.
- `ExitPlanMode` → **Plan** entry from `tool_input.plan` (markdown); *Approved*
  when it closes done, *Rejected* when declined or not run.
- Hidden: `ToolSearch`, and a `Write` / `Edit` to the plan file
  (`tool_input.planFilePath` of the next `ExitPlanMode`, or a path under
  `<config>/plans/`).
- A `Read` of an image → a thumbnail under the row, served from the path read.

### 4.2 Activity

**Working** from `UserPromptSubmit` to `Stop`: the phone offers **Stop** and queues
messages (the header's badge already shows the state). **Compacting** from
`PreCompact` to the next hook but a `Notification` (`PostCompact`, else the turn's
`Stop`): working too, since a `/compact` sends no `UserPromptSubmit`; live only, never journaled.
An interrupt (`Esc`) sends no `Stop`: Claude's session file leaving `busy` / `waiting`
for `idle` (`shell` while a background shell lives) after the turn began ends *working*
too — an older `idle` was read before the prompt, and a silent terminal (first seconds
of a turn, a long call, a dialog) ends nothing. Without
a `status` in that file, the pane's activity ([`agents.md`](agents.md) §2, layer B)
going idle does. A resumed session's turn is over, whatever its journal left open.

**Queued**: a prompt typed while Claude works is held by Claude Code, and its
`UserPromptSubmit` fires at once with the running turn's `prompt_id` (§13.3) — the
only hook it gets. The feed keeps it apart, oldest first, until Claude Code hands it
over: with the results of the turn's calls (the result that leaves no main-thread
call pending), or, the turn over, as a turn of its own — no `UserPromptSubmit`, its
first hook bears an unseen `prompt_id`: the held messages become user entries there,
pending calls *not run* (an `Esc` runs the queue next), working again. A new turn
opened by a prompt of its own means the queue was taken back in the terminal: it is
dropped; so it is at `SessionStart` / `SessionEnd`. A hook with no `prompt_id`
(older Claude Code) reads as before: every prompt an entry at once.
**Lost prompt**: Claude Code kills a hook that takes 30 s and runs the turn anyway.
A text, a call or a `Stop` whose `prompt_id` is unseen, with nothing queued, reads the
turn's prompt from the transcript (`promptId`) and places it first, journaled like a hook's.
**Taking back** (Mac §14, phone §9): helm types `↑` — Claude Code moves its queued
messages into its field — then one `Ctrl+U` + `Backspace` per row they may fill,
counted generously (a line wraps; both keys do nothing on an empty field), and drops
the queue; the turn runs on.

**Waiting on background work**: the turn is over and a task of §4.4 still lives —
Claude Code will start a turn of its own when one ends. The strip (§9) says *Waiting
on N background tasks*; no **Stop**, the composer sends as at rest.

### 4.3 Journal

Hooks only report what happens live, so helm keeps each session's events in a
journal of its own, `<support>/conversations/<session id>.jsonl` (the event, its
hook input trimmed to the fields of §4.1 and §4.4, its `prompt_id`, a timestamp;
an edit's line counts stand for its texts),
appended as they come: a replay places queued messages where they were delivered.
Opening the chat replays it; `SessionStart` `source: resume` keeps appending to
the same journal. A resumed session with no journal reads its transcript
(`transcript_path`) back as the hooks it sent (`conversation::transcript`): typed
messages (a command as `/name args`), answer texts, calls and their results,
compactions; subagent threads (`isSidechain`), injected context (`isMeta`, text
in Claude's own tags), compaction summaries and `<synthetic>` answers skipped; a
task notification reads as its **Background** entry, an `Agent` call takes its
count from its result. An
unreadable transcript leaves the divider *Earlier messages are in the terminal*.
Journals of sessions untouched for 30 days are deleted at startup.

### 4.4 Background work

What outlives the call that started it — a shell command, an agent, a monitor —
and the prompts Claude Code scheduled. Per session, beside the feed: the **live
tasks** (kind, description, when it opened), the **finished tasks** — those that ended
while others ran on, forgotten once nothing runs — and the **scheduled prompts**.

| Event | Effect |
|-------|--------|
| `PostToolUse` of `Bash` whose `tool_response` has a `backgroundTaskId` (asked with `run_in_background`, or moved there on a timeout) | a **shell** task opens under that id, described by its row's subject |
| `PostToolUse` of `Agent` whose `tool_response.status` is `async_launched` | an **agent** task opens under `agentId`, described by its row's subject; its subagent's calls keep counting on the row (§4.1) |
| `PostToolUse` of `Agent` whose `tool_response.status` is `teammate_spawned` (agent teams) | the same: a teammate is an agent task under its `agentId` |
| `TeammateIdle` | the teammate's task closes: its turn is over, it stays at rest |
| `SubagentStart` of an agent whose task closed | the task runs again on its row: Claude sent it another message |
| a **task notification**: `UserPromptSubmit` whose `prompt` is a `<task-notification>` block (`task-id`, `tool-use-id`, `status`, `summary`) | the task `task-id` closes; a **Background** entry: the subject of the call that opened it (else `summary`) and `status` — an error unless `completed` or `stopped`. One that names several `task-id`s (left unfinished by an earlier process) closes them all under its `summary`. An agent may notify again each time it stops: one entry each |
| `PostToolUse` of `TaskStop` | the task its `task_id` names closes, *interrupted*: no notification follows |
| a **monitor event**: a `<task-notification>` with no `status` (`task-id`, `summary`, `event`) | no task closes; a neutral **Monitor** entry: the first line of `event` |
| `Stop` (`background_tasks`: what still runs; `session_crons`) | both lists are **set** from them: a task helm did not know opens (a monitor, a workflow, a teammate…: its `type` and `description`), a live task they no longer list closes without an entry; a teammate stays listed at rest as at work, under an id no other hook gives, so it opens nothing and only closes the teammate's task once its description is gone; a subagent that was over and is listed again (Claude sent it another message) runs again on its row; the scheduled prompts are replaced (`schedule`, `prompt`) |
| `SessionStart` `source: resume`, `SessionEnd` | both lists empty: the tasks died with the process |

The row of a call that opened a task carries a *background* tag and reads
**running** while the task lives, then done — *interrupted* when stopped, error for
any other `status` of its notification than `completed`.

## 5. Waits — answered through the hook

`PermissionRequest` blocks Claude Code until its hook answers or exits; the TUI
shows its dialog meanwhile. `helm hook`, run for it, forwards the request
and **waits on the control socket** for helm's reply, which it prints and exits:

| helm replies | when |
|--------------|------|
| a **decision** (below) | the phone answered |
| **nothing** (exit `0`, no output) | the request is over without the phone: the same tool's `PostToolUse` / `PostToolUseFailure`, a typed `UserPromptSubmit`, `Stop` or `SessionEnd` of the session — the user answered in the terminal |

**Whose request.** The hook's `agent_id` tells a subagent's request from the main
thread's: it is about that subagent's own call, and leaves with that call's result, a
later request of the same subagent, or the subagent's end — never with the main
thread's `Stop` or a typed prompt, which a background subagent outlives. Several wait
side by side, the oldest shown.

`Esc` in the terminal kills the hook (§13): its socket closes, helm drops the
request. A late phone answer to a dropped request is refused (`choose_failed`,
§8) — and would be ignored by Claude Code anyway (§13). The hook's `timeout` is
`86400`: an expired hook only ends the phone's buttons, the TUI dialog stays.

The request becomes a **prompt** on the phone, by `tool_name`:

| Tool | Prompt | Buttons → decision (`hookSpecificOutput.decision`) |
|------|--------|-----------------------------------------------------|
| `AskUserQuestion` | **Questions**: every question of `tool_input.questions` on one sheet, *k of n*, header chip, *Select all that apply* for multiSelect, a **free answer** field per question | **Submit** → `allow` + `updatedInput` = `tool_input` + `answers: {<question>: <label>}` — a multiSelect's labels joined by `", "`, a free answer as typed. **Skip** → `deny` |
| `ExitPlanMode` | **Plan**: `tool_input.plan` rendered | **Approve** → `allow` + `updatedInput` = `tool_input` + `updatedPermissions: [{type: setMode, mode: acceptEdits, destination: session}]`. **Approve, review edits** → same with `mode: default`. **Change…** → `deny` + `message` = the typed feedback |
| any other | **Permission**: *Allow `<tool>`?* + context card (subject + detail line of §4.1) | **Allow** → `allow`. **Always allow** (only when `permission_suggestions` is non-empty, its label from them) → `allow` + `updatedPermissions` = the suggestions. **Deny** → `deny`; **Deny with a note…** → `deny` + `message` |

A phone answers by `request` id (§8), never by screen position: there is no menu
to step through and nothing to mistype.

Menus with no hook (`/model`, `/config`, the trust dialog, an MCP elicitation):
the phone does not see them. A `Notification` of type `elicitation_dialog` shows
the bar *Claude is waiting for you · Answer in terminal ›*, and so does a dialog
Claude's session file reports (`<config>/sessions/<pid>.json`: `status` `waiting`,
`waitingFor` `dialog open`, read by the agent watcher each second) once open
500 ms — the warning `/model <alias>` may raise before switching; a shorter wait is
the switch itself. The dialog a second `Ctrl+C` opens over background work
(*Background work is running*) is in no hook nor in the session file (2.1.358): the
watcher reads its title on the pane's screen.

## 6. Availability

| State | When | The phone |
|-------|------|-----------|
| **Chat** | the pane's `SessionStart` was received | feed + buttons per §5; before the first message the agent's logo and name (§14) and the composer |
| **Terminal only** | not Claude Code (Codex, opencode: [`conversation-agents.md`](conversation-agents.md) §4.5, §5.5), or a Claude Code that did not load helm's plugin (no `SessionStart`: started before helm's update, `CLAUDE_CODE_PLUGIN_DIRS` overwritten) | the Chat toggle is disabled, its reason underneath: *This Claude session has no chat — restart Claude in this pane* |

No degraded middle state: every answer goes through a documented decision, so
there is no reading that can half-fail.

## 7. Rendering — server side, untrusted text

The server renders each entry to an **HTML fragment** (`conversation::render`,
`pulldown-cmark`); the phone inserts it as is. Every text comes from the model,
the user or a tool: **all of it is escaped**. Raw HTML in markdown renders as
text; a link keeps its href only when it is `http(s)` or a resolved local path
(below), else it renders as plain text. Headings keep their level (H1–H3, deeper
as H4); tables (header row, sideways scroll) and strikethrough are on.

**Links.** A markdown link, an inline-code span or a bare word of the text that
names an **existing** path (relative to the session's cwd, `~/`, absolute,
`file://`; `:line(:col)` kept, surrounding punctuation and backticks trimmed)
becomes a link, like the mirror's tap ([`remote.md`](remote.md) §7.6):
- inside the agent's worktree → the viewer, `#/pane/<id>/file/<path>?line=<n>` (a
  folder → the files view);
- outside it → a **file only**, never under `.git`: an opaque `data-link=<n>`; the
  tap sends `open_chat_link {id, link}`, the server mints the grant then (never at
  render: a long session names hundreds of paths) and replies `link` (§7.6 flow);
- `http(s)` URLs → a new Safari tab, marked `↗`.

**Images** become thumbnails (tap → full-screen lightbox, pinch to zoom, *Open in
viewer ›*): an image the user attached with a path (a Finder drop, a phone
upload), an image `Read`, an image path in Claude's text (below the message). An
image pasted on the Mac without a path reaches no hook: an *Image* placeholder
tile.

**Code blocks** get a **Copy** button (`execCommand('copy')`).

## 8. Wire protocol — additions to [`remote.md`](remote.md) §6

Phone → server:

| `type` | Payload | Effect |
|--------|---------|--------|
| `chat` | `{id}` | follow this pane's conversation (one view per connection: replaces a `watch`); the pane counts as **seen**; **no size claim** — the Mac keeps its size |
| `chat_history` | `{id, before, count}` | `count` (≤ 100) entries before index `before` |
| `answer` | `{id, request, button, answers?, message?}` | answer the pending request with the button of §5; `answers` for Questions (`{<question>: <label> \| [<label>…] \| <free text>}`), `message` for a note or plan feedback |
| `open_chat_link` | `{id, link}` | a chat link outside the worktree → `link` with a grant |
| `chat_thumb` | `{id, link}` | a thumbnail outside the worktree came into view → `chat_thumb` with a grant; images only |
| `withdraw_queued` | `{id}` | take the queued messages back out of Claude Code's queue (§4.2), writable panes only |

`send` and `key` work on a followed conversation as on a watched pane, without
claiming the size (Stop = `key` `Escape`). `unwatch` ends the chat too.

Server → phone:

| `type` | Payload | When |
|--------|---------|------|
| `chat_meta` | `{id, state, reason, writable, agent, product, not_running, reconnecting, commands: [{name, description}], models: [{label, description, command}], efforts: [same]}` | on `chat`, then when the state or `writable` changes |
| `chat_entries` | `{id, total, entries: [{index, kind, html}]}` | on `chat`: the last 40; then new or changed entries (a delta, a tool closing); reply to `chat_history` |
| `chat_reset` | `{id}` | a new session in the pane: drop the feed, entries follow |
| `sessions` | `{id, sessions: [{title, meta, command}]}` | the phone sent `/resume` alone (§14): nothing typed, the sheet opens |
| `show_terminal` | `{id}` | a `send` ran a built-in that answers in the TUI alone (§14): the phone shows the terminal |
| `session_started` | `{id}` | a Claude session starts in the **watched** pane (none, or an ended one, when the watch began): the phone opens its chat when its box is ticked (§9) |
| `chat_activity` | `{id, working}` | on change |
| `chat_suggestion` | `{id, text}` — `text` null or Claude Code's suggested prompt (§14) | on `chat`, then on change |
| `chat_prompt` | `{id, prompt}` — `prompt` null or `{request, kind, head_html, questions: [{header, text, multi_select, options: [{label, description}]}], buttons: [{button, label, style, note}]}` (`note`: the button asks for the user's text first) | a request opens or ends |
| `choose_failed` | `{id, reason}` | an `answer` to a request that is over (answered in the terminal, interrupted) |
| `chat_thumb` | `{id, link, grant}` | reply to `chat_thumb` |
| `chat_status` | `{id, status}` — `status` null or `{model, effort, context_percent, context_label, context_high, account}` (§15) | on `chat`, then on change |
| `chat_queued` | `{id, messages: [text]}` — the queued messages (§4.2), oldest first; an image's alone is empty | on `chat`, then on change |
| `chat_background` | `{id, headline, headline_at_rest, tasks: [{label, description, actions, started}], scheduled: [{schedule, prompt}]}` (§4.4) — `headline`: the strip's line; `headline_at_rest`: the same once the turn is over; `label`: *Shell*, *Agent*, else the task's `type`; `actions`: null or an agent's *N actions*; `started` in epoch ms, the phone counts from it | on `chat`, then on change |

An entry's `kind` ∈ `user`, `assistant`, `tool` (a Background entry too: a row among
the calls), `questions`, `plan`, `compacted`, `earlier`; a prompt's `kind` ∈ `permission`, `questions`, `plan`,
`in_terminal` (no buttons: *Answer in terminal ›*); `state` ∈ `chat`,
`terminal_only` (`reason` set); `writable` as a `screen`'s
([`remote.md`](remote.md) §6): an agent is in the pane's foreground. Button `style` ∈ `primary` (*Allow*, *Approve*,
*Submit*), `broader` (*Always allow*, *Approve* with auto-accept), `danger`
(*Deny*), `minor` (*with a note…*, *Change…*, *Skip*). **Slash commands**: Claude
Code's built-ins, then `.claude/commands/*.md` and `.claude/skills/*/SKILL.md` of
the session's cwd and of `<config>`, by name, with their frontmatter
`description`.

## 9. Phone UI

- **No header — a floating pill** (top centre, over the feed; the terminal keeps
  a fixed band under it): back chevron, the state badge, project + branch, and one
  icon that toggles **Terminal ⇄ Chat**. The chat is its own route,
  `#/pane/<id>/chat`. Opening an agent lands on Chat when it is available and the
  phone's **Open Claude in Chat** box is ticked (agents menu, `localStorage`,
  ticked by default), else on the Terminal; the toggle switches without changing
  that box; *terminal only* dims the toggle. A Claude session that starts while
  its terminal is on screen — an agent just launched (remote.md §7.2), a new run
  in the pane — switches to Chat on `session_started`, the box ticked; once per
  run, as on the Mac (§14).
- **Agents menu**: a tap on the pill's name opens a card over the page — every
  agent grouped under its project (badge; branch with its worktree's `+N −M`,
  none when clean; the agent's recap on a muted second line; the current one
  checked, a tap switches in place of the current history entry), the reason when
  the chat is unavailable, **Files**, and the **Open Claude in Chat** box. Text
  size is pinch only.
- **Feed** (newest at the bottom, sticks to it unless scrolled up, *Jump to latest*
  pill once 160 px above): user bubbles on the right (markdown, attached images as
  thumbnails above); Claude's messages full width, growing as deltas arrive; tool
  rows compact (status icon, name, linked subject, detail line, a *declined* / *not
  run* tag), consecutive rows of a turn grouped — the last 3 shown, and any call or
  subagent still at work, *N more actions ›* unfolds the rest; a Questions card (question → answer, *Skipped*; a
  question's line breaks kept, as on the sheet); a Plan card (rendered plan + status); *Conversation compacted* divider; errors in
  red. Within 1200 px of the top the feed asks `chat_history`, one page at a time; the
  page is **held** until the feed rests (no finger, no momentum): iOS overrides a
  scroll position written before, and the feed would load up to its first message.
- **Subagents and background work in the feed** (§4.1, §4.4): an `Agent` row ends
  with *· N actions*, its subagent's latest call on a muted line underneath while
  it runs; a call gone to the background carries a *background* tag — its mark
  turns, in the accent colour, while the task lives, the tag stays once it is
  over; a **Background** row (drawn as a tool row, grouped with them) when a task
  ends: mark, *Background*, the subject, its status as a tag — red unless
  `completed` or `stopped`.
- **Background strip** (top of the dock, over the status row) while a task lives
  or a prompt is scheduled, gone otherwise: a pulsing dot and *N running in
  background*, *Waiting on N background tasks* once the turn is over (*· M
  scheduled*; *M scheduled* alone, its dot still). A tap unfolds
  the list — label, description, an agent's *N actions*, the time since it opened
  (`58s`, `1m 42s`, `1h 03m`); a scheduled prompt as *Scheduled*, its first line,
  its schedule spelled out (*every 30 min*, *weekdays at 09:00*; a finer one stays a
  cron expression). A long list scrolls. Folded on each visit; read only.
- **Queued strip** (in the dock, under the background strip) while Claude Code
  holds messages (§4.2): *Queued · sent once Claude is ready*, **Edit** and
  **Cancel**, each message's first line (*…* when more follow; *Image* alone).
  Edit puts them back in the field, before what it holds; both send
  `withdraw_queued`. Read only: no buttons.
- **Waiting sheet** (bottom, over the composer) while a prompt shows: its head
  (*Allow Bash?* + context card; the questions, one block each, options as
  toggles or radio buttons plus a free answer field; the plan), its buttons by
  `style`, **Answer in terminal ›**. Collapsible to a bar *Claude is waiting for
  you · Show*. When the Mac answers first, the sheet closes on its own.
- **Composer**: the input card of
  [`remote.md`](remote.md) §7 (paperclip, field, Send) plus **Stop** while
  working; the slash commands as **one row of chips** above it, scrolling
  sideways, filtered by the `/x` word under the caret — at the field's start or
  after a space, anywhere in it (word starts); the first match is outlined, no
  description (the row scrolls, a description would not); a tap completes that
  word in place.
  While the field is empty, Claude Code's suggested prompt (§14) is its
  placeholder and that row's one chip, *Suggested by Claude* above it: a tap (or
  `Tab` on a hardware keyboard) fills the field.
- **Links and images** per §7; a granted file's back lands on the chat.
- **Read only** (`writable = false`): no composer, no buttons — the feed stays,
  *Claude Code is not running in this pane* under the pill (`/exit`, Claude
  killed); *The terminal was closed on the Mac* once the pane is gone. A pane
  whose Claude exited leaves the agents list, yet its conversation is still
  followed and its screen watched (*The agent has exited — read only*) — on a
  reload, a reconnection, the toggle — while the pane lives and its project is
  shown, the pill named by `pane` ([`remote.md`](remote.md) §6); a new Claude
  run in it brings the composer back.

## 10. Canary — the hooks contract, on real Claude Code

`examples/claude_canary` (by hand, after each Claude Code update; not in CI):
launches the installed `claude` through a login shell with `--model haiku`,
`HELM_PANE` and helm's plugin (`CLAUDE_CODE_PLUGIN_DIRS`), in tmux on a scratch git repo, and checks the
**contract** helm relies on — not the screen. `--via <alias>` launches through
an alias (`claude` by default). Each hook runs the canary itself: it logs the
input, then sends it to the canary's own socket, served by helm's hook delivery
and conversation store (a running helm keeps its socket); a hook killed by `Esc`
logs no release:

| Scenario | Must hold |
|----------|-----------|
| launch through an alias | `SessionStart` with `HELM_PANE` and `source: startup` |
| text, a `Bash` call, text | `UserPromptSubmit`, `MessageDisplay` before and after, `PreToolUse` → `PermissionRequest` → (helm `allow`) → `PostToolUse` with the same `tool_use_id`, `Stop` |
| permission answered in the terminal | `PostToolUse` arrives while the hook still waits |
| permission, `Esc` in the terminal | the hook process is killed |
| `deny` + message | the call ends declined, the message reaches Claude |
| questions, one multiSelect, one free answer | `tool_input.questions` shape; `allow` + `answers` → `PostToolUse` `tool_response.answers` equal |
| plan approval | `tool_input.plan`; `allow` + `setMode` → the next edit asks permission (`default`) or not (`acceptEdits`) |
| `/clear`, `--resume` | `SessionEnd` + `SessionStart` `source: clear` with a new id; `source: resume` with the same id |
| an `Agent` whose subagent calls a tool | `SubagentStart` with an `agent_id`, after the `Agent`'s `PreToolUse` — which carries none; the `Agent`'s `PostToolUse` has `tool_response.agentId` equal to it, and `status: async_launched` or a `totalToolUseCount`; the subagent's `PreToolUse` carry that `agent_id`; a `<task-notification>` with it as `task-id` when the subagent ends |
| a `Bash` with `run_in_background`, left to end | `PostToolUse` with `tool_response.backgroundTaskId`; a `Stop` whose `background_tasks` lists that id; then a `UserPromptSubmit` whose `prompt` is a `<task-notification>` with that `task-id`, the call's `tool-use-id` and a `status`; the `Stop` after it no longer lists the task |
| a scheduled prompt (`/loop`) | `Stop` with a `session_crons` entry (`schedule`, `prompt`) |
| the account's usage limits | after every answer, the mod's `UsageLimits` with both windows and their reset (a subscription) |
| a prompt typed while Claude writes | its `UserPromptSubmit` carries the running turn's `prompt_id`; the turn's `Stop`, then the queue's own turn with another `prompt_id` and no `UserPromptSubmit`; the store shows it as the last prompt, nothing left queued |

Prints PASS / FAIL per scenario with `claude --version`; a FAIL keeps the hook
log. Cost: a few cents of Haiku.

## 11. Testing

| Level | What |
|-------|------|
| Unit | event sequences (fixtures: hook inputs captured by the canary, anonymized) → entries: deltas joined, tool done / error / interrupted / declined / not run, questions answered / skipped, plan approved / rejected, hidden plan writes, compacted, clear; journal replay; the decision JSON of every button of §5; a queued prompt (recorded session) handed over with its call's result, run as the next turn, taken back, dropped by a new prompt; the keys that take it back |
| Unit (background) | a subagent's calls counted on its `Agent` row, no row of their own (bound by `SubagentStart`, settled by the result; two agents at once; an unbound `agent_id`), its permission request still a prompt; a task notification → a Background entry, pending calls and a wait left open; a shell and an agent task opening, closing on their notification (completed, failed) and on a `Stop` that no longer lists them; a `Stop` opening an unknown task and replacing the scheduled prompts; a teammate closing at rest though every `Stop` lists it, running again on another message, gone once no longer listed (recorded session); a resume emptying both; journal replay and transcript read-back giving the same rows |
| Unit (launch) | the plugin's `hooks.json` (every event, `PermissionRequest`'s `timeout`, the mod's `modules`); the mod's module; a pane's `CLAUDE_CODE_PLUGIN_DIRS`; clearing the earlier hooks (handlers out, the user's kept, empty groups dropped, a non-object file left alone) |
| Unit (render) | escaping (`<script>`, raw HTML, `javascript:` link), links (inside / outside / missing / `.git` / URL), image thumbnails, code block Copy |
| Business e2e | server on `127.0.0.1`, a fake `claude` that runs the plugin's hook commands with recorded inputs: `chat` → `chat_meta` + `chat_entries`; a new event → new entry; `PermissionRequest` → `chat_prompt`; `answer` → the fake hook prints the expected decision; the tool's `PostToolUse` first → the hook exits without output and the phone gets `chat_prompt` null, a late `answer` → `choose_failed`; hook killed → request dropped; a pane without `SessionStart` ⇒ *terminal only*; the fake quits → `chat_meta` `writable` false, and a new socket's `chat` still gets the meta and the entries, its `watch` a `pane` and a `screen` not writable; a background `Bash` → `chat_background` with its task, its notification → a `background` entry and an empty `chat_background`; a queued prompt → `chat_queued`, `withdraw_queued` → `↑` and a cleared row typed, an empty `chat_queued` |
| UI e2e (Mac) | a running background row and its tag, an `Agent` row's count, the strip folded then unfolded, a long list scrolled, *Waiting on N background tasks* said once; the queued tray, Edit and `↑` back into the draft, Cancel leaving the draft |
| Simulator | `.claude/skills/mobile`: chat feed, sheet (permission, questions with free answer, plan), slash chips, agents menu, lightbox, light theme; background rows and the strip, folded and unfolded |
| Canary | §10, by hand |
| Manual | iPhone on the LAN: follow a live turn in Chat, answer a permission, questions and a plan with buttons, answer one on the Mac while the phone shows it, tap a file and an image, switch to Terminal and back |

## 12. Accepted limitations and follow-ups

- A `claude` typed by hand in a shell, or a Start command whose program is a
  function or a script, gets no hooks: terminal only.
- A terminal-side decline and an interrupt are both *not run*: no hook tells
  them apart.
- Menus without a hook (`/model`, `/config`, trust dialog) are answered in the
  terminal; the phone does not know they are shown.
- A session resumed without a helm journal shows only what follows the resume.
- An image pasted on the Mac without a path shows as a placeholder.
- Tool outputs are not shown in the chat.
- A subagent's thread — its texts, its calls one by one — stays in the terminal:
  the chat shows a count and the latest call.
- Agents started by one response are bound to their rows in call order: two of
  them may swap counts until their results settle them.
- A teammate launched by a session older than the `TeammateIdle` hook of its helm reads as
  running until the team is gone.
- A monitor, a workflow or a scheduled prompt shows from the next
  `Stop` on, and a task stopped in the terminal leaves at the next one: no hook
  reports them as they happen.
- A background task cannot be stopped from the chat, nor its output read.
- Queued messages taken back with `↑` in the terminal stay listed until the next
  prompt or turn: no hook says so. Taken back from helm the instant Claude Code
  hands them over, they are dropped from the feed though Claude read them. **Edit**
  gives back the images helm attached, not one pasted on the Mac. All queued
  messages go back at once, as `↑` takes them: one alone cannot be cancelled.
- A queued message delivered within a turn is a `queued_command` attachment in
  the transcript: a session read back from it does not show it.
- A session read back from Claude's transcript shows the notifications that
  opened a turn, not those queued while a turn ran (the transcript keeps them as
  attachments).
- A shell-mode command (`!`) shows only when helm typed it, without its output: no
  hook carries either. One typed in the terminal is not in the chat.
- `@` lists only the files of a session whose cwd is a git worktree's root (the
  files sidebar's index), no folders, from the first letter after `@`; a path
  holding a space completes unquoted.
- Claude's thinking is not shown: its text reaches a mod only under the user's
  `showThinkingSummaries`, a setting helm does not write (§3).
- `MessageDisplay` and the hook answers of `AskUserQuestion` / `ExitPlanMode` are
  documented less than the rest (§13 is what was observed): the canary watches
  them.
- **Follow-up — phone**: swipe between agents; PWA manifest and icon.

## 13. Spike findings — Claude Code 2.1.334

Observed 2026-12-02, `ccp` (alias for `CLAUDE_CONFIG_DIR=~/.claude-perso claude`)
typed in a login zsh inside tmux, Haiku, every hook logged by a script.

| Question | Observed |
|----------|----------|
| Options after an alias | `ccp --model haiku --session-id <uuid> --settings <file>` started the session with that id, config dir `~/.claude-perso` (`transcript_path`), hooks firing |
| Pane env in hooks | `HELM_PANE=7` exported by the shell was in every hook's environment |
| TUI while `PermissionRequest` waits | the full dialog is drawn and usable (`Do you want to proceed? ❯ 1. Yes …`) |
| Hook answers while the dialog shows | dialog closes, call runs, TUI prints *Allowed by PermissionRequest hook* |
| Dialog answered in the terminal | call runs, `PostToolUse` fires, the hook process **stays alive**; its later decision has no effect |
| `Esc` on the dialog | the hook process is killed; no `PostToolUse*`, no `Stop` |
| `deny` + `message` | TUI: *Denied by PermissionRequest hook*; Claude reads `Error: <message>`; no `PostToolUseFailure` for that call |
| `PermissionRequest` input | `tool_name`, `tool_input`, `permission_suggestions` — no `tool_use_id`; the matching `PreToolUse` (with it) comes just before |
| `AskUserQuestion` | `tool_input.questions[]` = `{question, header, options[{label, description}], multiSelect}`; `allow` + `updatedInput` with `answers: {"Which color…?": "Blue", "Which pets…?": "Cat, Fish"}` answered both, TUI *Answered Claude's questions*; a free text (`"Neither, I like teal"`) accepted as is |
| `ExitPlanMode` | `tool_input` = `{plan, planFilePath}`, `permission_mode: plan`; `allow` + `updatedInput` + `setMode default` approved it and the next `Write` asked permission |
| Text between tools | `MessageDisplay` `{turn_id, message_id, index: 0, final: true, delta: "I will check the date."}` before the tool, another after it |
| `/clear` | `SessionEnd` `reason: clear`, then `SessionStart` `source: clear` with a new `session_id` |
| `--resume <id>` | `SessionStart` `source: resume`, same `session_id`; no event replays the history |

Not observed yet: a long `MessageDisplay` streamed over several `index`es,
`setMode acceptEdits`, `updatedPermissions` from `permission_suggestions`, the
hook `timeout` ceiling — the canary's first run covers them.

### 13.1 Background work — Claude Code 2.1.335

Observed 2026-12-03 by the canary (Haiku) and in helm's journals of real sessions.

| Question | Observed |
|----------|----------|
| The `Agent` tool | `PreToolUse` (no `agent_id`), `SubagentStart` `{agent_id, agent_type}`, then at once `PostToolUse` with `tool_response` = `{isAsync: true, status: async_launched, agentId, description, outputFile…}` — in the background even when asked `run_in_background: false`; the turn goes on and ends without it |
| A subagent's tool hooks | reach the pane's `helm hook` like the main thread's, with `agent_id` and `agent_type`; in a real session, 9 `WebFetch` calls between an `Agent`'s `PreToolUse` and its `PostToolUse` (an agent type that runs in the foreground) |
| `Bash` gone to the background | `PostToolUse` `tool_response.backgroundTaskId` and `backgroundOutputPath`; a transcript's also carried `timedOutAfterMs` |
| `Stop` | `background_tasks`: `{id, type: shell, status: running, description, command}`, `{id, type: subagent, status: running, description, agent_type}` — `id` is the `backgroundTaskId` / `agentId`; a task that ended is no longer listed. `session_crons`: `{id, schedule: "*/30 * * * *", recurring, prompt}` after `/loop 30m …` |
| A background task ends | `UserPromptSubmit` with `prompt` = `<task-notification>` holding `<task-id>`, `<tool-use-id>` (the call's), `<output-file>`, `<status>` (`completed`, `failed`), `<summary>` (`Background command "<description>" completed (exit code 0)`, `Agent "<description>" finished`; XML-escaped); an agent's adds `<note>`, `<result>`, `<usage>`. Between two calls of a turn, or after a `Stop`; Claude answers it and a `Stop` follows |
| `SubagentStop` | also fires for agents no `Agent` call launched (no `agent_type`, around a turn's end); its `background_tasks` still lists the agent that stops as running |
| `Agent` over in the foreground (transcript `toolUseResult`) | `status: completed`, `agentId`, `agentType`, `totalToolUseCount`, `totalTokens`, `totalDurationMs` |

| A teammate (`CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS=1`, an `Agent` with a `name`; 2.1.358) | `PostToolUse` `tool_response` = `{status: teammate_spawned, agentId: agreeter-d843…, name, …}`, then `SubagentStart` and its calls under that `agent_id`; `TeammateIdle` `{agent_id, teammate_name}` as each of its turns ends; `SubagentStart` again on a `SendMessage`. Every `Stop` lists `{id: t6ctbrlnv, type: teammate, status: running, description}`, at rest too: the `id` is in no other hook. No task notification: its report comes as an `<agent-message>` prompt |

Not observed yet: the hooks of an `Agent` that runs in the foreground, the
`background_tasks` entry of a monitor or a workflow, a task stopped before its end.

### 13.2 Hooks from a plugin — Claude Code 2.1.336

Observed 2026-12-04: a plugin folder named in `CLAUDE_CODE_PLUGIN_DIRS`, its
`hooks/hooks.json` holding every hook of §1 (a script logging each) beside
`modules`; `cc` (`claude`) and `ccp` (`CLAUDE_CONFIG_DIR=~/.claude-perso claude`)
typed in an interactive zsh that sourced the user's rc, in a pty, Haiku.

| Question | Observed |
|----------|----------|
| Loaded through an alias, any config dir | `SessionStart` … `SessionEnd` fired for both, `CLAUDE_CONFIG_DIR` default and `~/.claude-perso`, `HELM_PANE` in every hook |
| `hooks` beside `modules` in one `hooks.json` | both accepted, the hooks fired |
| Interactive TUI | `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `MessageDisplay`, `Stop`, `Notification`, `PostCompact` (after `/compact`) fired |
| `PermissionRequest` from a plugin, `timeout: 86400` | the hook answered `allow` after 70 s (past the 60 s default): the call ran with no key pressed |
| An rc prepending to `PATH` | no effect: the variable is not a path lookup |

### 13.3 Queued prompts — Claude Code 2.1.340

Observed 2026-12-09 in tmux, Haiku, every hook logged (`queued.jsonl` fixture).

| Question | Observed |
|----------|----------|
| A prompt typed while Claude works | TUI: under the turn, *Queued · ctrl+x ctrl+s to send now*; the field reads *Press up to edit queued messages*. `UserPromptSubmit` fires at `Enter`, `prompt_id` the running turn's |
| Typed during a call | handed over with the call's results: no hook; Claude's next text answers both |
| Typed while Claude writes (no call to come) | the turn's `Stop`, then a turn of the queue's own: no `UserPromptSubmit`, its `MessageDisplay` and `Stop` with a new `prompt_id`; two queued messages run as one turn |
| `Esc` with a queue | the turn is interrupted (no `Stop`), the queue runs at once as its own turn |
| A prompt typed after an `Esc` | a new `prompt_id` |
| `↑` on the empty field | every queued message back in the field, one per line; no hook |
| `Ctrl+U` / `Backspace` | `Ctrl+U` clears the caret's row as drawn (a wrapped line needs more), `Backspace` steps onto the row above; on an empty field both do nothing; the turn runs on |
| `Ctrl+C` while working | interrupts the turn, the field kept; at rest with text, clears it |
| Hook order | each hook its own process: a turn's `Stop` may precede its last `MessageDisplay` |

### 13.4 Shell mode, `@` mentions, thinking — Claude Code 2.1.345

Observed 2026-12-11 in tmux, Haiku, every hook logged plus a mod on
`prompt.submit`, `turn.start`, `turn.step`, `tool.call`, `process.spawn`.

| Question | Observed |
|----------|----------|
| `!echo …` pasted (bracketed) then `Enter` | shell mode (TUI `! echo …`), the command runs, its output under it |
| Hooks of a shell-mode command | none: no `UserPromptSubmit`, `prompt.submit`, `tool.call`, `process.spawn` |
| After it | Claude Code runs a turn on the output: `turn.start` `text` = `<bash-stdout>…</bash-stdout><bash-stderr>…</bash-stderr>`, then `MessageDisplay` and `Stop`; the transcript holds `<bash-input>` and `<bash-stdout>` user messages |
| `!echo …` sent while a turn runs a `Bash` call | TUI *Queued · ctrl+x ctrl+s to send now*, the field *Press up to edit queued messages*; no hook. Runs after the turn's `Stop`, then a turn with a new `prompt_id` (no `UserPromptSubmit`) answers it |
| `@README.md …` pasted then `Enter` | `UserPromptSubmit` with the text as typed; Claude Code reads the file (*Read README.md*) |
| `see @READ` typed, its list shown, then `Enter` | the message is sent as typed: `Enter` does not take the list's row |
| Thinking | `turn.step` streams `thinking` chunks with empty text, the transcript keeps the block's signature only; with `showThinkingSummaries: true` (`--settings`) the chunks carry the summary. A `settings.json` in the plugin's folder is not applied |

### 13.5 Pasted image paths — Claude Code 2.1.353

Observed 2026-12-20 in a PTY, a `UserPromptSubmit` hook logging each prompt.

| Question | Observed |
|----------|----------|
| An image path pasted alone | becomes `[Image #n]` once loaded: 0.02 s (180 KB) to 0.7 s (10 MB) |
| `Enter` before the tag shows | lost: the image stays in the field, nothing is sent |
| An image path and text in one paste | sent as typed: the path is text, no image attached |
| Text, path, text in separate pastes, each tag awaited | `compare [Image #1] with [Image #2] please` |
| `n` | goes on from one message to the next |
| A `.heic` or `.svg` path | stays text |

## 14. Desktop — Chat in a pane

The same conversation (§4–5), drawn in egui inside the pane that runs Claude Code.
Claude Code keeps running in the pane's PTY: switching view changes nothing for
it, the PTY keeps its size while the chat shows. A chat pane without the focus
dims as an unfocused split does ([`terminal.md`](terminal.md), *Unfocused split dim*).

- **Toggle**: a Chat | Terminal segmented control of two icons (design-system
  *Segments*, quiet), the view shown chosen — at the pane's top right, beside its
  drag grip ([`terminal.md`](terminal.md) §5), the same spot over the chat and the
  terminal, while the pane is hovered (in the pane's title line once the tab is split); `Cmd+Shift+C` on the focused pane (the selected
  agent's on the Agents wall), and the palette's
  *Toggle Chat / Terminal*.
  Absent while the pane has no conversation (§6).
  The Agents wall ([`agents.md`](agents.md)) mirrors the pane's view: its chat
  when the pane shows it, with the same toggle.
- **Open Claude in Chat** (Preferences › Agents, unticked by default): the first
  `SessionStart` a pane receives switches it to Chat; the user's toggle wins
  afterwards (a `/clear` does not switch back). Unticked, panes open on the
  Terminal and the toggle stays.
- **Claude exits** (`SessionEnd` whose `reason` is not `clear` / `resume`): the
  pane goes back to its Terminal, once — the old feed stays a toggle away; the
  next Claude run in the pane is met anew (*Open Claude in Chat* applies again).
- **Look**: one raised surface at the bottom, plain text above it, no card, icon tile
  or colored header in the feed ([`design-system.md`](design-system.md) §4, *Chat*).
- **Feed**: §9's feed — the user's messages in bubbles on the right, their images
  over them; Claude's markdown full width (`ui::markdown`, 15pt prose), the
  line breaks typed in a message or a question kept, code blocks colored with a
  copy button on hover; 40pt over a message that opens a turn, 16pt inside it;
  sticks to the bottom unless scrolled up (*Jump to latest*). An image Claude embeds
  (`![](shot.png)`) is read from the session's cwd, and gets no second thumbnail when
  the message also names its path; a click opens the viewer; an SVG or a HEIC, which
  helm does not draw, stays a link.
- **Actions**: a line each — what Claude did muted (*Edited*, *Reading* while it
  runs, the bare verb for a call that never ran), then its subject, then what became
  of it: `+24 −9` for an `Edit` (lines of its `old_string` / `new_string` swap; none
  with `replace_all`), *failed*, *declined*, *12 actions*, *background*. A command's
  description stands alone. Files read one after the other share a row
  (*Read 5 files*, a click lists them). A run shows its last 3 rows, *N more actions ›*
  the rest; a click on a command's row shows it.
- **Questions and plans in the feed**: the question muted over its answer (its
  options and *Waiting for your answer* while it has none); *Plan* and its outcome
  over its text. Dividers between two hairlines.
- **Waiting sheet** in the composer's place, whose draft is kept. A permission asks
  in the call's words (*Push the branch to origin?*, *Edit notes.md?*, else
  *Allow `<tool>`?*) over the command; several questions show one at a time
  (*1 of 2*, **Next** / **Submit** once answered, **Back**), options as radios or
  checkboxes on a whole-row click, a free answer under them; a plan scrolls over its
  buttons. §5's buttons by style, a note field for *Deny with a note…* /
  *Change…*; **Answer in terminal** switches the pane to the Terminal; *Claude is
  waiting for you* for a dialog no hook answers. Answered through
  `Conversations::answer`, like the phone; the TUI dialog stays live. `Esc` and
  `Ctrl+C` reach the PTY as from the composer.
- **Composer**: a multi-line field at the prose's size, growing with its draft
  up to 10 rows then scrolling (`Enter` sends, `Shift+Enter` breaks the line), on
  one row between a `+` (*Attach files*: the file dialog) and a round **Send** — **Stop**
  (`Esc` to the PTY) while Claude works, beside Send once there is a draft; the buttons
  stay on its last row. The slash commands as a
  vertical list over the field (name, description's first line) filtered by the
  `/x` word under the caret — at the draft's start or after a space, anywhere in
  it; `↑` / `↓` move the highlight, `Tab` or `Enter` complete it (`Enter` sends a
  command already typed in full), a click completes the row — the session folder's
  files as the same list for an `@x` word (name, then its folder muted; ranked by
  the files sidebar's search, `files::search`, ignored files left out; read when the
  first `@` is typed, forgotten with the last; while a letter's ranking is on the
  way, the previous one's files the word still names stay listed, so the list holds
  still and never offers a file the word does not name), completing to `@<path>`
  relative to the cwd as a command completes (`Tab`, `Enter`, a click) — by the
  user's choice, where Claude Code's own list sends on `Enter` (§13.4); Claude Code
  attaches the file on send. `Esc` closes either list until its word changes,
  stopping nothing — shell mode while the draft opens on
  `!` (the draft in the code face, *Runs in your shell* under it, no `/` or `@` list),
  sent as typed, Claude Code running it in the session's shell — Claude Code's suggested prompt as
  the empty field's hint (`Tab` takes it as the draft, as in the terminal),
  the conversation's prompts on `↑` / `↓` as in the terminal (`↑` with the caret
  on the draft's first row recalls the last prompt, then walks back; `↓` walks
  forward and, past the last, gives the draft back; a recalled prompt once edited
  is a draft again — the feed's user messages, so nothing from other sessions),
  `+` (file dialog) and file
  drops added to the draft as paths, like a drop on the terminal — an image as
  Claude Code's `[Image #n]` tag (png, jpg, gif, webp; any other format stays a
  path), the caret after them; each image also a tile over the text, its cross taking
  the tag out. Sending types
  the text into the PTY then `Enter`; each image's path is pasted alone, what
  follows typed once Claude Code shows its tag (5 s at most, §13.5). In shell mode
  an image is its path. Stop is `Esc` (also `Esc` in the field).
  A built-in that answers in the TUI alone — `/model` or `/effort` without an argument, `/help`,
  `/memory`, `/cost`, `/context` — is typed, then the pane shows its Terminal: no
  hook reports its menu or panel. The phone does the same on `show_terminal`. Codex
  and opencode have their own list (conversation-agents.md §4.3).
  `/resume` alone opens helm's picker over the composer instead
  (`conversation::resume`): the folder's other sessions
  (`<config>/projects/<cwd>/*.jsonl`, 50 newest), titled by `custom-title`, else
  `ai-title`, else `last-prompt` (read from the last 256 KB, the whole file when
  they hold none), with age and branch; a search filters title and branch, arrows
  + `Enter` or a click type `/resume <id>`, which Claude resumes at once; `Esc`
  closes. The phone sends `/resume` as is and gets `sessions` for its sheet.
  Only while the agent watcher sees Claude Code in the pane's foreground (as the
  phone, `is_writable`): otherwise — exited without `SessionEnd`, killed — the
  composer gives way to *Claude Code is not running in this pane* and **Open
  terminal**, so no message reaches the shell.
  A shell-mode message helm types (the Mac's composer or the phone's) joins the
  feed and the journal as `ShellCommand`, drawn as the user's message: a code block
  `! <command>` — no hook reports the command, nor its output, which stays in the
  terminal. Sent while Claude works, Claude Code queues it (§13.4): it waits in
  the queued tray, not handed over with a call's results, and joins the feed as the
  turn after it opens. `↑` recalls it, and takes it back from the queue, with its `!`.
  `Ctrl+C` in the field goes to the PTY as is, draft untouched: it interrupts a
  working Claude; at rest, a second one within 800 ms (Claude Code's window)
  exits it, *Press Ctrl+C again to exit* in the line under the field meanwhile.
  The one after an interrupt already counts as at rest. With background work, the
  second opens Claude Code's exit dialog: the waiting sheet shows, where `Ctrl+C`
  twice exits and `Esc` stays.
- **Queued tray**: while Claude Code holds messages typed during a turn (§4.2), a
  line right above the composer per message — *Next:* then *Then:*, its first line
  (*…* when more follow, *Image* for an image alone) — **Edit** and **Cancel** on the
  first. Edit, or `↑` in the empty field as in the
  terminal, puts them back in the draft, one per line, before what it holds, their
  images attached again; both take them back out of Claude Code's queue. A message
  handed over becomes a user bubble where Claude read it.
- **Empty**: before the first message, the agent's logo over its name (*Claude Code*,
  *Codex*, *opencode*) and the pane's project and branch (*helm-studio · main*), centered;
  a pane too short for it drops the logo. The phone shows the same.
- **Head**: from the first message on, the same at the top of the feed, which it scrolls
  with: the logo, the agent's name, then *helm-studio · main · started 2h ago*. It keeps the
  first message clear of the pane's controls.
- **Working**: while Claude works on the turn and waits on nothing, *Claude is
  working* (*Compacting conversation* while it compacts) behind the agent's logo,
  pulsing, under the last entry.
- **Background sheet**: §9's strip, on a sheet tucked under the composer (or the wait in
  its place). Folded, one line: the dot, the headline, *N failed*, the running tasks'
  descriptions. A click unfolds the list, per pane: an icon for the kind, the
  description, *N actions*, the time since it opened. A task that ends well reads *done*
  for 4 s, then goes behind *N finished* — *Show* lists them, last first, *46m ago*; one
  that fails stays in its place, *failed*. Queued messages sit on the sheet too, under
  the list.
- **Links and images**: a path or a URL opens as a Cmd+click on the terminal
  does ([`terminal.md`](terminal.md) §12): a file in the configured editor at its
  line, a folder in Finder, a URL in the browser sidebar. A tool row's file opens
  the same way. Thumbnails per §7 (any readable path: the Mac needs no grant); a
  click opens the image viewer.
- **Link menu**: a right-click on a link. A URL: **Open link** (as a click), **Open in
  default browser**, **Copy link**. A path, a tool row's file included: **Open in
  editor** (as a click), **Reveal in Finder**, **Copy path** (absolute, without its
  line). A link that leads nowhere: **Copy link** alone. `Esc` closes an open menu
  without stopping Claude.

- **Suggested prompt**: helm's plugin (§3) also carries a mod
  that hooks Claude Code's `prompt.suggest`. Once Claude Code's own
  suggestion shows, it runs `helm hook` with `{"hook_event_name":
  "PromptSuggestion", "session_id", "text"}`. The pane's conversation of that
  session keeps it until its next hook but a `Notification`; a suggestion opens
  no conversation and is not journaled.

## 15. Status line — the session at a glance

What Claude Code's status line shows, under the chat's feed on the Mac (a line
under the composer: the agent's logo, account, model and effort, the machine the session
runs on, the context's ring on the right, whose
click details the context and the usage limits; while Claude waits, no model) and on the phone (a row
above it, the logo in the model's pill, the limits over it). Read by the agent watcher
(`agent_watch::claude_session`) from Claude's own files, for every Claude Code
pane — hooks or not — and re-read only when the transcript's mtime moves. Claude
Code writes no transcript before the first message: until then, the model, effort
and account come from the `SessionStart` hook and the settings.

- **Model**: the last answer's `message.model` (`<synthetic>` and
  sidechain answers skipped), labelled `Opus 5.5`. Before the first
  answer, the `model` of `SessionStart` (the default one resolved), else *Model*
  while Claude Code runs in the pane, so a model can be picked from the start.
  A click (Mac menu)
  or tap (phone sheet, models from `chat_meta`) offers Default / Opus / Fable /
  Sonnet / Haiku, each with Claude's own description, a check on the session's:
  the pick types `/model <alias>` (Claude also saves it as the
  default for new sessions); the pill follows `/model`'s outcome in the
  transcript (``Set model to `X` `` or, its warning declined, ``Kept model as `X` ``,
  past the last answer), its warning answered per §5. No
  permission mode: helm runs Claude in auto.
  Codex and opencode ([`conversation-agents.md`](conversation-agents.md)): the model
  and effort their connection tells, without a menu; their context against the model's
  window.
- **Effort**: on the Mac beside the model, one button and one menu for both (*Opus
  5.5, high*); a pill of its own on the phone — the effort of the last main-thread
  `api-request` (`params.output_config.effort`). Before the first one, the hook's
  `CLAUDE_CODE_EFFORT_LEVEL`, else the settings (`.claude/settings.local.json`,
  `.claude/settings.json`, the config dir's; in each
  `modelSettings.<model>.effortLevel`, then `effortLevel`), else *Effort*.
  A click (Mac menu) or tap (phone sheet, levels from `chat_meta`) offers
  low / medium / high / xhigh / max, each with Claude's own description, a check
  on the session's: the pick types `/effort <level>` (also saved as the default
  for new sessions); the pill follows its outcome in the transcript
  (`Set effort level to X`, past the last request).
- **Context**: the last answer's `input + cache_creation + cache_read` tokens, or
  the `postTokens` of a `compact_boundary` written after it. Against the
  auto-compact window: the process's `CLAUDE_CODE_AUTO_COMPACT_WINDOW`, else the
  config dir's `settings.json` (`env.CLAUDE_CODE_AUTO_COMPACT_WINDOW`, then
  `autoCompactWindow`); without one, the tokens alone (the model's window is not
  in the transcript). On the Mac, a ring and its share, amber from 80 %. A click
  details it: the tokens under a meter, then the usage limits. The phone's ring opens a sheet: the figures
  and *Send /compact*.
- **Account**: the process's `CLAUDE_CONFIG_DIR` — nothing for `~/.claude`,
  `~/.claude-perso` → `PERSO`, any other dir by its name.
- **Machine** (Mac): *On this Mac* or *On <host>*, once a host is set — always there, the
  agent waiting or gone too; a click opens the menu that moves the session
  ([`hosts.md`](hosts.md) §2). Its icon alone where the model would have no room.
- **Tail**: the last 64 KB, then the last 1 MB when they hold no answer (a big tool
  result pushes it up).
- **Usage limits**: the account's 5 h and weekly windows. On the Mac in the context's
  details, each with its meter and when it resets (*Usage* opens them before any
  context is known); on the line only from 80 %, `7d 86%` in amber, with its reset when
  it is alone and the line has room (a narrow pane: the most used one alone). On the phone `5h 23%` and `7d 41%`, amber from
  80 %, when each resets beside it. No hook nor
  file tells them: a second plugin, `<support>/claude-plugin/limits/`, hooks
  `session.measure` and after each turn, a window moved or not, runs `helm hook` with `{"hook_event_name": "UsageLimits", "session_id",
  "limits": [{"window": "five_hour" | "seven_day", "used_percent", "resets_at_ms"}]}`.
  Its own plugin because Claude Code takes one module per plugin and refuses the
  whole module for one event it does not know, `try` or not (2.1.357): the suggested
  prompt outlives a renamed `session.measure`. Kept in memory per config dir: a session's reading shows in every chat of its
  account. A window past its reset is dropped until the next reading. Nothing before
  the account's first answer since helm started, nor with an API key (Claude Code
  2.1.357: `rateLimits` is empty until a response). Not journaled; a gateway's
  `spend_limit` is left out.
