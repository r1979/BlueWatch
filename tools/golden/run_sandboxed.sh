#!/usr/bin/env bash
# Run the golden-fixture exporter and the classifier-table generator without network\n# access (spike S13).
#   Linux: unprivileged user + network namespace (unshare -rn).
#   macOS: sandbox-exec profile that denies all network access.
# PYTHON defaults to .venv/bin/python (needs `cryptography`, as Python 2.1 does).
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
py="${PYTHON:-$root/.venv/bin/python}"
out="${1:-$root/tests/golden}"
tables="$root/crates/bw-decode/src/classify/tables.rs"
sandboxed() {
  case "$(uname -s)" in
    Linux)  unshare -rn "$@" ;;
    Darwin) sandbox-exec -p '(version 1)(allow default)(deny network*)' "$@" ;;
    *) echo "run_sandboxed: unsupported OS" >&2; exit 1 ;;
  esac
}
sandboxed "$py" -I -B "$root/tools/golden/export_fixtures.py" "$root" "$out"
sandboxed "$py" -I -B "$root/tools/golden/export_store.py" "$root" "$out"
sandboxed "$py" -I -B "$root/tools/golden/gen_tables.py" "$root" "$tables"
