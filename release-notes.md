# Release notes

## 5.4.0

- **Set up with an agent**: helm finds the projects you already use with Claude Code,
  Codex or opencode, and an agent works out how each one runs: its command, its port, what
  prepares a new worktree. Open it from the empty window, `⌘P` or Preferences › Agents.
- **Set up with an agent**: pick who reads each project, account by account. The agents
  only read, and nothing is saved before you review it, correct it and apply.
- **Set up with an agent**: your other Claude accounts can join your agents in one go, and
  the ones not installed can leave the list.

## 5.3.1

- **Agents**: an orange dot says Codex or opencode needs you, in the sidebar, on the
  agents page and on the phone, with a macOS banner when you are elsewhere. `⌘J` reaches
  that agent once no finished one is left.
- **Agents**: Codex and opencode turn green as soon as their turn ends, and no longer in
  the middle of a long silent command.
- **Chat**: a Codex tool from an MCP server that asks before running now shows its
  buttons, **Allow for this session** included.
- **Chat**: the context used shows for Codex and opencode too.
- **Chat**: Codex's subagents, web searches, compactions and attached images show, and so
  do opencode's `!` commands and compactions.
- **Chat**: a message you take back in Codex or opencode leaves the chat.

## 5.3.0

- **Chat**: background tasks sit on a sheet tucked under the message field, one line when
  folded. A task that ends well leaves the list for *N finished*; one that fails stays in
  view while others run.
- **Chat**: an agent of a team leaves the running tasks once it has reported, and comes
  back when Claude writes to it again. Restart the Claude Code sessions already open to
  get this.
- **Memory**: helm at rest takes about a quarter of the memory it did, on a large window.
- **Sidebar**: a badge on a worktree says its dev server runs or has failed. A folded
  project shows it for its worktrees.
- **First launch**: the empty window shows where each part of helm goes, with its shortcut,
  around the pane that opens a folder.

## 5.2.2

- **Pull requests**: **Hide minor changes** now works on large pull requests. Deleted,
  moved and generated files are put away at once, and your agent reads the rest in
  parallel parts. If a part cannot be read, its changes stay shown and helm tells you.
- **Pull requests**: clicking a file in the list lands on it, even while diffs are still
  loading. **Hide tests** also covers mocks, fixtures and snapshots.
- **Preferences**: each agent has a **Judge** command, the one that sorts minor changes.
  Claude uses Sonnet for it; commit messages keep the Headless command.

## 5.2.1

- **Chat**: `Ctrl+C` twice leaves Claude Code reliably. When background work is still
  running, the chat now shows that Claude Code is waiting for you: `Ctrl+C` twice again
  exits, `Esc` stays. The *Press Ctrl+C again to exit* hint also shows right after you
  interrupt a turn.

## 5.2.0

- **Pull requests**: **Hide minor changes** (the ✨ chip above the file list) has your
  agent put away what needs no review: types, imports, renames, plumbing, generated
  files. Files with nothing else are hidden; elsewhere those changes fold under a row
  you click to open. Anything commented stays in view. Nothing is sent before you click;
  the agent and its prompt are in Preferences › Agents.

## 5.1.2

- **Memory**: helm no longer grows by gigabytes as chats, pull requests and documents
  show images. Those out of view are let go past 256 MB, and come back as you scroll
  to them.

## 5.1.1

- **Phone**: scrolling up fast through a long chat no longer jumps to its first message.
  Earlier messages load a page at a time and what you read stays in place, in the
  terminal view too.

## 5.1.0

A security release: update as soon as you can.

- **Repositories**: helm asks whether you trust a repository before opening it for the
  first time, since its git configuration can run commands. Your projects open as before.
- **Signed app**: helm is now signed and notarized by Apple, and installs only updates
  signed by its developer. macOS may ask for its permissions once more.
- **Phone**: the connection is encrypted. Safari warns on the first visit: *Show
  Details*, then *visit this website*.
- **Pull requests**: your GitHub or Bitbucket token is sent only to GitHub or Bitbucket,
  always encrypted.
- **Terminal**: pasted text can no longer slip in hidden control characters, and links
  open web pages and emails only.

## 5.0.3

- **Chat**: a permission asked by a background agent stays in the chat until you answer
  it or the agent ends, even once Claude's turn is over. Requests of several agents wait
  side by side.
- **Chat**: a background task that is stopped leaves the list at once, and no longer
  reads as a failure. An agent Claude sends back to work shows as running again.
- **Chat**: agents at work are never folded away behind *N more actions*.
- **Chat**: a long list of background tasks scrolls, and scheduled prompts read
  *every 30 min* instead of a cron expression, on the Mac and the phone.
