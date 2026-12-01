#!/usr/bin/env bash
#
# Build a macOS disk image containing snesforge.app.
#
# Expected input (one of):
#   target/<target>/release/snesforge   when TARGET is set
#   target/release/snesforge            native build
#
# Produced output:
#   dist/snesforge-<version>-macos-<arch>.dmg
#
# Must run on macOS because it uses hdiutil and codesign. Missing binaries are
# not fatal: the script warns and exits 0.
#
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

log() { printf '%s\n' "$*"; }
warn() { printf '::warning title=build-dmg::%s\n' "$*" >&2; }

VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)}"
VERSION="${VERSION#v}"
if [ -z "$VERSION" ]; then
  VERSION="0.0.0-dev"
  warn "No version found in Cargo.toml and VERSION is unset; using ${VERSION}"
fi

ARCH="${ARCH:-$(uname -m)}"
case "$ARCH" in
  arm64) ARCH="aarch64" ;;
  amd64) ARCH="x86_64" ;;
esac

if [ -n "${TARGET:-}" ]; then
  BIN="target/${TARGET}/release/snesforge"
else
  BIN="target/release/snesforge"
fi

if [ ! -f "$BIN" ]; then
  warn "$BIN not found. Build it with: cargo build --release --target <target> -p sf-frontend"
  exit 0
fi

if ! command -v hdiutil >/dev/null 2>&1; then
  warn "hdiutil is not available; run this script on macOS"
  exit 0
fi

DIST="$ROOT/dist"
STAGE="$DIST/dmg-stage"
APP="$STAGE/snesforge.app"
OUT="$DIST/snesforge-${VERSION}-macos-${ARCH}.dmg"

rm -rf "$STAGE"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

install -m 0755 "$BIN" "$APP/Contents/MacOS/snesforge"

cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>snesforge</string>
  <key>CFBundleExecutable</key>
  <string>snesforge</string>
  <key>CFBundleIdentifier</key>
  <string>org.snesforge.SnesForge</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>snesforge</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>__VERSION__</string>
  <key>CFBundleVersion</key>
  <string>__VERSION__</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.games</string>
  <key>LSMinimumSystemVersion</key>
  <string>11.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key>
      <string>SNES ROM image</string>
      <key>CFBundleTypeRole</key>
      <string>Viewer</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>public.data</string>
      </array>
      <key>CFBundleTypeExtensions</key>
      <array>
        <string>sfc</string>
        <string>smc</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
PLIST

sed -i '' "s/__VERSION__/${VERSION}/g" "$APP/Contents/Info.plist"

if [ -f packaging/snesforge.icns ]; then
  install -m 0644 packaging/snesforge.icns "$APP/Contents/Resources/snesforge.icns"
  /usr/libexec/PlistBuddy -c "Add :CFBundleIconFile string snesforge.icns" "$APP/Contents/Info.plist" 2>/dev/null || true
else
  warn "packaging/snesforge.icns is absent; the app uses the generic macOS icon"
fi

for candidate in LICENSE LICENSE.md LICENSE.txt COPYING; do
  if [ -f "$candidate" ]; then
    install -m 0644 "$candidate" "$APP/Contents/Resources/LICENSE"
    break
  fi
done
if [ ! -f "$APP/Contents/Resources/LICENSE" ]; then
  warn "No LICENSE file at the repository root; the app bundle will omit it"
fi

# Ad-hoc signing is required for Apple silicon binaries copied into a bundle.
# A real Developer ID is a later step; this keeps the app launchable locally.
if command -v codesign >/dev/null 2>&1; then
  if ! codesign --force --deep --sign - "$APP" >/dev/null 2>&1; then
    warn "Ad-hoc codesign failed; Gatekeeper may reject the app"
  fi
fi

ln -s /Applications "$STAGE/Applications"

mkdir -p "$DIST"
rm -f "$OUT"
log "Creating ${OUT}"
if ! hdiutil create -volname "snesforge ${VERSION}" -srcfolder "$STAGE" -ov -format UDZO "$OUT" >/dev/null; then
  warn "hdiutil failed to create the disk image"
  rm -rf "$STAGE"
  exit 0
fi

rm -rf "$STAGE"

if [ ! -f "$OUT" ]; then
  warn "hdiutil reported success but ${OUT} does not exist"
  exit 0
fi

log "Created ${OUT}"
