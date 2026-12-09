#!/usr/bin/env python3
"""Keep bw-hci's lint table identical to the workspace table except `unsafe_code`.

Cargo cannot override a single workspace lint, so bw-hci repeats the table (plan §2.9).
"""
import os
import pathlib
import sys
import tomllib

os.chdir(pathlib.Path(__file__).resolve().parents[2])

with open("Cargo.toml", "rb") as f:
    ws = tomllib.load(f)["workspace"]["lints"]
with open("crates/bw-hci/Cargo.toml", "rb") as f:
    hci = tomllib.load(f)["lints"]

ws_rust = dict(ws["rust"]); hci_rust = dict(hci["rust"])
ok = ws_rust.pop("unsafe_code") == "forbid" and hci_rust.pop("unsafe_code") == "allow"
ok = ok and ws_rust == hci_rust and ws["clippy"] == hci["clippy"]
if not ok:
    print("check_lints: crates/bw-hci/Cargo.toml [lints] drifted from [workspace.lints]", file=sys.stderr)
sys.exit(0 if ok else 1)
