# Release notes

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

## 5.0.2

- **Chat**: right-click a link for its menu. A URL opens in helm or in your default
  browser, or is copied; a file opens in your editor, shows in Finder or has its path
  copied.
- **Chat**: `Esc` with a menu open closes the menu instead of stopping the agent.

## 5.0.1

- **Browser**: new home page, on the worktree's color: one large search, the sites
  you visit most, and every favorite under its folder's name.
- **Browser**: Home is a tab like the others, in the same shape on every page. With
  no page open, it stands alone.
- **Browser**: imports from Chrome and Safari move to the `⋯` menu of the home page.
- **Browser**: tabs no longer move when you point at them.

## 5.0.0

- **New look**: one title bar over the whole window; the workspace and each sidebar
  are rounded blocks, resized from the space between them. The active worktree, with
  its open agents, joins the workspace it shows.
- **Tabs**: each one shows its most urgent agent and its pane count, and those that
  no longer fit move into a menu.
- **Panes**: in a split tab, each pane has a title line with its agent's state and
  name. An agent that finished in another pane stays marked until you focus it.
- **Projects**: open a folder without git, with its terminals, files, browser and
  agents.
- **Browser**: each worktree has its own color, tabs always show on top, and the
  start page gathers the open pages, every favorite and one search.
- **Pull requests**: descriptions and conversations read as a document, with real
  lists and task boxes; each thread is one block, its code edge to edge.
- **Git**: sections take the size of their files, you commit from inside the message
  field, and the sidebar can be hidden in the Git Graph.
- **Chat**: the context shows as a ring; click it for the tokens and usage limits.
- **CLI**: `helm spawn --agent codex|opencode` starts a child agent and prints its
  report; `helm send` and `helm wait` carry on with it.
- **CLI**: `helm run` and `helm spawn` answer while the window is hidden or covered.
- **Phone**: *Reach from anywhere* is removed: phone access works on your local
  network only.
