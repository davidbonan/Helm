# helm — Conversation view (Claude Code as a chat, on the phone)

On the phone, a Claude Code agent reads as a **conversation**: the user's messages
as bubbles, Claude's answers as rendered markdown, its actions as compact rows,
and the question it waits on as **buttons**. The terminal mirror
([`remote.md`](remote.md) §7) stays one tap away and remains the fallback for
everything the chat does not cover. Modules: `conversation` (domain: transcript,
screen menus, prompt, rendering) + `remote::chat` (one phone following one pane).

## 1. Principle — fully transparent

Claude Code runs **as the user launched it**: a plain terminal, nothing added.
helm injects nothing — no hook, no `--settings`, no Remote Control, no
`stream-json`, no SDK. It only **reads** two sources Claude already produces:

| Source | Gives | Read how |
|--------|-------|----------|
| **Transcript** — `<config>/projects/<cwd>/<session>.jsonl` | the conversation: messages, tool calls and their outcome, questions, plans | tailed, line by line (§3) |
| **Screen** — the pane's grid | what Claude waits on *now*: the menu, its options and cursor; the activity line | parsed each frame (§4) |

The pane → transcript mapping is the one the sidebar's last prompt already uses
([`agents.md`](agents.md) §6, `agent_watch::claude_session`): foreground agent pid
→ `<config>/sessions/<pid>.json` (session id + cwd) → transcript, `<config>` from
the process's own `CLAUDE_CONFIG_DIR`. A `/clear` or `/resume` changes the session
id: the view follows the new transcript.

Both sources are Claude Code's **internal** formats, which may change with any
release. The design makes a change **visible, never harmful** (§5): reading
degrades to the terminal, a wrong key is never sent, and the canary (§9) catches
the break before the phone does.

## 2. Scope

| In | Out (§11) |
|----|-----------|
| Claude Code panes (watchlist name `claude`) | Other agents (Codex, Gemini…): terminal only |
| Reading the whole session, older entries paged in | Editing or deleting a message, rewinding |
| Buttons for a permission prompt, an `AskUserQuestion`, a plan approval — when screen and transcript agree, or for the last two the screen alone is unmistakable (§5) | Buttons for other menus (`/model`, `/config`, trust dialog…): *Answer in terminal* |
| Composer: send, stop, paperclip ([`remote.md`](remote.md) §7.5), slash commands of the worktree | Free-text answer to a question (*Type something*): terminal |
| Tapping a file, an image or a URL in the chat | Tool outputs (command output, file contents): the terminal shows them |
| Phone | Desktop Chat / Terminal toggle in a pane (follow-up, §11) |

## 3. Transcript reading

**Defensive parsing.** One JSON object per line. Only known shapes are read,
everything else is skipped — never an error: a line that fails to parse, an
unknown `type`, an unknown content block. Read:

| Line | Becomes |
|------|---------|
| `type: user`, text content, not `isMeta` / `isCompactSummary` / `isVisibleInTranscriptOnly` | **User** message (text, `[Image #n]` tags removed) + its `image` blocks |
| `type: user`, `isMeta`, text `[Image: source: <path>]` | names the unnamed images of the last User message, in order |
| `type: user`, `isCompactSummary` | **Compacted** divider |
| `type: user`, text `[Request interrupted by user…]` | **Interrupted** line — dropped right after a declined tool |
| `type: user`, `tool_result` blocks | closes the matching tool call (§3.1) |
| `type: assistant`, `text` blocks | **Assistant** message (markdown) |
| `type: assistant`, `tool_use` blocks | **Tool** call, `pending` (§3.1) |
| `type: assistant`, `isApiErrorMessage` | **Error** line |
| `thinking`, `redacted_thinking`, system lines, `summary`, `last-prompt`, `ai-title`… | nothing |

### 3.1 Tool calls

A `tool_use` is **pending** until a `tool_result` with its id arrives: then
**done**, **error** (`is_error`), or **declined** (`toolUseResult` =
`"User rejected tool use"`). Shown as a row: tool name + **subject**:

| Tool | Subject | Detail line |
|------|---------|-------------|
| `Bash` | its `description`, else the command's first line | the command (monospace) |
| `Read` / `Edit` / `Write` / `NotebookEdit` | the path, relative to the cwd (`~/…` outside, `…/<last two>` when long) | — |
| `Grep` / `Glob` | the pattern | — |
| `WebFetch` / `WebSearch` | the URL / the query | — |
| `Task` / `Agent` | its `description` | — |
| any other | its first string input | — |

Special calls:
- `AskUserQuestion` → **Questions** entry: each question's header, text,
  options, `multiSelect`. Closed by its result: the answers (`toolUseResult.answers`),
  or *Skipped* when declined.
- `ExitPlanMode` → **Plan** entry: the plan's markdown, then *Approved* /
  *Rejected* from its result.
- Hidden: `ToolSearch`, and a `Write` / `Edit` to a plan file
  (`…/.claude*/…/plans/*.md`) — the Plan entry shows it. The reader keeps that
  file's text (a `Write`'s content, each `Edit` replayed on it; an `Edit` it cannot
  replay forgets it) as the **drafted plan** until the next `ExitPlanMode` (§5).
- A `Read` of an image returns `image` blocks: shown as a thumbnail under the row,
  served from the file read (§6).

### 3.2 Tail

The transcript is read whole when a phone starts following the pane, then
**tailed**: each push (§7) checks its length and reads the new complete lines only
(a partial last line waits). A result updates the entry it closes in place. A file
that shrinks or a new session id ⇒ read again from the start (`chat_reset`).

## 4. Screen reading

Each frame the server reads the pane's grid (under the short lock) into:

- **Menu** — the block around the last `❯` marker that is not the prompt input box
  (`❯` between two rules): numbered options `1. Yes` (wrapped lines joined, a
  `[ ]` / `[✔]` checkbox read as a toggle, an unnumbered `Submit` row kept — `Next` while questions follow), the
  cursor's option, the prompt lines above (question text; `Tip:` lines and key
  hints — `esc to`, `tab to`, `shift+`, `ctrl+`… — dropped). A question's tab bar
  (`←  ☒ Color  ☐ Pets  ✔ Submit  →`, or ` ☐ Color` over a single question) is read
  apart as its **question tabs**: header and answered (`☒`) or not, *Submit* left out.
  An option's ` · ` splits it into label and detail. Long absolute paths are
  shortened.
