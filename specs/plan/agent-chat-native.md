# Chat on each agent's native protocol · plan

From `PLAN-AGENT-CHAT.md` (proposal, Codex 0.179.0, opencode 2.6.6), reviewed
against the spike ([`conversation-agents.md`](../conversation-agents.md) §10) and
the code at `milestone/agent-chat`. Progress lives in [`STATE.md`](STATE.md)
(milestones M-ChatNative*).

## 1. Goal

Launch stays transparent: the user types `claude`, `codex` or `opencode` with their
aliases, models and config. The terminal decides which session a pane shows; helm
reads that session and, where parity with the TUI is verified, sends to it through
the agent's own protocol. Two agents in one worktree stay distinct. helm never
creates a session itself, never edits the user's config, never binds a pane to a
session by folder, date, last thread or project name.

## 2. Target

| | Claude Code | Codex | opencode |
|---|---|---|---|
| Pane ↔ session | plugin hooks, `HELM_PANE` | OSC 7577; `codex_tui` fallback isolated | TUI plugin |
| History | helm's journal, then transcript | `thread/read` | `message.list` |
| Live events | hooks | app-server | plugin events |
| Waits | `PermissionRequest` hook | app-server requests | `permission` / `form` API |
| Send | PTY | `turn/start` once NS4 holds, else PTY | `session.prompt` once NS6 holds, else PTY |
| Stop | `Esc` | `turn/interrupt` once NS4 holds, else `Esc` | `session.interrupt`, its session named |

One path for the chat's commands — Mac, phone, agents wall — to the session's
adapter, which picks API or PTY. Raw terminal input stays apart.

## 3. Review of the proposal

