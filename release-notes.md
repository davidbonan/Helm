# Release notes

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

## 4.2.8

- **Chat**: the effort level is pickable beside the model, on the Mac and the
  phone — low to max, with Claude's own descriptions.

## 4.2.7

- **Chat**: the model menu is there from the start, before the first answer.
- Text pasted into a prompt reads cleanly, without Claude Code's paste tags.
- An attached or dropped image shows as an `[Image #n]` tag in the draft.
- The Chat ⇄ Terminal switch sits at the pane's top right, beside the grip,
  shown on hover; the composer's hint is centred.

## 4.2.6

- **Chat**: tables no longer run past the column — in a conversation with
  several tables, text and messages were cut at the pane's edge.
- **Pull requests**: a table with many columns stays inside its card.

## 4.2.5

- **Chat**: a long conversation no longer slows the Mac chat down — only the
  messages in view are drawn, whatever its length.

## 4.2.4

- **Chat**: any Claude started in a pane gets its chat — an alias, a wrapper,
  any config dir — with nothing written to `~/.claude`. The *Chat with Claude
  typed in terminals* setting is gone.
- **Chat**: the composer grows with the draft up to 10 lines, then scrolls;
  its buttons sit on the last line. Chat text is a size larger.
- **Chat**: slash commands list vertically, for a `/word` anywhere in the
  draft. On the phone, the chips follow the `/word` under the caret.
- **Chat**: each event a Monitor reports is a discreet *Monitor* row instead
  of a red *Background* error.
- **Agents wall**: shows a pane's chat; `⌘⇧C` toggles it for the selected
  agent.

## 4.2.3

- **Phone**: a ✕ in the agent's top bar closes the agent — after a
  confirmation, its pane closes on the Mac too.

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
