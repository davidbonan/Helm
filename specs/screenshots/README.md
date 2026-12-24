# Screenshots

The root `README.md` references these files by **exact name**. They are captures of
the **real helm window** (traffic lights, web page and rounded corners included), on
a demo workspace of two small repos, `orbit-api` and `orbit-web`, with real Claude
Code sessions. The pull requests are fictional. Taken on v5.0.1.

| Filename | What it shows |
|---|---|
| `hero.png` | The money shot: Claude Code as a chat, the page it edited in the browser sidebar, the uncommitted change and the dev server's log |
| `agents-wall.gif` | Four live agents on one wall: a question answered, a task typed in each tile, the bands going from *Working* to green *Finished* |
| `chat.png` | A Claude Code session as a chat, its question answered with buttons |
| `phone.png` | iPhone (simulator): the agents list, a question, a finished turn |
| `pr-list.png` | The pull-request inbox grouped by next action, one PR with its worktree and its agent's status |
| `pr-review.png` | A pull request in-app: rendered description, open threads, reviewers, checks, *Address comments* |
| `wip-edit.gif` | Two constants fixed from the diff itself: caret, typing, `Cmd+S` |
| `git-staging.png` | Side-by-side diff, one hunk staged, a commit message drafted from the staged part |
| `git-graph.png` | The commit graph, a commit selected with its files |
| `conflicts.png` | The conflict editor: one side taken, the merged result below |
| `worktrees.png` | The *Create worktree* modal, creating a branch that does not exist yet |
| `browser.png` | The browser sidebar in its mobile viewport, next to the agent and the Run strip |
| `terminal.png` | A tab split into an agent and two shells |
| `preferences.png` | Preferences › Appearance, cropped to the theme cards |

## Retaking them

- One window size for the whole set: 1440×860 pt at 2× (1440×900 for `hero.png`),
  downscaled to 1920 px wide.
- Nothing personal in frame: no account email, no live pairing code from *Open on phone*.
- A GIF stays under 3 MB: these files live in git forever. The encode, at 1200 px wide:

```sh
ffmpeg -y -i take.mov -filter_complex "fps=8,scale=1200:-1:flags=lanczos,split[a][b];\
[a]palettegen=max_colors=128:stats_mode=full[p];\
[b][p]paletteuse=dither=none:diff_mode=rectangle" <name>.gif
```

`tests/shots_gen.rs` renders the same surfaces headless, from in-memory fixtures, into
`verify-artifacts/shots/`: a quick look at a widget, not the source of these files.
