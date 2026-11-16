#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"

OUT_DIR="$(mktemp -d "${TMPDIR:-/tmp}/comfy-studio-install.XXXXXX")"
trap 'rm -rf "$OUT_DIR"' EXIT

"$ROOT/scripts/package-macos-dmg.sh" "$OUT_DIR"

MOUNT_DIR="$(mktemp -d "${TMPDIR:-/tmp}/comfy-studio-mnt.XXXXXX")"
hdiutil attach "$OUT_DIR/Comfy-Studio-macOS-arm64.dmg" -mountpoint "$MOUNT_DIR" -nobrowse -quiet
trap 'hdiutil detach "$MOUNT_DIR" -quiet || true; rm -rf "$MOUNT_DIR" "$OUT_DIR"' EXIT

osascript -e 'tell application id "com.kidsseeghosts.comfy-studio" to if it is running then quit' 2>/dev/null || true
sleep 0.5

rm -rf "/Applications/Comfy Studio.app"
ditto "$MOUNT_DIR/Comfy Studio.app" "/Applications/Comfy Studio.app"
codesign --force --deep -s - "/Applications/Comfy Studio.app"
codesign --verify --deep --strict "/Applications/Comfy Studio.app"

echo "Installed /Applications/Comfy Studio.app"