- **Activity** — Claude's spinner line (`✻ Pondering… (12s · ↓ 1.2k tokens · esc
  to interrupt)`) → *Pondering… 12s*; **working** while a bottom line says `esc to
  interrupt`.

## 5. Prompts — buttons when both sources agree, or the screen is unmistakable

The phone gets **buttons** when the screen's menu and the transcript's last
pending entry describe the **same** wait — or, with no pending last entry, when the
screen alone shows a question or a plan approval:

| Transcript, last entry | Screen menu must | Prompt |
|------------------------|------------------|--------|
| Tool call pending (any tool but the two below) | have a first option starting with `Yes` | **Permission**: context card = tool + subject + detail line |
| Questions pending | show the text of one of its questions, and every option label of that question among its options | **Question**: *k of n*, header chip, *Select all that apply* for multiSelect |
| Plan pending | show options, one of them starting with `Yes` | **Plan**: the plan is the last entry of the feed |
| Not pending (or none) | be a **question**: a `Type something` option, and a `Chat about this` option or a tab bar (§4) | **Question** from the screen: the menu's prompt, chip and *k of n* from the question tabs, *Select all that apply* when its options are checkboxes |
| Questions pending, or not pending (or none) | be the **Review your answers** tab: a tab bar and exactly the options `Submit answers`, `Cancel` | **Review**: the menu's prompt (the answers quoted), *Submit answers* primary, no decline button |
| Not pending (or none) | be a **plan approval**: the prompt *Claude has written up a plan and is ready to execute. Would you like to proceed?*, a `Yes…` option and the `Tell Claude what to change` option | **Plan** from the screen: the drafted plan (§3.1) in a card under the menu's prompt, else *The plan is in the terminal* |

Why the screen alone: Claude Code (2.1.333, canary of §9) draws about half of its
question and plan-approval menus **before** writing their `tool_use` line, which
comes only with the answer; waiting for agreement would leave those on *Answer in
terminal*. Their shape is unmistakable, and safety stays with the closed loop
below (same menu key, cursor seen on the target). The bar marks the question shown
by colour only: helm takes the first unanswered tab (Claude Code moves on after
each answer), else the last. A permission menu still needs its pending call.

Anything else — a menu with no pending entry and no such shape (`/model`, a
permission), a pending entry of another kind, a
mismatch, an unreadable screen — shows **no button**: a card *Claude is waiting
for you* + **Answer in terminal ›**. Never a guess.

**Answering — closed loop.** A tap sends `choose {id, menu, option}`; `menu` is a
key of the menu the phone saw (its prompt, tab headers and option labels). The
server, on the connection's thread:

1. reads the screen: the same menu key must still be there, else stop;
2. moves the cursor one `↑` / `↓` at a time; after each key, waits (≤ 1 s,
   re-reading the grid) until the cursor sits on the next expected option, else stop;
3. on the target, sends `Enter` — `Space` for a checkbox option.

A **stop** sends nothing more and answers `choose_failed {reason}`: the phone says
*Couldn't answer from the chat — the terminal is open* and switches to the mirror.
A **Decline** button maps to the menu's `No…` option when it has one, else to
`Esc` (a question → *Skip*, a plan → *Reject*; same closed check that the menu is
still the one shown).

### 5.1 Degradation tiers

Per pane and session, automatic, shown in the chat header's menu:

| Tier | When | The phone |
|------|------|-----------|
| **Chat** | session file read — its transcript, written at the first message, followed once it appears | feed + buttons per §5; before the first message *No messages yet* and the composer |
| **Chat, menus in terminal** | a `choose` stopped in this session | feed; every wait shows *Answer in terminal ›* until the session changes |
| **Terminal only** | not Claude Code; no session file; a non-empty transcript yields no entry at all (format changed) | the Chat toggle is disabled, its reason underneath: *Conversation unavailable — <reason>* |

A tier only goes down within a session; a new session starts at **Chat** again.

## 6. Rendering — server side, untrusted text

The server renders each entry to an **HTML fragment** (`conversation::render`,
`pulldown-cmark`); the phone inserts it as is. Every text comes from the model,
the user or a tool result: **all of it is escaped**. Raw HTML in markdown renders
as text; a link keeps its href only when it is `http(s)` or a resolved local path
(below), else it renders as plain text.

**Links.** A markdown link, an inline-code span or a bare word of the text that
names an **existing** path (relative to the session's cwd, `~/`, absolute,
`file://`; `:line(:col)` kept, surrounding punctuation and backticks trimmed)
becomes a link, like the mirror's tap ([`remote.md`](remote.md) §7.6):
- inside the agent's worktree → the viewer, `#/pane/<id>/file/<path>?line=<n>` (a
  folder → the files view);
- outside it → a **file only**, never under `.git`: an opaque `data-link=<n>`; the
  tap sends `open_chat_link {id, link}`, the server mints the grant then (never at
  render: a long session names hundreds of paths) and replies `link` (§7.6 flow);
- `http(s)` URLs → a new Safari tab, marked `↗`. Unlike the mirror (§10 of
  remote.md), the href exists before the tap: Safari opens it.

**Images** become thumbnails (tap → full-screen lightbox, pinch to zoom, *Open in
viewer ›*):
- an image the user attached with a source path (a Finder drop, a phone upload) →
  served by its path, as a link above;
- an image pasted without a path → its bytes inline (`data:` URI), at most 2 MB,
  else a placeholder tile *Image*;
- an image `Read` → the file read;
- an image path in Claude's text → below the message.

**Code blocks** get a **Copy** button (`execCommand('copy')`: plain HTTP has no
`navigator.clipboard`).

## 7. Wire protocol — additions to [`remote.md`](remote.md) §6

Phone → server:

