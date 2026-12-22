# Agent marks

The logos the chat shows for the agent it runs (`specs/conversation.md` §14). Each
belongs to its maker; helm shows it unaltered, only to name that agent.

| File | Mark | Taken from |
|---|---|---|
| `claude.svg` | Claude (Anthropic) | Zed's `assets/icons/ai_claude.svg` |
| `codex.svg` | OpenAI, Codex having none of its own there | opencode's `services/site/public/providers/openai.svg` |
| `opencode.svg` | opencode | opencode's `packages/ui/src/components/logo.tsx` |

The Mac reads the opacity of the PNGs, drawn from the SVGs; the phone page carries the
same paths (`src/remote/assets/index.html`, `i-agent-*`):

```sh
sips -s format png claude.svg --out claude.png
```
