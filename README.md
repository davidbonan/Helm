<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand/helm-logo.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/brand/helm-logo-black.svg">
  <img src="assets/brand/helm-logo-black.svg" alt="Helm" width="340">
</picture>

### *Stay at the Helm.*

**One native macOS window for your AI agents, your git repos and everything in between.**

[![Release](https://img.shields.io/github/v/release/davidbonan/Helm?color=A78BFA&label=release)](https://github.com/davidbonan/Helm/releases/latest)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-6B7280)](#license)
![Platform](https://img.shields.io/badge/platform-macOS-0A0A0A)
![Rust](https://img.shields.io/badge/Rust-stable-EAB308?logo=rust&logoColor=white)

### [⬇ Download Helm](https://github.com/davidbonan/Helm/releases/latest)

<sub><a href="#features">Features</a> · <a href="#keyboard">Keyboard</a> · <a href="#documentation">Docs</a> · <a href="#build-from-source">Build from source</a> · <a href="CONTRIBUTING.md">Contributing</a></sub>

<img src="specs/screenshots/hero.png" alt="Helm — Claude Code as a chat, the page it is editing in the built-in browser, the dev server and the uncommitted change, in one window" width="960">

</div>

> **No Electron. No daemon.** One native binary written in Rust: terminals, a git
> client, a browser and an agent cockpit in a single window. Your agents do the
> work, **you see and control every change**.

```sh
curl -fsSL https://raw.githubusercontent.com/davidbonan/Helm/main/install.sh | sh
```

<sub>macOS only. Installs `helm.app` into `/Applications` and launches it.</sub>

**What's in the window**

| | |
|---|---|
| [**Agents**](#agents--every-one-of-them-on-one-wall) | Every Claude Code, Codex and opencode across your repos, live and typeable on one wall |
| [**Chat**](#chat--the-same-session-as-a-conversation) | The same session as a conversation, its questions and permissions answered with buttons |
| [**Phone**](#phone--from-the-couch) | Follow and answer your agents from your phone, on your own network |
| [**Hosts**](#hosts--the-heavy-work-elsewhere) | A Claude Code session on your VPS or another Mac, as if it ran here |
| [**Pull requests**](#pull-requests--reviewed-without-leaving-the-app) | GitHub and Bitbucket PRs in one inbox: review, hand to an agent, merge |
| [**Git**](#git--down-to-the-line) | Stage by file, hunk or line, edit inside the diff, send notes to the agent |
| [**Graph**](#git-graph--every-ref-and-interactive-rebase) · [**Conflicts**](#conflicts--resolved-in-place) | Every ref in one graph, interactive rebase, a three-pane conflict editor |
| [**Worktrees**](#worktrees--first-class-citizens) | Grouped under their project, created in two keystrokes |
| [**Browser**](#browser-and-dev-server--next-to-the-code) · [**Files**](#files--the-worktree-at-hand) | Your dev server's page and the worktree's files, beside the terminal |
| [**Terminal**](#terminal--ghostty-style-keyboard-splits) | Native PTY, Ghostty-style keyboard splits, tabs per repo |
| [**CLI**](#cli--for-you-and-your-agents) | `helm .` from any shell, and commands your agents can call |

---

## Features

### Agents — every one of them on one wall

The **Agents** entry (`⌘⌃0`) opens a wall of **live terminals** gathering every
agent running across your repos and worktrees. Read, scroll and reply to each one
in place.

- **Pick what you watch** — one chip per agent, grouped by project; click it to put
  its terminal on the wall, up to **four at once**, on **four pages** you can switch
  between.
- **Laid out like a tab** — drag a seam to resize, drag a tile's grip to rearrange.
- **Never lose the one that finished** — finished agents line up under the Agents
  entry, `⌘J` jumps to the first, and a native notification tells you when you are
  elsewhere.

<p align="center">
  <img src="specs/screenshots/agents-wall.gif" alt="Helm — the agents wall: four Claude Code sessions from two repos, a question answered, a task typed in each tile, then each one turning green as it finishes" width="960">
</p>

Every worktree row in the sidebar carries its agent's state: **working**, **done**
(green until you look or reply) or **idle**. Claude Code, Codex, opencode, gemini,
aider and amp are detected with nothing to configure, and `cargo build` or `vim`
won't trip it.

Details → [`specs/agents.md`](specs/agents.md)

### Chat — the same session, as a conversation

`⌘⇧C` switches a pane between its terminal and a **chat**. The agent keeps running
as its normal TUI: you change the view, not the session. Works for **Claude Code**,
**Codex** and **opencode** (v2), started the way you always start them.

- **Answer with buttons** — permissions, questions and plans come up as a sheet over
  the composer. The terminal's own dialog stays live: the first answer wins.
- **Read what happened** — commands and edits as one line each with their `+N −M`,
  Markdown, tables and images rendered.
- **A real composer** — `/` commands, `@` files, `!` shell, attached images, messages
  queued while the agent works; model, effort, context and usage limits under it.

<p align="center">
  <img src="specs/screenshots/chat.png" alt="Helm — a Claude Code session as a chat, asking a question answered with buttons" width="960">
</p>

Details → [`specs/conversation.md`](specs/conversation.md) ·
[`specs/conversation-agents.md`](specs/conversation-agents.md)

### Phone — from the couch

`⌘P` › **Open on phone** shows a QR code: scan it and your agents are in your phone's
browser, with **no app to install** and no account.

- **Everything the pane has** — the chat with its buttons, or the terminal at the
  phone's own size.
- **More than replies** — launch an agent in any worktree, browse its files, send it
  a photo.
- **On your network only** — helm listens on your LAN address, phones are paired one
  by one and revoked from Preferences. Traffic is encrypted with a certificate helm signs
  itself: Safari warns once, *Show Details* then *visit this website*.

<p align="center">
  <img src="specs/screenshots/phone.png" alt="Helm on an iPhone — the agents list, a Claude Code question answered with buttons, and a finished turn with its suggested reply" width="720">
</p>

Details → [`specs/remote.md`](specs/remote.md)

### Hosts — the heavy work elsewhere

Any machine you open with `ssh` can run your Claude Code sessions: a VPS, a server, another
Mac. Pick it in the pane, at any time: only the machine changes.

- **Everything follows** — the worktree with its uncommitted changes and `.env`, your
  skills, `CLAUDE.md`, settings and variables. You see what goes before the first move.
- **Your files stay here too** — what the agent writes there shows in your git sidebar as
  it works, what you edit is there before its next turn.
- **It goes on without helm** — close helm or your Mac, the session works on, and its tab is
  back when you are. A host out of reach? Continue here from the last turn.
- **Nothing to install** — helm puts itself and Claude Code on a Linux host. You sign in to
  Claude once per machine: no login is ever copied.

Details → [`specs/hosts.md`](specs/hosts.md)

### Pull requests — reviewed without leaving the app

One inbox for the PRs **waiting on you** across every repo in the workspace: GitHub
through the `gh` CLI, Bitbucket Cloud through its API (token in the macOS Keychain).

- **Sorted by what they wait on** — *your review*, *ready to merge*, *the author*;
  stacked PRs sit together in merge order.
- **Hand it to an agent** — **Review** starts one in the PR's own worktree, in the
  background; **Address comments** gives it every open thread of your PR. The row
  tells you when it is done.
- **Or do it yourself** — read the files without cloning the branch, comment on any
  line, reply, resolve, approve, **merge**.

<p align="center">
  <img src="specs/screenshots/pr-list.png" alt="Helm — the pull request inbox: PRs to review, ready to merge and waiting on their author, each with its next action" width="960">
  <br>
  <img src="specs/screenshots/pr-review.png" alt="Helm — a pull request read in-app: its description, open review threads, reviewers, checks and Address comments" width="960">
</p>

Details → [`specs/pull-requests.md`](specs/pull-requests.md)

### Git — down to the line

The right sidebar is a live git client: **unstaged · staged · commit**, refreshed as
your agents write.

- **Granular staging** — by **file, hunk or single line**, from a syntax-colored diff,
  unified or **side by side**.
- **Edit inside the diff** — click a line and type: the fix lands in the working tree
  when you leave, `Esc` rolls it back.
- **Send it back to the agent** — leave notes on the lines you don't like, then send
  the whole batch to your agent in one go.
- **AI commit messages** — drafted from what you staged, by the agent of your choice.

<p align="center">
  <img src="specs/screenshots/wip-edit.gif" alt="Helm — editing the uncommitted change from the diff itself: a click puts a caret on a line, the fix is typed in place" width="960">
  <br>
  <img src="specs/screenshots/git-staging.png" alt="Helm — a side-by-side diff with one hunk staged, and a commit message drafted from it" width="960">
</p>

Details → [`specs/git.md`](specs/git.md)

### Git graph — every ref, and interactive rebase

`⌘⇧G` flips the center from terminal to **commit graph**: branches, remotes and tags
in one lane layout.

- **Inspect** — click a commit for its message and files, click a file for its diff,
  `⌘F` to search.
- **Act** — double-click a branch to check it out (your changes are stashed first),
  right-click for worktree, branch, merge, rebase or delete.
- **Interactive rebase** — pick, reword, squash, fixup and drop on a full page, no
  todo file to edit.

<p align="center">
  <img src="specs/screenshots/git-graph.png" alt="Helm — the commit graph across all refs, with the selected commit's detail" width="960">
</p>

### Conflicts — resolved in place

A merge or rebase that stops on a conflict opens a **three-pane editor**: *ours* and
*theirs* side by side, the live result below. Take a side, both, or type the result
yourself; **Continue** lights up once every file is settled.

<p align="center">
  <img src="specs/screenshots/conflicts.png" alt="Helm — the three-pane conflict editor, one side taken and the merged result below" width="960">
</p>

Details → [`specs/conflicts.md`](specs/conflicts.md)

### Worktrees — first-class citizens

One agent per branch, without juggling `git worktree`. Each worktree sits under its
project with **its own tabs, browser, dev server and git state**.

- **Two keystrokes** — the project's `+` finds an existing branch or creates the one
  you type.
- **Ready to work** — your post-create script (`pnpm i`, copy the `.env`…) runs in its
  first terminal.
- **Always in sync** — worktrees made or removed elsewhere show up or leave by
  themselves; deleting one warns about uncommitted and ignored files first.

<p align="center">
  <img src="specs/screenshots/worktrees.png" alt="Helm — creating a worktree on a new branch, its name and destination previewed" width="960">
</p>

Details → [`specs/worktrees.md`](specs/worktrees.md)

### Browser and dev server — next to the code

`⌘R` runs the worktree's dev server on **a port of its own**, `⌘⇧B` opens its page
beside the terminal.

- **A real browser** — native WebKit with tabs, favorites, history, find, downloads
  and the Web Inspector; import favorites and cookies from Chrome or Safari.
- **Made for front-end work** — tablet and mobile widths, two tabs side by side,
  Picture in Picture, full window.
- **One color per worktree**, so you always know which branch you are looking at.

<p align="center">
  <img src="specs/screenshots/browser.png" alt="Helm — the dev server's page in the browser sidebar, in its mobile viewport, next to the agent that edited it and the Run strip's log" width="960">
</p>

Details → [`specs/browser.md`](specs/browser.md)

### Files — the worktree at hand

`⌘⇧E` opens the worktree's tree, tinted by git status, with a fuzzy search. Click a
file to read it, click in the text to **edit it**, leave notes for the agent, preview
Markdown; create, rename, duplicate or trash from the right-click menu.

Details → [`specs/files.md`](specs/files.md)

### Terminal — Ghostty-style keyboard splits

A **real terminal** under all of it: native PTY, full VTE emulation, scrollback,
links, a bundled Nerd Font.

- **Keyboard splits** — `⌘D` right, `⌘⇧D` below, `⌘⌥` + arrows to move, `⌘W` to close.
  Drag a pane by its grip to rearrange it, even into another tab.
- **Per-repo tabs** — switching repos brings its terminals back as you left them.
- **Built for agent CLIs** — `⇧↵`, `⌥↵`, signals and arrows reach them as they expect.

<p align="center">
  <img src="specs/screenshots/terminal.png" alt="Helm — a tab split into an agent and two shells, each pane under its title line" width="960">
</p>

Details → [`specs/terminal.md`](specs/terminal.md)

### CLI — for you and your agents

Install the shell command once (*Preferences › Terminal › Shell command*):

```sh
helm .                                # open the repo you are standing in
helm ~/dev/api.worktrees/feature-x    # open that worktree
```

The window already open takes it; a folder without git opens too. Other apps get the
same door through `helm://open?path=…`.

Your agents get two more:

```sh
helm run status | start | relaunch | logs   # this worktree's dev server, never a second one
helm spawn --agent codex "Review my diff"   # a child agent in its own tab, its report printed back
```

Claude Code already knows both when it runs in a helm pane: helm's plugin ships the
`helm:dev-server` and `helm:child-session` skills, and nothing is written to your
Claude config. `helm run` takes `--json`, and exits with `3` when helm is not running.

Details → [`specs/cli.md`](specs/cli.md)

### Preferences — make it yours

`⌘,` — six light and six dark themes, every shortcut, the commands behind each agent,
per-project setup and in-app updates.

<p align="center">
  <img src="specs/screenshots/preferences.png" alt="Helm — Preferences, Appearance: each theme as a card previewing helm in its colors" width="960">
</p>

Details → [`specs/preferences.md`](specs/preferences.md)

---

## Keyboard

| Shortcut | Action |
|---|---|
| `⌘P` | Command palette |
| `⌘O` | Open a folder |
| `⌘⌃0` | Agents wall |
| `⌘J` | Jump to the first finished agent |
| `⌘⌃1…9` · `⌃Tab` | Switch worktree · cycle |
| `⌘1…9` · `⌘T` | Switch tab · new tab |
| `⌘D` / `⌘⇧D` | Split right / below |
| `⌘⌥←/→/↑/↓` | Move pane focus |
| `⌘W` | Close pane / tab |
| `⌘⇧C` | Toggle Chat ⇄ Terminal |
| `⌘⇧G` | Toggle Terminal ⇄ Git graph |
| `⌘R` | Run / relaunch the dev server |
| `⌘B` / `⌘G` | Toggle projects / git sidebar |
| `⌘⇧E` / `⌘⇧B` | Toggle files / browser sidebar |
| `⌘↵` | Commit |
| `⌘,` | Preferences |

Full reference: [`specs/keybindings.md`](specs/keybindings.md).

## Built with

`egui` (UI, painted with Metal) · `alacritty_terminal` (grid + VTE) · `portable-pty`
(PTY) · `git2` / libgit2 (status, index, diff, commit) · `tree-sitter` (syntax
colors) · WebKit (browser pages) · `crossbeam-channel` (UI ⇄ worker threads).

## Build from source

```sh
cargo run                 # Compile and launch the app
cargo run --release       # Optimized build
cargo test                # Run the tests (unit + business e2e + headless UI e2e)
cargo fmt                 # Format (rustfmt)
cargo clippy -- -D warnings   # Lint (strict)
scripts/build-hosts.sh target/debug/hosts   # helm for Linux hosts, needed to move a session to one
```

That last one, like `scripts/bundle.sh`, needs `brew install zig cargo-zigbuild`.

The [`rust-toolchain.toml`](rust-toolchain.toml) pins the Rust version and
the `rustfmt` + `clippy` components.

## Documentation

The `specs/` folder freezes the product intent; `specs/plan/` tracks execution.

<details>
<summary><b>Spec index</b></summary>

| Spec | Contents |
|---|---|
| [`overview.md`](specs/overview.md) | Goal, layout, locked decisions |
| [`architecture.md`](specs/architecture.md) | Modules, threads, data flow, persistence |
| [`testing.md`](specs/testing.md) | The three-level test loop |
| [`agents.md`](specs/agents.md) | Agent detection, activity badges, the terminals wall |
| [`conversation.md`](specs/conversation.md) | Claude Code as a chat, on the Mac and the phone |
| [`conversation-agents.md`](specs/conversation-agents.md) | The chat for Codex and opencode |
| [`remote.md`](specs/remote.md) | Phone access: pairing, security, phone page |
| [`hosts.md`](specs/hosts.md) | Sessions on another machine: what follows them, checkpoints, service |
| [`pull-requests.md`](specs/pull-requests.md) | PR inbox, in-app review, agent actions |
| [`git.md`](specs/git.md) | Status, granular staging, diff, commit, Run strip, graph, rebase |
| [`conflicts.md`](specs/conflicts.md) | Conflict editor, takes, resolve & continue |
| [`worktrees.md`](specs/worktrees.md) | Worktree grouping, create / rename / delete, discovery |
| [`browser.md`](specs/browser.md) | Browser sidebar, tabs, favorites, import |
| [`files.md`](specs/files.md) | Files sidebar, viewer, editing, Markdown preview |
| [`terminal.md`](specs/terminal.md) | PTY, emulation, splits, focus, scrollback |
| [`cli.md`](specs/cli.md) | `helm <path>`, `helm://`, `helm run`, `helm spawn` |
| [`preferences.md`](specs/preferences.md) | Preferences page & settings |
| [`update.md`](specs/update.md) | Distribution & in-app update |
| [`keybindings.md`](specs/keybindings.md) | Complete shortcut reference |
| [`design-system.md`](specs/design-system.md) | Tokens & components |

</details>

## Release

[`scripts/publish-release.sh`](scripts/publish-release.sh) runs the checks on the
maintainer's Mac, builds helm there, signs it with the Developer ID, notarizes it, then
pushes the `v<version>` tag and publishes the GitHub Release: helm and `install.sh`
refuse any other signature.

## Contributing

Contributions are welcome. See [`CONTRIBUTING.md`](CONTRIBUTING.md) for the
architecture overview, the three-level test loop, and the `fmt` + `clippy` +
`test` gate to run before opening a pull request.

## License

Licensed under either of **Apache License, Version 2.0**
([`LICENSE-APACHE`](LICENSE-APACHE)) or the **MIT license**
([`LICENSE-MIT`](LICENSE-MIT)), at your option.

<details>
<summary>Bundled fonts & contributions</summary>

The bundled font keeps its own licenses: JetBrains Mono Nerd Font Mono — the
JetBrains Mono face ([`assets/JetBrainsMono-LICENSE`](assets/JetBrainsMono-LICENSE),
OFL) patched with the Nerd Fonts glyphs
([`assets/NerdFonts-LICENSE`](assets/NerdFonts-LICENSE), MIT).

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.

</details>
