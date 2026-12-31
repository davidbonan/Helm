# helm — Conversation view for Codex and opencode

The chat of [`conversation.md`](conversation.md) — feed, waits answered with
buttons, composer, phone and Mac (§4–§9, §14) — for a **Codex** or an **opencode**
run in a pane. **Transparent, as for Claude Code**: the user types `codex` or
`opencode` as always — by hand, through an alias (`opencode --auto`), from any rc,
whatever the `PATH` order — and the pane gets its Chat toggle. No wrapper, no shim,
no flag, no file of the user's written. Modules: `conversation` (the feed, waits,
rendering: shared), `conversation::codex` (pane binding + app-server client),
`conversation::opencode` (helm's TUI plugin + its connection).

## 1. Principle — each agent's own public channel

Each agent keeps running **as its normal TUI** in its pane. helm learns what it
needs through the channel each one ships, reached from the **pane's environment**
alone (§3):

| Need | Claude Code | Codex | opencode |
|------|-------------|-------|----------|
| which pane runs which session | hooks' `HELM_PANE` | **OSC 7577** the TUI writes to its terminal, signed with the pane's token (§4.1) | **helm's TUI plugin**, loaded in the TUI process, reports the session on screen (§5.1) |
| events (messages, text, tools, turn end) | hooks | the user's **app-server daemon**, helm as a second client (§4.2) | the TUI's event stream, forwarded by the plugin (§5.2) |
| waits and their answer | `PermissionRequest` hook | app-server approval requests, broadcast to every client (§4.3) | `permission.asked` / `form.created`, answered with the TUI's own client (§5.3) |
| history of a resumed session | helm's journal, else the transcript | `thread/read` | the session's messages (`message.list`) |

Same rules as Claude Code (conversation.md §1): helm never reads the screen, never
parses an agent's private files (opencode's database; a Codex rollout only when no
daemon runs its thread, §4.6), never steps through a menu with arrow keys. Typing into the pane stays for what the user types:
the composer's message. **First answer wins**: the TUI shows its own dialog while
the chat shows its buttons; the agent closes the other side.

## 2. Scope

| In | Out (§9) |
|----|----------|
| A Codex TUI whose thread runs on the user's app-server daemon — plain `codex`, `codex resume`, with or without launch flags (§4.1) | A Codex TUI running its thread in-process (`-c`, `--profile`, `--no-daemon`, `--strict-config`…): activity only (§4.5); `codex exec` |
| An opencode **v2** TUI — shared background service, `--standalone`, `--server` alike | opencode v1; `opencode run`, `opencode mini` (unverified, §10) |
| Feed: user messages, the agent's text (streamed), tool calls, plans, turn end, interrupt | Reasoning / thinking; tool outputs (as for Claude) |
| Buttons: Codex command and file approvals; opencode permissions and question forms | Plan approval (neither agent asks for one); Codex plan-mode questions as buttons (they are a message, §4.2) |
| Composer: send, stop; Chat ↔ Terminal toggle; phone and Mac | Slash-command and `@` completion for these agents; images from the composer |

## 3. Launch — the pane's environment

Every pane helm spawns exports, beside `HELM_PANE` and `HELM_SOCKET`:

- **`OSC7577_TOKEN`** — 32 random URL-safe characters, one per pane, kept in
  memory by helm (token → pane). Codex reads it and removes it from its children's
  environment: an agent's command cannot forge a report.
- **`OPENCODE_CLI_CONFIG_CONTENT`** — `{"plugins": ["<support>/opencode-plugin", …]}`.
  opencode merges it into its CLI config (`cli.json`) without writing it; arrays
  **replace**, so helm puts the `plugins` of the user's `cli.json` after its own
  (read, never written). A value already in helm's own environment is merged in:
  its other keys kept, helm's plugin first in its `plugins`.

And removes `TMUX`, `TMUX_PANE`, `STY` and `ZELLIJ*` inherited from the shell that
started helm: helm is the pane's terminal, and Codex turns OSC 7577 off under a
multiplexer.

**helm's opencode plugin.** `<support>/opencode-plugin/{package.json, tui.js}`,
written at startup when its content differs; running TUIs reload it. Nothing for
Codex: it ships the mechanism.

## 4. Codex

### 4.1 Binding a pane to its thread