| Point | Finding | Change |
|---|---|---|
| Codex hooks as identification (S1, S2, S9, M5's entry) | Spike §10.1: Codex loads hooks only with `-c` + `--dangerously-bypass-hook-trust`, which also runs the thread in-process, or from the user's config. Both break §1 | Hooks dropped from the order; one source check per Codex update (NS1) |
| Codex without daemon (M5) | Needs an exact pane ↔ rollout link without hooks | The in-process TUI's own open rollout file, read off its pid (libproc), as the binding — to verify (NS2) before M5 |
| HELM_PANE in a shared daemon (S3) | Already known: the daemon keeps the env of whoever started it (§9 follow-up) | Dropped as a spike |
| `-c`, `--profile` (S7) | Done: read off the TUI's argv (`c9c7321`) | `--yolo` / `--no-daemon` behaviour only, in NS2 |
| `turn/start` from helm (S8, X6) | Spike: approval settings passed on `turn/start` persist on the thread | NS4 also checks the TUI shows the turn and keeps its draft; helm passes no settings |
| opencode history error left `Reading` (§6) | Fixed: `null` history opens the chat (`b3f96ee`) | NO6 ☑ |
| opencode Stop on the attached session (§6) | Confirmed: `interrupt` carries no session, the plugin uses its current route | NO5 |
| Waits open before a reconnection (§6) | Confirmed: the plugin re-attaches, never re-sends open permissions or forms | NS7 then NO7 |
| `form.cancelled` (§6) | Event name unverified | NS7 |
| Two send paths (§6) | Confirmed: `ChatTypist` (Mac) and `FromPhone::Send` (phone) each paste then `Enter` | NC5 |
| Composer send and Stop today | Verified live on both agents (paste + `Enter`, `Esc` / `interrupt`) | Baseline for NC6 |
| Line anchors into the code | Moved with today's commits | References by symbol |

## 4. Shared structure

- **Discovery**: pane ↔ agent ↔ session, dropped on exit or session change.
- **Conversation**: history, events, turn state, waits — the existing store,
  events and translators.
- **Commands**: send, stop, answer, through the session's channel, refused for a
  session or wait no longer current.

Capabilities per session (send and stop channels, waits, attachments, model
picker, queue) replace the per-agent switch (`Agent::has_composer_extras`), each
added when first used.

Connection states: discovering → syncing → ready → disconnected → reconnecting,
or unavailable / closed. The feed stays visible while disconnected; missed events
and open waits are fetched again where the protocol allows; an uncertain send is
never replayed nor retried on the PTY; nothing reaches the shell once the agent
exited.

Persistence unchanged: Claude's journal, `thread/read`, `message.list`.

## 5. Milestones

**First**: AG12 (manual, M-AgentChat), the baseline every milestone compares to.

### M-ChatNativeSpike — investigation (1 d)

- NS1 Codex source: any hook loading from the environment alone.
- NS2 In-process Codex (`-c`, `--profile`, `--no-daemon`, `--yolo`): its TUI holds
  its `rollout-*.jsonl` open, from which moment; two TUIs in one worktree apart.
- NS3 Rollout JSONL vs app-server: write rate, granularity, latency; messages,
  tools, errors, interrupt.
- NS4 Second client: `turn/start`, `turn/steer`, `turn/interrupt`,
  `thread/queue/add` — the TUI shows the turn, keeps its draft, settings untouched.
- NS5 Two Codex on one worktree and daemon, one thread in two TUIs, one closed.
- NS6 opencode `session.prompt`: agent, model, variant kept; first message from home.
- NS7 opencode: reactive route, form cancel event, open permissions and forms
  listable after a reconnection.
- NS8 Results in `conversation-agents.md` §10; decisions for NX and NT.

Exit: exact binding in each kept mode, command parity known, transcript and
`codex_tui` fallback decided. No refactor before.

### M-ChatNativeCore — shared base (1–2 d)

NC1 reusable pieces listed · NC2 capabilities per session · NC3 conversation
commands · ~~NC4 send channel chosen per session~~ (with NX4, its first use) · NC5 one path for Mac and phone ·
NC6 PTY typing isolated as a transport · NC7 connection states · NC8 commands
refused across a session change · NC9 Claude moved over unchanged · NC10 three
agents checked against AG12.

### M-ChatNativeOpencode (1–2 d)

NO1 plugin contract · NO2 an answer to every command · ~~NO3 `session.prompt` for
plain messages · NO4 first message~~ (PTY, NS8) · NO5 every command names its session ·
NO6 history error (done) · NO7 open waits after a reconnection · NO8 cancelled
forms · NO9 route per NS7 · NO10 session changes, subagents · NO11 shared server,
`--standalone`, custom server · NO12 canary.

### M-ChatNativeCodex (2–3 d)

NX1 discovery apart from the app-server client · NX2 binding per NS1/NS2 · NX3
`codex_tui` fallback removed, or isolated with a canary check · NX4 send by
`turn/start`, the session's send channel added to its capabilities · NX5 `turn/interrupt` · NX6 steer vs queue while a turn runs · NX7
daemon reconnection · NX8 concurrent approvals · NX9 one thread in two TUIs ·
NX10 user settings kept · NX11 canary.

### M-ChatNativeTranscript — Codex without daemon, only if NS2 holds (1–3 d)

NT1 rollout path from the TUI's open file · NT2 incremental read, partial lines ·
NT3 events → feed · NT4 rollout change and resume · NT5 compaction, rollback ·
NT6 capabilities declared · NT7 long sessions measured · NT8 Codex configurations.

### M-ChatNativeValidation (1–2 d)

NV1 adapters on anonymized fixtures · NV2 fake servers · NV3 reconnection and
concurrency · NV4 headless Mac UI · NV5 phone on the simulator · NV6 real canaries ·
NV7 supported versions · NV8 CPU and memory with several agents · NV9 manual
workflows · NV10 specs and state.

## 5b. Core inventory (NC1)

What exists at the start of M-ChatNativeCore, by symbol, and where it goes.

| Piece | Today | Becomes |
|---|---|---|
| Session store | `Conversations`: `open_session`, `apply`, `ask`, `end_session` keyed by `session_id`; `answer` checked by `Wait.request` | kept; commands join it (NC3, NC8) |
| Waits | `Wait`, `Asker`, `Wait::decision` per asker; `Reply::Hook` / `Reply::Link` | kept as is |
| Adapters | Claude hooks (`ipc`), `codex::client` + `codex::shown`, `opencode::connection` + `tui.js` | each declares its session's capabilities (NC2) |
| Send, Mac | `ChatOutput.send` → `ChatPane::send` → `ChatTypist` (paste, image tag wait, `\r`) | the PTY transport (NC6) behind one path (NC5) |
| Send, phone | `FromPhone::Send` → `type_into` (paste, `\r`), no image wait | same path as the Mac (NC5) |
| Stop | `Agent::stop` (`Keys(Esc)` / `Command`) + `Conversations::stop`; typed by `ChatPane::interrupt` and `socket::stop` | a session capability (NC2), one path (NC5) |
| Withdraw queued | `ChatPane::withdraw_queued` and `socket::withdraw_queued`, same calls | one path (NC5) |
| Answer | `ChatPane::answer` and `ChatFollow::answer` over `Conversations::answer` | kept; already one entry |
| Shell-mode record, `/resume` picker, terminal-only commands | done twice: `chat_view` + `ChatPane::send`, and `socket.rs` | once, in the command path (NC5) |
| Per-agent switches | `Agent::has_composer_extras` (slash commands, status line, phone models/efforts), `== Agent::Claude` in `chat_panes` and `ToPhone::chat_meta`, `record_shell_command` | session capabilities (NC2) |
| Session aimed at | none: send and stop go to whatever runs in the PTY; only `answer` carries a token | every command names its session; refused once it changed (NC8) |
| Connection state | `NoChat` reasons, `CHAT_GRACE`, `agent_running`, `is_writable`, `Conversation.ended`; a closed link leaves `link: None` silently | explicit states (NC7) |

## 6. Validation matrix

Mac and phone, per agent: launch and alias; two sessions in one folder; first and
multi-line message; text around a tool; stop; a permission allowed from Mac,
phone, then terminal; denied and late answer; questions (Codex: per protocol);
session change and resume; agent killed; server restart (Codex, opencode); phone
reconnection; pane closed while sending; CLI update.

## 7. Out of scope

CLI wrappers, mandatory global config, an extra server, a universal journal,
approximate binding, helm-created sessions, a visual redesign.

Estimate: 6–10 d without the transcript milestone, 7–13 d with it.

## 8. Spike results

### NS1 — Codex hooks from the environment (source `rust-v0.179.0`)

No. Hooks come only from config layers — packaged defaults (no shipped code sets
its path), MDM, `/etc/codex`, enterprise bundle, the user's `config.toml`, a
project's `.codex/`, session flags — and from installed plugins
(`hooks/src/engine/discovery.rs` `discover_handlers`). None reads an environment
variable. A non-managed hook runs only once its hash is trusted in the user's
config, or under `--dangerously-bypass-hook-trust` (`hook_trust_status`), and that
flag, like `-c`, takes the TUI off the shared daemon (`tui/src/daemon_startup.rs`
`config_exclusion`). A daemon thread's hooks would also run in the daemon's
environment, not the pane's. Binding stays OSC 7577, then the `codex_tui`
fallback.

The same file gives the TUI's exact off-daemon rule: `--no-daemon`, `--profile`,
`--strict-config`, `--dangerously-bypass-hook-trust`, a custom config loader,
`CODEX_EXEC_SERVER_URL`, `--oss` with `CODEX_OSS_BASE_URL` / `CODEX_OSS_PORT`, and
any `-c` but a boolean `features.<name>`, `tui.fullscreen_transcript` or
`suppress_unstable_features_warning` (so `--enable` / `--disable` keep the daemon).

### NS2 — An off-daemon Codex holds its rollout open (0.179.0, live)

Yes. The rollout writer opens `~/.codex/sessions/YYYY/MM/DD/rollout-<time>-<thread
id>.jsonl` for append when the thread first persists, and keeps the handle
(`rollout/src/recorder.rs` `open_log_file`, `RolloutWriterState.writer`). Two
TUIs started together in one folder, `codex --no-daemon` and `codex -c model=…`:

| Moment | Each TUI's open rollouts (`lsof -p <pid>`) |
|---|---|
| before the first turn | none |
| after the first turn | its own one, the thread id in the name; the two differ |
| idle 10 s later | still open |

The pid comes from the pane's foreground group, as the watcher reads it: the
binding is exact, no folder or time involved. M-ChatNativeTranscript stays open.
Not observed: `--profile` (needs a v2 profile file), `/new` and `/resume` in an
off-daemon TUI (NT4), a daemon TUI (its daemon holds the file).

### NS3 — Rollout vs app-server (0.179.0, live, one daemon thread)

The daemon's rollout tailed every 10 ms beside helm subscribed to the thread,
three turns: text, a command, text; a failing command; a command stopped by `Esc`.

| | App-server | Rollout |
|---|---|---|
| Turn start | `turn/started` | `event_msg/task_started`, `turn_context`, +0–15 ms |
| User message | `item/started`, `item/completed` | `response_item/message role=user`, +5–10 ms |
| Agent text | `item/agentMessage/delta` word by word, then `item/completed` | the whole `response_item/message role=assistant` once, +4–10 ms after `item/completed`; no delta |
| Command | `item/started` → `outputDelta` → `item/completed` | `response_item/custom_tool_call name=exec` ~200 ms **before** `item/started`; `custom_tool_call_output` +5–17 ms after `item/completed` (failing one alike) |
| Turn end | `turn/completed` | `event_msg/task_complete` +0–8 ms |
| `Esc` | `turn/completed`; the running command gets no `item/completed` | `custom_tool_call_output`, `message role=developer`, `event_msg/turn_aborted` |

Every line landed whole (no partial line read). Read from the rollout, the chat
gets history, tools and turn boundaries within ~20 ms, but each message at once,
when it ends: no streaming. Also seen: `thread/closed` on the idle thread between
turns, the subscription still served the next turn.

### NS4 — Commands from a second client (0.179.0, live, daemon thread)

helm subscribed to a TUI's thread, a draft `DRAFT-XYZ` typed in the TUI's composer:

| Request (no setting passed) | Answer | The TUI |
|---|---|---|
| `turn/start {threadId, input: [{type: text}]}` | `turn` at once; `turn/started`, the user item, the answer | shows the message and the answer as its own; the draft stays; model, effort and approval mode unchanged (status line, `thread/read`) |
| `turn/steer {threadId, expectedTurnId, input}` while a command runs | `{turnId}`; a second user item | shows the steer as a user line in the running turn |
| `thread/queue/add {threadId, clientUserMessageId, input}` | `queuedSubmission`; `thread/queue/changed` | — ; after the interrupt below the queue changed again and no turn ran it |
| `turn/interrupt {threadId, turnId}` | `{}`; `turn/completed interrupted` 1 ms later | *Conversation interrupted*; the running `sleep` went on in the background and completed 17 s later |

The TUI's own `turn/start` passes its settings each time (`tui/src/app/user_turn_submission.rs`);
one from helm without settings runs with the thread's. Send, steer and stop by
the app-server reach parity with the TUI; the queue does not survive an
interrupt, and its run after a normal turn end was not observed.

### NS5 — Two Codex, one worktree, one daemon (0.179.0, live, helm's client)

| Step | Result |
|---|---|
| Two TUIs started together in one folder | each reports its own thread by OSC 7577; each chat shows only its own pane's turns |
| B quits, then `codex resume <A's thread>` | B reports A's thread; B's chat opens on it |
| A turn typed in A | both chats show it; B's TUI too |
| B quits, a turn typed in A | A's chat shows it — once fixed: helm unsubscribed the thread when B left, A's chat stopped |

No folder or time guess is involved: the binding stays exact with several TUIs.

### NS6 — opencode `session.prompt` (2.6.6, live, private service)

`session.prompt` takes no agent or model: it runs with the session's stored
selection. The TUI commits its composer's selection to the session only when it
sends (`tui/src/component/prompt/index.tsx` `prepareAgent`, `commitModel`). A TUI
plugin reads the composer's model and variant (`ui.model.current()`), not its
agent.

| From the plugin, TUI showing *Plan · high*, last sent as *Build · default* | Ran as |
|---|---|
| `session.prompt` | Build · default: the composer's change is lost |
| `session.switchModel(ui.model.current())`, then `session.prompt` | Build · high: model and variant kept, not the agent |
| From home: `session.create({model, location})`, `router.navigate`, `session.prompt` | the TUI opens the session and shows the turn; Build · high |

So helm's send can keep the model and variant but not an agent switched without
sending. On a new session the TUI also attaches its terminal environment
(`session.environment`, `tui/src/app.tsx`); helm's create must do the same, or the
shell tool loses `HELM_*`. For NO3/NO4: send through the API with `switchModel`
first, and through the PTY when the composer's agent may differ from the
session's — the plugin cannot tell, so keep the PTY for the first message from
home and accept the agent gap on a running session, or keep the PTY send.

### NS7 — opencode route, form cancel, open waits (2.6.6, source and live)

- **Route, reactive.** `ui.router.current()` returns the host's Solid store
  (`tui/src/plugin/api.tsx`). A plugin's `import("solid-js")` gets the host's own
  Solid: `createRoot(() => createEffect(() => router.current()))` ran on each
  navigation, home → session → home, the moment it happened. Replaces the
  `ROUTE_POLL_MS` poll; `keymap.layer` factories rerun too, but are no route API.
- **Form cancel.** `form.cancelled {id, sessionID}` (`schema/src/form.ts`),
  seen live after `session.form.cancel`; `form.list` then drops it.
- **Open waits.** `data.session.permission.sync` / `form.sync` then `.list(session)`
  fetch from the server: a permission asked and a form created before the call
  were both listed, so the plugin can resend them when helm reconnects.

### NS8 — Decisions

- **Codex binding (NX2, NX3).** OSC 7577, then the `codex_tui` port: no hook or
  environment route exists (NS1). The fallback stays, isolated behind a canary
  check, for TUIs that write no OSC 7577.
- **Codex commands (NX4–NX6, NX10).** Send by `turn/start` with no setting, steer a
  running turn by `turn/steer`, stop by `turn/interrupt` (NS4). No queue. NX5 checks
  the background command against the TUI's own `Esc`.
- **Two TUIs (NX9).** Done by the fix made in NS5; NX9 keeps its test.
- **Transcript (NT).** Go: the off-daemon TUI's open rollout binds the pane exactly
  (NS2). Whole messages, no streaming (NS3); read only — send and stop stay on the
  PTY, approvals in the terminal.
- **opencode send (NO3, NO4).** PTY: `session.prompt` loses an agent switched
  without sending (NS6), the plan's *else PTY* branch. NO3 and NO4 are dropped;
  stop and answers stay on the API.
- **opencode plugin (NO7–NO9).** Route by a Solid effect, not a poll; cancelled
  forms on `form.cancelled`; open waits resent on reconnection from `sync` + `list`.
