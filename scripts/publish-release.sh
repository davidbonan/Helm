#!/bin/bash
# Builds, signs, notarizes and publishes a tagged release (specs/update.md §3):
#   scripts/publish-release.sh v5.1.0
# On the maintainer's Mac only: the certificate must never reach GitHub, and what is
# signed must be what this checkout built. Once per Mac, before the first release:
#   xcrun notarytool store-credentials helm-notary --apple-id <id> --team-id <team>
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REPO="davidbonan/Helm"
TAG="${1:?usage: scripts/publish-release.sh v<version>}"
APP="$ROOT/dist/helm.app"
REQUIREMENT="$(cat "$ROOT/assets/release_requirement")"
cd "$ROOT"

fail() { echo "error: $1" >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || fail "the working tree is not clean"
[ "$(git rev-parse HEAD)" = "$(git rev-parse "$TAG^{commit}")" ] || fail "HEAD is not $TAG"
[ "v$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')" = "$TAG" ] ||
  fail "Cargo.toml holds another version than $TAG"
[ "$(gh run list --repo "$REPO" --workflow release.yml --branch "$TAG" --limit 1 \
  --json conclusion --jq '.[0].conclusion')" = success ] || fail "CI has not passed on $TAG"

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
gh release create "$TAG" "$tmp/helm-macos.zip" --repo "$REPO" --verify-tag \
  --title "$TAG" --generate-notes
