#!/usr/bin/env python3
"""Export golden fixtures from the frozen Python 2.1 code (plan §12.5, spike S13).

Runs the 2.1 `rpa`, `advdecode` and `classifier` functions over a deterministic corpus and
writes `tests/golden/<module>.jsonl`, one `{"input": ..., "output": ...}` object per line.
The Rust port must reproduce every output, except entries listed in
`tests/golden/exclusions.toml` (documented 2.1 bugs that must not be ported).

Run only through `tools/golden/run_sandboxed.sh`: the exporter refuses to run if it can
reach the network, and is executed with `python -I` so nothing from the working directory
or the environment is imported implicitly.

Usage: export_fixtures.py <repo-root> <out-dir>
"""
from __future__ import annotations

import json
import random
import re
import socket
import sys
from pathlib import Path

SEED = 0x2_1_0  # fixed: fixtures must be byte-identical across runs
RANDOM_PAYLOADS_PER_KEY = 4


def assert_offline() -> None:
    """Refuse to run with network access (the sandbox must remove it)."""
    try:
        with socket.create_connection(("1.1.1.1", 53), timeout=2):
            pass
    except OSError:
        return
    sys.exit("export_fixtures: network reachable; run through tools/golden/run_sandboxed.sh")


# --- JSON encoding of 2.1 argument shapes ---------------------------------------------------
# manufacturer_data: {int company_id: bytes} -> {"0x004c": "hex"}
# service_data:      {str uuid: bytes}       -> {"uuid": "hex"}

def enc_mfg(d):
    return None if d is None else {f"0x{k:04x}": bytes(v).hex() for k, v in sorted(d.items())}


def enc_svc(d):
    return None if d is None else {k: bytes(v).hex() for k, v in sorted(d.items())}


