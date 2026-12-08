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
    # Maker sensor formats (sensordecode.py): structured payloads with the names some need.
    sensors = [
        ({0x0499: bytes([5]) + rb(23)}, None, None),            # Ruuvi RAWv2
        ({0x0499: bytes([3]) + rb(13)}, None, None),            # Ruuvi RAWv1
        (None, {uuid16(0x181A): rb(15)}, None),                 # pvvx
        (None, {uuid16(0x181A): rb(16)}, None),
        (None, {uuid16(0x181A): rb(13)}, None),                 # ATC1441
        ({0xEC88: bytes([0]) + rb(8)}, None, None),             # Govee H5074
        ({0xEC88: bytes([0]) + rb(5)}, None, None),             # Govee H507x
        ({0x8801: rb(9)}, None, None),                          # Govee H5179
        ({0x0001: rb(6)}, None, "GVH5177_ABCD"),
        ({0x0969: rb(11)}, {uuid16(0xFD3D): bytes([0x77]) + rb(2)}, None),   # SwitchBot outdoor
        (None, {uuid16(0xFD3D): bytes([0x54]) + rb(5)}, None),  # SwitchBot meter
        (None, {uuid16(0x0D00): bytes([0x64]) + rb(2)}, None),  # contact
        (None, {uuid16(0xFD3D): bytes([0x73]) + rb(2)}, None),  # motion
        ({0x0702: rb(21)}, None, "Aranet4 1A2B3"),
        ({0x00DC: rb(3) + bytes([3]) + rb(5)}, None, None),     # Oral-B brushing
        ({0x004C: bytes([0x02, 0x15, 0xA4, 0x95, 0xBB, 0x10]) + bytes.fromhex("c5b14b44b5121370f02d74de") + rb(5)}, None, None),  # Tilt
    ]
    for _ in range(12):
        sensors.append(({rng.getrandbits(16): rb(7)}, None, rng.choice(["sps", "tps"])))   # Inkbird
        sensors.append(({(rng.getrandbits(8) << 8) | 0xC2: rb(2)}, None, "TP357 (1A2B)"))   # ThermoPro
        # MiBeacon: ctrl with object flag, then one object of each kind.
        for oid, n in ((0x1004, 2), (0x1006, 2), (0x100D, 4), (0x100A, 1), (0x1007, 3), (0x1008, 1), (0x1009, 2), (0x1010, 2)):
            body = bytes([0x40, 0x00]) + rb(3) + oid.to_bytes(2, "little") + bytes([n]) + rb(n)
            sensors.append((None, {uuid16(0xFE95): body}, None))
        # Qingping: 8 header bytes then TLVs.
        for t, n in ((0x01, 4), (0x02, 1), (0x07, 2), (0x12, 4), (0x13, 2)):
            sensors.append((None, {uuid16(0xFDCD): rb(8) + bytes([t, n]) + rb(n)}, None))
    # Plausible readings, so the range checks pass and the formatting paths run.
    import struct
    def ri(a, b):
        return rng.randint(a, b)
    def packed(t10, h10):  # Govee 24-bit: temp*10*1000 + hum*10, sign in bit 23
        v = abs(t10) * 1000 + h10
        return (v | (0x800000 if t10 < 0 else 0)).to_bytes(3, "big")
    for _ in range(25):
        sensors += [
            ({0x0499: bytes([5]) + struct.pack(">hHHhhhHBH", ri(-8000, 8000), ri(0, 40000), ri(0, 65534),
                                                  0, 0, 0, ri(0, 65535), ri(0, 255), 0) + rb(6)}, None, None),
            ({0x0499: bytes([3, ri(0, 200), ri(0, 60) | rng.choice([0, 0x80]), ri(0, 99)]) + rb(10)}, None, None),
            (None, {uuid16(0x181A): rb(6) + struct.pack("<hHHB", ri(-2000, 4000), ri(0, 10000), ri(2000, 3300), ri(0, 100)) + rb(rng.choice([2, 3]))}, None),
            (None, {uuid16(0x181A): rb(6) + struct.pack(">h", ri(-200, 400)) + bytes([ri(0, 100), ri(0, 100)]) + struct.pack(">H", ri(2000, 3300)) + rb(1)}, None),
            ({0xEC88: bytes([0]) + struct.pack("<hH", ri(-2000, 4000), ri(0, 10000)) + bytes([ri(0, 100)]) + rb(3)}, None, None),
            ({0xEC88: bytes([0]) + packed(ri(-200, 500), ri(0, 999)) + bytes([ri(0, 255)]) + rb(rng.choice([1, 2]))}, None, None),
            ({0x8801: rb(4) + struct.pack("<hH", ri(-2000, 4000), ri(0, 10000)) + bytes([ri(0, 100)])}, None, None),
            ({0x0001: rb(2) + packed(ri(-200, 500), ri(0, 999)) + bytes([ri(0, 255)])}, None, rng.choice(["GVH5101_1A2B", "Govee_H5177_X"])),
            ({0x0969: rb(8) + bytes([ri(0, 15), ri(0, 60) | rng.choice([0, 0x80]), ri(0, 100)])}, {uuid16(0xFD3D): bytes([rng.choice([0x77, 0x34]), 0, ri(0, 100)])}, None),
            (None, {uuid16(0xFD3D): bytes([rng.choice([0x54, 0x69]), 0, ri(0, 100), ri(0, 15), ri(0, 60) | rng.choice([0, 0x80]), ri(0, 100)])}, None),
            ({0x0702: rb(8) + struct.pack("<HHHBBBHH", ri(0, 12000), ri(0, 900), ri(9000, 11000), ri(0, 100), ri(0, 100), ri(0, 4), ri(60, 600), ri(0, 600))}, None, "Aranet4 1A2B3"),
            ({(ri(0, 255) << 8) | 0xC2: bytes([ri(0, 2), ri(0, 100)])}, None, rng.choice(["TP357 (1A2B)", "TP393S", "TP359"])),
            ({ri(-6000, 10000) & 0xFFFF: struct.pack("<H", ri(0, 10000)) + rb(3) + bytes([ri(0, 100)]) + rb(1)}, None, rng.choice(["sps", "tps"])),
            ({0x004C: bytes([0x02, 0x15, 0xA4, 0x95, 0xBB, rng.choice([0x10, 0x20, 0x80, 0x90])]) + bytes.fromhex("c5b14b44b5121370f02d74de") + struct.pack(">HH", ri(32, 90), rng.choice([ri(990, 1100), ri(9900, 11000)])) + rb(1)}, None, None),
            ({0x00DC: rb(3) + bytes([rng.choice([1, 2, 3, 4, 9, 115, 7])]) + rb(1) + bytes([ri(0, 9), ri(0, 59)]) + rb(2)}, None, None),
        ]
    for _ in range(6):
        for frame in (0x40, 0x41):
            for n in (21, 22, 33, 34, 20):
                sensors.append((None, {uuid16(0xFEAA): bytes([frame]) + rb(n - 1)}, None))   # Find Hub
        for state in range(8):
            sensors.append((None, {uuid16(0xFD5A): bytes([0x10 | state]) + rb(rng.choice([12, 15]))}, None))  # SmartTag
    # Range edges and rounding ties.
    for t in (-6000, -6001, 10000, 10001, 2225, 2235, -5):
        sensors.append(({0xEC88: bytes([0]) + struct.pack("<hH", t, 5050) + bytes([50]) + rb(3)}, None, None))
    for mfg, svc, nm in sensors:
        for _ in range(4):
            rows.append({"fn": "decode_adv_state",
                         "input": {"manufacturer_data": enc_mfg(mfg), "service_data": enc_svc(svc),
                                   "service_uuids": None, "name": nm},
                         "output": to_json(adv.decode_adv_state(mfg, svc, None, nm))})
            mfg = {k: bytes(v[:1]) + rb(len(v) - 1) if len(v) > 1 else v for k, v in (mfg or {}).items()} or None
            svc = {k: bytes(v[:7]) + rb(len(v) - 7) if len(v) > 7 else v for k, v in (svc or {}).items()} or None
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