| `type` | Payload | Effect |
|--------|---------|--------|
| `chat` | `{id}` | follow this pane's conversation (one view per connection: replaces a `watch`); the pane counts as **seen**; **no size claim** — the Mac keeps its size |
| `chat_history` | `{id, before, count}` | `count` (≤ 100) entries before index `before` |
| `choose` | `{id, menu, option}` | answer the shown prompt (§5), closed loop |
| `decline` | `{id, menu}` | the prompt's decline (§5) |
| `open_chat_link` | `{id, link}` | a chat link outside the worktree → `link` with a grant |
| `chat_thumb` | `{id, link}` | a thumbnail outside the worktree (`data-link`, `<img>` without `src`) came into view → `chat_thumb` with a grant; images only |

`send` and `key` work on a followed conversation as on a watched pane, without
claiming the size (Stop = `key` `Escape`). `unwatch` ends the chat too.

Server → phone:

| `type` | Payload | When |
|--------|---------|------|
| `chat_meta` | `{id, tier, reason, commands: [{name, description}]}` | on `chat`, then when the tier changes |
| `chat_entries` | `{id, total, entries: [{index, kind, html}]}` | on `chat`: the last 40; then new or changed entries (a tool closing); reply to `chat_history` |
| `chat_reset` | `{id}` | the session changed or the file shrank: drop the feed, entries follow |
| `chat_prompt` | `{id, activity, working, prompt}` — `prompt` null or `{menu, kind, head_html, options: [{index, label, detail, style, checked}], decline}`; `index` is what `choose` sends as `option` | on change, ≤ 10 /s |
| `choose_failed` | `{id, reason}` | a closed loop stopped (§5) |
| `chat_thumb` | `{id, link, grant}` | reply to `chat_thumb`: the grant is minted then; the phone sets the `<img>`'s `src` to `/file?pane=<id>&grant=<grant>` |

An entry's `kind` ∈ `user`, `assistant`, `tool`, `questions`, `plan`, `compacted`,
`interrupted`, `error`; a prompt's `kind` ∈ `permission`, `question`, `plan`,
`in_terminal` (no options: *Answer in terminal ›*); `tier` ∈ `chat`,
`menus_in_terminal`, `terminal_only` (`reason` set). Option `style` ∈ `primary` (`Yes`), `broader` (*always
allow*, *auto mode*, *don't ask*, *bypass*), `danger` (`No…`), `minor` (*Chat about
this*), `plain`. **Slash commands**: Claude Code's built-ins, then
`.claude/commands/*.md` and `.claude/skills/*/SKILL.md` of the session's cwd and of
`<config>`, by name, with their frontmatter `description`.

## 8. Phone UI

- **No header — a floating pill** (top centre, over the feed; the terminal keeps
  a fixed band under it): back chevron, the state badge, project + branch, and one
  icon that toggles **Terminal ⇄ Chat**. The chat is its own route,
  `#/pane/<id>/chat`. Opening an agent lands on the view last chosen on this phone
  (`localStorage`), Chat by default when available. *Menus in terminal* puts an
  amber dot on the toggle; *terminal only* dims it (a tap still retries).
- **Agents menu**: a tap on the pill's name opens a card over the page — every
  agent grouped under its project (badge, branch and tab name; the current one
  checked, a tap switches in place of the current history entry), the tier's reason when there is one, and
  **Files**. Text size is pinch only.
- **Feed** (newest at the bottom, sticks to it unless scrolled up, *Jump to latest*
  pill once 160 px above): user bubbles on the right (markdown, attached images as
  thumbnails above); Claude's messages full width; tool rows compact (status icon,
  name, linked subject, detail line, a *declined* tag), consecutive rows of a turn
  grouped — the last 3 shown, *N more actions ›* unfolds the rest; a Questions card
  (question → answer, *Skipped*); a Plan card (rendered plan + status);
  *Conversation compacted* divider; *Interrupted* muted line; errors in red.
  Scrolling to the top asks `chat_history`.
- **Waiting sheet** (bottom, over the composer) while a prompt shows: head (*Allow
  Bash?* + context card, the question with *k of n* and its chip, or a plan the feed
  does not hold yet — its draft in a card), one button per
  option by `style` (checkbox options toggle in place, *Submit* / *Next* sends), the
  decline, **Answer in terminal ›**. Collapsible to a bar *Claude is waiting for you
  · Show*. No prompt but a menu ⇒ the bar alone, *Answer in terminal ›*.
