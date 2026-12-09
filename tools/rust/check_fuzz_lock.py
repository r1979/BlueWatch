#!/usr/bin/env python3
"""Keep fuzz/Cargo.lock on the same versions as Cargo.lock (ADR-025).

fuzz/ is a separate workspace with its own lockfile, so a registry crate both lockfiles use
(serde, serde_json, thiserror, ...) could drift to a different version and the fuzz targets
would test code the product does not ship. For every registry crate in both lockfiles the set
of locked versions must be identical. Crates only the fuzz workspace uses (libfuzzer-sys and
its build dependencies) are not compared. Works from any directory.
"""
import os
import pathlib
import sys
import tomllib
from collections import defaultdict

os.chdir(pathlib.Path(__file__).resolve().parents[2])


def registry_versions(lockfile: str) -> dict[str, set[str]]:
    versions: dict[str, set[str]] = defaultdict(set)
    for pkg in tomllib.loads(pathlib.Path(lockfile).read_text())["package"]:
        if "source" in pkg:
            versions[pkg["name"]].add(pkg["version"])
    return versions


def main() -> int:
    root = registry_versions("Cargo.lock")
    fuzz = registry_versions("fuzz/Cargo.lock")
    errors = [
        f"{name}: Cargo.lock has {sorted(root[name])}, fuzz/Cargo.lock has {sorted(fuzz[name])}"
        for name in sorted(root.keys() & fuzz.keys())
        if root[name] != fuzz[name]
    ]
    for e in errors:
        print(f"check_fuzz_lock: {e}", file=sys.stderr)
    if errors:
        print(
            "check_fuzz_lock: align with `cargo update --manifest-path fuzz/Cargo.toml -p <crate> --precise <version>`",
            file=sys.stderr,
        )
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
