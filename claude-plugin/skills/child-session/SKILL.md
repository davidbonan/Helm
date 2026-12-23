---
name: child-session
description: Hand a task to a new Claude Code, Codex or opencode session in its own helm tab, which reports back to this session when done (`helm spawn`). Use when asked to delegate or offload work to another Claude, Codex or opencode session, get a second opinion from Codex or opencode, start a child / sub-session, or open a new agent in a helm tab.
---

# helm — child sessions (`helm spawn`)

Claude unless the user names Codex or opencode.

## Claude child

```sh
helm spawn --parent '<your session name>' '<task>'
```

- **Your session name** is what `ListAgents` reports as "This session is …": pass it
  whole, ref included (`Fix the build [a1b2c3]`). The child sends its report to that
  name with SendMessage — a wrong name, no report.
- It opens with your Claude config dir. **The report arrives as a message.**

## Codex or opencode child

```sh
helm spawn --agent codex '<task>'      # or: --agent opencode
helm send <child> '<next prompt>'      # once it is at rest
helm wait <child>                      # its last report, or the one under way
```

- Each one **blocks until the child ends its turn**, then prints its last message:
  **always run it in the background** (`run_in_background`). Its end wakes you: read
  the report in its output.
- `spawn` prints the child's number first. `send` and `wait` take that number, from
  this pane only, and `send` is refused while the child works.
- A child that ends its turn on a question waits for your `helm send`.
- It asks its permissions of the user, in its tab: never of you.
- `wait` killed or timed out: the child works on, `helm wait <child>` again.

## Every child

- It opens in a **new tab of this worktree**, behind what the user sees. Same
  worktree ⇒ never give two sessions the same files.
- **Self-contained task**: the child knows nothing but the task — give paths, what
  done means, constraints. Multi-line: `"$(cat <<'EOF' … EOF)"`.
- **Do not poll** or wait in a loop; carry on until the report comes.
- **Exit codes**: `0` started, or its turn is finished · `1` refused, or the child
  failed, was interrupted, left or never started: the message says which · `2`
  misuse · `3` helm down or not answering — then do the task yourself.
- When `helm` is not on `PATH`, use the binary the session's helm context names.