**OSC 7577 (primary).** A Codex TUI with `OSC7577_TOKEN` in its environment writes
`ESC ] 7577 ; pid=… : time=… : argv=<codex>,resume,<thread id> : cwd=… : mac=… ESC \`
to its terminal once its thread is saved (after its first turn), on
`codex resume <id>`, after `/resume`, and `ESC ] 7577 ; clear=1 ESC \` on `/new`,
`/resume`, `/exit`, Ctrl+C. helm's PTY reader picks these sequences out of the
byte stream (the terminal emulator ignores them) and binds the pane when:

- `mac` = `sha256(<body> ":" <pane's token>)` — another pane's report fails;
- `pid` is in the pane's process tree;
- the id after `resume` in `argv` names the thread. `--no-daemon` in `argv`: the
  thread runs in the TUI (§4.5).

`clear=1` unbinds after 1 s unless a report follows: Codex re-reports the same id
when its permissions change, a new id after `/resume`.

**Owner of the TUI's tool server (fallback).** OSC 7577 is off when Codex was
started with a flag (`-s`, `-a`, `--yolo`, `--add-dir`, `--oss`…), in a
full-disk-write profile, and before a new thread's first turn. Each Codex TUI on
the daemon serves its own MCP server on `127.0.0.1:<port>` and adds it to every
thread it starts or resumes as `codex_tui`. On `thread/started` (`originator:
codex-tui`, not `ephemeral`), helm asks `mcpServerStatus/list {threadId, serverName:
"codex_tui"}`, takes the port of its `httpUrl`, finds the process listening on it
(libproc), and binds the thread to the pane whose process tree holds it. On
connecting, helm does the same for the threads already loaded (`thread/loaded/list`,
then `thread/read` without turns for their originator), and again while a pane
running Codex on the daemon is bound to none — after 3 s, then twice as long each
time up to a minute, back to 3 s on a `thread/started`. The latest
thread started or resumed by a pid is its current one; a port nobody listens on is
ignored (an exited TUI's thread still reports it). An OSC 7577 report wins over this
binding. This relies on a Codex internal, not a contract: the canary watches it (§6).

### 4.2 Events — helm as a client of the user's daemon

helm opens **one** connection to `~/.codex/app-server-control/app-server-control.sock`
(WebSocket over the Unix socket) while at least one pane runs Codex, `initialize`s
with `experimentalApi`, and reconnects with backoff when the daemon restarts or
updates. Meanwhile each chat keeps its feed and says *Reconnecting to Codex…* in
place of its composer, its waits closed; once its thread is read again, what it
missed joins the feed. helm never starts, stops or configures the daemon.

- **Bind**: `thread/resume {threadId, excludeTurns: true}` (subscribes), then
  `thread/read {threadId, includeTurns: true}` rebuilds the feed — no journal.
  A thread bound before its first turn has no rollout yet: the daemon refuses
  the resume (`no rollout found`), and helm tries again a second later; a thread
  it cannot read either, twice as long each time, up to a minute. An answer about
  a thread its pane no longer shows is dropped.
- **Unbind**: `thread/unsubscribe`.
- **Model**: the `model` and `reasoningEffort` `thread/resume` answers, then each
  `thread/settings/updated` (the TUI's `/model` included), under the composer and in
  the phone's status row (conversation.md §15): shown, not switched there. `/model`
  is answered in the terminal.
- **Context**: `thread/tokenUsage/updated` after each answer: the tokens of the last
  one against the model's window, as Claude's (conversation.md §15).
- **A prompt taken back**: `thread/reverted` → `thread/read` again, the feed starts
  over on what is left.

| App-server | Feed (conversation.md §4.1) |
|------------|-----------------------------|
| item `userMessage` | the user's bubble — typed in the TUI, sent by `codex queue` or by the composer alike |
| item `agentMessage` (`commentary`, `final_answer`) + `item/agentMessage/delta` | the agent's text, streamed, between tool calls included |
| item `agentMessage` with `questions` (plan mode) | the text, each question with its options as chips; a chip sends its option as the next message |
| item `commandExecution` | a command row (*Ran*, the command); `declined` → *declined*, non-zero `exitCode` → *failed* |
| item `fileChange` | *Edited* / *Created* `<path>` `+a −b`, counted from its `diff` |
| item `plan` | the plan, rendered, with no buttons |
| item `mcpToolCall` | the server's tool, named and shown as Claude's `mcp__server__tool`; a refused one → *declined* |
| item `webSearch` | *Searched the web* `<query>`, once its query is known |
| item `contextCompaction` | *Compacting…*, then the compaction's line |
| item `subAgentActivity` | the subagent's row, by its name, running in the background until its own end, the turn's end included |
| any other item | a row with its type |
| `turn/completed` `completed` / `interrupted` / `failed` | the turn ends / *Interrupted* / the turn ends, its error kept for a parent (cli.md §11.1) |
| `thread/name/updated` | the session's title |

### 4.3 Waits

| App-server request | Prompt | Buttons → response |
|--------------------|--------|---------------------|
| `item/commandExecution/requestApproval` | **Permission**: *Run this command?* + the command, its `reason` | **Allow** → `accept`. **Allow for this session** (when `acceptForSession` is in `availableDecisions`) → `acceptForSession`. **Deny** → `decline` |
| `item/fileChange/requestApproval` | **Permission**: *Apply these edits?* + the files | same |
| `mcpServer/elicitation/request` with `_meta.codex_approval_kind: mcp_tool_call` (a tool not marked read-only) | **Permission**: the tool + its arguments | **Allow** → `accept`. **Allow for this session** (when `persist` has `session`) → `accept` + `_meta.persist: session`. **Deny** → `decline` |

What an MCP server asks for itself (any other elicitation) is answered in the terminal.

`serverRequest/resolved` for the request closes the prompt: the TUI answered. A
phone answer after it gets `choose_failed`. helm never passes approval or sandbox
settings on a request of its own: the daemon keeps them for the thread. A user
whose `approvals_reviewer` is `auto_review` gets no approval in the TUI nor in the
chat. Several requests wait one after the other, the oldest shown, each with its
command or file even when the feed has no row for it (a subagent's, in opencode). The daemon drops
a turn's requests when it ends, without a word: so does the chat.

**Menus** (`/new` asking where to run, `/model`): the app-server reports none. The TUI hides its cursor while one replaces its composer: the chat then shows
*Codex is waiting for you · Answer in terminal*, within a second, on or off the
daemon. A menu with a search field keeps the cursor and is not seen. A command known
to open a menu or a panel, typed in the chat, shows the terminal at once
(`conversation::commands`, a list per agent; conversation.md §14).

### 4.4 Composer

The message goes to the daemon as `turn/start`, its images as `localImage` items:
a new turn, or more input for the running one, as the daemon finds the thread. The
TUI shows it and keeps its own draft. No setting goes with it: the TUI pushes each
change of its own (model, mode, approvals) to the thread, which helm's turn runs
with. A line opening on `/` or `!` is the TUI's: typed into the pane.
**Stop** sends `turn/interrupt` for the turn shown, what `Esc` does in the TUI;
nothing between turns.

A message the daemon refuses stays in the feed, followed by *Codex did not take
this message: …*. One whose connection dropped before the answer says it may have
arrived: helm never sends it twice, nor types it.

### 4.5 Availability

| State | When |
|-------|------|
| **Chat** | the pane is bound to a thread (§4.1) and helm is subscribed to it, or reads its rollout (§4.6) |
| **Activity only** | Codex runs its thread in-process (`--no-daemon`, `-p` / `--profile`, `--strict-config`, `--dangerously-bypass-hook-trust`, or a `-c` other than a boolean `features.<name>`, `tui.fullscreen_transcript` or `suppress_unstable_features_warning` on the TUI's command line, or no daemon reachable), never looked for on the daemon, and has no rollout to read: before its first turn, *This Codex session opens its chat at its first message*; a thread in the older rollout format, *This Codex session has no chat — start `codex` without `-c` or `--profile`*. The agents badge as today ([`agents.md`](agents.md)) |
| **Terminal only** | no OSC 7577 and no fallback binding (tmux, `screen` or ssh inside the pane): *This Codex session has no chat — start `codex` in this pane, outside tmux, screen or ssh* |

On the Mac, a pane running an agent without a chat shows the switch's Chat
segment disabled, its reason as the tooltip; the phone shows it under the
disabled toggle (conversation.md §6). An agent gets 3 s from its start to open its
chat before the pane says why it has none. A chat left by another agent (Claude
exited, then `codex`) is not the pane's while that other agent runs.

The end of a turn comes as an event, an interrupted one's too: a silent terminal
ends none (with `animations = false`, Codex writes nothing while a command runs).

### 4.6 Off the daemon — the rollout

A TUI that runs its thread itself keeps the thread's rollout open from its first
turn, `~/.codex/sessions/YYYY/MM/DD/rollout-<time>-<thread>[_<rollout>].jsonl`.
helm lists the files the pane's processes hold open (libproc) and reads that one as
it grows.

- **Which one.** The thread OSC 7577 names; without a report (a launch option
  silences it), the one whose header has `thread_source: user` — its subagents and
  reviewers have rollouts of their own.
- **What.** `item_completed`, `task_started`, `task_complete` and `turn_aborted`
  lines, in the app-server's terms, then as §4.2. Whole messages, each when it ends:
  no streaming; a command shows once it ended.
- **Model.** Each turn's `turn_context`: one switched since shows at the next turn.
- **Context.** Each `token_count`, as §4.2.
- **History.** A fork or a prompt taken back begins a rollout on a prefix of another
  (`history_base`: its id, a byte offset), followed back to the first one; when one
  is gone, *Earlier messages are in the terminal*.
- **Read only.** Messages and `Esc` are typed. What Codex asks is answered in the
  terminal, where the chat sends the user while the TUI's title says *Action
  Required* (absent when `tui.terminal_title` leaves out the spinner) or its cursor
  is hidden (§4.3).
- **Format.** `history_mode: paginated`, the only one with whole items; an older
  thread gets no chat.

## 5. opencode

### 5.1 helm's TUI plugin

opencode v2's TUI loads **TUI plugins** in its own process, so the plugin sees the
pane's environment whatever server the TUI talks to. `tui.js` exports
`{id: "helm", setup(ctx)}`:

1. `HELM_PANE` or `HELM_SOCKET` unset → does nothing (opencode outside helm).
   `ctx.ui.router`, `ctx.data.listen` or `ctx.client` missing → sends
   `hello {unsupported}` and stops (§5.5).
2. Opens a long-lived connection on `HELM_SOCKET` (`op: opencode`): `hello {pane,
   pid, cwd, version}`; reconnects with backoff. A TUI run from an opencode tool
   (`OPENCODE_SESSION_ID`, which the shell tool sets for its commands, in its
   environment) does nothing: its `HELM_PANE` is the outer TUI's pane.
3. Follows the route (`ctx.ui.router.current()`, in an effect of the host's Solid): `{type: "session", sessionID}` →
   `attach {session}` (a child session → its root); home → `attach {session: null}`.
   Follows the first prompt, `/new`, the session list, `-c`, `-s <id>`.
   Follows the model and variant selected (`ctx.ui.model.current()`), named from the
   TUI's catalog, with the context it can hold: `model`, shown as Codex's (§4.2). An opencode without that API
   shows none.
   Follows its dialogs (`ctx.keymap.mode.current()` is `modal`): `dialog`, and the
   chat shows *opencode is waiting for you · Answer in terminal* while `/models` or
   the session list is open. A page (`/diff`, `/stats`) is no dialog.
4. Forwards the events of `ctx.data.listen` whose `sessionID` belongs to the
   attached session's family (subagents' child sessions included); none from home:
   the first prompt reaches helm through its session's history. Every TUI receives every
   event of its server — other projects' included: this filter is what keeps them
   out.
5. Runs helm's commands with the TUI's own client (no port, no password):
   `history` (`client.message.list`, ascending), `permission.reply`, `form.reply`,
   `interrupt`. Each answer goes back on the connection, a failure included: a
   refused reply is told as late (§5.3), a refused Stop shows in the feed as
   *opencode did not stop: …*.
6. The connection closing — `/exit`, a crash, a kill — ends the pane's chat.

The messages, one JSON object per line, version `protocol` (2) in `hello`; a
plugin of another helm version (none before 2) gets *restart opencode in this
pane*, which loads helm's current plugin:

| Plugin → helm | helm → plugin |
|---------------|---------------|
| `hello {op: opencode, pane, pid, cwd, version, supported, protocol}` | `history {session}` |
| `attach {session \| null}` | `permission.reply {session, id, reply, message?, wait}` |
| `event {event}` | `form.reply {session, id, answer, wait}` |
| `history {session, messages \| null, running}` | `interrupt {session}` |
| `model {name, effort?, window?}` | |
| `dialog {open}` | |
| `failed {op, wait?, error}`: any command it could not run | |

Every command names its session: a TUI that moved meanwhile still runs it on the
session helm's chat showed — never on the one in view.

### 5.2 Events → feed

| opencode event | Feed |
|----------------|------|
| `session.inbox.enqueued` `item.type: user` | the user's bubble |
| `session.inbox.enqueued` `item.type: synthetic` (`<background-result …>`) | a Background entry (conversation.md §4.4) |
| `session.text.started` / `.delta` / `.ended` | the agent's text, streamed; `.ended` holds the full text |
| `session.tool.called` → `.success` / `.failed` | a tool row, named by the feed's verbs (`shell` → *Ran*, `edit` → *Edited* `+a −b`, `read` → *Read*, `write` → *Created*, `grep` / `glob` → *Searched*, others by name); `failed` `permission.rejected` → *declined*, `tool.execution` *interrupted* → *Interrupted* |
| `subagent` tool + child session's calls | the subagent's row and its count, as Claude's `Agent` (conversation.md §4.4) |
| `session.execution.started` | the turn runs: its prompt may come first, with the history |
| `session.execution.succeeded` / `.interrupted` / `.failed` | the turn ends / *Interrupted* / the turn ends, its error kept for a parent (cli.md §11.1) |
| `session.renamed` | the session's title |
| `session.shell.started` / `.ended` | the user's own command (`!`), as a command row; non-zero `exit` → *failed* |
| `session.compaction.started` / `.ended` | *Compacting…*, then the compaction's line |
| `session.step.ended` | the context used: its input, output, reasoning and cache tokens, against the model's window |
| `session.revert.committed` | the prompts taken back leave: `history` asked again, the feed starts over. `/undo` only stages it: they stay until the next prompt |
| `session.reasoning.*` | not shown |

**History**: on `attach`, helm asks `history` and rebuilds the feed, then applies
the live events (durable ones carry a per-session `seq`: no double). A history the
TUI cannot read comes back as `null`: the chat opens on the live events, its
earlier messages marked as in the terminal. The permissions and forms the session's
family still waits on follow it, as their events (`sync` then `list`): a chat opened
late, or again after a reconnection, asks them too. A session whose connection
closed opens anew: the Mac and the phone start its feed over. Read in the middle of a
turn (`running`), it opens working: Stop is there.

### 5.3 Waits

| opencode | Prompt | Buttons → reply |
|----------|--------|-----------------|
| `permission.asked` | **Permission**: its `action` + `resources`, an edit's files and `+a −b` | **Allow** → `once`. **Always allow** (label from `save`) → `always`. **Deny** → `reject`. **Deny with a note…** → `reject` + `message` |
| `form.created` `kind: question` | **Questions**: every field, `multiselect` as *Select all that apply*, a free answer when `custom` | **Submit** → `form.reply {answer: {<key>: <label> \| [<labels>]}}` |

Several wait one after the other, the oldest shown. The end of a session's turn, a
subagent's included, takes its own away: opencode says nothing of them.
`permission.replied` / `form.replied` / `form.cancelled` closes the prompt: the TUI
answered or dismissed it — or answered at once, under `--auto`. A late reply is refused by opencode (404) and
the phone gets `choose_failed`.

### 5.4 Composer

The message is **typed into the pane**. **Stop** sends `interrupt` through the
plugin: opencode's TUI needs `Esc` twice.

### 5.5 Availability

| State | When |
|-------|------|
| **Chat** | the pane's plugin said `hello` and `attach`ed a session |
| **Terminal only** | no `hello`: opencode v1, or `OPENCODE_CLI_CONFIG_CONTENT` overwritten by the user's rc: *This opencode has no chat — restart opencode in this pane*; `hello {unsupported}`: *This opencode has no chat — update opencode* |

Before the first prompt (home), the pane has its toggle and the empty chat
(conversation.md §14).

## 6. Canaries

As conversation.md §10, by hand after each update, not in CI.
`examples/codex_canary` and `examples/opencode_canary` type the installed agent
into a real helm pane (its login shell, its env, its OSC sniffer), followed by
helm's own client and store, and check the contract helm relies on:

- Codex: run inside a git repo Codex trusts (helm's checkout), its scratch folder
  made there — the canary never answers the trust screen, which writes the user's
  config, and skips the update Codex may offer at each launch. The approvals set `approvalsReviewer: user` on the canary's own thread.
- Codex off the daemon (`examples/codex_off_daemon_canary`): the same, launched with
  a `-c`: first turn, a command, a message and `Esc` typed, a silent command still
  running, an approval sent to the terminal, a prompt taken back, `/new`,
  `codex resume`, `--no-daemon`.
- opencode: a scratch git repo, a private server (`--standalone`) configured by
  `OPENCODE_CONFIG_CONTENT` to ask every permission, the user's service and config
  untouched.


| Scenario | Codex must hold | opencode must hold |
|----------|-----------------|--------------------|
| launch through an alias | OSC 7577 after the first turn, MAC valid, `pid` the TUI | `hello` with `HELM_PANE`, then `attach` on the first prompt |
| model | the thread's, then an effort set on it, in the chat and the TUI | the one the TUI shows |
| text, a command, text | `userMessage`, `agentMessage` deltas before and after, `commandExecution` started → completed with one id, `turn/completed` | `inbox.enqueued`, `text.*` before and after, `tool.called` → `tool.success` with one id, `execution.succeeded` |
| context | the tokens used, under the model's window | same |
| prompt taken back | `Esc` `Esc` `Enter` in the TUI: it leaves the chat | `/undo`, then a prompt: it leaves the chat |
| compaction | `/compact` shows | same |
| the user's own command | — | `!echo` shows as a command row |
| permission answered by helm | `requestApproval` → `accept` → `serverRequest/resolved`, the command runs; the badge says *needs you* meanwhile | `permission.asked` → `once` → `permission.replied`, the call runs |
| permission answered in the terminal | `serverRequest/resolved` reaches helm | `permission.replied`; helm's late reply gets 404 |
| deny | the item ends `declined` | `reject` + message → `tool.failed permission.rejected`, the message reaches the model |
| questions | — | `form.created` shape; `form.reply` → `form.replied`, the answers in `tool.success` |
| message from helm | `turn/start` answered in the TUI, its draft kept; one more joins the running turn; one runs in the Plan mode set in the TUI since | typed |
| Stop from helm | `turn/interrupt` ends the turn, the TUI says *interrupted* | `interrupt` ends the turn |
| reconnection | — | the plugin loaded again: the permission still open is asked again and answered; the session, in its turn, is working |
| questions dismissed | — | `form.cancelled` closes them |
| subagent | — | the child session's calls count on its row |
| other servers (`--on shared`, `--on custom`) | — | a background service, `opencode serve` + `--server`: launch, permission, Stop, reconnection |
| new session, resume, exit | `clear=1` then a new id; `codex resume` → its id at start; `/exit` → `clear=1` | `attach` follows `/new`, `-s`, the session list; the connection closes on `/exit` |
| launch flag (`-s workspace-write`) | no OSC 7577; `mcpServerStatus/list` gives a port the TUI's pid listens on | — |

PASS / FAIL per scenario with the agent's version.

## 7. Activity without a chat

Codex and opencode also write **OSC 7501** (`state=idle | working | blocked:kind=… |
done | clear`, opencode adding `id=<session>`), with no token and in every mode —
Codex's in-process threads included. helm does not read it: the agents badge follows the
chat's own turns ([`agents.md`](agents.md) §3), which a pane without a chat lacks.

## 8. Testing

| Level | What |
|-------|------|
| Unit | OSC 7577 picked out of PTY chunks (split across reads, other OSCs around), MAC checked against the pane's token, `clear` debounce; `OPENCODE_CLI_CONFIG_CONTENT` (alone, merged with an inherited value, `cli.json`'s `plugins` after helm's); Codex items and opencode events (fixtures captured by the canaries, anonymized) → entries; every button's response; history → same entries as the live run |
| Business e2e | a fake app-server on a Unix socket (WebSocket): bind, history, deltas, an approval answered by helm, one resolved by the "TUI"; a fake opencode plugin on the control socket: `hello`, `attach`, events, `permission.reply` / `form.reply` round trip, a 404 → `choose_failed`, the connection closing → chat ends |
| UI e2e (Mac) | Codex and opencode panes: toggle, feed, permission and questions sheets, the disabled toggle's reason |
| Node | `tui.js` against a fake `ctx`: route changes → `attach`, family filter, commands run on `ctx.client` |
| Canary | §6, by hand |
| Manual | real helm panes: `codex` and `opencode` typed by hand, a permission answered on the phone then in the TUI, `/new`, resume, exit |

## 9. Accepted limitations and follow-ups

- Codex launched with a flag binds through an internal of Codex (§4.1); a Codex
  update may break it until the canary is run.
- Codex's app-server is experimental: its protocol is pinned per version, the
  canary runs on each update.
- A Codex subagent whose end was never written (its daemon killed) stays shown as
  running.
- Codex has no approval that carries a note: **Deny** only. Plan-mode questions
  are a message: their chips send text, they do not answer a request.
- opencode under `--auto` or an allow-all config never waits: its chat is a feed
  and a composer.
- `plugins` added to `cli.json` while a pane runs reach that pane at its next
  `opencode`.
- Every opencode TUI receives the whole server's events: a filter bug in the plugin
  would show another session.
- **Follow-up**: `helm` commands run by a Codex command see the daemon's stale
  `HELM_PANE`; resolve their pane from `CODEX_THREAD_ID` through the binding.
- **Follow-up**: slash commands, `@` files and images in the composer for these
  agents, a model picker (`model/list` answers on Codex).

## 10. Spike findings — Codex 0.179.0, opencode 2.6.6

Observed 2026-12-21, TUIs in tmux and under a PTY logger, the user's own daemon /
background service, source read at the matching tags (`openai/codex`
`rust-v0.179.0`, `anomalyco/opencode` `v2.6.6`).

### 10.1 Codex

| Question | Observed |
|----------|----------|
| Hooks | `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `PostToolUse`, `Stop`, `Interrupt`, `SessionEnd`: no assistant text but `Stop`'s last message; while a `PermissionRequest` hook waits the TUI shows *Running hook*, no dialog; loading them needs `-c` + `--dangerously-bypass-hook-trust`, which also moves the thread in-process. Rejected |
| `CODEX_HOME` | the only config variable; another dir → logged out for keyring users (key derived from the path), OSC 7577 off, a daemon per dir. Rejected |
| Plain `codex` | its thread runs on the shared daemon (`app-server --listen unix:// --managed-daemon`); `thread/started` `{id, cwd, originator: codex-tui}` — no pane, pid or env; the daemon's env is the one of whoever started it |
| OSC 7577 | token from `OSC7577_TOKEN` (22–64 `[A-Za-z0-9_-]`), stripped before any child; report = `pid`, `time`, `argv` (`…,resume,<id>`), `cwd`, `mac`; seen on the first turn, `codex resume`, `/resume`, `/new` (after its first turn), `clear=1` on `/exit` and Ctrl+C; two TUIs in one cwd told apart by their tokens. Off: any launch override, non-default `CODEX_HOME`, `TMUX`/`STY`/`ZELLIJ`, `TERM` `screen*`/`tmux*`/`dumb`, ssh, full-disk-write (`tui/src/startup_orchestration.rs`, `tui/src/app/terminal_resume.rs`, `tui/src/terminal_capabilities.rs`) |
| `codex_tui` MCP port | `mcpServerStatus/list {threadId, serverName: codex_tui}` → `httpUrl 127.0.0.1:<port>`, listener = the TUI's pid; resolved `-s` and `--yolo` TUIs, a thread before its first prompt, a `/resume`d one; an exited TUI's thread keeps reporting its dead port (`tui/src/dynamic_tools_mcp.rs`) |
| Second client | `thread/resume {excludeTurns: true}` subscribes; a running turn's item and pending approval are replayed; `thread/read {includeTurns: true}` = typed history |
| Text | `agentMessage` `phase: commentary` (between tools) or `final_answer`, `item/agentMessage/delta` word by word, `item/completed` with the full text |
| Tools | `commandExecution {id, command, status, exitCode, aggregatedOutput}`, `fileChange {changes[{path, kind, diff}]}` |
| Approvals | `item/commandExecution/requestApproval {itemId, reason, command, availableDecisions}` to every subscribed client and the TUI's dialog; helm's `accept` / `decline` / `acceptForSession` closed the dialog; the TUI answering first → `serverRequest/resolved` to helm. Approval settings passed by a client on `turn/start` persist on the thread |
| Questions, plan | plan mode asks through an `agentMessage` with `questions`, the turn ends; `plan` item; *Implement this plan?* is a TUI-local menu |
| MCP calls | `item/started` `mcpToolCall`, then `mcpServer/elicitation/request` (no item id) for a tool without `readOnlyHint`; `accept` + `persist: session` → the next call is not asked; `decline` → item `failed`, *user rejected MCP tool call* |
| Subagents, compaction, web search | `subAgentActivity {kind, agentThreadId, agentPath}` on the parent thread, its `completed` after the parent's turn without a new turn; `contextCompaction` started then completed; `webSearch.query` empty until completed |
| Revert | `thread/revert {threadId, beforeTurnId}` → `thread/reverted {threadId}`, `thread/read` then holds fewer turns |
| Account limits | `primary` / `secondary` null on a credits account: nothing to show |
| Not observed | `item/permissions/requestApproval`, `item/tool/requestUserInput`, a daemon restart under a subscribed client |

### 10.2 opencode

| Question | Observed |
|----------|----------|
| Server | the v2 TUI is a client; by default of the shared background service (`~/.local/state/opencode/service.json`), started by the first TUI with that TUI's env; `--standalone` = a private server; no API tells which client works on which session |
| Dialogs | `ctx.keymap.mode.current()` is `modal` while one is open, `base` once closed |
| Server plugins | `OPENCODE_CONFIG_CONTENT` loads one only in a server the pane started (`--standalone`); `OPENCODE_CONFIG_DIR` replaces the user's config. Rejected |
| TUI plugin | `OPENCODE_CLI_CONFIG_CONTENT='{"plugins":["<dir>"]}'` → loaded by a plain `opencode` (alias `opencode --auto`, user rc) on the user's shared service; `HELM_PANE`, `HELM_SOCKET` in its env; a directory with `package.json {"type":"module"}` + `tui.js` `{id, setup}`; edited → reloaded in running TUIs (`cli/src/config/config.ts`, `tui/src/plugin/context.tsx`) |
| Route | `ctx.ui.router.current()`: home at start; `session <id>` 75 ms after the first prompt's `session.created`; follows `/new` (home), the session list, `-c`, `-s <id>`; `/exit` runs the plugin's cleanup |
| Two TUIs, one worktree | each reports its own route; both receive every event of the server |
| Events | `inbox.enqueued/delivered`, `text.started/delta/ended`, `tool.called/progress/success/failed` (ids `call_…`), `permission.asked/replied`, `form.created/replied`, `execution.succeeded/interrupted`, `session.renamed`; a subagent = a child session (`parentID`) and a `synthetic` inbox item at its end |
| Answers | through `ctx.client`: `permission.reply` `once` / `always` / `reject` + message (TUI dialog closed), `form.reply` (free text accepted), `session.interrupt`, `message.list` (full typed history); a reply after the TUI's → 404 |
| Shell, compaction, undo | `session.shell.started` / `.ended {shell: {id, command, status, exit}}`, history message `shell`; `session.compaction.started` / `.ended`, history message `compaction`; `/undo` → `revert.staged`, the next prompt → `revert.committed`, `message.list` then without the messages |
| MCP server's form | `form.created` with `sessionID: global`: no session, so no pane. Left to the terminal |
| `--auto` | the TUI replies to `permission.asked` itself, 16 ms later, no dialog |
| OSC | 7501 with `id=<session>` while working; 7577 never written by the shipped TUI |
| Not observed | a subagent's child session in view, `mini` / `run`, a service restart under the plugin, the first opencode version with TUI plugins |

### 10.3 Native protocols — M-ChatNativeSpike

Same versions, live on the user's daemon (Codex) and a private opencode
service. Detail per question: [`plan/agent-chat-native.md`](plan/agent-chat-native.md) §8.

| Question | Observed |
|----------|----------|
| Codex hooks from the env | none: config layers and plugins only, trusted in the user's config or under `--dangerously-bypass-hook-trust`, which leaves the daemon (`hooks/src/engine/discovery.rs`) |
| Off-daemon rule | `--no-daemon`, `-p`, `--strict-config`, `--dangerously-bypass-hook-trust`, a `-c` other than a boolean `features.*` / `tui.fullscreen_transcript` / `suppress_unstable_features_warning` (`tui/src/daemon_startup.rs`) |
| Off-daemon rollout | the TUI holds `rollout-<time>-<thread id>.jsonl` open for append from its first turn; two TUIs, two files |
| Off-daemon cost (release build) | 92 real threads all open, the longest (19.8 MB) in 17 ms; 8 panes on such a rollout: 0.16 % of a core idle, 42 MB peak |
| A silent TUI | with `animations = false`, no byte while a command runs, nor while it asks; the title says *Action Required* then |
| Rollout vs app-server | whole items within ~20 ms of `item/completed`; no text delta; `task_started` / `task_complete` / `turn_aborted` mark turns |
| Second client commands | `turn/start` without settings: the TUI shows it, keeps its draft and settings; `turn/steer` joins the running turn; `turn/interrupt` stops at once, the running command finishing in the background; a queued submission did not run after an interrupt |
| Two Codex, one worktree | own thread each; a thread resumed in two TUIs shares its chat; a pane leaving no longer unsubscribes the thread for the others |
| opencode `session.prompt` | runs with the session's last committed agent and model; `switchModel` restores the composer's model and variant, no plugin API reads its agent; a session created from home opens in the TUI, without the TUI's terminal environment unless attached |
| opencode route | `import("solid-js")` in a TUI plugin is the host's Solid: an effect on `router.current()` fires at each navigation |
| opencode waits | `form.cancelled {id, sessionID}`; `permission` / `form` `sync` then `list` return the open ones from the server |
