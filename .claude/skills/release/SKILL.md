---
name: release
description: >-
  Deploys a new helm version end to end: preflight (clean main, synced with
  origin), version bump in Cargo.toml (single source of truth), release notes,
  "Release v<version>" commit, then scripts/publish-release.sh (local gate,
  signed and notarized build, tag, push, GitHub Release) and verification of the
  published helm-macos.zip (quarantine-free, codesign valid, Info.plist version
  matches). Argument: patch | minor | major | x.y.z; without an argument,
  proposes the patch bump and asks for confirmation. Never force-pushes, never
  deletes a published tag, never installs into /Applications.
argument-hint: "[patch|minor|major|x.y.z — optional]"
---

# release

Publishes a **helm** release end to end and proves it shipped.
[`scripts/publish-release.sh`](../../../scripts/publish-release.sh) does the shipping on
the user's Mac (update.md §2): checks, signed and notarized build, then tag, push and
GitHub Release. GitHub runs nothing for a release.

Repo: `davidbonan/Helm` (public ⇒ the API is readable without auth).

## Procedure

### 0. Preflight — stop on any failure, fix nothing silently

```sh
git rev-parse --abbrev-ref HEAD     # must be: main
git status --short                  # must be empty
git fetch origin && git rev-list --left-right --count origin/main...main
```

- **Dirty tree** → stop and ask: a release commit carries only the version
  bump, never unrelated work.
- **Behind origin/main** → stop and ask (pull first); **ahead** → list the
  unpushed commits to the user: they all ship with the release.
- `git tag -l` — the target tag must not already exist (local or remote).
- `security find-identity -v -p codesigning | grep "Developer ID Application"` — nothing
  ⇒ stop: only the user can create the certificate (Xcode › Settings › Accounts › Manage
  Certificates) and store the notary credentials (`scripts/publish-release.sh`, header).
- `gh auth status` — not authenticated ⇒ stop: the script publishes with `gh`.

### 1. Pick the version

Read the current version (single source):

```sh
grep -m1 '^version' Cargo.toml
```

- **Argument `x.y.z`** → use it (must be greater than current —
  `update::Version` ordering, no pre-release suffixes).
- **Argument `patch`/`minor`/`major`** → compute the bump.
- **No argument** → compute the **patch** bump, show the commits since the
  last tag (`git log v<last>..HEAD --oneline`) and **ask for confirmation**
  (AskUserQuestion) before touching anything — the version choice is the
  user's.

### 2. Bump the version

1. Edit `version = "<new>"` in `Cargo.toml` (Edit tool, not sed).
2. `cargo check` — refreshes the `helm` entry in `Cargo.lock`.

### 3. Author the release notes (`release-notes.md`)

The bundled notes (update.md §9) ship **in the release commit** — the boot
"What's new" modal and Preferences › Updates render this file, embedded at build
time (`include_str!`). `cargo test` validates it (`src/release_notes.rs`: the 10-version cap and that
every `## <version>` parses as semver):

1. Collect the commits since the last tag:
   ```sh
   git log v<last>..HEAD --no-merges --pretty=format:'%s'
   ```
2. Write a `## <new-version>` section — one terse, user-facing bullet per
   notable change. **Reformat** the subjects into product language and **drop
   noise** (refactors, test-only, tooling, formatting): the reader is a user, not a
   git log.
3. **Prepend** it under the `# Release notes` title (newest first), then **trim
   to the 10 most recent** `## <version>` sections — the oldest drop off
   (update.md §9.1).
4. **Ship the section as drafted, without asking for a review**; quote it in the
   report (§7).

Nothing user-facing since the last tag → an honest one-liner, never padding.

### 4. Commit

```sh
git add Cargo.toml Cargo.lock release-notes.md
git commit -m "Release v<version>"
```

No tag, no push: the script does both.

### 5. Publish

Ask the user first, unless they already asked for this release to go out. Then run in the
background:

```sh
scripts/publish-release.sh
```

macOS may ask the user to allow the key: theirs to answer. Never publish another way.

### 6. Verify the published release

Non-destructive, in a tempdir — **never** into `/Applications` (installing is
the user's call; they can run
`! curl -fsSL https://raw.githubusercontent.com/davidbonan/Helm/main/install.sh | sh`
themselves):

```sh
tmp="$(mktemp -d)"
curl -fsSL -o "$tmp/helm-macos.zip" \
  "https://github.com/davidbonan/Helm/releases/download/v<version>/helm-macos.zip"
ditto -x -k "$tmp/helm-macos.zip" "$tmp"
xattr -p com.apple.quarantine "$tmp/helm.app"   # expected: "No such xattr"
codesign --verify --strict -R="$(cat assets/release_requirement)" "$tmp/helm.app"
spctl --assess -vv --type execute "$tmp/helm.app"  # expected: Notarized Developer ID
/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' \
  "$tmp/helm.app/Contents/Info.plist"            # expected: <version>
```

Optional smoke launch: `open "$tmp/helm.app"`, confirm it starts, quit it
(`pkill -x helm`). Clean the tempdir afterwards.

### 7. Report

- Version, release commit hash, tag, release URL, asset size.
- Verification evidence: quarantine absent, notarized, codesign output, plist version.
- Any branch-protection bypass warning from the push.
- Reminder: bundled installs of **older** versions now show the boot toast
  "Update available v<version>" → Install & Relaunch (update.md §6) — this is
  the in-app update demo.

## Failures

- **The script stops before the push** (test, lint, signature, notarization): no version
  is spent. Report; fix in a commit of its own, then run the script again.
- **Tag pushed, no Release** (`gh` failed): run the script again, it accepts a tag already
  on HEAD.
- **Release exists but the asset is missing/corrupt**: report; replacing it is
  the user's call.
- **Push rejected** (protection, auth): report verbatim, do not retry with
  force or alternate remotes.

## Guardrails

- **One release at a time**.
- The release commit contains **only** `Cargo.toml` + `Cargo.lock` +
  `release-notes.md` (the authored notes section, §3).
- Never force-push, never retag, never touch `/Applications`.
- Skill scope is deployment only: no `STATE.md` / specs edits.
