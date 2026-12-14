# helm — Phone access from anywhere (end-to-end encrypted relay)

The phone page of [`remote.md`](remote.md), reachable **off the LAN**, with nothing
for the user to set up: no account, no VPN, no router port. Mac and phone both
dial out to a **relay** that only forwards ciphertext; the key travels in the
pairing QR, never through the relay. Module: `remote::relay` (Mac side) +
`relay/` (the relay itself, `helm-relay`, a Rust binary on the user's VPS) +
`relay.js` / `link.js` (phone page).

## 1. Intent & scope

| In | Out (§12) |
|----|-----------|
| Every feature of the phone page (agents, mirror, composer, launch, files, uploads, links, chat) off the LAN | Push notifications |
| One QR, one bookmark that works at home and away | A direct LAN path when phone and Mac share a network |
| End-to-end encryption: the relay reads no screen, keystroke or file | A relay chosen per user (URL in Preferences) |
| Pairing, rotation and revocation with the LAN's guarantees (§5) | Streaming playback (`Range`) of large videos |
| The relay owner's Macs (allowlisted rooms, §6.1) | Every helm install: other Macs are refused, a relay of their own is a follow-up |

Everything [`remote.md`](remote.md) §1 rules on stays: agents only, worktree
scope, grants, uploads folder. The relay changes the **transport**, not what a
paired device may do.

## 2. Entry point

Preferences › *Phone* ([`preferences.md`](preferences.md) §4) gains **Reach from
anywhere** (`phone_relay`, off by default): *Your phone reaches helm from any
network through helm's relay. Traffic is end-to-end encrypted: the relay sees
neither your screens nor your files.*

- **On**: whenever phone access is on (*Open on phone*, *Start at launch*), helm
  also connects to the relay (§9). The LAN server keeps its own rules
  ([`remote.md`](remote.md) §3.1).
- **Pairing modal**: the QR and the copyable URL become the relay's (§5.2); the
  line under the QR reads *Works on any network — end-to-end encrypted*. *Waiting
  for the network* now means *no relay connection*.
- **Devices list**: a device paired through the relay is tagged *anywhere*. LAN
  and relay pairings are distinct devices (two origins, two secrets); revoking
  one leaves the other.
- **Off**: closes the relay connection; relay devices stay paired, unreachable
  until it is back on.
- **Room id**: shown under the toggle, with *Copy* — what the relay's owner
  allowlists (§6.1). A refused Mac reads *This relay doesn't serve this Mac* in
  the pairing modal, with the same id.

## 3. Trust model

| Party | Sees | Can |
|-------|------|-----|
| Relay (`helm-relay` + the reverse proxy in front) | Room id, device ids, phone IPs, connection times, frame sizes and timing | Drop or delay traffic (denial of service). Read nothing, forge nothing: every frame is authenticated (§4) |
| Whoever administers the **VPS** | The same, plus the page's JavaScript it serves | **Serve a malicious page** that reads the pairing key or the device secret. The one trust left |
| Network between phone, relay and Mac | TLS, then ciphertext inside | Nothing |
| A thief of a phone's stored secret | — | One session at most before the phone notices (§5.3), as a stolen LAN cookie ([`remote.md`](remote.md) §3.2) |

## 4. Encrypted channel

**Noise `NNpsk0_25519_AESGCM_SHA256`**, phone = initiator, Mac = responder:
`-> psk, e` / `<- e, ee`. Ephemeral X25519 on both sides (forward secrecy), a
32-byte **PSK** known only to the phone and the Mac (mutual authentication).
Prologue: `helm-relay-v1` ‖ room id ‖ id (the device or pairing id of §5). A
failed handshake, a failed decryption or an out-of-order nonce closes the stream.

- **Mac**: `snow`. **Phone**: `relay.js`, a Noise implementation of this one
  pattern over WebCrypto (`X25519`, `AES-GCM`, `HMAC`/`SHA-256` for HKDF) — no
  third-party JS, embedded like the rest of the page. Interop pinned by test
  vectors that `snow` generates (§10).
- **Transport frames**: one Noise message (≤ 65 535 bytes) per relay frame;
  plaintext = 1 kind byte (`0` JSON text, `1` binary chunk, `2` JSON text
  fragment) + payload. A JSON text longer than one message goes as `2`…`2`,
  `0`: the receiver joins the bytes, then decodes once.

## 5. Pairing & device secrets

### 5.1 Room
On first use, helm mints a **room secret** (256 bits). **Room id** = the first 16
bytes of `SHA-256("helm-room" ‖ secret)`, hex. The relay checks the Mac by
recomputing that hash: no registration, no relay-side state. The secret lives in
`phone_devices.toml` (file mode `0600`); it authenticates the Mac **to the relay
only** — it never decrypts anything.

### 5.2 Pairing
- **QR**: `https://<relay host>/r/<room id>#p=<pairing id>.<pairing key>` — 128-bit
  id, 256-bit key, base64url. The fragment never leaves the phone; the page
  removes it from the address bar and the history (`history.replaceState`) once
  read. Single use, valid 5 min, minted like the LAN code ([`remote.md`](remote.md)
  §3.2).
- **Handshake** with PSK = pairing key, prologue id = pairing id. Then the phone
  sends `hello {user_agent, page_version}`; the Mac records a **device** (name
  from the `User-Agent`, as on the LAN) and answers `paired {device_id, secret}`:
  a 128-bit device id and a fresh 32-byte PSK. The phone stores both in
  IndexedDB, keyed by room id, and reconnects with them. Alert *New phone paired
  — <name>*.
- **Bookmark**: `https://<relay host>/r/<room id>` — the same at home and away,
  across helm updates (§6.3).

### 5.3 Rotation & revocation
- Every completed session handshake is followed by `rekey {secret}`: a new PSK.
  The previous one stays valid **until a handshake uses the new one**, then never
  again — a lost `rekey` leaves the phone paired. A copied secret is worth one
  session: whoever reconnects second finds it dead, and a phone finding itself
  unpaired is the visible alarm (same reasoning as the LAN cookie).
- The Mac stores the PSKs **raw** (Noise needs them), in `phone_devices.toml`
  (`0600`) beside the LAN devices' token hashes. A process able to read that file
  reads the worktrees anyway.
- **Revocation** (per device or all, Preferences): the device's secrets are
  deleted, its open streams closed. Unseen for 30 days ⇒ dropped, as on the LAN.
- Alert *<name> is connected twice — revoke it in Preferences if one isn't
  yours*: two live sessions of one device (stands in for the LAN's two-address
  alert, the Mac sees no phone IP).

## 6. Relay

**`helm-relay`**: a Rust binary, one process on the user's OVH VPS (§6.4);
nothing in the protocol ties it there (any Linux box behind a TLS reverse proxy
runs it). Same model as helm's server ([`remote.md`](remote.md) §4): `std::net` +
`tungstenite`, one thread per socket, channels, no async runtime. Rooms live **in
memory** (live sockets + the last announced version): a restart drops every
socket, Mac and phones reconnect (§9). Nothing written to disk but the pages
(§6.3).

- **Crate**: the repo becomes a Cargo **workspace**; `relay/` (package
  `helm-relay`) holds a **lib** — framing, room id, control frames — and the
  **bin** (server, behind a `server` feature). helm depends on the lib without
  that feature: one framing code for both ends, no egui on the VPS.
- **TLS** is the reverse proxy's (§6.4): `helm-relay` listens on `127.0.0.1`
  in plain `ws`, which also lets the e2e tests run the real relay (§10).

### 6.1 Connections
| Who | Endpoint | Auth |
|-----|----------|------|
| Mac | `wss://<relay host>/mac/<room id>` | `Authorization: Bearer <room secret>`; hash ≠ room id ⇒ `401`; room id not in the allowlist ⇒ `403`. A second Mac socket replaces the first (helm restarted) |
| Phone | `wss://<relay host>/phone/<room id>` | none at the relay: the Noise handshake is the auth. Mac not connected (or room not allowlisted) ⇒ close `4404` |

**Allowlist**: `/etc/helm-relay/rooms`, one room id per line, `#` comments. Read
at each Mac connection: adding a room needs no restart. A room removed from it
keeps its live socket until the next reconnect.

### 6.2 Framing
- The Mac holds **one** socket; each phone socket is a **stream** (u32 id the
  relay assigns). Relay → Mac control frames (JSON text): `open {stream}`,
  `close {stream}`; Mac → relay: `hello {version}`, `close {stream}`.
- Binary frames: on the Mac's socket `stream id (4 bytes BE) ‖ payload`; on a
  phone's socket the bare payload. The relay never looks into payloads.
- First phone payload: `kind (1 byte: 1 session, 2 pairing) ‖ id (16 bytes) ‖
  Noise message 1`. No completed handshake within 10 s ⇒ the Mac closes the stream.
  A handshake the Mac refuses (unknown device, dead secret, spent code) is
  answered by the single byte `0x00` instead of message 2 (≥ 48 bytes): the page
  shows *no longer paired*.
- A stream the Mac closes reaches the phone as close `1000`; a Mac leaving or
  replaced closes its phones with `4404`.
- **Caps**:

| Cap | Value | Past it | Why |
|-----|-------|---------|-----|
| Phone streams per room | 8 | new socket closed `4429` | a phone, its reconnect overlap, a pairing in flight, a second device |
| Frame | 65 535 B payload (+ 4 B stream id on the Mac's socket) | socket closed | one Noise message |
| Bytes per room, both directions | 8 MiB/s, 1 s token bucket | the relay stops reading the sender (backpressure, nothing dropped) | a mirror at 60 /s stays far below; a 200 MB file in ~25 s. The VPS uploads ~37 MiB/s |

### 6.3 Page hosting
- The release workflow ([`update.md`](update.md)) uploads the phone page's
  assets — the very files helm embeds — to the VPS, `<pages dir>/<version>/`,
  **before** the GitHub release is published. `helm-relay` serves them under
  `/_v/<version>/`, read from disk (a new version needs no restart).
- `GET /r/<room id>` serves `index.html` of the version the room's Mac last sent
  in `hello` (unknown room or version ⇒ the latest), with `<base
  href="/_v/<version>/">`. The page always matches the Mac it talks to; old
  versions are never deleted.
- After each handshake the Mac sends `version {version}` in the channel; a page
  of another version (helm updated meanwhile) reloads `/r/<room id>`.
- Headers on every response: `Content-Security-Policy: default-src 'none';
  script-src 'self'; style-src 'self'; img-src 'self' blob: data:; media-src
  blob:; connect-src 'self'; frame-src 'self' blob:; base-uri 'self'`,
  `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`; `Cache-Control: no-cache`
  on `/r/*`, `immutable` on `/_v/*`.

### 6.4 Deployment (VPS)
OVH VPS `vps-2b908d26`: Ubuntu 26.04, `x86_64`, 2 vCPU, 3.7 GiB, IPv4
`217.182.70.149` + IPv6, no Docker. Today only SSH (22) is open (`ufw`); Hermes
runs as user units of `ubuntu`, all bound to `127.0.0.1` (`9222`, `5900`, `6080`).
The relay sits beside it and touches none of it.

- **Host**: the bare IPv4, `<relay host>` = `217.182.70.149`. No domain, no DNS,
  no third party. The origin is tied to the IP (§12).
- **TLS**: **Caddy** from Caddy's own apt repository (Ubuntu's 2.6.2 predates
  ACME profiles), system service. Let's Encrypt **IP certificate**: `shortlived`
  profile only (160 h), TLS-ALPN-01 or HTTP-01, renewed by Caddy about every 2 days. An IP site
  defaults to Caddy's internal CA: the ACME issuer is set explicitly. `ufw` opens
  `80/tcp` and `443/tcp`. Whole `Caddyfile`:
  ```
  217.182.70.149 {
      tls {
          issuer acme {
              profile shortlived
          }
      }
      reverse_proxy 127.0.0.1:7381
  }
  ```
  (WebSocket upgrades pass through `reverse_proxy` as is.) Let's Encrypt allows 5
  certificates per IP per 7 days: Caddy's data dir (`/var/lib/caddy`) is never
  wiped on reinstall. Issuance checked on Caddy 2.11.9 (2026-12-13): the
  certificate carries `IP Address:217.182.70.149`, macOS verifies it.
- **Service**: system unit `helm-relay.service`, user `helm-relay` (system,
  no shell), `Restart=always`, `NoNewPrivileges`, `ProtectSystem=strict`,
  `ReadOnlyPaths=/var/lib/helm-relay /etc/helm-relay`. Flags: `--listen
  127.0.0.1:7381 --pages /var/lib/helm-relay/pages --rooms
  /etc/helm-relay/rooms`. Logs to the journal: connections and closes only, never
  a payload.
- **Layout**: binary `/usr/local/bin/helm-relay`; pages
  `/var/lib/helm-relay/pages/<version>/`; allowlist `/etc/helm-relay/rooms`
  (edited by hand over SSH, §6.1).
- **Deploy** (release workflow, [`update.md`](update.md)):
  - user `helm-deploy`, one `authorized_keys` line with a forced `command=` on
    `/usr/local/bin/helm-relay-deploy` (`restrict`): reads `pages <version>` or
    `binary` and a tarball on stdin, unpacks pages into a fresh
    `pages/<version>/` (an existing version is refused, never overwritten —
    an identical re-upload passes, so a re-run release does), or
    installs the binary then `systemctl restart helm-relay` — the one `sudo`
    rule it has. The private key is the GitHub secret `RELAY_DEPLOY_KEY`, the
    host key pinned in `RELAY_KNOWN_HOSTS`. Without them the jobs build but
    skip the deploy with a warning: the page is then uploaded by hand
    (`relay/deploy/ci-deploy pages <version>`) before the tag is pushed.
  - Job **`relay`** (`ubuntu-latest`): when `relay/` changed since the previous
    tag, `cargo build -p helm-relay --release --target
    x86_64-unknown-linux-musl` (static), then `binary` deploy.
  - Job **`release`** (macOS, after `relay`): `pages <version>` deploy of
    `src/remote/assets`, **then** the GitHub release. A failed upload fails the
    release: no Mac updates to a version whose page the relay lacks.
- **First install** (by hand, once): `relay/deploy/install.sh [deploy key]` as
  root — Caddy, users, unit, deploy script, sudoers rule, empty allowlist; `ufw`
  opened by hand; a first binary built on the VPS itself (rustup + `musl-tools`).

## 7. Protocol over the channel

**WebSocket messages**: unchanged — every message of [`remote.md`](remote.md) §6
and [`conversation.md`](conversation.md) §8 travels as one JSON text frame. Ping
and liveness (3 s / 10 s) run end to end inside the channel: the page answers
each `ping` with `pong`.

**HTTP routes** become messages, `req` = a phone-chosen u32:

| Phone → Mac | Mac → phone | Rules |
|-------------|-------------|-------|
| `files {req, pane, path}` | `files {req, entries, total}` | [`remote.md`](remote.md) §7.3 |
| `file {req, pane, path \| grant}` | `file_head {req, type, size}`, binary chunks `req (4 B) ‖ ≤ 60 KiB`, `file_end {req}` | §7.3 + §7.6; **200 MB** cap |
| `file_ack {req, received}` | — | phone acks each MiB; the Mac keeps ≤ 4 MiB unacked |
| `cancel {req}` | — | stops a transfer (viewer left) |
| `upload {req, pane, name, size}`, binary chunks, `upload_end {req}` | `uploaded {req, name}` | §7.5: same store, same 50 MB cap, same paste |
| — | `error {req, status}` | the LAN route's status (`404`, `413`…) |

`GET /` and its theme inlining have no counterpart: the page paints with the
theme it cached last (`localStorage`), then the `theme` message.

## 8. Architecture

### 8.1 Mac — refactor first
- **`PhoneLink` seam**: the per-connection session handler of `remote` takes a
  link (receive text / binary / closed / timeout, send text / binary) and an
  authenticated device, instead of a `tungstenite` socket and a cookie. LAN link =
  today's WebSocket; relay link = a Noise stream.
- The bodies of `/files`, `/file`, `/upload` move out of the HTTP layer into
  functions the HTTP routes and the §7 messages both call: one scope check, one
  `Content-Type` rule, one upload store.
- **Relay thread** (`remote::relay`): owns the WSS client (`tungstenite` with
  `rustls` + `webpki-roots`), demuxes streams to **one thread per phone stream**
  (Noise + session handler) over channels — threads and channels, no async
  runtime ([`remote.md`](remote.md) §4). Reconnects with backoff 1 s → 30 s,
  jittered. `HELM_RELAY_URL` overrides the host (local relay, tests).
- New deps: `snow`, `rustls` + `webpki-roots` (tungstenite features), the
  `helm-relay` lib (path dependency, no `server` feature).

### 8.2 Phone
- **`link.js`**: the page talks to a link only — socket, `listFiles`, `loadFile`
  (→ `Blob`), `upload`. LAN link = today's WebSocket + `fetch`; relay link =
  `relay.js`. The page picks by origin.
- **Files**: loaded as `Blob`s, shown through `blob:` URLs (images, video, audio,
  PDF, text). **HTML** shows in an `<iframe sandbox srcdoc>` with no script;
  **SVG** as `<img>`. Never a document of the relay's origin: a worktree file would
  reach IndexedDB. *Open* becomes **Share** (`navigator.share` with the file:
  Save to Files, AirDrop, open in another app).
- **Uploads**: chunked over the link; the progress chip of §7.5 reads the acked
  bytes.

## 9. Lifecycle

- **Start**: access on and `phone_relay` on ⇒ connect, on any network — *Start at
  launch* skips the recorded-network check for the relay (it still applies to
  the LAN server).
- **Stop** (*Stop phone access*, preference off, helm quit): relay socket closed,
  every relay stream with it; phones show *Mac out of reach*.
- **Keeping the Mac reachable** ([`remote.md`](remote.md) §5): the activity is
  held **while connected to the relay**, on any network.
- **Mac refused** (`401` / `403`): no backoff loop — retried every 5 min (an
  allowlist entry added meanwhile takes effect alone) and at each toggle; the
  pairing modal says it (§2).
- **Phone states**: relay unreachable ⇒ *Relay out of reach*; `4404` ⇒ *Mac out
  of reach — helm is closed, asleep or offline*; secret refused ⇒ *This phone is
  no longer paired — scan the code again*; `4429` ⇒ *Too many connections to this
Mac — close another tab*. Reconnects like the LAN page.

## 10. Testing

| Level | What |
|-------|------|
| Unit (Rust, both crates) | room id from secret; relay framing encode / decode (stream ids, control frames); first-payload parsing; rekey state machine (old valid until new used, lost `rekey`); pairing id single use + 5 min (injected clock); chunk flow control (≤ 4 MiB unacked, `cancel`); upload assembly + caps |
| Unit (JS, `node --test`, no npm dependency) | `relay.js` against `snow` test vectors (handshake + transport, fixed ephemerals, `examples/noise_vectors`); a tampered frame rejected |
| Relay e2e (`helm-relay`) | server on `127.0.0.1`: Mac auth (`401` on a wrong secret, `403` on a room outside the allowlist, a room added to it accepted without restart), second Mac socket replaces the first, stream mux, `4404` without a Mac, caps (`4429` past 8 streams, an oversized frame closes, the byte bucket throttles without dropping), `/r/<room>` serves the announced version from a temp pages dir, a version added to it served without restart |
| Business e2e (Rust) | the real `helm-relay` on `127.0.0.1` (plain `ws`), a `snow` initiator playing the phone, fake agent: pair → `paired` → session → `agents` → `send` reaches the PTY → `files` / `file` chunks → `upload` pastes the path → `rekey` then the old secret refused → revoke closes the stream; relay restarted ⇒ the Mac reconnects; the page's `link.js` under `node` (`tests/js/relay_page.mjs`) pairs from the QR and opens its session |
| Simulator | `.claude/skills/mobile` against a local `helm-relay` serving `src/remote/assets`: pairing from the QR, theme from cache, files as blobs |
| Manual | iPhone on cellular: pair, follow a Claude Code turn, answer a prompt, open a video, send a photo; Mac on another Wi-Fi |

## 11. Decisions

| Question | Decision |
|----------|----------|
| Where | The user's OVH VPS, beside Hermes (kept, untouched) — §6.4 |
| Host | The VPS's bare IPv4 `217.182.70.149`, no domain, no DNS service |
| TLS | Caddy, Let's Encrypt IP certificate (`shortlived`), none existed |
| Who may use it | Allowlisted rooms only: the user's Macs (§6.1) |
| Caps | §6.2, sized on ~37 MiB/s measured VPS upload |
| Dev builds | Unreleased versions have no page on the VPS ⇒ a local `helm-relay` serving `src/remote/assets`, through `HELM_RELAY_URL` |

## 12. Accepted limitations & out of scope

- Trust in the VPS for the page's code (§3). Metadata visible to the
  relay (§3).
- Latency: one relay hop, even at home.
- Videos and large files load whole before they show (no `Range`); 200 MB cap.
- HTML previews run no script.
- With the relay on, the Mac does not idle-sleep while access is on, battery
  included: *Stop phone access* when it matters.
- An iOS Home Screen web app may keep its own storage apart from Safari: pair
  from inside it ([`remote.md`](remote.md) §9).
- VPS down, rebooting or the relay restarting ⇒ no off-LAN access until it is
  back (Mac and phones reconnect by themselves); a LAN pairing still works at
  home. One box, no redundancy: provisional by design.
- The host is the VPS's IP: **moving the relay** changes its origin, so every
  phone loses its bookmark and its stored secret (IndexedDB is per origin) and
  pairs again. A domain of our own would make the move transparent.
- 160 h certificates: a renewal broken for ~6 days (Let's Encrypt down, port 80
  closed by mistake) takes the relay offline; Caddy logs each failed attempt to
  the journal.
- Other helm installs show the toggle but the relay refuses their room (§2),
  until a relay URL in Preferences lets each user run their own.
- Follow-ups: **Web Push** (the relay origin is HTTPS: now possible), direct LAN
  path when reachable, a relay URL in Preferences (each user their own relay),
  `Range` streaming through a service worker.
