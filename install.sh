#!/bin/sh
# Installs the latest Helm release into /Applications (specs/update.md §2), once its
# signature is checked. One-liner:
#   curl -fsSL https://raw.githubusercontent.com/davidbonan/Helm/main/install.sh | sh
set -eu

url="https://github.com/davidbonan/Helm/releases/latest/download/helm-macos.zip"
# Same as assets/release_requirement
requirement='identifier "io.github.davidbonan.helm" and anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = "P6JNX4J4ZU"'

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
echo "Downloading $url"
curl -fSL "$url" -o "$tmp/helm-macos.zip"
ditto -x -k "$tmp/helm-macos.zip" "$tmp/unzipped"
codesign --verify --strict -R="$requirement" "$tmp/unzipped/helm.app" || {
  echo "error: the download is not signed by helm's developer" >&2
  exit 1
}
rm -rf /Applications/helm.app
ditto "$tmp/unzipped/helm.app" /Applications/helm.app
echo "Installed /Applications/helm.app"
open /Applications/helm.app
