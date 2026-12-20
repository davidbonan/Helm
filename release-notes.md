# Release notes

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

## 4.6.0

- **Syntax colors**: code in the file viewer, diffs, the inline editor and the
  conflict editor is colored by tree-sitter for 22 languages (Rust, TS/TSX, JS,
  Python, Go, JSON, TOML, YAML, Bash, CSS, HTML, C/C++, Java, Ruby, Lua, Swift,
  C#, PHP, Markdown with its code blocks): types, calls, fields and parameters
  now read at a glance, in every theme.
- **Syntax colors**: a file opens already colored, with highlighting done off
  the UI thread; Extend context lines in a diff are colored too, and a line
  comment no longer bleeds into the next line.

## 4.5.0

- **Diffs**: a header switch shows any diff side by side, old next to new, in
  the Git panel, commits and PR reviews. Staging, comments, Extend context and
  text selection work on each side; the choice is remembered.

## 4.4.1

- **Phone**: pairing through the relay works: scanning the QR code no longer
  ends on *This code no longer works*.

## 4.4.0

- **Phone**: *Reach from anywhere* (Preferences › Phone) lets your phone follow
  and drive your agents from any network, through helm's relay. Traffic is
  end-to-end encrypted: the relay sees neither your screens nor your files. One
  QR code, one bookmark, at home and away.
- **Phone**: through the relay, files open on the phone and **Share** hands them
  to other apps; photos and files still go to the agent.

## 4.3.6

- **Chat**: resuming a session that shows a very tall image (a full-page
  capture) no longer crashes helm; oversized images are scaled down to fit.

## 4.3.5

- **Chat**: `Esc` stops Claude's turn, as in Claude Code.
- **Chat**: `!command` runs a shell command through Claude Code's shell mode;
  the command shows in the chat, and waits for the turn's end when Claude is
  working.
- **Chat**: `@` lists the session folder's files as you type; `Tab` or `Enter`
  completes the highlighted one.

## 4.3.4

- **Browser**: copy, paste and the other Edit shortcuts (`Cmd+C/V/X/A/Z`) now
  work in web pages.
- **Browser**: `Cmd`-click a link to open it in a background tab;
  `Cmd+Shift`-click opens it in a shown tab.

## 4.3.3

- **Child sessions**: a Claude session in a pane can hand a task to a new
  Claude session in its own tab (`helm spawn`); the child reports back to it
  through Claude Code's session messaging. Taught by the helm plugin.

## 4.3.2

- **Panes**: drag a pane by its grip onto another tab's chip to move it there,
  or onto `+` to open it in a new tab — its terminal keeps running. Moving a
  tab's last pane merges the tabs.
- **Phone**: the agents menu shows each agent's `+N −M` changed lines next to
  its branch.
- **Claude plugin**: Claude Code now knows `helm run` out of the box, through
  the session context and a dev-server skill; `helm init claude` is gone.
