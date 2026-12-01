#!/usr/bin/env bash
#
# Run the checks that CI runs locally.
#
#   scripts/check.sh              fmt --check, clippy, tests
#   scripts/check.sh --fix        format, then clippy and tests
#   scripts/check.sh --no-clippy  skip clippy
#
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

FIX=0
RUN_CLIPPY=1

for arg in "$@"; do
  case "$arg" in
    -h|--help)
      sed -n '3,8p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    --fix)
      FIX=1
      ;;
    --no-clippy)
      RUN_CLIPPY=0
      ;;
    *)
      printf 'error: unknown option: %s\n' "$arg" >&2
      exit 1
      ;;
  esac
done

command -v cargo >/dev/null 2>&1 || { printf 'error: cargo is required\n' >&2; exit 1; }

if [ "$FIX" -eq 1 ]; then
  printf '==> cargo fmt\n'
  cargo fmt --all
else
  printf '==> cargo fmt --check\n'
  cargo fmt --all -- --check
fi

if [ "$RUN_CLIPPY" -eq 1 ]; then
  printf '==> cargo clippy\n'
  cargo clippy --workspace --all-targets -- -D warnings -W clippy::all
fi

printf '==> cargo test\n'
cargo test --workspace

printf '\nAll checks passed.\n'
