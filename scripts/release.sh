#!/usr/bin/env bash
#
# Cut a snesforge release.
#
#   scripts/release.sh 1.2.3                 bump, commit, tag, push
#   scripts/release.sh v1.2.3                the leading v is accepted
#   scripts/release.sh 1.2.3 --no-push       bump, commit and tag only
#   scripts/release.sh 1.2.3 --allow-dirty   skip the clean-tree check
#
# The version lives in [workspace.package] in the root Cargo.toml. Pushing the
# tag triggers .github/workflows/release.yaml, which builds every platform and
# publishes the GitHub release.
#
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

usage() {
  sed -n '3,12p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

die() { printf 'error: %s\n' "$*" >&2; exit 1; }
log() { printf '%s\n' "$*"; }

VERSION=""
PUSH=1
ALLOW_DIRTY=0

for arg in "$@"; do
  case "$arg" in
    -h|--help)
      usage
      exit 0
      ;;
    --no-push)
      PUSH=0
      ;;
    --allow-dirty)
      ALLOW_DIRTY=1
      ;;
    -*)
      die "unknown option: $arg"
      ;;
    *)
      if [ -n "$VERSION" ]; then
        die "only one version argument is accepted"
      fi
      VERSION="$arg"
      ;;
  esac
done

[ -n "$VERSION" ] || { usage; exit 1; }
VERSION="${VERSION#v}"

if ! printf '%s' "$VERSION" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.-]+)?$'; then
  die "version must look like 1.2.3 or 1.2.3-beta.1 (got: $VERSION)"
fi

command -v git >/dev/null 2>&1 || die "git is required"

git rev-parse --is-inside-work-tree >/dev/null 2>&1 || die "not inside a git repository"

BRANCH="$(git symbolic-ref --quiet --short HEAD || true)"
[ -n "$BRANCH" ] || die "detached HEAD; check out a branch before releasing"

if ! git var GIT_COMMITTER_IDENT >/dev/null 2>&1; then
  die "git user.name and user.email are not set; configure them before releasing"
fi

if git rev-parse --quiet --verify "refs/tags/v$VERSION" >/dev/null; then
  die "tag v$VERSION already exists"
fi

if [ "$ALLOW_DIRTY" -eq 0 ]; then
  if [ -n "$(git status --porcelain)" ]; then
    die "working tree is not clean; commit or stash changes, or pass --allow-dirty"
  fi
fi

[ -f Cargo.toml ] || die "Cargo.toml not found at the repository root"
grep -q '^\[workspace\.package\]' Cargo.toml || die "Cargo.toml has no [workspace.package] section"

CURRENT="$(awk '
  /^\[workspace\.package\]/ { in_section = 1; next }
  /^\[/ { in_section = 0 }
  in_section && /^version[[:space:]]*=/ {
    line = $0
    sub(/^[^"]*"/, "", line)
    sub(/".*$/, "", line)
    print line
    exit
  }
' Cargo.toml)"

[ -n "$CURRENT" ] || die "could not read the workspace version from Cargo.toml"
[ "$CURRENT" != "$VERSION" ] || die "workspace version is already $VERSION"

log "Bumping version: $CURRENT -> $VERSION"

TMP="$(mktemp "${TMPDIR:-/tmp}/snesforge-cargo.XXXXXX")"
trap 'rm -f "$TMP"' EXIT

awk -v version="$VERSION" '
  /^\[workspace\.package\]/ { in_section = 1; print; next }
  /^\[/ { in_section = 0 }
  {
    if (in_section && $0 ~ /^version[[:space:]]*=/) {
      sub(/"[^"]*"/, "\"" version "\"")
    }
    print
  }
' Cargo.toml > "$TMP"
mv "$TMP" Cargo.toml
trap - EXIT

UPDATED="$(awk '
  /^\[workspace\.package\]/ { in_section = 1; next }
  /^\[/ { in_section = 0 }
  in_section && /^version[[:space:]]*=/ {
    line = $0
    sub(/^[^"]*"/, "", line)
    sub(/".*$/, "", line)
    print line
    exit
  }
' Cargo.toml)"

[ "$UPDATED" = "$VERSION" ] || die "version update failed; Cargo.toml still reports $UPDATED"

git add Cargo.toml
if git diff --cached --quiet; then
  die "no staged changes after the version bump"
fi

if ! git commit -m "chore(release): v$VERSION"; then
  git reset --quiet Cargo.toml || true
  git checkout -- Cargo.toml 2>/dev/null || true
  die "git commit failed; Cargo.toml was restored"
fi

if ! git tag -a "v$VERSION" -m "snesforge v$VERSION"; then
  git reset --quiet --soft HEAD~1 || true
  git checkout -- Cargo.toml 2>/dev/null || true
  die "could not create tag v$VERSION; the release commit was rolled back"
fi

log "Created commit and tag v$VERSION on $BRANCH"

if [ "$PUSH" -eq 0 ]; then
  log "Skipping push (--no-push). Push manually with:"
  log "  git push origin $BRANCH && git push origin v$VERSION"
  exit 0
fi

git remote get-url origin >/dev/null 2>&1 || die "no origin remote configured"

log "Pushing $BRANCH and v$VERSION to origin"
git push origin "$BRANCH"
git push origin "v$VERSION"

log "Done. The release workflow is building v$VERSION:"
log "  https://github.com/BJZR/snesforge/actions/workflows/release.yaml"