def to_json(value):
    """Make 2.1 outputs JSON-safe and order-stable."""
    if isinstance(value, (bytes, bytearray)):
        return {"$bytes": bytes(value).hex()}
    if isinstance(value, dict):
        return {str(k): to_json(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [to_json(v) for v in value]
    if isinstance(value, float):
        return {"$float": repr(value)}
    return value


def uuid16(u: int) -> str:
    return f"0000{u:04x}-0000-1000-8000-00805f9b34fb"


# --- Corpus mined from the 2.1 sources -------------------------------------------------------

def mine_constants(src: str) -> tuple[list[int], list[int], list[str]]:
    """Company IDs / 16-bit UUIDs (0xNNNN literals) and quoted name fragments in a module."""
    ids = sorted({int(m, 16) for m in re.findall(r"0x([0-9A-Fa-f]{4})\b", src)})
    words = sorted({w for w in re.findall(r'"([A-Za-z][A-Za-z0-9 \-+]{2,30})"', src)})
    return ids, ids, words


def payloads(rng: random.Random, n: int) -> list[bytes]:
    out = [b"", b"\x00", b"\xff" * 31]
    out += [bytes(rng.getrandbits(8) for _ in range(rng.randint(1, 31))) for _ in range(n)]
    return out


def write(out: Path, name: str, rows: list[dict]) -> None:
    path = out / f"{name}.jsonl"
    with path.open("w", encoding="utf-8", newline="\n") as f:
        for row in rows:
            f.write(json.dumps(row, sort_keys=True, ensure_ascii=False) + "\n")
    print(f"{path}: {len(rows)} cases", file=sys.stderr)


# --- Exporters --------------------------------------------------------------------------------

def export_rpa(rpa, rng: random.Random) -> list[dict]:
    rows = []
    # Bluetooth Core Spec Vol 3 Part H, D.7 sample data for ah().
    spec_irk = bytes.fromhex("ec0234a357c8ad05341010a60a397d9b")
    rows.append({"fn": "ah", "input": {"irk": spec_irk.hex(), "prand": "708194"},
                 "output": rpa._bt_ah(spec_irk, bytes.fromhex("708194")).hex()})
    irks = [bytes(rng.getrandbits(8) for _ in range(16)) for _ in range(8)]
    for irk in irks:
        for _ in range(16):
            prand = bytes([0x40 | rng.getrandbits(6)]) + bytes(rng.getrandbits(8) for _ in range(2))
            good = prand + rpa._bt_ah(irk, prand)
            bad = prand + bytes(rng.getrandbits(8) for _ in range(3))
            nonrpa = bytes([rng.getrandbits(6)]) + good[1:]
            for addr in (good, bad, nonrpa):
                mac = ":".join(f"{b:02X}" for b in addr)
                rows.append({"fn": "resolve_rpa", "input": {"irk": irk.hex(), "mac": mac},
                             "output": rpa.resolve_rpa(irk, mac)})
    for s in ["", "zz", "0x" + "ab" * 16, "AB:" * 15 + "AB", "ab" * 15, "ab" * 17]:
        try:
            out = {"ok": rpa.parse_irk_hex(s).hex()}
        except ValueError:
            out = {"err": "ValueError"}
        rows.append({"fn": "parse_irk_hex", "input": s, "output": out})
    return rows


def export_advdecode(adv, src: str, rng: random.Random) -> list[dict]:
    ids, uuids, words = mine_constants(src)
    rows = []
    for key in ids:
        for p in payloads(rng, RANDOM_PAYLOADS_PER_KEY):
            for mfg, svc in (({key: p}, None), (None, {uuid16(key): p})):
                rows.append({"fn": "decode_adv_state",
                             "input": {"manufacturer_data": enc_mfg(mfg), "service_data": enc_svc(svc),
                                       "service_uuids": [uuid16(key)], "name": None},
                             "output": to_json(adv.decode_adv_state(mfg, svc, [uuid16(key)], None))})
    # Structured payloads so the decoders get past their length/type gates.
    def rb(n):
        return bytes(rng.getrandbits(8) for _ in range(n))
    structured = []
    for t, n in ((0x02, 21), (0x06, 13), (0x12, 25), (0x12, 2), (0x10, 3)):   # Apple TLVs
        structured.append(({0x004C: bytes([t, n]) + rb(n)}, None))
    for obj in range(0x00, 0x60):                                           # BTHome v2 objects
        structured.append((None, {uuid16(0xFCD2): bytes([0x40, obj]) + rb(4)}))
    for u, n in ((0xFEAA, 22), (0xFD5A, 20), (0xFD6F, 20), (0xFFF6, 8), (0xFE03, 6)):
        structured.append((None, {uuid16(u): rb(n)}))
    structured.append(({0x0006: bytes([0x01, 0x09]) + rb(20)}, None))       # Microsoft CDP
    structured.append(({0x0171: rb(12)}, {uuid16(0xFE03): b""}))            # Amazon Sidewalk
    for mfg, svc in structured:
        for _ in range(3):
            rows.append({"fn": "decode_adv_state",
                         "input": {"manufacturer_data": enc_mfg(mfg), "service_data": enc_svc(svc),
                                   "service_uuids": None, "name": None},
                         "output": to_json(adv.decode_adv_state(mfg, svc, None, None))})
            mfg = {k: bytes(v[:2]) + rb(len(v) - 2) if len(v) > 2 else v for k, v in (mfg or {}).items()} or None
            svc = {k: bytes(v[:2]) + rb(len(v) - 2) if len(v) > 2 else v for k, v in (svc or {}).items()} or None
    for w in words[:200]:
        rows.append({"fn": "decode_adv_state",
                     "input": {"manufacturer_data": None, "service_data": None, "service_uuids": None, "name": w},
                     "output": to_json(adv.decode_adv_state(None, None, None, w))})
    return rows


def export_classifier(cls, src: str, rng: random.Random) -> list[dict]:
    ids, uuids, words = mine_constants(src)
    rows = []

    def case(**kw):
        args = dict(vendor=None, name=None, service_uuids=None, device_class=None,
                    manufacturer_data=None, appearance=None, service_data=None, mac=None)
        args.update(kw)
        out = cls.classify_device_detail(**args)
        enc = dict(args, manufacturer_data=enc_mfg(args["manufacturer_data"]),
                   service_data=enc_svc(args["service_data"]))
        rows.append({"fn": "classify_device_detail", "input": enc, "output": to_json(out)})

    macs = [None, "5A:11:22:33:44:55", "00:1A:7D:DA:71:13"]
    for key in ids:
        for p in payloads(rng, RANDOM_PAYLOADS_PER_KEY):
            case(manufacturer_data={key: p}, mac=rng.choice(macs))
            case(service_data={uuid16(key): p}, service_uuids=[uuid16(key)])
        case(service_uuids=[uuid16(key)])
        case(appearance=key)
        case(device_class=key << 8 | rng.getrandbits(8))
    for w in words:
        case(name=w)
        case(vendor=w, mac=rng.choice(macs))
    return rows


def main() -> int:
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    root, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    assert_offline()
    sys.path.insert(0, str(root))
    from bluewatch import advdecode, classifier, rpa  # noqa: E402  (frozen 2.1 code)

    out.mkdir(parents=True, exist_ok=True)
    pkg = root / "bluewatch"
    write(out, "rpa", export_rpa(rpa, random.Random(SEED)))
    write(out, "advdecode", export_advdecode(advdecode, (pkg / "advdecode.py").read_text(), random.Random(SEED + 1)))
    write(out, "classifier", export_classifier(classifier, (pkg / "classifier.py").read_text(), random.Random(SEED + 2)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
