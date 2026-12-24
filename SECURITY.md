# Security

## Reporting a vulnerability

Report it privately, never in a public issue: on GitHub, **Security › Report a
vulnerability**. Say which version, what an attacker controls, and how to reproduce it.

Only the latest release gets fixes; helm updates itself from Preferences › Updates.

## What helm defends

- **Repositories** — opening one lets its git configuration run commands, so helm asks
  before opening a repository it does not know. One you trusted can run code, as in any
  terminal.
- **Updates** — installed only when signed with helm's Developer ID, which is not kept
  on GitHub ([`specs/update.md`](specs/update.md) §3).
- **Phone access** — off until you start it, encrypted, one pairing per phone, on your
  local network only ([`specs/remote.md`](specs/remote.md) §3).
- **Forge credentials** — sent only over HTTPS to the forge's own hosts.

Agents run with your rights: what they do in a pane is outside what helm can contain.
