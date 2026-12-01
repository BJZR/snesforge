#!/usr/bin/env bash
#
# Download a small set of freely redistributable test ROMs for local testing.
#
# Only public-domain, permissively licensed or homebrew ROMs are listed below.
# Commercial ROMs are never downloaded by this script, and no ROMs are stored in
# the repository: the destination directory is ignored with its own .gitignore.
#
# Usage:
#   scripts/fetch-testroms.sh [destination]
#   scripts/fetch-testroms.sh --list
#
# Default destination: ./testroms
#
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEST="${ROOT}/testroms"

usage() {
  sed -n '3,14p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

# Catalog format, pipe-separated:
#   filename | url | sha256 | licence | description | archive member
#
# All entries are homebrew or permissively licensed test material. The checksums
# pin the exact files this script was written against; a mismatch is reported as
# a warning because upstream fixtures are occasionally regenerated.
CATALOG=(
  "opensnes-lorom-good.sfc|https://raw.githubusercontent.com/k0b3n4irb/opensnes/main/tools/opensnes-rom/tests/fixtures/good.sfc|f46d196eb24b293c22a201dbe60d886b46efc362c3588a76697aaefaa4638c98|MIT|opensnes fixture: valid LoROM image, useful for loader and mapping tests|"
  "opensnes-hirom.sfc|https://raw.githubusercontent.com/k0b3n4irb/opensnes/main/tools/opensnes-rom/tests/fixtures/hirom.sfc|c504da4f319de38579c7b1ea26c90400f2e5dd3dec2d80e3fd64910f4249b1be|MIT|opensnes fixture: valid HiROM image, exercises the HiROM mapping path|"
  "opensnes-copier-header.smc|https://raw.githubusercontent.com/k0b3n4irb/opensnes/main/tools/opensnes-rom/tests/fixtures/copier.sfc|303968a80251bf366d9b8105adc2761b06663ffa59f44884180db3aa31d60bd1|MIT|opensnes fixture: 512-byte copier header plus a 64 KiB image, exercises .smc header stripping|"
  "space-rescue-squad-demo.sfc|https://github.com/undisbeliever/space-rescue-squad/releases/download/game-jam-v1.1/Space.Rescue.Squad.Demo.v1.1.zip|a919acd1511f2880e58912be11bce7ab9a4d5aaa8b351f86669d2958bbbc8920|zlib|Space Rescue Squad demo, a free homebrew SNES game used as a smoke test|Space Rescue Squad Demo v1.1.sfc"
)

LIST_ONLY=0
if [ "${1:-}" = "--list" ]; then
  LIST_ONLY=1
  shift
elif [ "${1:-}" = "-h" ] || [ "${1:-}" = "--help" ]; then
  usage
  exit 0
fi

if [ -n "${1:-}" ]; then
  DEST="$1"
fi

if [ "$LIST_ONLY" -eq 1 ]; then
  printf '%-32s %-10s %s\n' "FILE" "LICENCE" "DESCRIPTION"
  for entry in "${CATALOG[@]}"; do
    IFS='|' read -r name url sha licence description member <<< "$entry"
    printf '%-32s %-10s %s\n' "$name" "$licence" "$description"
  done
  exit 0
fi

command -v curl >/dev/null 2>&1 || command -v wget >/dev/null 2>&1 \
  || { printf 'error: curl or wget is required\n' >&2; exit 1; }

mkdir -p "$DEST"
printf '*\n' > "$DEST/.gitignore"

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    printf ''
  fi
}

download() {
  local url="$1"
  local output="$2"
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --retry 3 --max-time 120 -o "$output" "$url"
  else
    wget -q -O "$output" "$url"
  fi
}

extract_member() {
  local archive="$1"
  local member="$2"
  local output="$3"

  if command -v unzip >/dev/null 2>&1; then
    unzip -p "$archive" "$member" > "$output"
    return
  fi

  local python_bin=""
  if command -v python3 >/dev/null 2>&1; then
    python_bin="python3"
  elif command -v python >/dev/null 2>&1; then
    python_bin="python"
  fi

  [ -n "$python_bin" ] || return 1
  "$python_bin" - "$archive" "$member" "$output" <<'PY'
import sys
import zipfile

archive, member, output = sys.argv[1:4]
with zipfile.ZipFile(archive) as bundle:
    with bundle.open(member) as source, open(output, "wb") as target:
        target.write(source.read())
PY
}

printf 'Fetching freely redistributable test ROMs into %s\n' "$DEST"
printf 'Commercial ROMs are never downloaded. Check each upstream licence before redistributing.\n\n'

FAILED=0
TMPDIR_LOCAL="$(mktemp -d "${TMPDIR:-/tmp}/snesforge-roms.XXXXXX")"
trap 'rm -rf "$TMPDIR_LOCAL"' EXIT

for entry in "${CATALOG[@]}"; do
  IFS='|' read -r name url sha licence description member <<< "$entry"
  target="$DEST/$name"

  if [ -f "$target" ]; then
    existing="$(sha256_of "$target")"
    if [ -n "$existing" ] && [ "$existing" = "$sha" ]; then
      printf '  ok      %s (already present)\n' "$name"
      continue
    fi
  fi

  printf '  fetch   %s\n' "$name"
  printf '          licence: %s\n' "$licence"

  if ! download "$url" "$TMPDIR_LOCAL/download"; then
    printf '  FAILED  %s: download failed\n' "$name" >&2
    FAILED=1
    continue
  fi

  if [ -n "$member" ]; then
    if ! extract_member "$TMPDIR_LOCAL/download" "$member" "$TMPDIR_LOCAL/rom"; then
      printf '  FAILED  %s: could not extract %s\n' "$name" "$member" >&2
      FAILED=1
      continue
    fi
  else
    mv "$TMPDIR_LOCAL/download" "$TMPDIR_LOCAL/rom"
  fi

  actual="$(sha256_of "$TMPDIR_LOCAL/rom")"
  if [ -n "$actual" ] && [ "$actual" != "$sha" ]; then
    printf '  WARN    %s: checksum changed upstream\n' "$name" >&2
    printf '          expected %s\n' "$sha" >&2
    printf '          got      %s\n' "$actual" >&2
  fi

  mv "$TMPDIR_LOCAL/rom" "$target"
  rm -f "$TMPDIR_LOCAL/download"
  printf '  saved   %s\n' "$target"
done

printf '\n'
if [ "$FAILED" -ne 0 ]; then
  printf 'Some files could not be downloaded. Re-run the script to retry.\n' >&2
  exit 1
fi

printf 'Done. These ROMs are test material only; they are not part of snesforge releases.\n'
