# helm — Hosts (agent sessions run on another machine over SSH)

Any machine the user opens with `ssh` takes the heavy sessions — a VPS, a server, another
Mac: the agent, its commands, its tests and its renders run there, while everything the
user sees and does stays in helm on this Mac. Module: `host`. *The host* is that machine,
*a hosted session* an agent session it runs.

## 1. Intent & scope

- **One menu per session**, *On this Mac ⌄*. Same pane, same chat, same shortcuts, same git
  sidebar, files and browser: only the machine doing the work changes.
- **Nothing to install nor to keep up to date by hand**: helm puts itself there (§4);
  settings, skills, environment and files follow the session (§3).
- **The user stays in control**: nothing leaves before a host is chosen and the first move
  of a project agreed to (§2); where a session runs is always shown; this Mac always holds
  enough to go on alone; no work is overwritten silently (§5.3).

| In | Out (§13) |
|----|-----------|
| Claude Code, moved before its first message (phase 1), then at any time, both ways (phase 2) | Codex and opencode hosted: their chat has its own channels |
| Git projects and unversioned folders | Repositories with Git LFS or submodules |
| As many hosts as the user sets: Linux (arm64, x86_64), macOS on Apple silicon | Intel Macs, other systems |

**Rejected.** *Agent here, commands there* (`CLAUDE_CODE_SHELL_PREFIX`): memory, MCP
and language servers stay here, a compound command mixes both machines, everything
stops when this Mac sleeps. *Claude Desktop's SSH sessions*: skills in
`~/.claude/skills`, settings, hooks and `.env` are left to the user to copy. *A network
share*: this Mac keeps the disk and antivirus load. *Mutagen*: no release since
February 2025, and git's own state would still need §5.

## 2. The menu

- Once a host is set, where the session runs is told: *On this Mac*, *On <host>*. In a chat,
  always, on the line under its composer (conversation.md §15). Over a terminal, at the
  pane's top right before *Chat | Terminal* (conversation.md §14): in sight as long as the
  session can move, during a move and while the host is out of reach; else while the pane is
  hovered.
- A click lists under *Run this session on* this Mac, the hosts and *Manage hosts…* (§10);
  palette: *Run this session on …*. A session that cannot move says why on hover, and what
  to do instead.
- Moving shows its step there (*Copying 120 MB of 1.4 GB…*) and never blocks helm; a click
  keeps the session where it is. What the user sends meanwhile waits among the queued
  messages, then goes to the session where it runs.
- A move that fails leaves the session where it was: a toast says why, with *Check host*
  (§10) when the host is the cause.
- From a host to another, a session comes by this Mac.
- A hosted session carries the host's name in its tab, its pane title, its agent row
  ([`agents.md`](agents.md) §6) and the Agents wall.
- **First move of a project to a host**: a sheet lists what goes there — the project with
  its uncommitted changes and `.env` files, Claude's settings, skills and memory, git's, npm's
  and `gh`'s settings with their tokens, the shell's variables, API keys among them —,
  offers the ignored entries over 500 MB, unticked, and names what stays because it was
  built for this Mac (§3). The answer is kept per project and host; Preferences › Project
  asks again.
- *Start sessions on* (Preferences › Project): *This Mac* (default) or a host. A Claude Code
  session opened in that project then goes there at once; one opened with a prompt stays,
  several opened together each have their turn at the sheet. A host whose address changes
  keeps what the projects say of it.

## 3. What follows a session

| What | Way | When | How |
|------|-----|------|-----|
| Commits, branch, index, uncommitted and untracked files | both | §5.4 | checkpoints (§5) |
| The other branches | both | at the move, at each turn's end | git over the link: one moved on a single side follows, one moved on both stays as each has it |
| Tags, remote branches | to the host | at the move | the same push |
| Ignored files: `.env`, caches | to the host | at the move, then before a turn when changed here | `rsync`; an entry over 500 MB only when ticked (§2) |
| Ignored files a turn wrote: renders, builds | back | at each turn's end | `rsync` of what changed since the last pass; over 500 MB, *Copy here* in a toast |
| Folders a tool fills again: `node_modules`, `.venv`, `target`… | to a host like this Mac only | at the move | never back. On another system the project's post-create script ([`worktrees.md`](worktrees.md) §6) runs there, once per worktree |
| Claude's settings, skills and what they name, its memory of the project | both | before each start, at each turn's end | §6 |
| Exported variables | to the host | at the move | §6; never written to disk |
| The session: transcript, its folder, `file-history/<id>` | back | at each turn's end | the files of its id |
| A file the user gives | to the host | when given | §8 |
| Any other file | both | when a call names it (phase 2) | §7 |

