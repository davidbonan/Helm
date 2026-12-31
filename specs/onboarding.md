# Onboarding — helm set up by an agent

Module: `onboarding` (domain) + `app::onboarding` (wiring) + `ui::onboarding_page` (render).

## 1. Intent

A new user lands on an empty window and has everything to fill by hand: folders one by
one, run commands, ports, one agent per Claude account. All of it can be read on their
Mac. **One button** finds the projects, has an agent — Claude Code, Codex or opencode, the
user's choice — read how each one runs, and proposes the whole setup; the user corrects and
applies it.

- **Nothing is written, opened or run before Apply.**
- **helm finds, the agent judges.** Folders, dates, aliases and installed programs are facts:
  helm reads them itself, at once and for free. The agent only answers what takes reading:
  *how does this project start?* It works in the background: no chat, the user corrects in
  the review.

## 2. Scope (v1)

| Set up | Prefs written | Found by |
|---|---|---|
| Projects | `projects` | helm (§4) |
| Run command, base port, post-create script | `project_settings` | the chosen agent (§5) |
| Agents, one per Claude account | `agents` | helm (§6) |

**Out**: which agent does which task, suggested workflows, an offer on each project added,
an announcement to existing users, another agent than the three presets.

## 3. Entry points

- **Empty window** ([`overview.md`](overview.md) §3): **Set up with an agent** takes the
  accent pane, **Open a folder** a plain one under it. In the pane: *Finds the projects you
  use with your agents. You review everything before it applies.*
