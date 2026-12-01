#!/usr/bin/env bash
#
# Package the Windows build as a standalone executable and a portable zip.
#
# Expected inputs, in this order of preference:
#   target/x86_64-pc-windows-msvc/release/snesforge.exe
#   target/x86_64-pc-windows-gnu/release/snesforge.exe
#   target/release/snesforge.exe
#
# Produced outputs:
#   dist/snesforge-<version>-windows-<arch>.exe
#   dist/snesforge-<version>-windows-<arch>.zip
#
# Cross-compiling from Linux:
#   rustup target add x86_64-pc-windows-gnu
#   sudo apt-get install mingw-w64
#   cargo build --release --target x86_64-pc-windows-gnu -p sf-frontend -p sf-cli
#   VERSION=1.2.3 ARCH=x86_64 bash packaging/build-windows.sh
#
# Missing binaries are not fatal: the script warns and exits 0.
#
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

log() { printf '%s\n' "$*"; }
warn() { printf '::warning title=build-windows::%s\n' "$*" >&2; }

VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)}"
VERSION="${VERSION#v}"
if [ -z "$VERSION" ]; then
  VERSION="0.0.0-dev"
  warn "No version found in Cargo.toml and VERSION is unset; using ${VERSION}"
fi

ARCH="${ARCH:-x86_64}"

find_binary() {
  local name="$1"
  local dir
  for dir in \
    "target/x86_64-pc-windows-msvc/release" \
    "target/x86_64-pc-windows-gnu/release" \
    "target/release"; do
    if [ -f "$dir/$name" ]; then
      printf '%s\n' "$dir/$name"
      return 0
    fi
  done
  return 1
}

EXE="$(find_binary snesforge.exe || true)"
if [ -z "$EXE" ]; then
  warn "snesforge.exe was not found. Build it with: cargo build --release -p sf-frontend"
  warn "For a GNU cross build, add --target x86_64-pc-windows-gnu."
  exit 0
fi

CLI="$(find_binary snesforge-cli.exe || true)"
NAME="snesforge-${VERSION}-windows-${ARCH}"
DIST="$ROOT/dist"
STAGE="$DIST/$NAME"

rm -rf "$STAGE"
mkdir -p "$STAGE"

install -m 0755 "$EXE" "$DIST/${NAME}.exe"
install -m 0755 "$EXE" "$STAGE/snesforge.exe"

if [ -n "$CLI" ]; then
  install -m 0755 "$CLI" "$STAGE/snesforge-cli.exe"
else
  warn "snesforge-cli.exe was not found; the portable zip will contain only the desktop app"
fi

for candidate in LICENSE LICENSE.md LICENSE.txt COPYING; do
  if [ -f "$candidate" ]; then
    install -m 0644 "$candidate" "$STAGE/LICENSE.txt"
    break
  fi
done
if [ ! -f "$STAGE/LICENSE.txt" ]; then
  warn "No LICENSE file at the repository root; the ZIP will omit it"
fi
if [ -f README.md ]; then
  install -m 0644 README.md "$STAGE/README.md"
fi

create_zip() {
  local folder="$1"
  local archive="$2"

  if command -v zip >/dev/null 2>&1; then
    ( cd "$DIST" && zip -qr "$archive" "$folder" )
    return $?
  fi

  if command -v 7z >/dev/null 2>&1; then
    ( cd "$DIST" && 7z a -tzip -bso0 -bsp0 "$archive" "$folder" )
    return $?
  fi

  local python_bin=""
  if command -v python3 >/dev/null 2>&1; then
    python_bin="python3"
  elif command -v python >/dev/null 2>&1; then
    python_bin="python"
  fi

  if [ -z "$python_bin" ]; then
    warn "No zip tool (zip, 7z or python) is available; leaving the unzipped folder"
    return 1
  fi

  ( cd "$DIST" && "$python_bin" -c \
      'import shutil, sys; shutil.make_archive(sys.argv[2], "zip", ".", sys.argv[1])' \
      "$folder" "${archive%.zip}" )
}

if create_zip "$NAME" "${NAME}.zip"; then
  rm -rf "$STAGE"
  log "Created dist/${NAME}.exe and dist/${NAME}.zip"
else
  warn "ZIP creation failed; the standalone .exe is still available"
fi
