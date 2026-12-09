#!/usr/bin/env bash
# Every TODO/FIXME in Rust code must carry an issue number, e.g. `TODO(#123)` (plan §2.10).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
# All Rust code we write: workspace crates, binaries, fuzz targets and repo-level tests.
if grep -rnE '(TODO|FIXME)' crates bins fuzz/fuzz_targets tests --include='*.rs' | grep -vE '(TODO|FIXME)\(#[0-9]+\)'; then
  echo "check_todos: TODO/FIXME without an issue number" >&2
  exit 1
fi
