#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"

OUT_DIR="${1:-$ROOT/dist-installers}"
APP_NAME="Comfy Studio"
BUNDLE_ID="com.kidsseeghosts.comfy-studio"
EXE_NAME="comfy-studio"
VERSION="0.2.0"
# Finder shows the update build number; unnumbered local builds fall back to the version.
BUNDLE_VERSION="${COMFY_STUDIO_BUILD_NUMBER:-$VERSION}"

cd "$ROOT"
cargo build --release --locked --bin "$EXE_NAME"
EXE_PATH="${CARGO_TARGET_DIR:-$ROOT/target}/release/$EXE_NAME"
lipo "$EXE_PATH" -verify_arch arm64

mkdir -p "$OUT_DIR"
STAGE_DIR="$(mktemp -d "${TMPDIR:-/tmp}/comfy-studio-dmg.XXXXXX")"
trap 'rm -rf "$STAGE_DIR"' EXIT

APP_BUNDLE="$STAGE_DIR/$APP_NAME.app"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources"

cp "$EXE_PATH" "$APP_BUNDLE/Contents/MacOS/$EXE_NAME"
chmod +x "$APP_BUNDLE/Contents/MacOS/$EXE_NAME"
cp "$ROOT/crates/comfy-studio-rune/assets/icons/icon.icns" "$APP_BUNDLE/Contents/Resources/icon.icns"

cat > "$APP_BUNDLE/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>${APP_NAME}</string>
  <key>CFBundleDisplayName</key>
  <string>${APP_NAME}</string>
  <key>CFBundleIdentifier</key>
  <string>${BUNDLE_ID}</string>
  <key>CFBundleExecutable</key>
  <string>${EXE_NAME}</string>
  <key>CFBundleIconFile</key>
  <string>icon</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${BUNDLE_VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF

SIGN_ID="${MAC_APP_SIGN:--}"
codesign --force --deep --sign "$SIGN_ID" "$APP_BUNDLE"
codesign --verify --deep --strict "$APP_BUNDLE"

ln -s /Applications "$STAGE_DIR/Applications"

DMG_PATH="$OUT_DIR/Comfy-Studio-macOS-arm64.dmg"
rm -f "$DMG_PATH"
hdiutil create \
  -volname "$APP_NAME" \
  -srcfolder "$STAGE_DIR" \
  -ov \
  -format UDZO \
  "$DMG_PATH"

echo "Built signed macOS bundle and DMG: $DMG_PATH"
