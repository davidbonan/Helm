---
name: child-session
description: Hand a task to a new Claude Code session in its own helm tab, which reports back to this session when done (`helm spawn`). Use when asked to delegate or offload work to another Claude session, start a child / sub-session, or open a new Claude in a helm tab.
---

# helm — child sessions (`helm spawn`)

```sh
helm spawn --parent '<your session name>' '<task>'
```

- **Your session name** is what `ListAgents` reports as "This session is …": pass it
  whole, ref included (`Fix the build [a1b2c3]`). The child sends its report to that
  name with SendMessage — a wrong name, no report.
- The child opens in a **new tab of this worktree**, behind what the user sees, with
  your Claude config dir. Same worktree ⇒ never give two sessions the same files.
- **Self-contained task**: the child knows nothing but the task — give paths, what
  done means, constraints. Multi-line: `"$(cat <<'EOF' … EOF)"`.
- **The report arrives as a message**: do not poll or wait in a loop; carry on.
- **Exit codes**: `0` started · `1` refused (not in a helm pane, pane gone) · `2`
  misuse · `3` helm not answering (down, or its window hidden/minimized) — then do the
  task yourself.
- When `helm` is not on `PATH`, use the binary the session's helm context names.