**Sign-ins stay per machine**: Claude, its MCP servers, `gh` when its token is in the
Keychain, the VPN, SSH keys unless lent (§6).

## 4. The host service

- `helm host serve`: helm's own binary without a window. On a Mac, launchd keeps it in the
  **open graphical session** (`gui/<uid>`): elsewhere the Keychain is locked, so no Claude
  login. On Linux helm starts it apart from the connection, and again at the next move
  once the machine restarted.
- **Reached by SSH only**: `ssh <host> helm host connect` joins its stdio to the service's
  socket (`<support>/host/host.sock`, `0600`). No other port, no password kept. One
  connection carries every command (`ControlMaster`), forwards nothing but the lent keys,
  and is given up after 15 s without an answer.
- One JSON line asks and one answers, until `attach` turns the channel into frames:

| Request | Effect |
|---------|--------|
| `hello` | protocol, platform, build, sessions |
| `open` | the agent's command line in the login shell there, in a PTY of the client's size |
| `attach` | output kept so far (8 MB), then live: output, input, resize, relayed asks (§8), readings, exit |
| `stop` | ends the session's process tree |
| `retire` | leaves the place to the helm installed since, once no session runs |
| `prepare`, `adapt`, `take`, `land`, `branches`, `written` | the host's half of §5 and of §3's ignored files |
| `share_setup`, `setup_written`, `merge_state`, `session_files` | the host's half of §6; a session's own files |

- git and rsync use the same connection, beside the service.
- **Sessions outlive the link**: this Mac asleep or the network lost, the agent works on,
  and the pane takes its place again by itself. A Mac is held awake on mains power, and on
  battery while a session runs, as long as its lid is open. **Quitting helm stops them**
  (phase 1), their last files back first, once the user said yes when one they wrote to
  runs; an update ends them before the new helm starts. One a crash left there is stopped at
  the next move from the same Mac: a session's name starts with the Mac it is of.
- **The service ends with its machine**, and its sessions with it: a host that answers
  without one gives the pane its prompt back.
- **Installed by helm** when a move finds none, or another build and no session: this Mac
  sends its own app to a Mac, and to Linux the static binary the app carries
  (`Contents/Resources/hosts/<platform>/helm`, [`update.md`](update.md)), each in a folder of
  its own, a link naming the one in use.
- **Home**: the agent has this Mac's home path as `HOME`, so every absolute path holds —
  transcripts, skill links, hook commands. helm makes that folder (`0700`), with `sudo` when
  no password is asked. On a Mac whose account has another name, its `Library` is a link to
  the account's: the Keychain is found through it.

## 5. Checkpoints — a worktree on two machines

### 5.1 What one is

The full state of a worktree as a git commit, never on a branch: its tree is every
file git does not ignore, its parent a commit of the **index**, whose parents are `HEAD`
and the branch's upstream; its message names the branch. Fixed author and date: the same
state gives the same id, so *nothing changed* is an id compared. Built with an index of
helm's own; the user's index, files and stash are not touched. Kept under
`refs/helm/<host>/<worktree>/…`, both names chosen here, which the graph does not walk and
a push does not send. An untracked file over 50 MB goes with the ignored ones (§3).

### 5.2 Landing one

`base` is the last state both sides shared, `ours` a checkpoint just taken, `theirs` the
one received.

1. One of them is `base`: the target is the other. Else a three-way merge of the files,
   and of the index.
2. Files: `git read-tree -m -u ours target`, which refuses to touch a file changed since
   `ours` was taken; then taken again.
3. `HEAD`, branch and index: those of the side that moved them since `base`.

### 5.3 Both sides changed

