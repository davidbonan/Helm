#!/bin/bash
# Builds what Linux hosts run of helm (specs/hosts.md §4), one <folder>/<platform>/helm
# each. An unbundled helm finds them beside itself: scripts/build-hosts.sh target/debug/hosts
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FOLDER="${1:?usage: scripts/build-hosts.sh <folder>}"

command -v cargo-zigbuild >/dev/null || {
  echo "error: Linux hosts need a cross compiler: brew install zig cargo-zigbuild" >&2
  exit 1
}

build() {
  local platform="$1" target="$2"
  (cd "$ROOT" && rustup target add "$target")
  cargo zigbuild --profile host --locked --bin helm --target "$target" \
    --manifest-path "$ROOT/Cargo.toml"
  mkdir -p "$FOLDER/$platform"
  cp "$ROOT/target/$target/host/helm" "$FOLDER/$platform/helm"
}

build linux-arm64 aarch64-unknown-linux-musl
build linux-x86_64 x86_64-unknown-linux-musl