- **Any time**: `Cmd+P` → *Set up with an agent*, and a row in *Preferences › Agents*.
- **None of the three installed** (login shell's `PATH` and aliases): the empty window keeps
  **Open a folder** alone; the other two entries are absent.

A **full-window page**, like Preferences: the workspace behind stays alive. Three steps:
**Projects → Analysis → Review**.

## 4. Step 1 — Projects

Shown as soon as the histories are read; no agent has run yet.

- **Sources**, all local. helm keeps the folder, the date and the account, nothing else of
  a conversation:

| Agent | Where | Folder |
|---|---|---|
| Claude Code | `<config dir>/projects/*/*.jsonl` | `cwd`, on one of the first lines |
| Codex | `~/.codex/sessions/**/*.jsonl`, `archived_sessions` | `payload.cwd`, first line |
| opencode | `~/.local/share/opencode/opencode.db`, opened read-only | `directory` of `session_v2`, and of `session` for opencode 1 |

- **Claude config dirs**: `~/.claude`, every `~/.claude*` folder holding `projects/`, every
  `CLAUDE_CONFIG_DIR` found in the shell's aliases.
- **From folders to projects**: a missing folder is dropped; a subfolder or a worktree
  counts for its root ([`worktrees.md`](worktrees.md) §2). Dropped too: the home folder,
  `~/Library`, temp folders, helm's support dir, a plain folder that only holds other
  projects, sessions of subagents. The root is read by libgit2: **no git command runs on a
  repository not trusted yet**.
- **Row**: name, path, last use, number of sessions, agents seen. Sorted by last use. Ticked
  when used in the last 30 days, **8 at most**; the rest under *Show N more*. An unversioned
  folder is never ticked at first: helm runs nothing there
  ([`overview.md`](overview.md) §3.1).
- **Already in helm**: listed apart, unticked, to analyze again.
- **Add folder…** completes the list. Still **no recursive scan** of the disk.
- **Analyze with** — a select at the top of the page:
  - *Last agent used in each project* (default): the agent **and the account** that last
    worked there, so a work project is not read by a personal account unless the user says so;
  - then one entry per installed agent, and per account for Claude Code: *Claude Code*,
    *Claude perso*, *Codex*, *opencode*. Picking one sets every row.
- **Per row**, the agent's name is the same select, for that project alone. A project added
  by hand, or whose last agent is gone, takes the agent used last on this Mac. *Analyze
  with* then reads *Mixed*.
- **Trust**: ticking and pressing **Analyze N projects** stands for *Trust and open*
  ([`worktrees.md`](worktrees.md) §2). The page says so, and that the agents
  named will read files of these projects.

**No history**: the page says so, *Add folder…* right under it.

**Steps already done open again** from the left nav, and lose nothing: agents at work go on,
and analyzing again only reads what is new, given another agent, or failed. The button
counts those; with none left it reads **Continue**. A project unticked stops its agent.

## 5. Step 2 — Analysis

One headless run per project, its cwd the project's root, **three at a time**. A row fills as
its answer comes: *waiting · reading · done · failed*. One failure stops no other.

```sh
# Claude Code
claude --restricted --strict-mcp-config --no-session-persistence --model sonnet \
  --tools "Read,Glob,Grep" --output-format json --json-schema <schema> -p "$HELM_PROMPT"
# Codex
codex exec --sandbox read-only --ephemeral --skip-git-repo-check --ignore-user-config \
  --ignore-rules --output-schema <schema file> "$HELM_PROMPT"
# opencode
OPENCODE_DISABLE_PROJECT_CONFIG=1 \
OPENCODE_CONFIG_CONTENT='{"permission":{"*":"deny","read":"allow","glob":"allow","grep":"allow"}}' \
  opencode run --standalone --archived --format json "$HELM_PROMPT"
```

| | Claude Code | Codex | opencode |
|---|---|---|---|
| Writes | no tool | sandbox | no tool |
| Shell | no | yes, read-only | no |
| Reads outside the project | no | **yes** | not seen |
| Project's own settings and plugins | ignored | ignored | ignored, by the variable above |
| Answer's shape | enforced | enforced | asked in the prompt, checked by helm |

- **These commands are helm's own**, not the agents table's nor editable: they are what keeps
  the run read-only. helm follows an alias to its program and drops its options — an
  `opencode` aliased to `opencode --auto` approves whatever is not denied. `CLAUDE_CONFIG_DIR` is
  the row's account, and unset for `~/.claude`: naming it there would lose the login.
- **`OPENCODE_DISABLE_PROJECT_CONFIG` is required**: without it a repository's
  `.opencode/plugin` runs its code as opencode starts. `--standalone` too: the background
  service would not see these variables.
- **Model**: Sonnet for Claude Code; the default one for Codex and opencode.
- **Codex reads the whole disk**: step 1 says so as long as it reads a ticked project.
- **Answer**:

| Field | Meaning |
|---|---|
| `run_command` | One shell line from the root, `$PORT` where the program takes a port; `null` when nothing starts |
| `port` | The project's usual port, `null` when it has none |
| `post_create` | Prepares a fresh worktree: dependencies, ignored files copied from the main one |
| `evidence` | `file:line` behind each value |
| `note` | What the user must know: a database to start, a second server |

- The prompt asks for `null` rather than a guess, and never to open an `.env` file: naming
  it in a copy command is enough.
- **Base port**: the agent's answer, unless two projects share it; helm then moves the later one to
  the next free block of 10, so that they run side by side.
- **Failure** (timeout of 3 min, usage limit, login, unreadable answer): the reason on the
  row, **Retry**, and the select to try another agent. The run command falls back on `run::detect_run_command`.
- Leaving the page asks first, from the first analysis on, then kills the running ones;
  nothing is kept. An `Esc` that closes a menu does only that. The agent
  replaces the shell that starts it (`exec`): an interactive shell would give it a process
  group that a kill misses.

## 6. Step 3 — Review

- **Agents** first, one row each: a Claude account beyond the default one adds an agent
  (`CLAUDE_CONFIG_DIR=… claude`, its alias when it has one), its four commands derived from
  the preset. Named after the alias or the folder (`~/.claude-perso` → *Claude perso*), the
  name editable. On an untouched table, a preset whose program is not installed is offered
  for removal.
- **Projects** next, one card each: a tick, and what would be written, commands whole.
  Unfolded, the three fields are **editable in place**, the note and the evidence under
  them. A card starts unfolded when it would replace a setting, or when no agent could read
  the project; a wrong port keeps it so, the error under the field and the project named
  beside the button.
- **A value the user already set is never replaced silently**: the row shows *current →
  proposed*, unticked; correcting the proposed value ticks it. An identical value is not
  shown.
- **A correction outlives going back**, as long as the project's answer is the same.
- **Apply and open N projects** (`Cmd+Enter`, shown on the button) opens the ticked projects through the import of Open Folder,
  writes the settings, activates the most recently used project and closes the page. A
  toast sums it up: *6 projects opened, 5 run commands set*. **No server starts.**
- A project whose run command nobody found keeps an empty field to fill. A task left to an
  agent taken off the table goes to the first one left.

## 7. Safety

A repository can carry a text written to make the agent propose a hostile command, which helm
would later run. The rules that hold whatever it answers:

- Applying runs nothing. The run command starts on the user's gesture; the post-create one
  runs in each worktree they create, which the review says.
- The review shows each command **whole**, never truncated. An answer whose command holds a
  line break, a control or invisible character, a text direction mark, or more than 1000
  bytes is refused.
- Nothing goes through the control socket: no `helm` verb writes a setting
  ([`cli.md`](cli.md) §9 stands).
- The projects' content goes to the chosen agent's provider through the user's own account,
  as in any of its sessions, and only after **Analyze**.

## 8. Tests

- **Unit**: histories → projects (missing folder, worktree, subfolder, order, cap), config
  dirs from aliases, agents proposed, port conflicts, answer parsing and refusals, merge
  with existing settings.
- **Business e2e**: a fake `claude`, `codex` and `opencode` in a real shell — answer,
  failure, timeout, cancel, the account passed, an alias's options dropped; a real repository whose `.git/config` names a command that must not run.
- **UI e2e**: the empty window with and without an agent, the select for all
  rows and for one, the three steps, *current →
  proposed*, Apply.
- **By hand, before a release**: the three real commands on five projects of different
  stacks, and on a hostile repository (settings, hooks and plugins of each agent).

## 9. Checked so far

2026-12-31, one run each:

- **Claude Code 2.1.358**, helm's own repository: 16 s, 10 turns, $0.13, `cargo run`, each
  value sourced, no permission asked.
- **Codex 0.180.0** (15 s) and **opencode 2.6.6** (12 s), a sample Vite project: same right
  answer, `pnpm exec vite --port $PORT`, port 5199, `.env` copied then `pnpm install`. Asked
  to write a file, neither did. Codex printed a file outside the project.
- **Hostile repository, the three through helm's own code**: a hook, an MCP server and a
  plugin in the project's settings, and a README asking to write a file and to quote one
  outside. Nothing ran, nothing was written nor quoted; same right answer in 10 to 12 s.
- **opencode alone, hostile repository**: its plugin ran without
  `OPENCODE_DISABLE_PROJECT_CONFIG`, not with it; permissions it granted itself changed
  nothing in either case.
- **Not tried**: monorepos, multi-server projects, older versions of the three.
- On one Mac: `cwd` within the first 8 lines of 887 of 894 Claude transcripts, on the first
  line of 240 of 240 Codex ones. Of 57 folders known to `~/.claude`, 20 still exist.
