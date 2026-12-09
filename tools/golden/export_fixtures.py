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


def export_advdecode_targeted(adv, rng: random.Random) -> list[dict]:
    """Cases that reach every advdecode and sensordecode branch the mined corpus misses
    (sensors, Find Hub, SmartTag, state chips, odd UUID keys). Appended after the mined
    cases with their own RNG, so those stay byte-identical."""
    def rb(n):
        return bytes(rng.getrandbits(8) for _ in range(n))

    def le(v, n, signed=False):
        return int(v).to_bytes(n, "little", signed=signed)

    def be(v, n, signed=False):
        return int(v).to_bytes(n, "big", signed=signed)

    cases = []   # (manufacturer_data, service_data, service_uuids, name)

    def svc(u, data, **kw):
        cases.append((kw.get("mfg"), {uuid16(u): data}, kw.get("uuids"), kw.get("name")))

    def mfg(d, name=None, service=None, uuids=None):
        cases.append((dict(sorted(d.items())), service, uuids, name))

    # BTHome v2: header variants, every binary object at 0/1/2, chips, sized and text objects.
    for info in (0x40, 0x41, 0x44, 0x20, 0x00, 0x45):
        svc(0xFCD2, bytes([info, 0x01, 0x64, 0x02]) + le(-1234, 2, True))
    for obj in (0x0F, 0x10, 0x11, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x1E, 0x1F,
                0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2A, 0x2B, 0x2C, 0x2D):
        for v in (0, 1, 2):
            svc(0xFCD2, bytes([0x40, obj, v]))
    svc(0xFCD2, bytes([0x40, 0x1A, 1, 0x29, 1, 0x21, 1]))          # alarm beats open beats motion
    svc(0xFCD2, bytes([0x40, 0x11, 1, 0x22, 1]))
    svc(0xFCD2, bytes([0x40, 0x20, 1]))                                # moisture wording
    svc(0xFCD2, bytes([0x40, 0x53, 3]) + b"abc" + bytes([0x01, 50]))   # text then battery
    svc(0xFCD2, bytes([0x40, 0x54, 9, 1, 2]))                          # raw, truncated
    svc(0xFCD2, bytes([0x40, 0x00, 7, 0x3A, 1, 0xF0, 1, 2, 0x02]) + le(2150, 2, True))
    svc(0xFCD2, bytes([0x40, 0x02, 0x10]))                             # measure truncated
    svc(0xFCD2, bytes([0x40, 0xFE, 0x01, 0x10]))                       # unknown object stops
    for obj, size, signed in ((0x02, 2, True), (0x04, 3, False), (0x0A, 3, False), (0x3F, 2, True),
                              (0x58, 1, True), (0x62, 4, True), (0x46, 1, False), (0x3E, 4, False),
                              (0x45, 2, True), (0x57, 1, True), (0x5C, 4, True)):
        for raw in (0, 1, -1, -5, 5, 123, -123, 2**(8 * size - 1) - 1, -(2**(8 * size - 1))):
            if not signed and raw < 0:
                continue
            svc(0xFCD2, bytes([0x40, obj]) + le(raw, size, signed))
    for _ in range(40):
        svc(0xFCD2, bytes([0x40]) + rb(rng.randint(1, 20)))

    # Matter: commissionable flags, proximity ranging, other opcodes.
    for flags in (0, 1, 2, 3):
        svc(0xFFF6, bytes([0x00]) + rb(6) + bytes([flags]))
    svc(0xFFF6, bytes([0x02]) + rb(20))
    svc(0xFFF6, bytes([0x02]) + rb(10))
    svc(0xFFF6, bytes([0x00]) + rb(3))

    # Apple TLVs: HomeKit paired/unpaired, categories, lengths, over-long length;
    # Find My forms and battery; Tilt iBeacon.
    tail = bytes.fromhex("c5b14b44b5121370f02d74de")
    for status in (0x00, 0x01):
        for cat in (0, 5, 6, 10, 18, 30, 31, 999):
            for n in (9, 11, 12, 13):
                value = bytes([status]) + rb(6) + le(cat, 2) + rb(n - 9)
                mfg({0x004C: bytes([0x06, n]) + value})
    mfg({0x004C: bytes([0x06, 0x31]) + bytes([0x01]) + rb(12)})       # length past the end
    mfg({0x004C: bytes([0x06, 0x00]) + rb(9)})
    for status in (0x00, 0x04, 0x44, 0x84, 0xC4):
        for n in (25, 2, 7):
            mfg({0x004C: bytes([0x12, n, status]) + rb(n - 1)})
    for colour in (0x10, 0x40, 0x80, 0x90):
        for major, minor in ((68, 1050), (72, 9990), (32, 5000), (200, 65535)):
            body = bytes([0xA4, 0x95, 0xBB, colour]) + tail + be(major, 2) + be(minor, 2) + b"\xc5"
            mfg({0x004C: bytes([0x02, len(body)]) + body})
    mfg({0x004C: bytes([0x10, 0x03]) + rb(3) + bytes([0x12, 0x02, 0x00, 0x01])})

    # Google Find Hub, every length, both frames; SmartTag states, batteries, UWB.
    for frame in (0x40, 0x41, 0x42):
        for n in (21, 22, 33, 34, 23):
            svc(0xFEAA, bytes([frame]) + rb(n - 1))
    for state in range(8):
        for batt in (0, 1, 2, 3, 4, 7):
            svc(0xFD5A, bytes([0x10 | state]) + rb(11) + bytes([batt]) + rb(rng.randint(0, 6)))
    svc(0xFD5A, bytes([0x11]) + rb(10))
    svc(0xFD5A, bytes([0x20]) + rb(14))

    # Amazon Sidewalk: announced by service UUID or service data; every beacon and state bit.
    for app, mode in ((0x04, 1), (0x03, 0), (0x06, 2), (0x21, 0), (0x99, 3)):
        for batt in range(4):
            for ble in (0, 1):
                state = ble | (mode << 1) | (batt << 3)
                mfg({0x0171: bytes([app, state]) + rb(4)}, uuids=[uuid16(0xFE03)])
    mfg({0x0171: bytes([0x04, 0x03])}, service={uuid16(0xFE03): b""})
    mfg({0x0171: bytes([0x04])}, uuids=[uuid16(0xFE03)])
    mfg({0x0171: bytes([0x04, 0x03])})                                 # no FE03: not decoded

    # Exposure Notification; Microsoft CDP with and without a computer name.
    svc(0xFD6F, rb(20))
    svc(0xFD6F, b"")
    for kind in (1, 9, 15, 17, 0x29):
        for sharing in (0, 1, 2, 0x21):
            mfg({0x0006: bytes([0x01, kind, sharing]) + rb(7) + b" DESKTOP-42 "})
    mfg({0x0006: bytes([0x01, 9, 1]) + rb(7) + b"Caf\xe9"})
    mfg({0x0006: bytes([0x01, 9, 1]) + rb(7) + b"   "})
    mfg({0x0006: bytes([0x01, 9, 1]) + rb(7) + b"x" * 20})
    mfg({0x0006: bytes([0x01, 9])})
    mfg({0x0006: bytes([0x02, 9, 1])})

    # Sensors (sensordecode.py), with sane and out-of-range readings.
    for t, h in ((2150, 18000), (-32768, 0xFFFF), (30000, 50000), (-1000, 100)):
        p = bytes([5]) + be(t, 2, True) + be(h, 2) + be(51325, 2) + rb(6) + be(0xB016, 2) + bytes([7]) + rb(2)
        mfg({0x0499: p})
        mfg({0x0499: p[:17]})
    mfg({0x0499: bytes([5]) + be(100, 2, True) + be(4000, 2) + be(0xFFFF, 2) + rb(6) + be(0xFFFF, 2) + bytes([0xFF]) + rb(2)})
    for hum, whole, frac in ((90, 21, 50), (90, 0x80 | 5, 7), (250, 21, 0), (40, 0x7F, 99)):
        mfg({0x0499: bytes([3, hum, whole, frac]) + be(51000, 2) + rb(6) + be(2950, 2)})
    for t, h in ((2153, 4567), (-1250, 9999), (12000, 5000)):
        p = rb(6) + le(t, 2, True) + le(h, 2) + le(2950, 2) + bytes([87]) + rb(2)
        svc(0x181A, p)
        svc(0x181A, p + rb(1))
        svc(0x181A, rb(6) + be(t // 10, 2, True) + bytes([h // 100 % 256, 77]) + be(2950, 2) + rb(1))
    svc(0x181A, rb(14))
    for product in (0x0098, 0x055B, 0x1234):
        for frame in (0x0050, 0x0070, 0x0040, 0x0058, 0x0010):
            objs = (le(0x1004, 2) + bytes([2]) + le(-35, 2, True) + le(0x1006, 2) + bytes([2]) + le(455, 2)
                    + le(0x100A, 2) + bytes([1, 93]) + le(0x1007, 2) + bytes([3]) + le(12345, 3)
                    + le(0x1008, 2) + bytes([1, 41]) + le(0x1009, 2) + bytes([2]) + le(321, 2)
                    + le(0x1010, 2) + bytes([2]) + le(7, 2) + le(0x100D, 2) + bytes([4]) + le(215, 2, True) + le(501, 2))
            head = le(frame, 2) + le(product, 2) + bytes([9])
            mac = rb(6) if frame & 0x0010 else b""
            cap = bytes([0x20]) + rb(2) if frame & 0x0020 else b""
            svc(0xFE95, head + mac + cap + objs)
            svc(0xFE95, head + mac + cap + le(0x1004, 2) + bytes([2]) + le(2000, 2, True))
    svc(0xFE95, le(0x0040, 2) + le(0x0098, 2) + bytes([1]) + le(0x1004, 2) + bytes([5, 1]))
    svc(0xFE95, le(0x0060, 2) + le(0x0098, 2) + bytes([1]))
    for _ in range(3):
        tlv = (bytes([0x01, 4]) + le(-52, 2, True) + le(389, 2) + bytes([0x02, 1, 76, 0x07, 2]) + le(10132, 2)
               + bytes([0x12, 4]) + le(12, 2) + le(19, 2) + bytes([0x13, 2]) + le(612, 2) + bytes([0x55, 1, 0]))
        svc(0xFDCD, rb(8) + tlv)
        svc(0xFDCD, rb(8) + bytes([0x13, 2]) + le(800, 2))
        svc(0xFDCD, rb(8) + bytes([0x01, 4]) + le(-900, 2, True) + le(100, 2))
    svc(0xFDCD, rb(8) + bytes([0x01, 9, 0]))
    for kind in (0x54, 0x69, 0xD4, 0x77, 0x34, 0x64, 0x73, 0x41):
        sd = bytes([kind, 0, 0x80 | 88, 0x05, 0x80 | 22, 0x80 | 45])
        out = rb(8) + bytes([0x03, 0x15, 61])
        svc(0xFD3D, sd, mfg={0x0969: out})
        svc(0x0D00, sd[:3])
        svc(0xFD3D, bytes([kind, 0, 50, 0x09, 0x05, 40]))
    svc(0xFD3D, b"\x54\x00")
    mfg({0xEC88: bytes([0]) + le(2155, 2, True) + le(4560, 2) + bytes([88]) + rb(3)})
    mfg({0xEC88: bytes([0]) + le(-7000, 2, True) + le(4560, 2) + bytes([88]) + rb(3)})
    for v in (215456, 0x800000 | 52450, 999999, 0):
        mfg({0xEC88: bytes([0]) + be(v, 3) + bytes([0x80 | 77]) + rb(2)})
        mfg({0xEC88: bytes([0]) + be(v, 3) + bytes([77]) + rb(1)})
    mfg({0xEC88: bytes([1]) + rb(5)})
    mfg({0x8801: rb(4) + le(2412, 2, True) + le(3311, 2) + bytes([64])})
    mfg({0x8801: rb(4) + le(2412, 2, True) + le(3311, 2)})
    for name in ("GVH5100_1A2B", "Govee_H5177_00", "GVH5075", "Thermo"):
        mfg({0x0001: rb(2) + be(225500, 3) + bytes([0x80 | 61])}, name=name)
    for name in ("sps", "tps", "spx"):
        mfg({2240: le(5520, 2) + rb(3) + bytes([71]) + rb(3)}, name=name)
        mfg({0xF830: le(5520, 2) + rb(3) + bytes([71]) + rb(3)}, name=name)
    mfg({2240: rb(6)}, name="sps")
    mfg({2240: rb(9), 2241: rb(9)}, name="sps")
    for name in ("TP357", "TP359S (1A2B)", "TP393", "TP35", "TP358\u0663x"):
        mfg({0x00C2 | (be(215, 2, True)[1] << 8): bytes([0x00, 55]) + rb(3)}, name=name)
        mfg({0x01C2: bytes([0xFF, 55])}, name=name)
        mfg({0x01C3: bytes([0xFF, 55])}, name=name)
    for name in ("Aranet4 12345", "Aranet2", None):
        for co2 in (612, 0, 12000):
            p = rb(8) + le(co2, 2) + le(440, 2) + le(10132, 2) + bytes([41, 87, 2]) + le(300, 2) + le(42, 2)
            mfg({0x0702: p}, name=name)
    mfg({0x0702: rb(20)}, name="Aranet4 x")
    for state in (1, 2, 3, 4, 7, 115):
        mfg({0x00DC: rb(3) + bytes([state, 0, 2, 5]) + rb(2)})
    mfg({0x00DC: rb(8)})
    for _ in range(10):
        for key in (0x0499, 0x0702, 0x00DC, 0xEC88, 0x8801, 0x0969):
            mfg({key: rb(rng.randint(1, 26))}, name=rng.choice([None, "sps", "Aranet4", "TP357", "GVH5100"]))
        for u in (0x181A, 0xFE95, 0xFDCD, 0xFD3D, 0x0D00):
            svc(u, rb(rng.randint(1, 26)))

    # Several decoders in one advertisement, and service keys that are not full UUIDs.
    cases.append(({0x004C: bytes([0x12, 0x02, 0x00, 0x01]), 0x0006: bytes([0x01, 9, 0])},
                  {uuid16(0xFCD2): bytes([0x40, 0x01, 77]), uuid16(0xFD6F): rb(20)}, None, None))
    for key in ("fcd2", "FCD2", "0000fcd2", "0000FCD2-0000-1000-8000-00805F9B34FB", "0000fcd2-0000-1000-8000-00805f9b34fc",
                "1234fcd2", "fcd", " fcd", "+fcd", "f_cd", "0xfc", "fcd2-", "fc-d2", "zzzz", "",
                "0000fcd2000010008000-00805f9b34fb"):
        cases.append((None, {key: bytes([0x40, 0x01, 66])}, None, None))
    # 2.1 slices service keys by code point: "0000fcd\u0662..." is BTHome (0xFCD2).
    for key in ("0000fcd\u0662-0000-1000-8000-00805f9b34fb", "0000fcd\u0662"):
        cases.append((None, {key: bytes([0x40, 0x01, 66])}, None, None))
    for key in ("fe03", "0000fe03", "FE03", "1fe03", "fe0"):
        cases.append(({0x0171: bytes([0x04, 0x03])}, None, [key], None))

    rows = []
    for m, s, u, n in cases:
        rows.append({"fn": "decode_adv_state",
                     "input": {"manufacturer_data": enc_mfg(m), "service_data": enc_svc(s),
                               "service_uuids": u, "name": n},
                     "output": to_json(adv.decode_adv_state(m, s, u, n))})
    return rows


def export_classifier(cls, src: str, rng: random.Random) -> list[dict]:
    ids, uuids, words = mine_constants(src)
    rows = []

    def case(**kw):
        args = dict(vendor=None, name=None, service_uuids=None, device_class=None,
                    manufacturer_data=None, appearance=None, service_data=None, mac=None)
        args.update(kw)
        # Python gets the same (sorted) key order the JSON encoding gives the Rust side.
        for key in ("manufacturer_data", "service_data"):
            if args[key] is not None:
                args[key] = dict(sorted(args[key].items()))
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
    classifier_targeted(cls, case, rng)
    classifier_helpers(cls, rows, rng)
    # Short UUIDs are `int(x, 16)` of code points 4..8: Unicode digits, a space or "0x" count.
    base = "-0000-1000-8000-00805f9b34fb"
    for u in ("0000\u0663\u0660\u0668\u0661" + base, "\u0663\u0660\u0668\u0661", "0000\u0661\u0668\u0660\u0662" + base,
              "\u0661\u0668\u0660\u0662", "0x30", "0000 308" + base):
        case(service_uuids=[u])
    return rows


def classifier_helpers(cls, rows: list, rng: random.Random) -> None:
    """The other public classifier helpers: Remote ID, Apple activity, Samsung status,
    the advert-shape fingerprint, UUID names and the rotation handover pick."""
    rb = lambda n: bytes(rng.getrandbits(8) for _ in range(n))  # noqa: E731
    fffa = uuid16(0xFFFA)

    def row(fn, inp, out):
        rows.append({"fn": fn, "input": to_json(inp), "output": to_json(out)})

    def drone(payload):
        svc = {fffa: payload}
        rows.append({"fn": "decode_drone_remote_id", "input": {"service_data": enc_svc(svc)},
                     "output": to_json(cls.decode_drone_remote_id(svc))})

    serials = [p.encode() for p, _ in cls._DRONE_SERIAL_MAKERS] + [b"9999X", b"1581f"]
    for _ in range(40):
        for mt in range(7):
            for n in (1, 2, 8, 10, 17, 18, 19, 20, 22, 25, 26):
                msg = bytes([(mt << 4) | rng.getrandbits(4)]) + rb(n - 1)
                drone(bytes([0x0D, rng.getrandbits(8)]) + msg)
        uas = rng.choice(serials) + rb(rng.randint(0, 6)) + b"\x00" * rng.randint(0, 3)
        uas = (b"  " if rng.random() < 0.2 else b"") + uas
        drone(bytes([0x0D, 0, 0x00, (1 << 4) | rng.getrandbits(4)]) + (uas + rb(20))[:20] + rb(2))
        loc = bytearray(rb(19)); loc[0] = 0x10
        if rng.random() < 0.3:
            loc[5:13] = bytes(8)
        if rng.random() < 0.3:
            loc[15:19] = b"\xff\xff\xff\xff"
        drone(bytes([0x0D, 0]) + bytes(loc))
        auth = bytearray(rb(8)); auth[0] = 0x20; auth[1] = rng.getrandbits(4) << 4 | rng.choice([0, 0, 1])
        if rng.random() < 0.2:
            auth[4:8] = bytes(4)
        drone(bytes([0x0D, 0]) + bytes(auth))
        sysm = bytearray(rb(rng.choice([10, 17, 18, 20, 24]))); sysm[0] = 0x40
        sysm[1] = (rng.choice([0, 1, 2]) << 2) | rng.getrandbits(2)
        if rng.random() < 0.3:
            sysm[2:10] = bytes(8)
        if len(sysm) >= 20 and rng.random() < 0.3:
            sysm[18:20] = rng.choice([b"\x00\x00", b"\xff\xff"])
        drone(bytes([0x0D, 0]) + bytes(sysm))
    for p in (b"", b"\x0d", b"\x0d\x00", b"\x0c\x00\x00" + rb(20)):
        drone(p)
    rows.append({"fn": "decode_drone_remote_id", "input": {"service_data": None},
                 "output": to_json(cls.decode_drone_remote_id(None))})

    for _ in range(120):
        msgs = [bytes([0x10, n]) + rb(n) for n in (rng.choice([0, 1, 2, 5]),)]
        if rng.random() < 0.5:
            msgs.insert(0, bytes([0x0C, 3]) + rb(3))
        mfg = {0x004C: b"".join(msgs)}
        rows.append({"fn": "decode_apple_activity", "input": {"manufacturer_data": enc_mfg(mfg)},
                     "output": to_json(cls.decode_apple_activity(mfg))})
    for cl in range(16):
        for power in (0x01, 0x40, 0x80, 0x00, 0x41):
            for head in (b"\x42\x04", b"\x42\x05"):
                mfg = {0x0075: head + bytes([(rng.getrandbits(4) << 4) | cl, power]) + rb(2)}
                rows.append({"fn": "decode_samsung_status", "input": {"manufacturer_data": enc_mfg(mfg)},
                             "output": to_json(cls.decode_samsung_status(mfg))})
    rows.append({"fn": "decode_samsung_status", "input": {"manufacturer_data": enc_mfg({0x0075: b"\x42\x04\x01"})},
                 "output": to_json(cls.decode_samsung_status({0x0075: b"\x42\x04\x01"}))})

    pool = [uuid16(0x180D), "0000180D-0000-1000-8000-00805F9B34FB", "fe2c", "FD6F", "180f",
            "00000001-ba2a-46c9-ae49-01b0961f68bb", "6E400001-B5A3-F393-E0A9-E50E24DCCA9E", "1802", "fc6a",
            "0000fd6f0000100080000080" + "5f9b34fb", "abcd", "hap-category:lock"]
    for _ in range(150):
        uu = rng.sample(pool, rng.randint(0, 4)) if rng.random() < 0.9 else None
        mfg = {rng.choice([0x004C, 0x0006, 0x0075]): rb(2) for _ in range(rng.randint(0, 2))} or None
        svc = {rng.choice(pool[:6]): rb(2) for _ in range(rng.randint(0, 2))} or None
        app = rng.choice([None, 0, 64, 961])
        if mfg:
            mfg = dict(sorted(mfg.items()))
        if svc:
            svc = dict(sorted(svc.items()))
        rows.append({"fn": "behavioral_fingerprint",
                     "input": {"service_uuids": uu, "manufacturer_data": enc_mfg(mfg),
                               "service_data": enc_svc(svc), "appearance": app},
                     "output": cls.behavioral_fingerprint(uu, mfg, svc, app)})
        rows.append({"fn": "get_uuid_names", "input": {"service_uuids": uu},
                     "output": cls.get_uuid_names(uu)})

    for _ in range(300):
        cands = [{"gap_s": rng.choice([None, 0, rng.uniform(-30, 900), float(rng.randint(0, 600))]),
                  "last_rssi": rng.choice([None, rng.randint(-100, -30)])} for _ in range(rng.randint(0, 4))]
        new = rng.choice([None, rng.randint(-100, -30)])
        got = cls.pick_rotation_match(cands, new)
        idx = None if got is None else next(i for i, c in enumerate(cands) if c is got)
        row("pick_rotation_match", {"candidates": cands, "new_rssi": new}, idx)

    # Names and live state the device store uses (own generator: earlier rows stay as they were).
    from bluewatch import company_identifiers
    r2 = random.Random(SEED + 20)
    rb2 = lambda n: bytes(r2.getrandbits(8) for _ in range(n))  # noqa: E731
    atrius = bytes.fromhex(cls._ATRIUS_IBEACON_UUID_HEX)
    codes = sorted(cls.APPLE_AIRPODS_MODEL_MAP) + [0x0000, 0x2002, 0xFFFF]
    for _ in range(600):
        msgs = []
        for _ in range(r2.randint(0, 3)):
            ty = r2.choice([0x07, 0x07, 0x02, 0x02, 0x10, 0x0C, 0x16, 0x09, 0x01, 0x05, r2.getrandbits(8)])
            if ty == 0x07:
                code = r2.choice(codes)
                body = bytes([r2.choice([0x01, 0x01, 0x00])]) + code.to_bytes(2, "big") + rb2(r2.randint(0, 6))
            elif ty == 0x02:
                body = (atrius if r2.random() < 0.6 else rb2(16)) + rb2(r2.randint(0, 5))
            else:
                body = rb2(r2.randint(0, 4))
            body = body[:r2.choice([len(body)] * 4 + [r2.randint(0, len(body))])]
            msgs.append(bytes([ty, len(body)]) + body)
        tail = r2.choice([b"", b"", b"\x00\x05", rb2(3)])
        payload = b"".join(msgs) + tail
        mfg = {0x004C: payload}
        if r2.random() < 0.3:
            mfg[r2.choice([0x0006, 0x0075, 0xFFFF, 0x0F00, 0xABCD])] = rb2(2)
        mfg = dict(sorted(mfg.items()))
        inp = {"manufacturer_data": enc_mfg(mfg)}
        model = cls.identify_apple_model(mfg)
        rows.append({"fn": "identify_apple_model", "input": inp, "output": None if model is None else list(model)})
        rows.append({"fn": "identify_apple_unknown_label", "input": inp, "output": cls.identify_apple_unknown_label(mfg)})
        rows.append({"fn": "identify_ibeacon_label", "input": inp, "output": cls.identify_ibeacon_label(mfg)})
    ids = sorted(company_identifiers._COMPANIES)
    for _ in range(400):
        mfg = {r2.choice([r2.choice(ids), r2.getrandbits(16), 0xFFFF]): rb2(1) for _ in range(r2.randint(0, 3))}
        mfg = dict(sorted(mfg.items()))
        rows.append({"fn": "vendor_from_manufacturer_data", "input": {"manufacturer_data": enc_mfg(mfg)},
                     "output": company_identifiers.vendor_from_manufacturer_data(mfg)})
    keys = [uuid16(0xFCB2), "0000FCB2-0000-1000-8000-00805F9B34FB", "fcb2", uuid16(0xFEAA), uuid16(0x180F)]
    for _ in range(200):
        svc = {r2.choice(keys): rb2(r2.randint(0, 4)) for _ in range(r2.randint(0, 3))}
        svc = dict(sorted(svc.items()))
        rows.append({"fn": "decode_dult_state", "input": {"service_data": enc_svc(svc)},
                     "output": to_json(cls.decode_dult_state(svc))})


def classifier_targeted(cls, case, rng: random.Random) -> None:
    """Cases aimed at every branch of classify_device_detail (the mined corpus above hits
    few of them: most need a specific byte, name shape or combination)."""
    from bluewatch import fastpair_models, rtl433, sigtypes
    rb = lambda n: bytes(rng.getrandbits(8) for _ in range(n))  # noqa: E731
    fe2c = uuid16(0xFE2C)

    # Fast Pair: every 7th registry entry, unknown IDs, wrong lengths, dashless keys.
    for i, mid in enumerate(sorted(fastpair_models._MODELS)):
        if i % 7 == 0:
            case(service_data={fe2c: bytes.fromhex(mid)})
    for v in (b"\x00\x00\x00", rb(2), rb(4), b""):
        case(service_data={fe2c: v})
    case(service_data={"0000FE2C00001000800000805F9B34FB": bytes.fromhex(sorted(fastpair_models._MODELS)[3])})

    # Samsung VD family, every class nibble; the Samsung service-data UUID.
    for cl in range(16):
        case(manufacturer_data={0x0075: bytes([0x42, 0x04, (rng.getrandbits(4) << 4) | cl]) + rb(3)})
    case(manufacturer_data={0x0075: bytes([0x42, 0x04])})
    case(service_data={uuid16(0xFD69): rb(5)})

    # Remote ID, DULT, Find Hub.
    for v in (bytes([0x0D]) + rb(25), bytes([0x0C]) + rb(5), b""):
        case(service_data={uuid16(0xFFFA): v})
    for v in (rb(1), rb(2), rb(8)):
        case(service_data={uuid16(0xFCB2): v})
    for frame in (0x40, 0x41, 0x42):
        for n in (21, 22, 33, 34, 23):
            case(service_data={uuid16(0xFEAA): bytes([frame]) + rb(n - 1)})

    # mDNS and pseudo-UUIDs from the other radios.
    for cat in sorted(cls._MDNS_HAP_TYPES) + ["unknowncat"]:
        case(service_uuids=[f"hap-category:{cat}", "_hap._tcp"], name="Thing.local")
    for svc in ("_ipp._tcp", "_esphome._tcp", "_meshtastic._tcp", "_IPP._tcp", "_airplay._tcp",
                "_raop._tcp", "_spotify-connect._tcp", "_googlecast._tcp", "_yandexio._tcp",
                "_smb._tcp", "_ssh._tcp", "_http._tcp"):
        for nm in (None, "Living-Room-AppleTV", "HomePod mini", "Jo's MacBook Pro", "iMac",
                   "studio mac14,2 x", "Mac Mini", "nas"):
            case(service_uuids=[svc], name=nm)
    for tag in sorted(cls._WIFI_TAG_TYPES) + ["nonsense"]:
        case(service_uuids=[f"wifi-sig:{tag}"])
        case(service_uuids=[f"wifi-sig:{tag}", "wifi-sig:pwnagotchi"])
        case(service_uuids=[f"wifi-sig:{tag}", "wifi-sig:hidden-cam-ssid", "wifi-sig:car-ssid"])
    case(service_uuids=["lorawan-operator"])
    case(service_uuids=["ble-sig:malformed"])

    # Addresses: OUIs, separators, case, macOS UUIDs and Python int() quirks.
    for mac in ("0C:FA:22:00:11:22", "80-e1-26-00-11-22", "12:20:13:aa:bb:cc", "B4:1E:52:01:02:03",
                "00:25:DF:01:02:03", "b4-1e-52-01-02-03", "460649E9-2306-1FF2-1272-A8D9B9D9143D",
                " 0x5A:11:22:33:44:55", "-2:11", "5_A:11", "5__A:11", "zz:11", "", "4E", "+6:00"):
        for vendor in (None, "Apple, Inc.", "Flock Safety"):
            case(mac=mac, vendor=vendor)
            case(mac=mac, vendor=vendor, name="Flock-1234")

    # Surveillance clue combinations.
    names = ["Flock", "FLCK_cam", "flockcam", "Penguin-123456", "fs-abcd", "FS Ext Battery", "Axon Body 3",
             "axon-x", "BodyWorn remote", "falcon", "My Flock thing", "1234567890", " Flock ", "Sparrows"]
    for nm in names:
        for extra in ({}, {"manufacturer_data": {0x09C8: rb(4)}}, {"manufacturer_data": {0x034D: rb(4)}},
                      {"service_uuids": [uuid16(0x3100)]}, {"service_uuids": [uuid16(0x3101), "3500"]},
                      {"service_uuids": [cls.FLOCK_GATT_SERVICE_UUID]}, {"service_uuids": ["fc81"]},
                      {"mac": "B4:1E:52:01:02:03"}, {"mac": "00:25:DF:01:02:03"}):
            case(name=nm, **extra)
    for blob in (b"BWCDEVICE", b"BWCDEVICE"[::-1]):
        case(manufacturer_data={0x1234: rb(2) + blob})
        case(service_data={uuid16(0x1234): blob + rb(2)})
    case(service_uuids=[uuid16(0x3200), uuid16(0x3201)])
    case(service_uuids=[cls.FLOCK_GATT_SERVICE_UUID], mac="B4:1E:52:01:02:03")
    case(manufacturer_data={0x09C8: rb(3)})

    # Manufacturer data: each company-ID rule and payload decoder.
    for cid in (0x0E29, 0x01AB, 0x10F9, 0x060C, 0x0D53, 0x03C2, 0x0B6B, 0x011B):
        for p in (b"", b"\x08" + rb(4), rb(6)):
            case(manufacturer_data={cid: p})
    for p in (b"", rb(3), rb(2) + b"META_RB_GLASS" + rb(2)):
        case(manufacturer_data={0x058E: p})
    for cid in sorted(cls.SMART_LOCK_COMPANY_IDS | cls.SMART_HOME_COMPANY_IDS | cls.VEHICLE_OEM_COMPANY_IDS
                      | cls.VEHICLE_TPMS_COMPANY_IDS):
        case(manufacturer_data={cid: rb(4)})
    for model in sorted(cls.DJI_DRONE_MODEL_IDS | cls.DJI_CAMERA_MODEL_IDS | cls.DJI_POWER_MODEL_IDS) + [999]:
        case(manufacturer_data={0x08AA: model.to_bytes(2, "little") + rb(4)})
    case(manufacturer_data={0x08AA: b"\x70"})
    for kind in range(32):
        case(manufacturer_data={0x0006: bytes([1, (rng.getrandbits(3) << 5) | kind]) + rb(3)})
    case(manufacturer_data={0x0006: bytes([2, 1])})

    # Apple Continuity: each message type, chains, truncation, iBeacon UUIDs.
    tesla = bytes.fromhex(cls._TESLA_IBEACON_UUID_HEX)
    aruba = bytes.fromhex(cls._ARUBA_IBEACON_UUID_HEX)
    atrius = bytes.fromhex(cls._ATRIUS_IBEACON_UUID_HEX)
    msgs = [bytes([0x12, 25]) + rb(25), bytes([0x07, 25, 0x05]) + rb(24), bytes([0x07, 25, 0x01, 0x0e, 0x20]) + rb(22),
            bytes([0x03, 2]) + rb(2), bytes([0x06, 13]) + rb(13), bytes([0x08, 7]) + rb(4) + b"\x00\x07" + rb(1),
            bytes([0x08, 7]) + rb(7), bytes([0x02, 21]) + tesla + rb(5), bytes([0x02, 21]) + aruba + rb(5),
            bytes([0x02, 21]) + atrius + rb(5), bytes([0x02, 20]) + rb(20), bytes([0x10, 5]) + rb(5),
            bytes([0x0C, 14]) + rb(14), bytes([0x09, 6]) + rb(6), bytes([0x16, 8]) + rb(8), bytes([0x10, 0]),
            bytes([0x10, 9]) + rb(3)]
    for m in msgs:
        case(manufacturer_data={0x004C: m})
        case(manufacturer_data={0x004C: bytes([0x0C, 2]) + rb(2) + m}, vendor="Apple, Inc.",
             mac=rng.choice(["5A:11:22:33:44:55", "00:1A:7D:DA:71:13"]))
    case(manufacturer_data={0x004C: b""}, vendor="Apple, Inc.", mac="00:1A:7D:DA:71:13")
    case(vendor="Apple, Inc.", mac="5A:11:22:33:44:55")

    # Service UUID patterns, as listed UUIDs and as service-data keys.
    for pattern, _ in cls.SERVICE_UUID_PATTERNS:
        u = (pattern + "0000100080000080" + "5f9b34fb")[:32] if len(pattern) < 32 else pattern
        dashed = f"{u[:8]}-{u[8:12]}-{u[12:16]}-{u[16:20]}-{u[20:]}".upper()
        case(service_uuids=[dashed])
        case(service_data={u: rb(3)})
    for u in sorted(sigtypes.SIG_UUID_TYPES):
        case(service_uuids=[f"{u:04x}"])
        case(service_data={uuid16(u): rb(2)})
    for cid in sorted(sigtypes.SIG_COMPANY_TYPES) + list(cls.VENDOR_COMPANY_ID_MAP):
        case(manufacturer_data={cid: rb(3)})
        case(manufacturer_data={cid: rb(3), 0x0001: rb(1)}, name="nothing special")
    for cat in range(64):
        case(appearance=(cat << 6) | rng.getrandbits(6))
    for major in range(32):
        case(device_class=(rng.getrandbits(8) << 13) | (major << 8) | rng.getrandbits(8))

    # Names: rule shapes, combinations with company IDs, Unicode and whitespace edges.
    product = ["S60845be37d53334eC", "S60845BE37D53334EC", "S60845be37d53334eC\n", "tsTPMS_1", "FOBO Tyre",
               "Insta360 GO 3S", "Swapfiets", "AP-a1b2c3d4e5f6", "ap-A1B2C3D4E5F6", "Polar H10 1A2B", "Polar OH1",
               "Polar Vantage V2", "Polaroid", "HUAWEI P30", "SmartEyeglass", "MOVERIO BT-40", "RayNeo X2",
               "Meta RB Display 12", "Quest", "Quest 3S", "Quest-abc", "Meta Quest Pro", "QuestX", "UV-PRO",
               " UV-PRO ", "KHS-56BT-x", "ASB1a2B3c", "WM500_0A1F", "WM500_0a1f", "TD-H9 plus", "HC-05", "HM-10",
               "JDY-08", "JDY-09", "MeshCore-abc", "My Meshtastic", "UVC G4 Instant", "Skydio X10", "HOVERAir X1",
               "tello-ABC", "Holy Stone HS", "Skycontroller 4", "POWER2000", "P mesh", "lime-123", "lime-12a",
               "Chipolo ONE", "moto tag", "Lockly Vision", "Kwikset", "Helium Hotspot", "Plaud NotePin",
               "Fieldy", "iTAG", "iTAG\n", "iTAG\n\n", "ROVE R2-4K", "ROVEX", "ROVE", "Mazda3_SPL", "DL-0123456789",
               "DL-012345678", "ET-2850 Series", "[TV] Samsung Q60", "QLED", "[LG_Washer]", "LG_Speaker",
               "xreal air", "RNode 1A2b", "Burris_BTH", "PORKCHOP", "M5PORKCHOP v2", "ResMed AirSense",
               "Ruuvi 1A2B", "ATC_A1B2C3", "TP357", "sps", "GVH5075_1234", "Aranet4 0A1B2",
               "Jo's iPhone", "Galaxy Tab S9", "ThinkPad X1", "iMac", "Mi Band 8", "Buds2", "Echo Dot",
               "Bedroom TV", "My Car", "Lexus key", "LaCrosse-TX141", "Somfy RTS", "KeeLoq remote",
               "Wireless-MBus", "M-Bus meter", "ERT-SCM", "Neptune-R900", "efergy e2", "IDM",
               "ıPHONE", "İPHONE", "STRASSE", "ΣΟΦΟΣ", "\u00a0iTAG", "\x1cUV-PRO", "", " "]
    for nm in product:
        case(name=nm)
        case(name=nm, manufacturer_data={rng.choice([0x006B, 0x027D, 0x012D, 0x0040, 0x0BC6, 0x020F]): rb(4)},
             service_uuids=[uuid16(0x1122), uuid16(0x1580)])
    for pattern, _ in cls.VENDOR_PATTERNS:
        case(vendor=pattern.upper(), mac=rng.choice(["5A:11:22:33:44:55", "00:1A:7D:DA:71:13", None]))
    for prefix in rtl433.METER_MODEL_PREFIXES:
        case(name=prefix.upper() + "x")
    for t in cls.TWO_WAY_RADIO_SERVICE_UUIDS:
        case(service_data={t: rb(2)})
    for u in (0x3080, 0x3083, 0x308A):
        case(service_uuids=[uuid16(u)])
        case(service_data={f"{u:04X}": rb(1)})


def export_fastpair(root: Path, rng: random.Random) -> list[dict]:
    """Model registry, battery decoder and the pure parts of the anti-spoof handshake.
    `fastpair.py` imports bleak (not installed here); only its non-I/O functions are used,
    so a stub module stands in for it."""
    import base64
    import types
    sys.modules.setdefault("bleak", types.SimpleNamespace(BleakClient=object, BleakScanner=object))
    from bluewatch import fastpair, fastpair_models as fm
    rb = lambda n: bytes(rng.getrandbits(8) for _ in range(n))  # noqa: E731
    fe2c = uuid16(0xFE2C)
    rows = []

    def row(fn, inp, out):
        rows.append({"fn": fn, "input": inp, "output": to_json(out)})

    ids = sorted(fm._MODELS)
    for mid in ids[::5] + ["000000", "ffffff", "0" + ids[0], ids[1].upper(), "", "xyz", ids[2][:5]]:
        row("lookup_fastpair_model", {"model_id_hex": mid}, fm.lookup_fastpair_model(mid))
    for _ in range(200):
        svc = {}
        for _ in range(rng.randint(0, 3)):
            key = rng.choice([fe2c, fe2c.upper(), "fe2c", "0000FE2C00001000800000805F9B34FB", uuid16(0xFEAA)])
            svc[key] = bytes.fromhex(rng.choice(ids)) if rng.random() < 0.5 else rb(rng.choice([0, 2, 3, 4, 9]))
        svc = dict(sorted(svc.items()))
        row("identify_fastpair_device", {"service_data": enc_svc(svc)}, fm.identify_fastpair_device(svc))
    for _ in range(600):
        n = rng.randint(0, 14)
        p = bytearray(rb(n))
        if n > 3 and rng.random() < 0.7:  # plausible TLV chain
            fl, sl, nb = rng.randint(0, 4), rng.randint(0, 3), rng.randint(0, 5)
            p = bytearray(rb(1) + bytes([fl << 4]) + rb(fl) + bytes([sl << 4 | 1]) + rb(sl) + bytes([nb << 4 | 3])
                          + bytes(rng.choice([rng.getrandbits(8), 127, 0xFF, 100]) for _ in range(nb + rng.choice([-1, 0, 0, 1]))))
        svc = {rng.choice([fe2c, "FE2C"]): bytes(p)}
        row("decode_fastpair_battery", {"service_data": enc_svc(svc)}, fm.decode_fastpair_battery(svc))
    row("decode_fastpair_battery", {"service_data": None}, fm.decode_fastpair_battery(None))

    # Key-store entries: parsed exactly as resolve_anti_spoofing_key() does after lookup.
    def parse_key(entry):
        if not entry:
            return None
        try:
            if all(c in "0123456789abcdefABCDEF" for c in entry):
                key = bytes.fromhex(entry)
            else:
                key = base64.b64decode(entry)
        except (ValueError, base64.binascii.Error):
            return None
        return key if len(key) == 64 else None
    assert "base64.b64decode(entry)" in (root / "bluewatch" / "fastpair.py").read_text()
    alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/= \n!-_."
    for _ in range(400):
        k = rb(64)
        entry = rng.choice([k.hex(), k.hex().upper(), base64.b64encode(k).decode(), k.hex()[:-1],
                            base64.b64encode(k).decode().rstrip("="), base64.b64encode(k + rb(1)).decode(),
                            "".join(rng.choice(alphabet) for _ in range(rng.randint(0, 100))),
                            base64.b64encode(k).decode().replace("A", "A\n"),
                            base64.b64encode(k[:63]).decode() + "==" + base64.b64encode(k[63:]).decode()])
        row("parse_anti_spoofing_key", {"entry": entry}, parse_key(entry))

    for _ in range(100):
        secret = rb(rng.choice([0, 32, 65]))
        row("derive_aes_key", {"shared_secret": secret.hex()}, fastpair._derive_aes_key(secret))
        key, block = rb(16), rb(16)
        row("aes_ecb_encrypt_block", {"key": key.hex(), "block": block.hex()}, fastpair._aes_ecb_encrypt_block(key, block))
    macs = ["AA:BB:CC:DD:EE:FF", "aa:bb:cc:dd:ee:ff", " a:0x1b:+c:d_d:ee:0", "AA:BB:CC:DD:EE", "AA:BB:CC:DD:EE:FF:00",
            "AA:BB:CC:DD:EE:100", "AA:BB:CC:DD:EE:-1", "AA-BB-CC-DD-EE-FF", "", "zz:bb:cc:dd:ee:ff"]
    for mac in macs:
        pad, salt = rb(6), rb(2)
        urandom = iter([pad, salt])
        fastpair.os = types.SimpleNamespace(urandom=lambda n: next(urandom))
        try:
            out = fastpair._build_request(mac)
        except (ValueError, AssertionError):
            out = None
        row("build_request", {"provider_mac": mac, "padding": pad.hex(), "salt": salt.hex()}, out)
    return rows


def export_lorawan(rng: random.Random) -> list[dict]:
    """Frame parsing, operator lookup and OperatorWatch sequences (time passed in)."""
    import dataclasses
    from bluewatch import lorawan as lw
    rb = lambda n: bytes(rng.getrandbits(8) for _ in range(n))  # noqa: E731
    rows = []
    ops = lw.OPERATORS

    def addr_in(op):
        span = 32 - op.bits
        return (op.prefix & ~((1 << span) - 1) & 0xFFFFFFFF) | rng.getrandbits(span) if span else op.prefix

    def frame(addr, mtype=None, fopts=None, n=None):
        mtype = rng.choice([2, 3, 4, 5]) if mtype is None else mtype
        fopts = rng.randint(0, 3) if fopts is None else fopts
        body = bytes([mtype << 5]) + addr.to_bytes(4, "little") + bytes([rng.getrandbits(4) << 4 | fopts]) + rb(2)
        body += rb(fopts) + rb(rng.randint(0, 6)) + rb(4)
        return body if n is None else (body + rb(n))[:n]

    def enc(f):
        return None if f is None else dataclasses.asdict(f)

    addrs = [addr_in(rng.choice(ops)) for _ in range(300)] + [rng.getrandbits(32) for _ in range(300)]
    addrs += [0, 0xFFFFFFFF, 0xFE000000, 0xFF000000, 0x7FFFFFFF]
    for a in addrs:
        op = lw.operator_for(a)
        rows.append({"fn": "operator_for", "input": {"addr": a},
                     "output": None if op is None else dataclasses.asdict(op)})
        rows.append({"fn": "devaddr_type", "input": {"addr": a}, "output": lw.devaddr_type(a)})
    for _ in range(800):
        raw = rng.choice([
            frame(addr_in(rng.choice(ops))),
            frame(rng.getrandbits(32)),
            frame(addr_in(rng.choice(ops)), mtype=rng.randint(0, 7)),
            frame(addr_in(rng.choice(ops)), fopts=rng.randint(0, 15), n=rng.randint(8, 20)),
            bytes([rng.getrandbits(8)]) + rb(rng.randint(0, 20)),
        ])
        rows.append({"fn": "parse", "input": {"raw": raw.hex()}, "output": enc(lw.parse(raw))})

    for _ in range(60):
        watch = lw.OperatorWatch()
        pool = [rng.choice(ops) for _ in range(rng.randint(1, 3))]
        devs = [addr_in(rng.choice(pool)) for _ in range(rng.randint(1, 5))]
        now = rng.choice([0.0, 30.0, 1.7e9]) + rng.uniform(0, 100)
        steps = []
        for _ in range(rng.randint(5, 40)):
            now += rng.choice([0.5, 10.0, 59.9, 60.0, 61.0, 600.0, 3599.0, 3600.0, 3601.0, rng.uniform(0, 4000)])
            raw = frame(rng.choice(devs), mtype=rng.choice([2, 3, 3, 4, 5, 5])) if rng.random() < 0.9 else rb(10)
            rssi = rng.choice([None, rng.randint(-130, -20), rng.uniform(-130, -20), -70.5, -71.5, True])
            hit = watch.feed(raw, rssi=rssi, now=now)
            steps.append({"raw": raw.hex(), "rssi": to_json(rssi), "now": to_json(now),
                          "hit": None if hit is None else to_json(dataclasses.asdict(hit))})
        rows.append({"fn": "OperatorWatch.feed", "input": {"steps": [{k: v for k, v in st.items() if k != "hit"} for st in steps]},
                     "output": [st["hit"] for st in steps]})
    return rows


def export_mesh(rng: random.Random) -> list[dict]:
    """Meshtastic/MeshCore/LoRa APRS decoders (`lorasniff.py`) on frames built with the public
    keys, mutated, and random. Name fields never hold a large varint (plan §11 D4)."""
    import dataclasses
    import hashlib
    import hmac
    import struct
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
    from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
    from bluewatch import lorasniff as ls
    from bluewatch import meshlog
    rb = lambda n: bytes(rng.getrandbits(8) for _ in range(n))  # noqa: E731
    rows = []

    def msg(m):
        if m is None:
            return None
        d = dataclasses.asdict(m)
        d.pop("received_at")
        return to_json(d)

    # --- text pieces ---
    def rand_text() -> bytes:
        pick = rng.random()
        if pick < 0.3:
            return rng.choice([b"hello", b"  spaced out \n", b"\x00\x01ctl\x7f", b"r\xc3\xa9sum\xc3\xa9 \xf0\x9f\x93\xa1",
                               b"\xff\xfe bad \xc3", b"\xed\xa0\x80sur", b"x" * 600, b"\xe2\x80\x8bzw\xe2\x80\xa8",
                               b"", b"   ", b"\n\n", b"a\x00b", b"\xc2\xa0nbsp\xc2\xa0", b"tab\there\r\n"])
        if pick < 0.6:
            return "".join(chr(rng.choice([rng.randint(0x20, 0x7e), rng.randint(0, 0x20), rng.randint(0x80, 0x3000),
                                           rng.randint(0xE000, 0x10FFFF)])) for _ in range(rng.randint(0, 40))
                           ).encode("utf-8", "surrogatepass")
        return rb(rng.randint(0, 50))

    for _ in range(500):
        cps = [rng.choice([rng.randint(0, 0x7f), rng.randint(0x80, 0x2fff), rng.randint(0x3000, 0xd7ff),
                           rng.randint(0xe000, 0x10ffff)]) for _ in range(rng.randint(0, 30))]
        text = "".join(map(chr, cps))
        rows.append({"fn": "clean", "input": {"text": text}, "output": meshlog._clean(text)})
    for _ in range(200):
        text = rand_text().decode("utf-8", "replace")
        text = rng.choice(["", "n: ", "n" * rng.randint(30, 34) + ": ", ": ", "a:b "]) + text
        rows.append({"fn": "split_meshcore_text", "input": {"text": text}, "output": list(meshlog.split_meshcore_text(text))})

    # --- Meshtastic ---
    def pb(fields) -> bytes:
        out = b""
        for num, wire, val in fields:
            out += ls_varint(num << 3 | wire)
            if wire == 0:
                out += ls_varint(val)
            elif wire == 1:
                out += struct.pack("<Q", val)
            elif wire == 2:
                out += ls_varint(len(val)) + val
            elif wire == 5:
                out += struct.pack("<I", val)
        return out

    def ls_varint(v: int) -> bytes:
        out = b""
        while True:
            b, v = v & 0x7F, v >> 7
            out += bytes([b | (0x80 if v else 0)])
            if not v:
                return out

    channels = [(n, k) for n in ls.MESHTASTIC_PRESET_NAMES + ("Test",) for _, k in ls.meshtastic_default_keys()]
    channels += [(n, __import__("base64").b64decode(b)) for n, b in ls.MESHTASTIC_PUBLISHED_CHANNELS]

    def name_field():
        return rng.choice([(2, rand_text()), (2, b"Alice"), (2, b""), (0, rng.randint(0, 40))])

    def data_msg(sender: int) -> bytes:
        kind = rng.choice(["text", "text", "text", "nodeinfo", "nodeinfo", "position", "other", "junk", "weird"])
        if kind == "text":
            f = [(1, 0, 1), (2, 2, rand_text())]
            if rng.random() < 0.3:
                f.append(rng.choice([(8, 0, rng.choice([0, 1, 0x1F600])), (8, 2, rng.choice([b"", b"x"]))]))
            return pb(f)
        if kind == "nodeinfo":
            uid = rng.choice([None, f"!{sender:08x}".encode(), b"!deadbeef", 7])
            f = [] if uid is None else [(1, 0, uid) if isinstance(uid, int) else (1, 2, uid)]
            w, v = name_field()
            f.append((2, w, v))
            w, v = rng.choice([(2, b"AL"), (2, b""), (2, rand_text()), (0, 3)])
            f.append((3, w, v))
            if rng.random() < 0.7:
                f.append(rng.choice([(7, 0, rng.randint(0, 14)), (7, 2, b"x"), (7, 0, 2**40)]))
            user = pb(f) if rng.random() < 0.9 else rb(rng.randint(1, 10))
            return pb([(1, 0, 4), (2, 2, user)])
        if kind == "position":
            def coord(lim):
                return rng.choice([(5, rng.randint(-lim, lim) & 0xFFFFFFFF), (5, 0), (0, rng.randint(-lim, lim) & 0xFFFFFFFF),
                                   (0, (rng.randint(-lim, -1)) & 0xFFFFFFFFFFFFFFFF), (1, rng.randint(0, 2**32 - 1)),
                                   (5, 0xFFFFFFFF), (2, b"x")])
            f = []
            for num, lim in ((1, 950_000_000), (2, 1_900_000_000)):
                if rng.random() < 0.95:
                    w, v = coord(lim)
                    f.append((num, w, v))
            return pb([(1, 0, 3), (2, 2, pb(f) if rng.random() < 0.9 else rb(5))])
        if kind == "other":
            return pb([(1, 0, rng.choice([0, 5, 67, 511, 512, 600])), (2, 2, rb(rng.randint(0, 10)))])
        if kind == "weird":
            return pb(rng.choice([[(1, 2, b"\x01")], [(1, 0, 1), (2, 0, 5)], [(2, 2, b"hi")], [(1, 0, 1)],
                                  [(1, 1, 1), (2, 2, b"hi")], [(1, 0, 4)], [(1, 0, 1), (2, 2, b"hi"), (1, 0, 4)]]))
        return rb(rng.randint(0, 30))

    def mt_packet(sender, pid, to=None, flags=None, ch=None):
        name, key = ch if ch is not None else rng.choice(channels)
        to = rng.choice([0xFFFFFFFF, 0xFFFFFFFF, 0xFFFFFFFF, rng.getrandbits(32)]) if to is None else to
        flags = rng.getrandbits(8) if flags is None else flags
        chash = ls.meshtastic_channel_hash(name, key) if rng.random() < 0.95 else rng.getrandbits(8)
        ct = ls._aes_ctr(key, ls.meshtastic_nonce(pid, sender), data_msg(sender))
        return struct.pack("<IIIBBBB", to, sender, pid, flags, chash, 0, 0) + ct

    for _ in range(250):
        extra = rng.choice([(), ("Test",), ("Test", ""), ("",)])
        dec = ls.MeshtasticDecoder(extra)
        senders = [rng.choice([rng.getrandbits(32), 0, 0xFFFFFFFF]) if rng.random() < 0.1 else rng.getrandbits(32)
                   for _ in range(rng.randint(1, 4))]
        sent = []
        steps = []
        for _ in range(rng.randint(5, 30)):
            r = rng.random()
            if sent and r < 0.2:
                raw = bytearray(rng.choice(sent))
                if len(raw) > 12:
                    raw[12] = rng.getrandbits(8)  # a repeater: new hop counts, same packet
                raw = bytes(raw)
            elif r < 0.85:
                raw = mt_packet(rng.choice(senders), rng.getrandbits(32))
            else:
                raw = rb(rng.randint(0, 40))
            rssi = rng.choice([None, -80, -95.5])
            snr = rng.choice([None, 7.25, -3])
            try:
                node = dec.node(raw)
                got = dec.decode(raw, rssi=rssi, snr=snr)
            except (MemoryError, OverflowError):
                continue  # plan §11 D4: 2.1 raises out of the decoder, before any state change
            sent.append(raw)
            steps.append({"raw": raw.hex(), "rssi": to_json(rssi), "snr": to_json(snr),
                          "decode": msg(got), "node": to_json(node)})
        rows.append({"fn": "MeshtasticDecoder", "input": {"extra": list(extra),
                     "steps": [{k: st[k] for k in ("raw", "rssi", "snr")} for st in steps]},
                     "output": [{k: st[k] for k in ("decode", "node")} for st in steps]})

    # --- MeshCore ---
    def ecb(secret, data):
        e = Cipher(algorithms.AES(secret[:16]), modes.ECB()).encryptor()
        return e.update(data) + e.finalize()

    def mc_frame(ptype, payload, route=None, hops=None, size=None, ver=0):
        route = rng.randint(0, 3) if route is None else route
        hops = rng.choice([0, 0, 1, 2, 5]) if hops is None else hops
        size = rng.choice([1, 1, 2, 3]) if size is None else size
        out = bytes([ver << 6 | ptype << 2 | route])
        if route in (0, 3):
            out += rb(4)
        return out + bytes([(size - 1) << 6 | hops]) + rb(hops * size) + payload

    def grp(secret, ttype=0):
        text = rng.choice([b"Bob: hi there", b"Alice: ", b"no sender here", b": x", b"\x01Ctl: \x02 body",
                           b"N" * 33 + b": long", rand_text(), b"Eve: " + rand_text()])
        plain = rb(4) + bytes([ttype << 2 | rng.randint(0, 3)]) + text + (b"\x00" + rb(3) if rng.random() < 0.3 else b"")
        plain += b"\x00" * (-len(plain) % 16)
        ct = ecb(secret, plain)
        mac = hmac.new(secret.ljust(32, b"\x00"), ct, hashlib.sha256).digest()[:2]
        if rng.random() < 0.05:
            mac = bytes([mac[0] ^ 1, mac[1]])
        return bytes([hashlib.sha256(secret).digest()[0]]) + mac + ct

    secrets_ = [meshlog.MESHCORE_PUBLIC_KEY, ls.meshcore_hashtag_secret("#test"), ls.meshcore_hashtag_secret("#Ops"),
                ls.meshcore_hashtag_secret("#other")]
    for _ in range(80):
        tags = rng.choice([(), ("test",), (" #Ops ", "", "test"), ("#test", "#test")])
        dec = ls.MeshCoreDecoder(tags)
        sent, steps = [], []
        for _ in range(rng.randint(5, 25)):
            r = rng.random()
            if sent and r < 0.2:
                raw = rng.choice(sent)  # heard again from a repeater
            elif r < 0.8:
                raw = mc_frame(5, grp(rng.choice(secrets_), ttype=rng.choice([0, 0, 0, 1])),
                               size=rng.choice([1, 1, 2, 3, 4]), ver=rng.choice([0] * 9 + [1]))
            elif r < 0.9:
                raw = mc_frame(rng.randint(0, 15), rb(rng.randint(0, 40)))
            else:
                raw = rb(rng.randint(0, 40))
            sent.append(raw)
            rssi = rng.choice([None, -101, -88.5])
            steps.append({"raw": raw.hex(), "rssi": to_json(rssi), "snr": None,
                          "decode": msg(dec.decode(raw, rssi=rssi, snr=None))})
        rows.append({"fn": "MeshCoreDecoder", "input": {"hashtags": list(tags),
                     "steps": [{k: st[k] for k in ("raw", "rssi", "snr")} for st in steps]},
                     "output": [st["decode"] for st in steps]})

    def advert():
        sk = Ed25519PrivateKey.from_private_bytes(rb(32))
        key = sk.public_key().public_bytes_raw()
        flags = rng.choice([rng.getrandbits(8), 0x91, 0x82, 0xF3, 0x11, 0x80, 0x04])
        app = bytes([flags])
        if flags & 0x10:
            lat = rng.choice([rng.randint(-90_000_000, 90_000_000), 0, 91_000_000, 1])
            lon = rng.choice([rng.randint(-180_000_000, 180_000_000), 0, -181_000_000])
            app += struct.pack("<ii", lat, lon) if rng.random() < 0.9 else rb(3)
        app += rb(2) if flags & 0x20 else b""
        app += rb(2) if flags & 0x40 else b""
        if flags & 0x80:
            app += rng.choice([b"Node-1", b"", b"\xff\xfeName", b"Rep\x00junk", b"\x01\x02", b"x" * 40])
        app = app[:32] if rng.random() < 0.9 else app
        if rng.random() < 0.1:
            app = b""
        stamp = rb(4)
        sig = sk.sign(key + stamp + app)
        if rng.random() < 0.1:
            sig = bytes([sig[0] ^ 1]) + sig[1:]
        return key + stamp + sig + app

    for _ in range(500):
        r = rng.random()
        if r < 0.75:
            raw = mc_frame(4, advert(), size=rng.choice([1, 1, 2, 3, 4]), ver=rng.choice([0] * 9 + [2]))
        elif r < 0.9:
            raw = mc_frame(rng.randint(0, 15), rb(rng.randint(0, 140)))
        else:
            raw = rb(rng.randint(0, 20))
        if rng.random() < 0.05:
            raw = raw[:rng.randint(0, len(raw))]
        rows.append({"fn": "meshcore_advert", "input": {"raw": raw.hex()}, "output": to_json(ls.meshcore_advert(raw))})
        rows.append({"fn": "meshcore_flood_path", "input": {"raw": raw.hex()}, "output": ls.meshcore_flood_path(raw)})

    # --- LoRa APRS ---
    for _ in range(1000):
        call = rng.choice(["N0CALL-9", "DL1ABC", "OE5XYZ-12", "", " K1ABC ", "TOOLONGCALL12", "TOOLONGCALL123",
                           "N0 CALL", "ÀÉ-1", "ª²µº¼", "×bad", "A_B"]) if rng.random() < 0.7 else \
            "".join(chr(rng.randint(0x20, 0xff)) for _ in range(rng.randint(0, 14)))
        head = call + rng.choice([">APLRT1,WIDE1-1", ">APRS", ">", ">,X", ">" + "D" * 25, "", ">AB>CD"])
        body = rng.choice(["!4903.50N/07201.75W-Test", "", "   ", ":BLN1:hi", "x" * 600, "ctl\x07\x1fend"])
        line = (rng.choice(["", " ", "\x1c", "\xa0"]) + head + rng.choice([":", ""]) + body + rng.choice(["", "\r\n", "\x85"]))
        raw = rng.choice([b"<\xff\x01", b"<\xff\x01", b"<\xff\x02", b""]) + line.encode("latin-1")
        if rng.random() < 0.1:
            raw = rb(rng.randint(0, 30))
        rows.append({"fn": "decode_lora_aprs", "input": {"raw": raw.hex()}, "output": msg(ls.decode_lora_aprs(raw))})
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
    write(out, "advdecode",
          export_advdecode(advdecode, (pkg / "advdecode.py").read_text(), random.Random(SEED + 1))
          + export_advdecode_targeted(advdecode, random.Random(SEED + 3)))
    write(out, "classifier", export_classifier(classifier, (pkg / "classifier.py").read_text(), random.Random(SEED + 2)))
    write(out, "fastpair", export_fastpair(root, random.Random(SEED + 3)))
    write(out, "lorawan", export_lorawan(random.Random(SEED + 4)))
    write(out, "mesh", export_mesh(random.Random(SEED + 5)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
