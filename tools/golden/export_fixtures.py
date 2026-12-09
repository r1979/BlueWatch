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
    return 0


if __name__ == "__main__":
    sys.exit(main())
