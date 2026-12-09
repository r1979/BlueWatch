#!/usr/bin/env python3
"""Enforce the crate dependency direction from RUST_PORT_PLAN.md §2.3.

model <- decode <- {store, radio-*} <- core <- server; only bluewatch-hci links bw-hci
(ADR-026); the UI depends only on model, client and ui-core. Allowed edges and crate roles
live in tools/rust/crates.toml; any internal edge not listed there fails the check. Works
from any directory.
"""
import json
import os
import pathlib
import subprocess
import sys
import tomllib

os.chdir(pathlib.Path(__file__).resolve().parents[2])

ROLES = {"pure", "platform-free", "adapter", "binary"}
CRATES = tomllib.loads(pathlib.Path("tools/rust/crates.toml").read_text())["crates"]
ALLOWED: dict[str, set[str]] = {name: set(c["deps"]) for name, c in CRATES.items()}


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
        errors.append(f"{name}: workspace member missing from crates.toml")
    for name in sorted(ALLOWED.keys() - members):
        errors.append(f"{name}: in crates.toml but not a workspace member")
    for name, c in sorted(CRATES.items()):
        if c.get("role") not in ROLES:
            errors.append(f"{name}: role {c.get('role')!r} is not one of {sorted(ROLES)}")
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
