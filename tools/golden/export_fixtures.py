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


def export_classifier_targeted(cls, fastpair, rng: random.Random) -> list[dict]:
    """Cases built to reach every branch of `classify_device_detail` that the mined corpus misses:
    mDNS, Wi-Fi and LoRaWAN tags, Fast Pair models, Samsung, Remote ID, DULT, Find Hub, the
    name rules (including Python `re` edge cases: `$` before a final newline, IGNORECASE on
    i/ı/İ, K/K and s/ſ, `\\b` next to non-ASCII letters), surveillance clues, every manufacturer
    decoder, UUID patterns and grades, SIG tables, rtl_433 names and vendor patterns.
    Dicts are passed in sorted key order, the order the fixture records them in."""
    rows = []

    def rb(n):
        return bytes(rng.getrandbits(8) for _ in range(n))

    def case(**kw):
        args = dict(vendor=None, name=None, service_uuids=None, device_class=None,
                    manufacturer_data=None, appearance=None, service_data=None, mac=None)
        args.update(kw)
        for k in ("manufacturer_data", "service_data"):
            if args[k] is not None:
                args[k] = dict(sorted(args[k].items()))
        out = cls.classify_device_detail(**args)
        enc = dict(args, manufacturer_data=enc_mfg(args["manufacturer_data"]),
                   service_data=enc_svc(args["service_data"]))
        rows.append({"fn": "classify_device_detail", "input": enc, "output": to_json(out)})

    def u128(h):
        return f"{h[0:8]}-{h[8:12]}-{h[12:16]}-{h[16:20]}-{h[20:32]}"

    # LAN (mDNS) devices, strong and weak signals.
    for svcs, name in (
            (["hap-category:lock"], None), (["hap-category:camera", "_hap._tcp"], None),
            (["hap-category:bridge"], None), (["hap-category:nothing"], None), (["HAP-CATEGORY:lock"], None),
            (["_ipp._tcp"], None), (["_esphome._tcp"], None), (["_meshtastic._tcp"], None),
            (["_http._tcp"], "Living Room AppleTV"), (["_http._tcp"], "Apple TV"), (["_http._tcp"], "HomePod mini"),
            (["_http._tcp"], "AudioAccessory5,1"), (["_http._tcp"], "MacBook Pro"), (["_http._tcp"], "iMac"),
            (["_http._tcp"], "Mac mini"), (["_http._tcp"], "macmini9,1"), (["_http._tcp"], "Mac14,2"),
            (["_http._tcp"], "xMac14,2"), (["_http._tcp"], "Mac14,2x"), (["_http._tcp"], "Mac14,2 é"),
            (["_http._tcp"], "Mac14,2é"), (["_http._tcp"], "éMac14,2"), (["_http._tcp"], "Mac14,"),
            (["_http._tcp"], "Mac١٤,٢"), (["_http._tcp"], "_Mac14,2"),
            (["_airplay._tcp"], None), (["_raop._tcp"], "Samsung TV"), (["_spotify-connect._tcp"], None),
            (["_googlecast._tcp"], None), (["_yandexio._tcp"], None), (["_smb._tcp"], None), (["_ssh._tcp"], None),
            (["_AIRPLAY._TCP"], None), (["_http._tcp"], None), (["_airplay._tcp"], "kitchen tv"),
            (["_airplay._tcp", "_ipp._tcp"], None)):
        case(service_uuids=svcs, name=name)
    case(service_uuids=["lorawan-operator"])
    case(service_uuids=["ble-sig:malformed"])
    # Wi-Fi signature tags, alone and mixed.
    for tag in ("pwnagotchi", "pineapple", "deauther", "axon-ssid", "flock-ssid", "flock-oui", "axon-oui",
                "ezviz-ssid", "remote-id-fr", "dji-droneid", "elrs-ssid", "bodycam-oui", "shotspotter-oui",
                "camera-oui", "osmo-ssid", "glasses-oui", "drone-oui", "radio-ssid", "hidden-cam-ssid",
                "drone-ssid", "optic-ssid", "rc-ssid", "dashcam-ssid", "dashcam-oui", "fleetcam-oui",
                "fleet-router-oui", "fleet-router-ssid", "radio-oui", "car-ssid", "eld-ssid", "speaker-ssid",
                "speaker-oui", "smart-setup-ssid", "router-ssid", "porkchop", "unknown-tag", ""):
        case(service_uuids=[f"wifi-sig:{tag}"])
    for tags in (("flock-oui", "pwnagotchi"), ("hidden-cam-ssid", "car-ssid"), ("car-ssid", "dashcam-ssid"),
                 ("hidden-cam-ssid", "camera-oui"), ("camera-oui", "flock-oui"), ("car-ssid", "hidden-cam-ssid"),
                 ("unknown-tag", "car-ssid")):
        case(service_uuids=[f"wifi-sig:{t}" for t in tags])
    case(service_uuids=["WIFI-SIG:pwnagotchi"])

    # Fast Pair: one model per registry category, unknown ids and key spellings.
    by_type = {}
    for mid, model in sorted(fastpair._MODELS.items()):
        by_type.setdefault(model["device_type_raw"], mid)
    for raw, mid in sorted(by_type.items(), key=lambda kv: str(kv[0])):
        case(service_data={uuid16(0xFE2C): bytes.fromhex(mid)})
    some = sorted(by_type.values())[0]
    for key in ("0000FE2C-0000-1000-8000-00805F9B34FB", "0000fe2c", "fe2c", "0000fe2cXYZ"):
        case(service_data={key: bytes.fromhex(some)})
    case(service_data={uuid16(0xFE2C): bytes.fromhex(some) + b"\x00"})
    case(service_data={uuid16(0xFE2C): b"\xfe\xdc\xba"})
    case(service_data={uuid16(0xFE2C): b"\x00\x00\x00"})

    # Samsung VD family and its service data.
    for cls_byte in (0x01, 0x03, 0x05, 0x06, 0x02, 0x11, 0x13, 0xF6):
        case(manufacturer_data={0x0075: bytes([0x42, 0x04, cls_byte, 0x01])})
    case(manufacturer_data={0x0075: bytes([0x42, 0x04])})
    case(manufacturer_data={0x0075: bytes([0x42, 0x05, 0x01])})
    case(manufacturer_data={0x0075: b""})
    case(service_data={uuid16(0xFD69): rb(4)})
    case(service_data={"0000FD69": b""})
    case(manufacturer_data={0x0075: bytes([0x42, 0x04, 0x02])}, service_data={"0000fd69": b"x"})

    # Remote ID, DULT and Find Hub.
    for value in (bytes([0x0D]) + rb(5), bytes([0x0C]) + rb(5), b"", bytes([0x0D])):
        case(service_data={uuid16(0xFFFA): value})
        case(service_data={"0000FFFA00001000800000805F9B34FB": value})
    case(service_data={"0000fffa": bytes([0x0D])})
    for value in (bytes([0x01, 0x00]), bytes([0x01]), b"", rb(8)):
        case(service_data={uuid16(0xFCB2): value})
    case(service_data={"0000fcb2-a": b"\x01", "0000fcb2-b": b"\x01\x01"})
    case(service_data={"0000fcb2-a": b"\x01\x01", "0000fcb2-b": b"\x01"})
    for first, n in ((0x40, 21), (0x41, 22), (0x40, 33), (0x41, 34), (0x42, 21), (0x40, 20), (0x40, 23)):
        case(service_data={uuid16(0xFEAA): bytes([first]) + rb(n - 1)})
    case(service_data={"feaa": bytes([0x40]) + rb(20)})

    # Name rules ahead of the manufacturer data.
    names = [
        "S60845be37d53334eC", "S60845be37d53334eC\n", "S60845be37d53334eC\n\n", "S60845BE37D53334EC",
        "S60845be37d53334eCx", "tsTPMS_01", "FOBO Tyre", "fobo", "Insta360 X3", "my INSTA360",
        "AP-0123456789ab", "ap-0123456789AB", "AP-0123456789ab\n", "AP-0123456789abc", "AP-0123456789aK",
        "Polar H10 12345678", "Polar OH1", "Polar Verity Sense", "Polar Ignite 3", "Polar H١", "Polar",
        "META RB DISPLAY 1", "Meta RB Display", "Quest", "Quest 3S", "Quest-abc", "Meta Quest 3",
        "Meta Quest", "Quester", "Quest\n", "Quest \nx", "quest",
        "UV-PRO", " UV-PRO ", "UV-PRO\n", "uv-pro", "UV-50PRO", "GA-5WB", "VR-N75", "VR-N76", "VR-N7500",
        "VR-N7600", "DB50-B", "ICOM BT(ID-52)", "ICOM BT-002", "KHS-55BT", "KHS-56BT", "KHS-56BTx",
        "SSM-BT10", "SSM-BT20", "BHM-88", "PTT-Z", "PTT-AZ", "PTT-Z01", "ICOM BT(IC-705)",
        "ICOM BT(ID-5200)", "ICOM BT-003", "walkie-talkie", "TD-H9", "TD-H9 pro", "ASB12ab3Z",
        "ASB12ab3", "ASB12ab3Z9", "ASB12ab3é", "WM500_1A2B", "WM500_1a2b", "WM500_1A2B3",
    ]
    for n in names:
        case(name=n)
    case(name="S0123456789abcdef0", service_uuids=["00001122-0000-1000-8000-00805f9b34fb"])
    case(name="S0123456789ABCDEF0", service_uuids=["0000112200001000800000805f9b34fb"])
    case(name="S0123456789abcdef0\n", service_uuids=["1122"])
    case(name="S0123456789abcdef0", service_uuids=["0000180f-0000-1000-8000-00805f9b34fb"])
    case(name="S0123456789abcdef0")
    for n, u, m in (("Swapfiets", ["00001580-0000-1000-8000-00805f9b34fb"], {0x020F: b"x"}),
                    ("Swapfiets", ["00001580-0000-1000-8000-00805f9b34fb"], {0x020E: b"x"}),
                    ("Swapfiets", ["0000180f-0000-1000-8000-00805f9b34fb"], {0x020F: b"x"}),
                    ("swapfiets", ["00001580"], {0x020F: b"x"}),
                    ("Swapfiets", None, {0x020F: b"x"})):
        case(name=n, service_uuids=u, manufacturer_data=m)
    case(name="Polar Ignite", manufacturer_data={0x006B: b""})
    case(name="my polar", manufacturer_data={0x006B: rb(3)})
    case(name="HUAWEI P30", manufacturer_data={0x027D: rb(3)})
    case(name="HUAWEI P30")
    for n, cid in (("SmartEyeglass", 0x012D), ("MOVERIO BT-40", 0x0040), ("RayNeo X2", 0x0BC6),
                   ("SmartEyeglass", 0x0040), ("rayneo", 0x012D)):
        case(name=n, manufacturer_data={cid: rb(2)})

    # Radio accessory services, Flipper and BUSY Bar.
    for u in ("00000001-ba2a-46c9-ae49-01b0961f68bb", "2320AE58-8394-4652-95F7-0A872AC0958F",
              "00000001ba2a46c9ae4901b0961f68bb"):
        case(service_uuids=[u])
        case(service_data={u: b""})
    for u in ("3080", "3081", "3082", "3083", "308A", uuid16(0x3081), uuid16(0x308A), "3084",
              "0000308a-0000-1000-8000-00805f9b34fc", " 3081", "+3081"):
        case(service_uuids=[u])
    case(service_data={uuid16(0x3083): b"\x01"})
    case(manufacturer_data={0x0E29: b""})
    # Address prefixes and surveillance clues.
    for mac in ("12:20:13:00:00:01", "12-20-13-00-00-01", "0c:fa:22:01:02:03", "80:E1:26:01:02:03",
                "B4:1E:52:00:00:01", "b4-1e-52-00-00-01", "00:25:DF:00:00:01", "B6:1E:52:00:00:01",
                "460649E9-2306-1FF2-1272-A8D9B9D9143D", "460649e9-2306-1ff2-1272-a8d9b9d9143d\n"):
        case(mac=mac)
        case(mac=mac, name="Flock")
    for n in ("Flock", " Flock ", "FLOCK", "flck", "FlockCam", "pigvision", "PIGVİSİON", "Penguin",
              "FS Ext Battery", "flock-123", "flck_x", "Flock ", "flock-", "Penguin-1234",
              "penguin-1234567890123", "penguin-١٢", "fs-abcd", "FS-ABCDEF12", "fs-abc", "fs-abcdef123",
              "ﬂock", "Axon Body 3", "AXON FLEX", "axon fleet 2", "Axon Dock", "Axon-X", "axon", "BodyWorn cam",
              "my bodyworn", "my flock", "Condor", "falcon x", "Falconer", "the sparrow", "_condor",
              "écondor", "condoré", "condor١", "ſparrow", "1234567890", " 1234567890\n", "123456789",
              "١٢٣٤٥٦٧٨٩٠"):
        case(name=n)
        case(name=n, mac="B4:1E:52:00:00:01")
    for m in ({0x09C8: b""}, {0x034D: b""}, {0x034D: b"", 0x09C8: b"x"}, {0x0001: b"xxBWCDEVICExx"},
              {0x0001: b"ECIVEDCWB"}, {0x0001: b"BWCDEVIC"}):
        case(manufacturer_data=m)
    case(service_data={uuid16(0x1234): b"..BWCDEVICE"})
    for us in (["e8ccbb38-9532-46a8-9fe5-1814df172e6f"], ["E8CCBB38-9532-46A8-9FE5-1814DF172E6F"],
               ["3100"], ["3500"], ["30ff"], ["3501"], ["3100", "3101"], ["3100", "3100"],
               [uuid16(0x3200), "3201"], ["fc81"], ["FE6B", "fe6c"], ["0000fc81-0000-1000-8000-00805f9b34fb"]):
        case(service_uuids=us)
        case(service_uuids=us, name="flock")
        case(service_uuids=us, mac="B4:1E:52:00:00:01")
    case(service_data={"e8ccbb38-9532-46a8-9fe5-1814df172e6f": b""}, mac="B4:1E:52:00:00:01")
    case(name="condor", manufacturer_data={0x09C8: b""})
    # \b beside non-ASCII characters: a combining accent is not a word character, an accented
    # letter is.
    # U+24B6 and U+0BBE are alphabetic to Rust's `char::is_alphanumeric` but not `str.isalnum()`.
    for n in ("condor\u0301x", "condor\u00e9x", "\u0301falcon", "\u00e9falcon", "sparrow\u00b7", "condor\u24b6",
              "\u0bbefalcon"):
        case(name=n, mac="B4:1E:52:00:00:01")
    for n in ("Mac14,2\u00b7", "\u00b7Mac14,2", "Mac14,2\u0301", "\u00aaMac14,2", "Mac14,2\u0bbe", "\u24b6Mac14,2"):
        case(service_uuids=["_http._tcp"], name=n)
    case(name="1234567890", service_uuids=["3100"])
    case(name="Axon Body 3", manufacturer_data={0x034D: b""})
    case(name="BodyWorn", service_uuids=["fc81"])

    # Manufacturer-data decoders.
    tesla = bytes.fromhex("74278bdab64445208f0c720eaf059935")
    aruba = bytes.fromhex("4152554ef99b4a3b86d0947070693a78")
    atrius = bytes.fromhex("5993a94c7d974df79abfe493bfd5d000")
    for m in ({0x01AB: b""}, {0x10F9: b"x"}, {0x060C: b"x"}, {0x0D53: b"x"}, {0x03C2: b"x"},
              {0x058E: b"..META_RB_GLASS.."}, {0x058E: b"META_RB_GLAS"}, {0x058E: b""},
              {0x012E: b""}, {0x0124: b""}, {0x0BDE: b""}, {0x0199: b""}, {0x01D1: b""}, {0x013B: b""},
              {0x0725: b""}, {0x05BA: b""}, {0x014B: b""}, {0x015E: b""}, {0x0C64: b""}, {0x0196: b""},
              {0x08AA: (112).to_bytes(2, "little")}, {0x08AA: (126).to_bytes(2, "little") + b"x"},
              {0x08AA: (6).to_bytes(2, "little")}, {0x08AA: (34).to_bytes(2, "little")},
              {0x08AA: (4500).to_bytes(2, "little")}, {0x08AA: (999).to_bytes(2, "little")}, {0x08AA: b"\x70"},
              {0x08AA: b""},
              {0x0006: bytes([1, 0x01])}, {0x0006: bytes([1, 0x26])}, {0x0006: bytes([1, 0x07])},
              {0x0006: bytes([1, 0x08])}, {0x0006: bytes([1, 0x09])}, {0x0006: bytes([1, 0x0B])},
              {0x0006: bytes([1, 0x0C])}, {0x0006: bytes([1, 0x0D])}, {0x0006: bytes([1, 0x0E])},
              {0x0006: bytes([1, 0x0F])}, {0x0006: bytes([1, 0x10])}, {0x0006: bytes([1, 0x02])},
              {0x0006: bytes([2, 0x09])}, {0x0006: bytes([1])},
              {0x004C: bytes([0x12, 0x02, 0, 0])}, {0x004C: bytes([0x07, 0x01, 0x05])},
              {0x004C: bytes([0x07, 0x03, 0x01, 0x0e, 0x20])}, {0x004C: bytes([0x03, 0x01, 0])},
              {0x004C: bytes([0x06, 0x01, 0])}, {0x004C: bytes([0x08, 0x07, 0, 0, 0, 0, 0, 7, 0])},
              {0x004C: bytes([0x08, 0x07, 0, 0, 0, 0, 0, 6, 0])}, {0x004C: bytes([0x08, 0x06, 0, 0, 0, 0, 0, 7])},
              {0x004C: bytes([0x02, 0x15]) + tesla + rb(5)}, {0x004C: bytes([0x02, 0x15]) + aruba + rb(5)},
              {0x004C: bytes([0x02, 0x15]) + atrius + rb(5)}, {0x004C: bytes([0x02, 0x14]) + rb(20)},
              {0x004C: bytes([0x02, 0x16]) + rb(22)}, {0x004C: bytes([0x02, 0x15]) + rb(10)},
              {0x004C: bytes([0x16, 0x01, 0, 0x12, 0x01, 0])}, {0x004C: bytes([0x16, 0x00, 0x12, 0x01, 0])},
              {0x004C: bytes([0x16, 0x05, 0, 0x12, 0x01, 0])}, {0x004C: bytes([0x10, 0x02, 0x07, 0x00])},
              {0x004C: bytes([0x0C, 0x01, 0x00])}, {0x004C: bytes([0x16, 0x01, 0x00])}, {0x004C: b""},
              {0x004C: bytes([0x0F, 0x02, 0, 0, 0x10, 0x02, 0, 0])}, {0x004C: bytes([0x10])},
              {0x011B: b"\x08"}, {0x011B: b"\x07"}, {0x011B: b""},
              {0x0723: b""}, {0x0915: b""}, {0x0826: b""}, {0x0977: b""}, {0x0BA6: b""}, {0x0A10: b""},
              {0x05EB: b""}, {0x011F: b""}, {0x0120: b""}, {0x020B: b""}, {0x0C34: b""},
              {0x0B99: b""}, {0x0601: b""}, {0x0E32: b""}, {0x0B6B: b""},
              {0x0878: b""}, {0x0434: b""}, {0x06A8: b""},
              {0x004C: bytes([0x12, 0x02, 0, 0]), 0x0006: bytes([1, 0x09])},
              {0x01AB: b"", 0x012E: b""}):
        case(manufacturer_data=m)
        case(manufacturer_data=m, name="Galaxy Watch 6", vendor="Apple, Inc.")

    # Service UUID patterns (all of them), their grades, and service-data keys.
    for pattern in [p for p, _ in cls.SERVICE_UUID_PATTERNS]:
        full = (pattern + "0" * 32)[:32] if len(pattern) < 32 else pattern
        case(service_uuids=[u128(full)])
        case(service_data={u128(full): b""})
    for us in (["0000180D"], ["x6e40fec1y"], ["0000180d", "6e40fec1"], ["6e40fec1", "0000180d"],
               ["00002a00-0000-1000-8000-00805f9b34fb"], ["0000-180d"]):
        case(service_uuids=us)
    # Appearance and device class edges.
    for a in (-64, -1, 0, 63, 64, 2688, 2752, 4096, 65535, 1 << 40):
        case(appearance=a)
    for dc in (-256, -1, 0x1F00, 0x0900, 0x0A00, 1 << 40):
        case(device_class=dc)
    # SIG member UUIDs and company ids, in every key form.
    import bluewatch.sigtypes as sig  # noqa: E402  (frozen 2.1 code)
    for u in sorted(sig.SIG_UUID_TYPES):
        case(service_uuids=[f"{u:04x}"])
        case(service_data={uuid16(u).upper(): b""})
    for c in sorted(sig.SIG_COMPANY_TYPES):
        case(manufacturer_data={c: rb(2)})
    case(service_uuids=["0000-fe-ed"])
    case(service_uuids=[" 1802"])
    case(service_uuids=["0x1802"])
    case(service_uuids=["18_02"])
    case(service_uuids=["0000 1820000010008000 0805f9b34fb"])
    case(manufacturer_data={0x0001: b"", 0x0043: b"", 0x0055: b""})
    # 2.1 slices UUID strings by code point, so non-ASCII digits in the short part still count.
    for u in ("0000\u0663\u0660\u0668\u0661-0000-1000-8000-00805f9b34fb", "0000\u0661\u0668\u0660\u0662-0000-1000-8000-00805f9b34fb",
              "\u0663\u0660\u0668\u0661", "0000\u0663\u0660\u0668\u0661"):
        case(service_uuids=[u])
    # Keys that are not hex. 2.1 sigtypes._short raises ValueError on a SIG-base key with a non-hex
    # short part (see docs/dev/follow-ups.md), so that form only appears where an earlier rule wins.
    case(service_uuids=["zzzz"])
    case(service_uuids=["0000zzzz-0000-1000-8000-00805f9b34fb"], manufacturer_data={0x0E29: b""})
    case(service_uuids=["0000zzzz-0000-1000-8000-00805f9b34fb"], manufacturer_data={0x004C: bytes([0x12, 0x02, 0, 0])})

    # Names after the UUID checks: serial modules, drones, trackers, catalog rules, words, rtl_433.
    names = [
        "HC-03", "HC-05", "HC-06", "HC-07", "HM-10", "HMSoft", "CC41-A", "AT-09", "BT05", "MLT-BT05",
        "JDY-08", "JDY-10", "JDY-16", "JDY-31", "JDY-31\n", "JDY-32", "MeshCore-abc", "my Meshtastic",
        "UVC G4 Instant", "UVC G4 instant", "Skydio 2", "Autel EVO", "Hover X1", "HOVERAir", "ANAFI Ai",
        "Bebop 2", "TELLO-123", "rmtt-1", "Potensic", "Holy Stone", "hubsan", "Yuneec", "SwellPro",
        "Crazyflie", "Parrot SkyController 4", "Power2000", "P mesh", "lime-123", "lime-123\n", "lime-",
        "lime-١٢", "Chipolo ONE", "Pebblebee", "moto tag", "Moto Tag", "LOCKLY x", "Lockly", "Kwikset",
        "Helium hotspot", "Fieldy", "Plaud Note", "Plaud NotePin",
        "sps", "tps", "TP357", "TP399x", "TP3٣5", "TP34", "GVH5075", "GVH5١٢٣", "Govee_H5177", "Aranet4 1",
        "ATC_A1B2C3", "ATC_a1b2c3", "ATC_A1B2C3\n", "Ruuvi 1A2B", "Ruuvi 1A2B3", "sps\n", "sps\nx",
        "Feniex 4200", "70mai Dash", "BlackVue", "OBDII", "OBD BLE", "OBD2", "OBD2x", "Galaxy Buds2",
        "Buds FE", "soundcore", "Galaxy Watch", "WHOOP", "Hume", "[AV] Soundbar", "[TV] Samsung",
        "My QLED", "The Frame", "Crystal UHD", "UN55CU7000", "CU8000", "CU9000", "ET-2850 Series",
        "ET- Series", "ET-x Series\n", "ET-\nx Series", "U6-Lite", "UXG", "MJ_HT_V1", "LYWSD03MMC",
        "LYWSD02", "MHO-C401", "LAP-V201S", "Core300S", "MELK-OA", "NEEWER", "Platco", "SleepTracker",
        "Cardo", "Cardo\n", "Cardo x", "FREECOM 4", "TOZO", "ELK-BLEDO", "GLI1050", "GR-AC_1",
        "LG S77S", "[LG_MicrowaveOven]", "[LG_Oven]", "[LG_Refrigerator]", "[LG_Wall-Mount A/C]",
        "[LG_Washer]", "[LG_Window A/C]", "[LG_Dryer]", "LG_Speaker", "GM_PEPS", "Mazda3_SPL",
        "Mazda_SPL", "Mazda_SPL\n", "Mazda_SPLx", "ClearSky Smart Fleet", "ROVE", "ROVE R2", "ROVEr",
        "ROVE1", "ROVEé", "Mentra_Live", "XyBLE_1", "Even G2_1", "Solos", "AIRGO", "AİrGo", "aırgo",
        "xreal", "Nreal", "inmo", "Rokid", "Echo Frames", "monocle", "RNode 1A2b", "RNode 1A2", "Burris_BTH",
        "Nighthunter X", "Nighthunter-", "Nighthunter", "STEINER Thermal Handheld", "Steiner LRF",
        "LRF X", "LRF1535", "WirelessONE-1", "DL-0123456789", "DL-012345678", "DL-0123456789\n",
        "DL-01234567890", "DEI-1", "LCIRemote", "ArrowQ", "Kia ", "AABL", "SmartSolar ", "SmartShunt ",
        "Cerbo GX ", "BlueParrott", "No Connect TB 1", "OontZ", "ST-NIMBUS", "My AMBEO Soundbar", "DREO",
        "ALPHA HWR", "LEDnetWF", "LHB-1", "PrepWizard", "Pura-1", "PCar-1", "Rinnai 1", "TM5040 1", "Kuna",
        "VIVINT-HUB-1", "DBC350_1", "HALIBUT2-1", "iTAG", "itag", "iTAG\n", "ResMed 11", "PORKCHOP",
        "PORKCHOP\n", "PORKCHOPx", "M5PORKCHOP",
        "My iPhone", "android", "Pixel 8", "Galaxy S24", "Galaxy Z", "iPad", "Tab S9", "tablet",
        "MacBook Air", "ThinkPad", "XPS 13", "laptop", "iMac", "Mac mini", "Mac Pro", "desktop", "watch",
        "Band 8", "Mi Band", "AirPods", "buds", "earbuds", "headphone", "HomePod", "Echo Dot", "speaker",
        "Living TV", "Roku", "Firestick", "Chromecast", "car", "vehicle", "Model 3", "Model Y", "Model S",
        "TPMS", "Ford", "Lincoln", "Honda", "Acura", "Hyundai", "Genesis", "Toyota", "Lexus", "Nissan",
        "Infiniti", "Subaru", "BMW", "Volkswagen", "Porsche", "Jaguar", "Land Rover", "Range Rover", "BYD",
        "LaCrosse-TX141", "La Crosse", "Bresser-5in1", "Auriol", "FineOffset", "Fine Offset", "Oregon-THGR",
        "Oregon Scientific", "Nexus-TH", "WH1080", "WH31", "WH51", "WH65", "WH80", "WH90", "WH45", "WS80",
        "WS90", "Somfy", "Nice-Flor", "Dickert", "Proflame", "Instat", "Watts-Vision", "Honeywell-ActivLink",
        "ELRO-DB", "Chuango", "Cavius", "HCS200", "HCS300", "KeeLoq", "Secplus", "Wireless-MBus", "M-Bus",
        "ERT-SCM", "SCMplus", "IDM", "NETIDM", "Neptune-R900", "Badger-ORION", "Mueller-HotRod",
        "AradMsMeter", "Flowis", "LandisGyr-GS", "IKEA-Sparsnas", "Efergy", "CurrentCost", "emonTx",
        "ESA-x000", "ELV-EM1000", "ESIC-EMT7110", "Clipsal-CMR113", "Blueline-PowerCost", "GEO-minim",
        "Revolt-1", "revolt", "İMAC", "ǅ",
    ]
    for n in names:
        case(name=n)
    case(name="UVC G4 Instant", device_class=0x0200)
    case(name="nothing here", device_class=0x0200)
    case(name="", device_class=0x0100, vendor="Apple")
    case(name="", service_uuids=[])

    # Vendor patterns, the randomized-address rule for Apple, and the final mDNS fallback.
    for v in [p for p, _ in cls.VENDOR_PATTERNS] + ["APPLE INC.", "Nothing Technology", "Bosch", ""]:
        case(vendor=v)
    for mac in ("5A:11:22:33:44:55", "58:11:22:33:44:55", "zz:11", "-3:11", "7:", " 6 :x", "", "0x2:1",
                "1_2:3", "460649E9-2306-1FF2-1272-A8D9B9D9143D", "١٢:00", "fffffffffffffffffff6:1"):
        case(vendor="Apple Inc.", mac=mac)
        case(vendor="Apple Inc. Samsung Electronics", mac=mac)
    case(vendor="Apple Inc.", mac="5A:11:22:33:44:55", service_uuids=["_airplay._tcp"])
    case(vendor="Unknown", service_uuids=["_smb._tcp"], name="nothing")
    return rows


def main() -> int:
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    root, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    assert_offline()
    sys.path.insert(0, str(root))
    from bluewatch import advdecode, classifier, fastpair_models, rpa  # noqa: E402  (frozen 2.1 code)

    out.mkdir(parents=True, exist_ok=True)
    pkg = root / "bluewatch"
    write(out, "rpa", export_rpa(rpa, random.Random(SEED)))
    write(out, "advdecode",
          export_advdecode(advdecode, (pkg / "advdecode.py").read_text(), random.Random(SEED + 1))
          + export_advdecode_targeted(advdecode, random.Random(SEED + 3)))
    write(out, "classifier",
          export_classifier(classifier, (pkg / "classifier.py").read_text(), random.Random(SEED + 2))
          + export_classifier_targeted(classifier, fastpair_models, random.Random(SEED + 4)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
