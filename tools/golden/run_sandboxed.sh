#!/usr/bin/env bash
# Run the golden-fixture exporter without network access (spike S13).
#   Linux: unprivileged user + network namespace (unshare -rn).
#   macOS: sandbox-exec profile that denies all network access.
# PYTHON defaults to .venv/bin/python (needs `cryptography`, as Python 2.1 does).
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
py="${PYTHON:-$root/.venv/bin/python}"
out="${1:-$root/tests/golden}"
cmd=("$py" -I -B "$root/tools/golden/export_fixtures.py" "$root" "$out")
case "$(uname -s)" in
  Linux)  exec unshare -rn "${cmd[@]}" ;;
  Darwin) exec sandbox-exec -p '(version 1)(allow default)(deny network*)' "${cmd[@]}" ;;
  *) echo "run_sandboxed: unsupported OS" >&2; exit 1 ;;
esac
