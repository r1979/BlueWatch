#!/usr/bin/env python3
"""Enforce per-crate line-coverage floors from an llvm-cov JSON summary.

Usage: check_coverage.py <llvm-cov summary.json>
Floors live in tools/rust/coverage_floors.toml. Works from any directory.
"""
import json
import pathlib
import sys
import tomllib

root = pathlib.Path(__file__).resolve().parents[2]
floors = tomllib.loads((root / "tools/rust/coverage_floors.toml").read_text())["floors"]
report = json.loads(pathlib.Path(sys.argv[1]).read_text())

lines: dict[str, list[int]] = {}
for f in report["data"][0]["files"]:
    rel = pathlib.Path(f["filename"]).resolve().relative_to(root)
    if len(rel.parts) > 2 and rel.parts[0] == "crates":
        c = lines.setdefault(rel.parts[1], [0, 0])
        c[0] += f["summary"]["lines"]["covered"]
        c[1] += f["summary"]["lines"]["count"]

ok = True
for crate, floor in sorted(floors.items()):
    if not (root / "crates" / crate / "Cargo.toml").is_file():
        print(f"check_coverage: {crate}: no such crate in crates/", file=sys.stderr)
        ok = False
        continue
    covered, count = lines.get(crate, (0, 0))
    if count == 0:
        print(f"check_coverage: {crate}: no measured lines yet, floor {floor}% not applied")
        continue
    pct = 100.0 * covered / count
    status = "ok" if pct >= floor else "BELOW FLOOR"
    print(f"check_coverage: {crate}: {pct:.2f}% of {count} lines (floor {floor}%) {status}")
    ok = ok and pct >= floor
sys.exit(0 if ok else 1)
