#!/usr/bin/env bash
# Bump the workspace version in Cargo.toml (AGENTS.md, "Versioning").
#
#   scripts/bump.sh commit   X.Y.Z -> X.Y.Z+1
#   scripts/bump.sh push     X.Y.Z -> X.Y+1.Z
#   scripts/bump.sh release  X.Y.Z -> X+1.Y.Z
#
# Only the named component goes up; the others stay. A prerelease suffix such as
# `-alpha.0` is kept as is. Cargo.lock and fuzz/Cargo.lock are refreshed so the workspace crates match.
# The script edits files only; staging and committing stay with the caller.
set -euo pipefail

usage() {
  echo "usage: ${0##*/} commit|push|release" >&2
  exit 2
}

[[ $# -eq 1 ]] || usage
event=$1

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
manifest=$root/Cargo.toml

# The version line inside [workspace.package]; first match only.
current=$(awk '
  /^\[/ { in_pkg = ($0 == "[workspace.package]") }
  in_pkg && /^version[[:space:]]*=/ { split($0, parts, "\""); print parts[2]; exit }
' "$manifest")

if [[ ! $current =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)(-[0-9A-Za-z.-]+)?$ ]]; then
  echo "bump: cannot parse version '${current}' in [workspace.package]" >&2
  exit 1
fi
major=${BASH_REMATCH[1]}
minor=${BASH_REMATCH[2]}
patch=${BASH_REMATCH[3]}
suffix=${BASH_REMATCH[4]:-}

case $event in
  commit) patch=$((patch + 1)) ;;
  push) minor=$((minor + 1)) ;;
  release) major=$((major + 1)) ;;
  *) usage ;;
esac
next=$major.$minor.$patch$suffix

# Rewrite only the version line of [workspace.package].
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
awk -v next_version="$next" '
  /^\[/ { in_pkg = ($0 == "[workspace.package]") }
  in_pkg && !done && /^version[[:space:]]*=/ { print "version = \"" next_version "\""; done = 1; next }
  { print }
' "$manifest" >"$tmp"
cat "$tmp" >"$manifest"

# Keep Cargo.lock in step with the workspace crates; no dependency changes, no network.
(cd "$root" && cargo update --workspace --offline --quiet)
# fuzz/ is a separate workspace with its own lockfile that pins bw-model by path.
(cd "$root" && cargo update --manifest-path fuzz/Cargo.toml -p bw-model --offline --quiet)

echo "$current -> $next"