- Different lines, or different files: merged, both sides end up the same.
- The **same lines**: the host's file stays, this Mac's state is kept under
  `refs/helm/…/aside/<id>`; a toast that stays names the files.
- **Commits on both sides**: the host's stay on the branch, this Mac's go to
  `<branch>-aside-<id>`; the same toast.
- A merge, a rebase or a conflict under way on one side: following pauses until it ends;
  a toast says it, then that it follows again. So does whatever keeps git from landing a
  state six rounds in a row.
- A file only one side's commits hold (ignored or over 50 MB on the other) is taken in like
  any file both sides wrote.

### 5.4 When

Right before a turn — its `UserPromptSubmit` hook waits for it, 4 s at most —, after each
tool call — calls in a row make one round —, at the turn's end, every 3 s during a turn and
15 s at rest, a round taking a tenth of the time at most.

### 5.5 First time on the host

`git init` at the same path, every branch, remote branch and tag pushed over the link,
`config`, `hooks/` and `info/` copied, `core.ignorecase` set for the host's own disk, `git
worktree add` for a linked worktree, then the checkpoint lands. An unversioned folder uses
a repository of helm's own, `<support>/host/folders/<host>-<worktree>.git`, the folder as its
work tree. What an older session left there comes back first. **A clone the host had by
itself** takes this Mac's state: its own work is kept there, as in §5.3, its `config`,
`hooks/` and `info/` in `<support>/host/replaced/`; toasts say so.

## 6. Global setup

Found by reading the settings, not listed by hand, and copied before each start:

- **Claude config dirs**: `~/.claude` and the session's `CLAUDE_CONFIG_DIR`, minus what a
  machine writes for itself (`sessions`, `file-history`, `history.jsonl`, caches, logs,
  credentials), and Claude's memory of the project.
- **What they point to**: targets of links (`skills/*`, dotfiles kept elsewhere), `@`
  imports of `CLAUDE.md`, paths in hook, status line and MCP commands. The whole repository of each when it is under
  200 MB, its ignored files with it (a skill's `.env`), its history left here.
- **`.claude.json`**: merged, not copied — MCP servers, onboarding, and the project's own
  entry (trust, approvals); identity keys stay the host's.
- **Tool files**: `.gitconfig`, `.config/git`, `.gitignore_global`, `.npmrc`, `.config/gh`;
  more paths in Preferences.

| | A host like this Mac | Another system |
|---|---|---|
| Claude Code | this Mac's own | the same version, by Anthropic's installer |
| Shell files, tool folders of `PATH` under 200 MB | copied | the host's own |
| Variables | what the agent's environment adds to a fresh login shell's | all of them but the machine's own and those naming a place of this Mac; its time zone |

- **Both ways**: what an agent writes there in Claude's settings, skills, commands, rules and
  memory comes back at the turn's end, the newer one staying; a toast names it. This Mac
  decides which files may: never the shell's nor another tool's.
- **What the host had of its own** in these places is moved, the first time, to
  `<support>/host/replaced/`; a toast that stays says so.
- **Sign-in**: when Claude Code does not know the user there, `claude auth login` runs in the
  pane before the session, once per config dir. Credentials are never copied.
- **SSH keys** stay here. *Let its sessions use my SSH keys* (§10) forwards the agent as long as helm is
  connected, and gives the host this Mac's `.ssh/config`, `known_hosts` and public keys,
  included from the account's own config.

## 7. Files outside the worktree — on demand (phase 2)

`PreToolUse` runs **before** the call and waits for its answer. When the call names a path
(`file_path`, `path`, an absolute or `~/` path of a command) that exists here, not there,
and is under 100 MB, helm copies it first: the call then finds it. A write outside the
worktree comes back on `PostToolUse`. Never a system folder nor `~/Library/Keychains`.

## 8. In the pane

- **A terminal like any other**: its shell runs `helm host attach <session>`. The emulator,
  resizing and the phone mirror see no difference; the session's end gives the prompt back.
- **Hooks**: on the host, `HELM_SOCKET` is a relay; each request travels the link and `attach`
  gives it to this Mac's `helm.sock` as its own pane's. The chat, its permission buttons,
  the usage limits and `helm run` work as for a local session. Link down: a hook is kept and
  delivered in order on return, a permission request waits, the rest is answered as out of
  reach.
- **State**: no local process to probe, so `attach` tells the app what the host reads
  (agent, start, turn, dialog); the watcher takes it in the probe's place
  ([`agents.md`](agents.md) §2). The last prompt, model and context are read from the
  transcript once back.
- **Dev server**: `helm run` keeps its server on this Mac, beside the browser. Its port is
  lent to the host's `localhost`, one `RemoteForward` per server, tried again every 10 s; a
  port the host uses itself is told once.
- **Files given to the agent** (drop, paste, image of the clipboard, phone): there before
  their path is typed. Under 500 MB, never `~/.ssh` nor the Keychains; one of a passing
  folder (`/tmp`, a volume) goes by a copy.
- **Child sessions**: refused there, *a session on a host cannot start or drive a child
  session yet*.

## 9. Moving

### 9.1 Before the first message (phase 1)

1. Connect; what blocks is named in the toast (§10).
2. Send the setup, the worktree and its ignored files, run the post-create script on
   another system; the session here is left alone.
3. The host runs the **agent's own command line and variables**, read from its process: an
   alias such as `ccp` keeps its account.
4. Its terminal takes the pane once Claude Code is up, or at once when it asks to sign in;
   the session here then ends.

A first message typed here meanwhile keeps the session on this Mac. One move at a time per
host. Coming back starts the same command line here, the same way.

### 9.2 Later (phase 2)

The same, plus the session's files, and `--resume <id>`: Claude Code finds the
conversation, its model and its permission mode again; the pane's chat goes on in the
same feed.

- **During a turn**: *When this turn ends* (default), or *Now* — interrupted here, then
  *Continue from where you left off.* sent on the other side.
- **Background shells, agents, monitors** end with the process: the sheet names them
  before moving.

### 9.3 Without the host (phase 2)

- **Host out of reach**: *Continue here*, from the last checkpoint and the transcript
  brought back. The session left there is stopped when the host answers again, its later
  work kept aside (§5.3), never merged unasked.
- **Quitting helm** leaves the sessions running: at the next launch each gets its tab back.

## 10. Preferences › Hosts

One card per host: its name, the `ssh` line that reaches it, its state and *Check again*.

| State | Meaning |
|-------|---------|
| *Ready* | sessions run there; what they do without is listed, marked *Optional* |
| *N things to install or fix* | no session runs there until then |
| *Can't connect* | off, asleep, or the key is refused: nothing else is known |

- **Checked by itself** when added, and when the user comes to the page or back to helm on
  it, unless known to be ready.
- Each thing missing has its row: what, why it matters, and the command that settles it.
  *Fix in Terminal* runs that command in the app macOS opens a `.command` file with —
  Terminal, unless the user chose another —, never in a worktree of helm.
- **Advanced**, folded, says *Recommended defaults* or *Customized*: name, address, *Let its
  sessions use my SSH keys* (off), *Copy more files* (none), *Remove this host*.
- **Add a host**: *Type an address…*, or one of the user's `~/.ssh/config`, named as such.
  Sessions are offered a new one once it is connected to.

| Requirement | Fix |
|-------------|-----|
| SSH answers with a key | `ssh-copy-id` |
| This Mac's home path can be written | none when the account is root or `sudo` asks no password; else `sudo mkdir`, `chown`, `chmod` |
| Linux: `git`, `rsync`, `curl`, `bash` | the machine's package manager |
| Mac: a session open on its screen; Apple's command line tools; on mains power | —; `xcode-select --install`; optional |
| The programs Claude's settings call by name: hooks, status line, MCP servers | optional; on a Mac, `brew install` of those this one has from Homebrew; else — |

## 11. Testing

- **Unit**: setup discovery (links, imports, hook paths), what comes back, state file merge,
  variables per system, checks, wire frames, branches.
- **Business e2e**: two homes on one Mac, a fake `ssh` running the real service in the other
  — checkpoints, exchanges, setup both ways, the whole move, link cut then back, hooks
  through the relay, given files, servers lent, install and update.
- **UI e2e**: menu, first-move sheet, hosted marks, Preferences › Hosts.
- **Linux**: clippy of the host's program on Linux in CI. A move to a real Linux with a real
  Claude Code is by hand (§12).

## 12. Findings

**A real Linux, 2026-12-31** — the whole app here, Claude Code 2.1.358 against a scripted
API, a Debian 13 arm64 virtual machine:

| Case | Observed |
|------|----------|
| Blank machine, no git nor rsync | named by the toast; the fix ran the `apt-get` line; then ready |
| First move, Claude Code to install | 6 to 8 s, about 5 of them for its installer; later ones 1.5 s |
| Accounts: `sudo` without a password, root, `fish` without `sudo` | the same, the home folder made by hand for the last |
| The agent's first turn | same path, variable with a space, `.env`, an edit typed right before; `node_modules` built there by the post-create script, this Mac's left alone |
| Permission asked there | answered from the chat here |
| Network silent for 35 s | out of reach told after 19 s, back by itself, the edit typed meanwhile there |
| Accents in names, a rename by case alone | the same on both sides |
| A skill, a command and the memory written there | here at the turn's end; `.gitconfig` left alone |
| Not signed in | `claude auth login` at once in the pane; no credentials copied |
| `helm run start` there | the server runs here, `curl localhost` there reads it |
| helm quit | session stopped there in 0.3 s |

**A real Mac**, same day, the same way — an M1 Max on the local network, macOS 15.6.1 then
27.3.1, its account named otherwise, its home folder made by hand:

| Case | Observed |
|------|----------|
| A connection; copies | 0.2 s; 50 MB/s there, 42 MB/s back |
| First move, helm and Claude Code (324 MB) to copy | 17 s; later ones 6 s |
| Sign-in | none asked: Claude Code finds the account's own in the Keychain |
| The same Claude Code run over SSH, outside the service | Keychain locked, signed out |
| *Render the cube* asked in the chat, Blender 5.2 | Cycles on the 32 GPU cores, 40 s; the image here at the turn's end |
| Headless Chrome in the service | WebGL on Metal |
| The whole signed app sent (61 MB) | served by launchd in 3.4 s, its signature intact |
| Programs Claude's settings call, looked up by hand | `node` there, `rtk` missing |
| Lid closed | it no longer answers |

**Checkpoints, prototype**, same day — two clones of helm (502 files), git 2.55, a Mac at
load average 70: checkpoint 185 ms, transfer 160–355 ms, landing 0.5–1 s.

**A home folder apart from the account's**, same day, on this Mac:

| Case | Observed |
|------|----------|
| A link in place of the folder | node's `process.cwd()` gives the link's target: transcripts would change folder |
| `HOME` set to a real folder | zsh, git, node and Python follow it; `ssh` keeps the account's `~/.ssh` |
| `claude auth status`, no `Library` in it | no Keychain, signed out |
| `claude auth status`, `Library` linked to the account's | signed in |

**Claude Code's documentation**: a transcript moved to another machine resumes there
(*Resume across hosts*); model and permission mode come back on `--resume`; over SSH the
macOS Keychain is locked; auto memory is one folder per repository, shared by its worktrees.

## 13. Accepted limitations and follow-ups

- **A host is trusted as this Mac is**: it holds the project, its keys and tokens, and what
  comes back runs here (scripts, Claude's hooks).
- Claude in Chrome and computer use act on the host, where they need their own setup.
- A tool or a service on this Mac's `localhost`, but for the Run server, is not reached; a
  server the agent starts there without helm is not seen here.
- `git push` there needs the host's own credentials, or the lent keys; commits come back.
- Removing an ignored file, a branch or a skill is not carried from the host; a stash or
  another worktree made there stays there.
- A program the settings call must exist on the host: *Check* names those missing. Those a
  script or the agent itself calls are found missing when it does.
- `git log --all` lists the checkpoints.
- `/copy` in a hosted Claude Code does not reach this Mac's clipboard; a selection in the
  pane or the chat does.
- **Follow-ups**: Codex and opencode; the Run server on the host; a move offered when this
  Mac is overloaded.
