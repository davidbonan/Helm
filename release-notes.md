# Release notes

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

## 4.3.1

- **Chat**: a message sent while Claude works now waits in a **Queued** box
  above the composer, and lands in the conversation once Claude reads it.
  **Edit** (or ↑ in the empty field) puts it back in your draft, **Cancel**
  drops it; Claude's current turn keeps running. Same on the phone.

## 4.3.0

- **Pull requests**: each row carries its next move — **Review** hands the PR
  to your agent (another agent or the prompt from the chevron), then **Read
  review**; **Address comments** on your own PR with changes requested;
  **Merge** once it's ready. Flags show a checked-out worktree and what its
  agent is doing.
- The agent starts in a new tab of the PR's worktree without leaving the
  cockpit; a missing worktree is checked out for it.
- **Your review** heads the Conversation rail — agent, verdict, summary,
  Submit — and **Merge** closes it. On your own PR, **Address N comments**
  sends every open thread to the agent.
- The Inbox now holds exactly the PRs waiting on you: reviews you owe, and
  your own PRs with changes requested or ready to merge.
- **Chat**: a compaction under way shows as *Compacting conversation…*.
