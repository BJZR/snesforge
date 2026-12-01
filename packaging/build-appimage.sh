#!/usr/bin/env bash
#
# Build a Linux AppImage for snesforge.
#
# Expected input:  target/release/snesforge
# Produced output: dist/snesforge-<version>-linux-<arch>.AppImage
#
# Missing binaries are not fatal: the script warns and exits 0 so a release
# workflow can continue without this optional artifact.
#
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

log() { printf '%s\n' "$*"; }
warn() { printf '::warning title=build-appimage::%s\n' "$*" >&2; }

VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)}"
VERSION="${VERSION#v}"
if [ -z "$VERSION" ]; then
  VERSION="0.0.0-dev"
  warn "No version found in Cargo.toml and VERSION is unset; using ${VERSION}"
fi

ARCH="${ARCH:-$(uname -m)}"
case "$ARCH" in
  amd64) ARCH="x86_64" ;;
  arm64) ARCH="aarch64" ;;
esac

BIN="target/release/snesforge"
if [ ! -f "$BIN" ]; then
  warn "$BIN not found. Build it with: cargo build --release -p sf-frontend"
  exit 0
fi

if [ ! -f packaging/snesforge.desktop ] || [ ! -f packaging/snesforge.svg ]; then
  warn "packaging/snesforge.desktop or packaging/snesforge.svg is missing"
  exit 0
fi

DIST="$ROOT/dist"
APPDIR="$DIST/AppDir"
OUT="$DIST/snesforge-${VERSION}-linux-${ARCH}.AppImage"

# Keep dist/ clean on every exit path, including the tolerant early ones.
trap 'rm -rf "$APPDIR"' EXIT

rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" \
         "$APPDIR/usr/share/applications" \
         "$APPDIR/usr/share/icons/hicolor/scalable/apps" \
         "$APPDIR/usr/share/doc/snesforge"

install -m 0755 "$BIN" "$APPDIR/usr/bin/snesforge"
install -m 0644 packaging/snesforge.desktop "$APPDIR/snesforge.desktop"
install -m 0644 packaging/snesforge.desktop "$APPDIR/usr/share/applications/snesforge.desktop"
install -m 0644 packaging/snesforge.svg "$APPDIR/snesforge.svg"
install -m 0644 packaging/snesforge.svg "$APPDIR/usr/share/icons/hicolor/scalable/apps/snesforge.svg"
cp "$APPDIR/snesforge.svg" "$APPDIR/.DirIcon"

# The licence must travel with the binary. Prefer the repository copy; if it is
# absent, still identify the licence rather than shipping an unlicensed payload.
LICENCE=""
for candidate in LICENSE LICENSE.md LICENSE.txt COPYING COPYING.md; do
  if [ -f "$candidate" ]; then
    LICENCE="$candidate"
    break
  fi
done
if [ -n "$LICENCE" ]; then
  install -m 0644 "$LICENCE" "$APPDIR/usr/share/doc/snesforge/LICENSE"
  install -m 0644 "$LICENCE" "$APPDIR/LICENSE"
else
  warn "No LICENSE file at the repository root; writing a short licence notice"
  cat > "$APPDIR/usr/share/doc/snesforge/LICENSE" <<'NOTICE'
snesforge is licensed under the GNU General Public License, version 3 or later.
The full licence text is published at https://www.gnu.org/licenses/gpl-3.0.txt
and in the project repository at https://github.com/BJZR/snesforge
NOTICE
  cp "$APPDIR/usr/share/doc/snesforge/LICENSE" "$APPDIR/LICENSE"
fi

cat > "$APPDIR/AppRun" <<'APPRUN'
#!/bin/sh
set -e
HERE=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
export PATH="$HERE/usr/bin:$PATH"
exec "$HERE/usr/bin/snesforge" "$@"
APPRUN
chmod 0755 "$APPDIR/AppRun"

# Optional PNG icon for environments that do not render SVG icons.
if command -v rsvg-convert >/dev/null 2>&1; then
  rsvg-convert -w 256 -h 256 packaging/snesforge.svg -o "$APPDIR/snesforge.png" || true
elif command -v convert >/dev/null 2>&1; then
  convert -background none packaging/snesforge.svg -resize 256x256 "$APPDIR/snesforge.png" || true
elif command -v inkscape >/dev/null 2>&1; then
  inkscape packaging/snesforge.svg -w 256 -h 256 -o "$APPDIR/snesforge.png" >/dev/null 2>&1 || true
fi

TOOL_DIR="$ROOT/.cache/appimage"
mkdir -p "$TOOL_DIR"
TOOL="$TOOL_DIR/appimagetool-${ARCH}.AppImage"
TOOL_URL="${APPIMAGETOOL_URL:-https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-${ARCH}.AppImage}"

if [ ! -x "$TOOL" ]; then
  log "Downloading appimagetool from $TOOL_URL"
  rm -f "$TOOL"
  if command -v wget >/dev/null 2>&1; then
    wget -q -O "$TOOL" "$TOOL_URL" || true
  elif command -v curl >/dev/null 2>&1; then
    curl -fsSL -o "$TOOL" "$TOOL_URL" || true
  else
    warn "Neither wget nor curl is available; cannot download appimagetool"
    exit 0
  fi
  chmod +x "$TOOL" 2>/dev/null || true
fi

if [ ! -x "$TOOL" ]; then
  warn "appimagetool could not be downloaded for ${ARCH}; skipping the AppImage"
  exit 0
fi

mkdir -p "$DIST"
rm -f "$OUT"
export ARCH

log "Assembling ${OUT}"
if ! APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL" --no-appstream "$APPDIR" "$OUT"; then
  warn "appimagetool failed to run directly; retrying from an extracted copy"
  rm -f "$OUT"
  if ( cd "$TOOL_DIR" &&
       "$TOOL" --appimage-extract >/dev/null 2>&1 &&
       APPIMAGE_EXTRACT_AND_RUN=1 ./squashfs-root/AppRun --no-appstream "$APPDIR" "$OUT" ); then
    :
  else
    warn "appimagetool could not create the AppImage"
    rm -rf "$TOOL_DIR/squashfs-root"
    exit 0
  fi
  rm -rf "$TOOL_DIR/squashfs-root"
fi

if [ ! -f "$OUT" ]; then
  warn "appimagetool reported success but ${OUT} does not exist"
  exit 0
fi

chmod 0755 "$OUT"
rm -rf "$APPDIR"
log "Created ${OUT}"