- **Composer**: the activity pill (*Pondering… 12s*) above it while working; the
  input card of [`remote.md`](remote.md) §7 (paperclip, field, Send) plus **Stop**
  while working; the slash commands as **one row of chips** above it, scrolling
  sideways, filtered as the user types `/x` (word starts); the first match is
  outlined and its description shows above the row; a tap fills the field.
- **Links and images** per §6; a granted file's back lands on the chat.
- **Read only** (`writable = false`): no composer, no buttons — the feed stays.

## 9. Canary — real Claude Code, before the phone breaks

`examples/claude_canary` (by hand, after each Claude Code update; not in CI):
drives the installed `claude` with `--model haiku` in a tmux session on a scratch
git repo, scenario by scenario — permission (`Bash`), single question, multi-question
with a multiSelect, plan approval, `/model` menu, interrupted turn, image read,
links in the answer. For each: the transcript and screen readers must yield the
expected entries and prompt kind (or none for `/model`) — a question or a plan
reached either way, agreed or screen only (§5), the note says which; a screen-only
plan must carry the drafted plan — and a closed-loop answer
sent through tmux must reach the expected transcript outcome. Prints PASS / FAIL
per scenario with `claude --version`; the captures of a FAIL are kept as new
fixtures. Cost: a few cents of Haiku.

## 10. Testing

| Level | What |
|-------|------|
| Unit | transcript fixtures (real lines, anonymized) → entries: user + images + isMeta source, tool statuses (done / error / declined), Questions with answers / skipped, Plan approved / rejected, drafted plan (written, edited, shown by `ExitPlanMode`), hidden tools, compacted, interrupted after a decline, unknown lines skipped, a cut last line waiting; tail appends and updates in place |
| Unit (screen) | captured grids (`tests/fixtures/conversation/`) → menu: permission with inline detail and wrapped path, single question with its tab, multiSelect with checkboxes and Submit (Next before another question), tab bar (answered or not), plan, `/model`; prompt input box ⇒ no menu; activity line |
| Unit (prompt) | table of §5 incl. each mismatch; screen only: question (first unanswered tab), plan with / without drafted plan, review tab (agreed or screen only); permission / `/model` ⇒ terminal; closed-loop key plan (up, down, space vs enter); tiers |
| Unit (render) | escaping (`<script>`, raw HTML, `javascript:` link), links (inside / outside / missing / `.git` / URL), image thumbnails, code block Copy |
| Business e2e | server on `127.0.0.1`, a fake `claude` (watchlist name) writing a transcript and drawing a permission menu in its PTY: `chat` → `chat_meta` + `chat_entries`; an appended line → new entry; `chat_prompt` with options; `choose` → the fake receives `↓` then `\r` and logs it; a menu changed mid-loop → `choose_failed`, nothing more typed; `open_chat_link` outside → `link` with a grant `GET /file` serves; not Claude ⇒ tier *Terminal only* |
| Simulator | `.claude/skills/mobile`: chat feed, sheet, slash chips, agents menu, lightbox, light theme |
| Canary | §9, by hand |
| Manual | iPhone on the LAN: follow a live turn in Chat, answer a permission, a question and a plan with buttons, tap a file and an image, switch to Terminal and back |

## 11. Accepted limitations and follow-ups

- Internal formats (§1): a Claude Code release can break reading; the tiers keep
  the phone usable, the canary tells.
- A menu with no transcript counterpart (`/model`, `/config`, trust dialog, MCP
  prompts) is answered in the terminal; a question or plan approval drawn before
  its call is written reads from the screen alone (§5).
- A screen-only question's chip and *k of n* assume the first unanswered tab is
  the one shown: after stepping back with `←` in the terminal they name another
  tab (the text and buttons stay the screen's).
- *Type something* (free answer to a question) is answered in the terminal.
- Tool outputs are not shown in the chat.
- A huge transcript is read whole on `chat` (the first open of a long session takes
  longer).
- **Follow-up — desktop**: a Chat / Terminal toggle next to a pane's drag grip
  ([`terminal.md`](terminal.md)), the same domain rendered in egui.
- **Follow-up — phone**: swipe between agents; PWA manifest and icon.
