#!/bin/bash
# Tests, builds, signs, notarizes, tags and publishes HEAD as the version Cargo.toml
# holds (specs/update.md §2). The tag is pushed last: a failure before it costs no
# version, fix and run again.
# On the maintainer's Mac only: the certificate must never reach GitHub, and what is
# signed must be what this checkout built. Once per Mac, before the first release:
#   xcrun notarytool store-credentials helm-notary --apple-id <id> --team-id <team>
#   brew install zig cargo-zigbuild
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REPO="davidbonan/Helm"
APP="$ROOT/dist/helm.app"
REQUIREMENT="$(cat "$ROOT/assets/release_requirement")"
cd "$ROOT"
TAG="v$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')"

fail() { echo "error: $1" >&2; exit 1; }
[ "$(git branch --show-current)" = main ] || fail "not on main"
[ -z "$(git status --porcelain)" ] || fail "the working tree is not clean"
git fetch --quiet --tags origin
git merge-base --is-ancestor origin/main HEAD || fail "main is behind origin/main"
if git rev-parse --quiet --verify "refs/tags/$TAG" >/dev/null; then
  [ "$(git rev-parse "$TAG^{commit}")" = "$(git rev-parse HEAD)" ] ||
    fail "$TAG already names another commit: bump the version"
fi

cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked

CODESIGN_IDENTITY="Developer ID Application" scripts/bundle.sh
codesign --verify --strict -R="$REQUIREMENT" "$APP" ||
  fail "installed apps would refuse this signature (assets/release_requirement)"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
ditto -c -k --keepParent "$APP" "$tmp/notarize.zip"
xcrun notarytool submit "$tmp/notarize.zip" --keychain-profile helm-notary --wait
xcrun stapler staple "$APP"
spctl --assess --type execute "$APP"
ditto -c -k --keepParent "$APP" "$tmp/helm-macos.zip"

[ -z "$(git status --porcelain)" ] || fail "the working tree changed during the build"
git rev-parse --quiet --verify "refs/tags/$TAG" >/dev/null || git tag "$TAG"
git push --atomic origin main "$TAG"
gh release create "$TAG" "$tmp/helm-macos.zip" --repo "$REPO" --verify-tag \
  --title "$TAG" --generate-notes
