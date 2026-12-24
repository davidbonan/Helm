# Release notes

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

## 4.8.3

- **Themes**: Preferences › Appearance shows each theme as a card, with a small
  preview of helm in its colors.
- **Themes**: new **Graphite** theme, neutral grey, in dark and light.
- **Themes**: secondary text, terminal greys and code comments are readable in
  every theme; a diff's changed words no longer hide the text under them.
- **Chat**: your Claude account's 5-hour and weekly limits show under the
  composer, on the Mac and the phone.

## 4.8.1

- **Chat**: the conversation and the composer are wider on a large pane.

## 4.8.0

- **Chat**: Codex and opencode (v2) get the chat Claude Code has, on the Mac and
  the phone. Start `codex` or `opencode` in a pane as usual and switch it to Chat:
  messages, commands and edits as they happen, permissions answered with buttons,
  send and stop.
- **Chat**: Codex started with `-c`, `--profile` or `--no-daemon` has a chat too;
  its approvals are answered in the terminal.
- **Chat**: the agent's logo and the model it runs show under the composer. An
  agent's pane with no chat says why.
- **Chat**: several permissions asked at once wait in line, and one asked by a
  subagent shows the command it would run.
- **Files**: right-click to create a file or folder, rename, duplicate or move to
  the Trash. Nothing is ever overwritten.
- **Browser**: `Cmd+L` selects the address, `Cmd+[` / `Cmd+]` go back and forward,
  `Cmd+Shift+T` reopens a closed tab; right-click a tab to duplicate it or close
  the others.
- **Browser**: **More** gains History and Website Data, to search and clear them;
  downloads can be cancelled, and resumed when the site allows it.
- **Modals**: `Esc` no longer also closes the file viewer or diff behind.

## 4.7.0

- **Chat**: a quieter look: the composer fits on one row, with `+` to attach
  files, and the account, model and context sit on a line under it.
- **Chat**: images show in a gallery that wraps on narrow panes; photos stand
  upright, and an image that cannot load shows as a named tile.
- **Chat**: `Esc` and **Stop** interrupt Claude for the whole turn, including
  its first seconds, a permission question or a background command.
- **Chat**: edits keep their `+N −M` line counts in a resumed session.

## 4.6.1

- **Chat**: images sent from the Mac chat reach Claude as real attachments, even
  several in one message with text between them, and show as thumbnails in the
  conversation.
- **Chat**: a prompt that went missing from the conversation while Claude
  answered it now shows in its place.
- **Chat**: the model, effort and account show as soon as Claude Code starts,
  before your first message.
- **Panes**: a screenshot dragged straight from its floating thumbnail can be
  read by Claude.
