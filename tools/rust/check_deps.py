#!/usr/bin/env python3
"""Enforce the crate dependency direction from RUST_PORT_PLAN.md §2.3.

model <- decode <- {store, radio-*, hci} <- core <- server; the UI depends only on
model, client and ui-core. Any internal edge not listed in ALLOWED fails the check.
"""
import json
import subprocess
import sys

ALLOWED: dict[str, set[str]] = {
    "bw-model": set(),
    "bw-decode": {"bw-model"},
    "bw-store": {"bw-model", "bw-decode"},
    "bw-hci": {"bw-model"},
    "bw-radio-ble": {"bw-model", "bw-decode"},
    "bw-radio-wifi": {"bw-model", "bw-decode"},
    "bw-radio-sdr": {"bw-model", "bw-decode"},
    "bw-mesh": {"bw-model", "bw-decode"},
    "bw-net": {"bw-model"},
    "bw-card": {"bw-model"},
    "bw-anchor": {"bw-model"},
    "bw-auth": {"bw-model", "bw-store"},
    "bw-evidence": {"bw-model", "bw-decode", "bw-store", "bw-hci", "bw-card", "bw-anchor"},
    "bw-core": {
        "bw-model", "bw-decode", "bw-store", "bw-hci", "bw-radio-ble", "bw-radio-wifi",
        "bw-radio-sdr", "bw-mesh", "bw-net", "bw-evidence",
    },
    "bw-server": {"bw-model", "bw-store", "bw-core", "bw-auth", "bw-evidence"},
    "bw-client": {"bw-model"},
    "bw-ui-core": {"bw-model", "bw-client"},
    "bw-ui": {"bw-model", "bw-client", "bw-ui-core"},
    "bw-app": {"bw-model", "bw-client", "bw-ui-core"},
    "bluewatch": {"bw-model", "bw-core", "bw-server", "bw-store", "bw-evidence"},
    "bluewatch-ear": {"bw-model", "bw-decode", "bw-hci", "bw-net", "bw-radio-ble"},
    "bluewatch-hci": {"bw-model", "bw-hci"},
    "bluewatch-import": {"bw-model", "bw-store"},
}


def main() -> int:
    meta = json.loads(
        subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"],
            check=True, capture_output=True, text=True,
        ).stdout
    )
    members = {p["name"] for p in meta["packages"]}
    errors = []
    for name in sorted(members - ALLOWED.keys()):
        errors.append(f"{name}: workspace member missing from ALLOWED")
    for pkg in meta["packages"]:
        allowed = ALLOWED.get(pkg["name"], set())
        for dep in pkg["dependencies"]:
            if dep["name"] in members and dep["kind"] != "dev" and dep["name"] not in allowed:
                errors.append(f"{pkg['name']} -> {dep['name']}: not an allowed direction")
    for e in errors:
        print(f"check_deps: {e}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
