# Release notes

## 4.2.2

- **Chat**: the model picker shows the new model as soon as it is switched,
  and a warning Claude raises before switching brings up *Answer in
  terminal* instead of going unseen. On the phone too.
- **Chat**: the Chat ⇄ Terminal switch moves to the status row under the
  composer.
- **Phone**: an agent launched from the phone opens on its chat; once its
  Claude exits, the chat and the terminal turn read only.

## 4.2.1

- **Chat**: work Claude Code leaves in the background shows — a strip over
  the composer lists the running shells and agents with their elapsed time,
  and the scheduled prompts; *Waiting on N background tasks* once the turn
  is over. On the phone too.
- **Chat**: an agent's calls no longer flood the feed: its row counts them
  and shows the latest. A background task's end is a row of its own instead
  of raw XML.
- **Chat**: a message and a question keep the line breaks typed in them.
- **Chat**: `↑` / `↓` in the composer walk back through the conversation's
  prompts.
- A chat pane without the focus dims like an unfocused split.
- The waiting sheet's typed fields stand out from the card; the account
  badge is a tinted pill.

## 4.2.0

- **Phone**: the agents list is redrawn — each agent shows what it is doing
  over its branch, behind a state tile (working, done, idle); projects wear
  their sidebar color.
- **Phone**: *New agent* is a button at the bottom right, within thumb reach.

## 4.1.2

- **Chat**: Claude Code's suggested next prompt shows in the
  empty composer, `Tab` to take it — on the phone, a tap on its chip.
  Works for Claude typed by hand in a pane too.
- **Chat**: `/resume` opens helm's own session picker, and a resumed
  session shows its whole history. The model pill opens a menu to
  switch models.
- `Shift+Enter` breaks the line in the composer instead of sending.
- The waiting sheet wraps long options, renders questions as markdown
  and scrolls when tall, Submit in view.
- A file dropped from the Finder lands in the chat under the mouse.
- The chat gives the keyboard back when another pane takes the focus.

## 4.1.1

- **Browser**: Picture in Picture is now a toolbar button, next to Full
  window. The floating panel's bar (host, reload, Dock) stays shown; its top
  edge resizes the panel.
- Dragging the floating browser over a Claude Code pane no longer selects
  lines in the terminal beneath.

## 4.0.0

- **Claude Code as a chat**: a pane running Claude Code can show its
  conversation natively — messages, links and images, a sheet for questions
  and plan approvals, and a composer. Toggle it with the grip icon or `⌘⇧C`;
  Preferences › Agents › Open Claude in Chat opens new sessions on it.
- A status line under the chat shows model and effort, permission mode (click
  to switch), context used and the account.
- Claude started by hand (an alias, a wrapper) gets the chat too: turn on
  Preferences › Agents › Chat with Claude typed in terminals.
- **Phone**: a Claude pane reads as a chat — follow the conversation, answer
  its questions and menus, slash commands as chips, send files and images
  (paperclip or paste). Tapped paths open on the phone, even outside the
  worktree.
- **Files sidebar**: a search field in the header, and an eye toggle to hide
  ignored files.
- Terminal: a plain `file://` link opens as its path.
- Sidebar: worktree rows nest under their project name.

## 3.11.2

- **Pull requests**: a Bitbucket repository that was deleted, renamed or is no
  longer accessible no longer hides every Bitbucket pull request — the others
  still list, and the warning names the repository with Bitbucket's reason.

## 3.11.1

- **Phone**: the back chevron returns to the previous screen again — opening an
  agent no longer reloads the page, and a page reopened on an agent or a file
  goes back up to the agents list.

## 3.11.0

- **Project cards** in the sidebar: each project sits on its own card, with a
  monogram and a colour derived from its name, worn by its worktree icons and
  its active row. Diff stats show as a small pill.
- **Agents under each worktree**: a chevron (on hover) unfolds the worktree's
  agent sessions, hung on a thread in the project colour — each with its state
  and recap; hover shows Claude's last prompt, click focuses its terminal.
- **Browser**: full window (`⌘⇧↩`) and split view with two tabs side by side.
  Page dialogs, file pickers, downloads (with a shelf), links opening a new
  tab, and a failure page offering to start the dev server.
- Browser sidebar: its resize edge now grabs at any height.

## 3.10.0

- Browser: copy, cut, paste, select all and undo (`⌘C` `⌘X` `⌘V` `⌘A` `⌘Z`)
  now work in web pages, and `⌘⌫`, `⌘←` / `⌘→` delete and move by line. The
  menu bar gains an Edit menu.
- Browser sidebar: easier to resize — the whole gap along its left edge grabs it.
