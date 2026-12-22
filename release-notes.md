# Release notes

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
