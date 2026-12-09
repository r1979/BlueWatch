"""Export device-store scenarios from Python 2.1 (`db.upsert_device`) as golden fixtures.

Usage: export_store.py ROOT OUT_DIR

Each scenario runs a seeded sequence of observations against a fresh 2.1 database with
the clock frozen (TZ=UTC, so 2.1's naive local times are UTC). After every step the
device is read back with `db.get_device` and the fields the port keeps are recorded.
Payloads are drawn from the decoder corpora already exported (classifier, advdecode),
so the scenarios exercise names, vendors, live states and identity linking.

Run through run_sandboxed.sh: no network, `python -I`.
"""
from __future__ import annotations

import asyncio
import dataclasses
import json
import os
import random
import sys
import tempfile
import types
import time
from datetime import datetime
from pathlib import Path

os.environ["TZ"] = "UTC"
time.tzset()

ROOT = Path(sys.argv[1]).resolve()
OUT = Path(sys.argv[2]).resolve()
sys.path.insert(0, str(ROOT))

SEED = 0xB1E5_70E
SCENARIOS = 120
START_MS = 1_780_000_000_000  # 2026-05-28, a fixed instant


def load_pool() -> dict[str, list]:
    """Advertisement fragments harvested from the decoder corpora."""
    pool: dict[str, list] = {"mfg": [], "svc": [], "uuids": [], "names": [], "vendors": []}

    def mfg(d):
        return [[int(k, 16), v] for k, v in (d or {}).items()]

    def svc(d):
        return [[k, v] for k, v in (d or {}).items()]

    for line in (ROOT / "tests/golden/classifier.jsonl").read_text().splitlines():
        case = json.loads(line)
        inp = case["input"]
        if inp.get("manufacturer_data"):
            pool["mfg"].append(mfg(inp["manufacturer_data"]))
        if inp.get("service_data"):
            pool["svc"].append(svc(inp["service_data"]))
        if inp.get("service_uuids"):
            pool["uuids"].append(list(inp["service_uuids"]))
        if case["fn"] == "classify_device_detail":
            if inp.get("name"):
                pool["names"].append(inp["name"])
            if inp.get("vendor"):
                pool["vendors"].append(inp["vendor"])
    for line in (ROOT / "tests/golden/advdecode.jsonl").read_text().splitlines():
        inp = json.loads(line)["input"]
        if inp.get("manufacturer_data"):
            pool["mfg"].append(mfg(inp["manufacturer_data"]))
        if inp.get("service_data"):
            pool["svc"].append(svc(inp["service_data"]))
    for line in (ROOT / "tests/golden/fastpair.jsonl").read_text().splitlines():
        case = json.loads(line)
        if case["fn"] in ("decode_fastpair_battery", "identify_fastpair_device") and case["output"]:
            pool["svc"].append(svc(case["input"]["service_data"]))
    for k in pool:
        # Stable, de-duplicated, small enough to keep scenarios varied but repeatable.
        seen, out = set(), []
        for v in pool[k]:
            key = json.dumps(v, sort_keys=True)
            if key not in seen:
                seen.add(key)
                out.append(v)
        pool[k] = out
    return pool


def rpa_for(irk: bytes, rng: random.Random) -> str:
    from bluewatch import rpa

    prand = bytes([0x40 | rng.randrange(0x40), rng.randrange(256), rng.randrange(256)])
    h = rpa._bt_ah(irk, prand)
    return ":".join(f"{b:02X}" for b in prand + h)


def random_mac(rng: random.Random, randomized: bool) -> str:
    b = [rng.randrange(256) for _ in range(6)]
    b[0] = (b[0] | 0x40) if randomized else (b[0] & 0x3C)  # 0x40: random; clear for public
    if randomized:
        b[0] |= 0xC0 if rng.random() < 0.3 else 0x40
    return ":".join(f"{x:02X}" for x in b)


class Clock:
    now = datetime.fromtimestamp(START_MS / 1000)


def frozen_datetime():
    class Frozen(datetime):
        @classmethod
        def now(cls, tz=None):  # noqa: ARG003 - 2.1 never passes tz
            return Clock.now

    return Frozen


class FirstSeenSet(set):
    """`set` that iterates in first-inserted order when built from an iterable.

    2.1 merges service UUIDs through `set()`, so the stored order, and with it the
    classification, depends on the hash seed. The port keeps first-heard order (plan §11 D5);
    pinning 2.1 to that order makes its answers comparable and the corpus reproducible.
    """

    def __init__(self, items=()):
        order = list(dict.fromkeys(items))
        super().__init__(order)
        self._order = order

    def __iter__(self):
        if len(self._order) == len(self):
            return iter(self._order)
        return super().__iter__()


def to_ms(dt) -> int | None:
    if dt is None:
        return None
    return round(dt.timestamp() * 1000)


def snapshot(dev, ident_names: dict[int, str]) -> dict:
    def live(v):
        return v if v else None

    return {
        "vendor": dev.vendor,
        "friendly_name": dev.friendly_name,
        "radio": dev.bt_type,
        "auto_type": dev.auto_type,
        "auto_confidence": dev.auto_confidence,
        "first_seen_ms": to_ms(dev.first_seen),
        "last_seen_ms": to_ms(dev.last_seen),
        "total_sightings": dev.total_sightings,
        "service_uuids": list(dev.service_uuids or []),
        "manufacturer_data": [[int(k), v.hex()] for k, v in (dev.manufacturer_data or {}).items()],
        "service_data": [[k, v.hex()] for k, v in (dev.service_data or {}).items()],
        "device_class": dev.device_class,
        "appearance": dev.appearance,
        "name_conflict_ms": to_ms(dev.name_conflict_at),
        "name_conflict_name": dev.name_conflict_name,
        "identity": ident_names.get(dev.identity_id) if dev.identity_id else None,
        "identity_link_method": dev.identity_link_method,
        # 2.1 counts the NULL identity as 0 addresses; without an identity there is no count.
        "identity_mac_count": dev.identity_mac_count if dev.identity_id else None,
        "live": {
            "apple_activity": live(dev.apple_activity),
            "samsung_status": live(dev.samsung_status),
            "fastpair_battery": live(dev.fastpair_battery),
            "drone": live(dev.drone_state),
            "rf": live(dev.rf_state),
            "dult": live(dev.dult_state),
            "adv": live(dev.adv_state),
        },
    }


async def run_scenario(db, n: int, pool: dict, rng: random.Random) -> dict:
    import aiosqlite

    irks = []
    for i in range(rng.randrange(3)):
        irks.append([f"key{i}", bytes(rng.randrange(256) for _ in range(16)).hex()])
    for label, hexkey in irks:
        await db.add_irk_key(label, hexkey)
    vendor_map = []
    for _ in range(rng.randrange(3)):
        vendor_map.append([rng.choice(pool["names"]), rng.choice(pool["vendors"])])
    async with aiosqlite.connect(db.DB_PATH) as c:
        for name, vendor in vendor_map:
            await c.execute(
                "INSERT INTO name_vendor_map (name, vendor) VALUES (?, ?) "
                "ON CONFLICT(name) DO UPDATE SET vendor = excluded.vendor",
                (name, vendor),
            )
        await c.commit()

    # A small cast of addresses, so updates, conflicts and rotations happen.
    macs = [random_mac(rng, rng.random() < 0.7) for _ in range(rng.randrange(2, 7))]
    for label, hexkey in irks:
        for _ in range(rng.randrange(1, 3)):
            macs.append(rpa_for(bytes.fromhex(hexkey), rng))
    shared_name = rng.choice(pool["names"])
    shape = {
        "mfg": rng.choice(pool["mfg"]),
        "svc": rng.choice(pool["svc"]),
        "uuids": rng.choice(pool["uuids"]),
        "appearance": rng.choice([None, 64, 192]),
        "rssi": rng.randrange(-90, -40),
    }

    steps = []
    t = START_MS + n * 86_400_000
    for _ in range(rng.randrange(4, 18)):
        rotate = rng.random() < 0.2
        if rotate:
            # A nameless address rotation: same advertisement shape, new random address,
            # inside the 10 s - 20 min handover window.
            t += rng.choice([15_000, 60_000, 300_000, 900_000])
        else:
            t += rng.choice([1_000, 5_000, 15_000, 60_000, 300_000, 1_500_000, 4_000_000])
        Clock.now = datetime.fromtimestamp(t / 1000)
        if rotate:
            macs.append(random_mac(rng, True))
            mac = macs[-1]
        elif rng.random() < 0.15:
            macs.append(random_mac(rng, True))
            mac = macs[-1]
        else:
            mac = rng.choice(macs)
        same_shape = rotate or rng.random() < 0.3
        obs = {
            "address": mac,
            "vendor": rng.choice(pool["vendors"]) if rng.random() < 0.2 else None,
            "name": (shared_name if rng.random() < 0.5 else rng.choice(pool["names"]))
            if rng.random() < 0.35 and not rotate else None,
            "rssi": (shape["rssi"] + rng.randrange(-6, 7) if same_shape else rng.randrange(-100, -30))
            if rng.random() < 0.9 else None,
            "service_uuids": (shape["uuids"] if same_shape else rng.choice(pool["uuids"]))
            if rotate or rng.random() < 0.4 else [],
            "radio": rng.choice(["ble", "ble", "ble", "classic"]),
            "device_class": rng.choice([None, None, 0x240404, 0x5a020c, 0]),
            "manufacturer_data": (shape["mfg"] if same_shape else rng.choice(pool["mfg"]))
            if rotate or rng.random() < 0.6 else [],
            "service_data": (shape["svc"] if same_shape else rng.choice(pool["svc"]))
            if rotate or rng.random() < 0.4 else [],
            "appearance": shape["appearance"] if same_shape
            else rng.choice([None, None, None, 64, 192, 961]),
            "rf_state": None,
        }
        if rng.random() < 0.05 and not rotate:
            obs["radio"] = "rf"
            obs["rf_state"] = {"model": rng.choice(["Acurite-Tower", "LaCrosse-TX141THBv2"]),
                               "temperature_C": rng.randrange(-200, 400) / 10,
                               "battery_ok": rng.choice([0, 1])}
        if rng.random() < 0.1 and not rotate:
            obs["service_uuids"] = obs["service_uuids"] + ["ble-sig:malformed"]
        _, is_new = await db.upsert_device(
            obs["address"],
            vendor=obs["vendor"],
            friendly_name=obs["name"],
            rssi=obs["rssi"],
            service_uuids=list(obs["service_uuids"]) or None,
            bt_type=obs["radio"],
            device_class=obs["device_class"],
            manufacturer_data={k: bytes.fromhex(v) for k, v in obs["manufacturer_data"]} or None,
            service_data={k: bytes.fromhex(v) for k, v in obs["service_data"]} or None,
            appearance=obs["appearance"],
            rf_state=obs["rf_state"],
        )
        async with aiosqlite.connect(db.DB_PATH) as c:
            async with c.execute("SELECT id, name FROM identities") as cur:
                ident_names = dict(await cur.fetchall())
        # 2.1 returns the row read before the type refresh; read it back (plan §11 D6).
        dev = await db.get_device(mac)
        steps.append({"t": t, "obs": obs, "is_new": is_new, "device": snapshot(dev, ident_names)})
    return {"scenario": n, "irks": irks, "vendor_map": vendor_map, "steps": steps}


EDIT_SCENARIOS = 80
TYPES = ["phone", "audio", "watch", "tracker", "smart", "my-custom-type"]


def edit_snapshot(dev) -> dict | None:
    if dev is None:
        return None
    return {
        "vendor": dev.vendor,
        "friendly_name": dev.friendly_name,
        "device_type": dev.device_type,
        "manual_confidence": dev.manual_confidence,
        "ignored": dev.ignored,
        "watched": dev.watched,
        "notes": dev.notes,
        "new_device_notified": dev.new_device_notified,
        "notify_arrive": dev.notify_arrive,
        "notify_arrive_expires_ms": to_ms(dev.notify_arrive_expires_at),
        "notify_depart": dev.notify_depart,
        "notify_depart_expires_ms": to_ms(dev.notify_depart_expires_at),
        "identity_link_method": dev.identity_link_method,
        "identity_mac_count": dev.identity_mac_count if dev.identity_id else None,
        "total_sightings": dev.total_sightings,
        "last_seen_ms": to_ms(dev.last_seen),
    }


async def run_edit_scenario(db, n: int, pool: dict, rng: random.Random) -> dict:
    """Upserts interleaved with every operator setter, merge, unmerge and forget."""
    import aiosqlite

    macs = [random_mac(rng, rng.random() < 0.5) for _ in range(rng.randrange(3, 8))]
    names = [rng.choice(pool["names"]) for _ in range(3)]
    steps = []
    t = START_MS + n * 86_400_000
    for _ in range(rng.randrange(8, 30)):
        t += rng.choice([1_000, 60_000, 3_600_000, 86_400_000, 10 * 86_400_000])
        Clock.now = datetime.fromtimestamp(t / 1000)
        mac = rng.choice(macs)
        op = rng.choice(["upsert"] * 6 + [
            "set_friendly_name", "set_ignored", "set_watched", "set_device_type",
            "set_device_confidence", "set_device_vendor", "set_device_notes",
            "mark_new_device_notified", "set_device_notify", "merge", "unmerge", "forget",
        ])
        step = {"t": t, "op": op, "address": mac}
        if op == "upsert":
            name = rng.choice(names) if rng.random() < 0.4 else None
            mfg = rng.choice(pool["mfg"]) if rng.random() < 0.5 else []
            step["name"] = name
            step["manufacturer_data"] = mfg
            await db.upsert_device(mac, friendly_name=name, rssi=-60,
                                   manufacturer_data={k: bytes.fromhex(v) for k, v in mfg} or None)
        elif op == "set_friendly_name":
            step["value"] = rng.choice(names)
            await db.set_friendly_name(mac, step["value"])
        elif op in ("set_ignored", "set_watched"):
            step["value"] = rng.random() < 0.5
            await getattr(db, op)(mac, step["value"])
        elif op == "set_device_type":
            step["value"] = rng.choice(TYPES)
            await db.set_device_type(mac, step["value"])
        elif op == "set_device_confidence":
            step["value"] = rng.choice([None, "low", "medium", "high"])
            await db.set_device_confidence(mac, step["value"])
        elif op == "set_device_vendor":
            # 2.1 stores a blank vendor as ""; the port clears it (plan §11 D9): not drawn.
            step["value"] = rng.choice(pool["vendors"]) if rng.random() < 0.8 else None
            await db.set_device_vendor(mac, step["value"])
        elif op == "set_device_notes":
            step["value"] = rng.choice([None, "", "parked outside", "neighbour's"])
            await db.set_device_notes(mac, step["value"])
        elif op == "mark_new_device_notified":
            await db.mark_new_device_notified(mac)
        elif op == "set_device_notify":
            if rng.random() < 0.2:
                mac = step["address"] = random_mac(rng, False)  # not heard yet
                macs.append(mac)
            step["event"] = rng.choice(["arrive", "depart"])
            step["mode"] = rng.choice([None, "off", "always", "temp"])
            step["hours"] = rng.choice([1, 6, 24]) if step["mode"] == "temp" else None
            await db.set_device_notify(mac, step["event"], step["mode"], step["hours"])
        elif op == "merge":
            group = rng.sample(macs, rng.randrange(1, min(4, len(macs)) + 1))
            step["addresses"] = group
            step["name"] = rng.choice(names + ["Merged by hand"])
            await db.merge_devices_into_identity(group, step["name"])
            # 2.1 leaves the old link method on a hand merge; the port clears it (§11 D8).
            async with aiosqlite.connect(db.DB_PATH) as c:
                await c.executemany(
                    "UPDATE devices SET identity_link_method = NULL WHERE mac = ?", [(m,) for m in group])
                await c.commit()
        elif op == "unmerge":
            await db.unmerge_device(mac)
            async with aiosqlite.connect(db.DB_PATH) as c:
                await c.execute("UPDATE devices SET identity_link_method = NULL WHERE mac = ?", (mac,))
                await c.commit()
        elif op == "forget":
            step["days"] = rng.choice([0, 1, 7, 30])
            step["result"] = await db.forget_inactive_devices(step["days"])
        async with aiosqlite.connect(db.DB_PATH) as c:
            async with c.execute("SELECT name, vendor FROM name_vendor_map ORDER BY name") as cur:
                step["vendor_map"] = [list(r) for r in await cur.fetchall()]
            async with c.execute("SELECT count(*) FROM hourly_seen") as cur:
                step["hourly_rows"] = (await cur.fetchone())[0]
        step["devices"] = {m: edit_snapshot(await db.get_device(m)) for m in sorted(set(macs))}
        steps.append(step)
    return {"scenario": n, "steps": steps}


SIGHTING_SCENARIOS = 60


def iso_ms(s: str) -> int:
    return to_ms(datetime.fromisoformat(s))


async def run_sighting_scenario(db, n: int, rng: random.Random) -> dict:
    """Sightings over days, with every per-device query and both prunes checked in turn.

    Queries run half a second after a whole second, so no stored sighting (all on whole
    seconds) sits exactly on a cutoff: 2.1 compares cutoffs strictly, the bucket API
    takes inclusive starts.
    """
    macs = [random_mac(rng, rng.random() < 0.5) for _ in range(rng.randrange(2, 6))]
    steps = []
    t = START_MS + n * 86_400_000
    for _ in range(rng.randrange(20, 60)):
        t += rng.choice([1_000, 30_000, 600_000, 3_600_000, 5 * 3_600_000, 86_400_000, 9 * 86_400_000])
        Clock.now = datetime.fromtimestamp(t / 1000)
        mac = rng.choice(macs)
        op = rng.choice(["upsert"] * 8 + ["query", "query", "cleanup", "prune"])
        step = {"t": t, "op": op, "address": mac}
        if op == "upsert":
            step["rssi"] = rng.randrange(-100, -20) if rng.random() < 0.85 else None
            await db.upsert_device(mac, rssi=step["rssi"])
        elif op == "cleanup":
            step["days"] = rng.choice([1, 3, 30])
            step["result"] = await db.cleanup_old_sightings(step["days"])
        elif op == "prune":
            step["days"] = rng.choice([0, 1, 7])
            step["min_sightings"] = rng.choice([0, 2, 5])
            if rng.random() < 0.3:
                await db.set_watched(mac, True)
                step["watched"] = True
            step["result"] = await db.prune_stale_devices(step["days"], step["min_sightings"])
        else:
            q = t + 500
            Clock.now = datetime.fromtimestamp(q / 1000)
            step["t"] = q
            step["days"] = rng.choice([1, 7, 30])
            step["minutes"] = rng.choice([1, 15, 120])
            sightings = await db.get_sightings(mac, step["days"])
            step["sightings"] = [[to_ms(x.timestamp), x.rssi] for x in sightings]
            step["rssi_history"] = [[iso_ms(x["timestamp"]), x["rssi"]]
                                    for x in await db.get_rssi_history(mac, step["days"])]
            step["recent"] = [[iso_ms(x["timestamp"]), x["rssi"]]
                              for x in await db.get_recent_sightings(mac, step["minutes"])]
            step["hourly"] = sorted([h, c] for h, c in (await db.get_hourly_distribution(mac, step["days"])).items())
            step["weekday"] = sorted([d, c] for d, c in (await db.get_daily_distribution(mac, step["days"])).items())
            step["daily"] = [[x["date"], x["count"], x["avg_rssi"]]
                             for x in await db.get_daily_sightings(mac, step["days"])]
            step["last_rssi"] = await db.get_last_rssi(mac)
            step["export_days"] = step["days"] if rng.random() < 0.5 else None
            export = await db.get_sightings_for_export(sorted(set(macs)), step["export_days"])
            step["export"] = [[x["mac"], iso_ms(x["timestamp"]), x["rssi"]] for x in export]
            oldest = await db.get_oldest_sighting_time()
            step["oldest"] = to_ms(oldest)
            step["last_seen"] = sorted([m, to_ms(v)] for m, v in (await db.get_last_seen_map()).items())
        steps.append(step)
    return {"scenario": n, "addresses": sorted(set(macs)), "steps": steps}


LIST_SCENARIOS = 60
FILTERS = ["all", "watched", "phone", "laptop", "audio", "smart", "unknown"]
SORTS = ["class", "mac", "vendor", "identifier", "sightings", "last_seen", "first_seen", "rssi", "group"]


def search_text(rng: random.Random, words: list[str]) -> str:
    """A fragment of a name, vendor or address, without LIKE wildcards (plan §11 D10)."""
    w = rng.choice(words).replace("%", "").replace("_", "")
    if not w:
        return "a"
    i = rng.randrange(len(w))
    return w[i:i + rng.randrange(1, 5)]


async def run_list_scenario(db, n: int, pool: dict, rng: random.Random) -> dict:
    """A populated database, then every list query with random filters and sorts."""
    groups = [f"group{i}" for i in range(rng.randrange(0, 4))]
    for g in groups:
        await db.create_group(g)
    t = START_MS + n * 86_400_000
    macs = []
    setup = []
    for _ in range(rng.randrange(8, 30)):
        t += rng.choice([1_000, 60_000, 900_000, 3_600_000, 86_400_000])
        Clock.now = datetime.fromtimestamp(t / 1000)
        if not macs or rng.random() < 0.6:
            macs.append(random_mac(rng, rng.random() < 0.4))
        mac = rng.choice(macs)
        obs = {
            "address": mac,
            "vendor": rng.choice(pool["vendors"] + ["Apple, Inc."]) if rng.random() < 0.3 else None,
            "name": rng.choice(pool["names"] + ["Apple Watch"]) if rng.random() < 0.5 else None,
            "rssi": rng.randrange(-100, -30) if rng.random() < 0.8 else None,
            "radio": rng.choice(["ble", "ble", "classic", "lan"]),
            "manufacturer_data": rng.choice(pool["mfg"]) if rng.random() < 0.5 else [],
        }
        await db.upsert_device(mac, vendor=obs["vendor"], friendly_name=obs["name"], rssi=obs["rssi"],
                               bt_type=obs["radio"],
                               manufacturer_data={k: bytes.fromhex(v) for k, v in obs["manufacturer_data"]} or None)
        setup.append({"t": t, "op": "upsert", **obs})
        r = rng.random()
        if r < 0.1:
            await db.set_watched(mac, True)
            setup.append({"op": "watched", "address": mac})
        elif r < 0.17:
            await db.set_ignored(mac, True)
            setup.append({"op": "ignored", "address": mac})
        elif r < 0.27 and groups:
            g = rng.randrange(1, len(groups) + 1)
            await db.set_device_group(mac, g)
            setup.append({"op": "group", "address": mac, "group": g})
        elif r < 0.33:
            ty = rng.choice(["phone", "laptop", "speaker", "unknown"])
            await db.set_device_type(mac, ty)
            setup.append({"op": "type", "address": mac, "value": ty})
        elif r < 0.38 and len(macs) > 1:
            group = rng.sample(macs, 2)
            await db.merge_devices_into_identity(group, "Merged")
            setup.append({"op": "merge", "addresses": group})
        elif r < 0.42:
            await db.set_device_notify(mac, "arrive", "always")
            setup.append({"op": "notify", "address": mac})

    q_now = t + 500
    Clock.now = datetime.fromtimestamp(q_now / 1000)
    words = [m for m in macs] + [w for w in pool["names"][:50]] + ["Apple", "app", "BC:"]
    queries = []
    for _ in range(rng.randrange(10, 25)):
        q = {
            "include_ignored": rng.random() < 0.7,
            "filter": rng.choice(FILTERS) if rng.random() < 0.4 else "all",
            "search": search_text(rng, words) if rng.random() < 0.3 else None,
            "sort": rng.choice(SORTS),
            "direction": rng.choice(["asc", "desc"]),
            "exclude_randomized": rng.random() < 0.3,
            "group_ids": rng.sample(range(1, len(groups) + 1), rng.randrange(len(groups) + 1)) if groups and rng.random() < 0.3 else None,
            "show_all": rng.random() < 0.4,
            "hide_classified": rng.random() < 0.15,
            "hide_grouped": rng.random() < 0.15,
            "active_within_seconds": rng.choice([None] * 6 + [60, 3600, 86400]),
            "first_seen_filter": rng.choice([None] * 6 + ["6h", "24h", "7d", "30d"]),
            "hide_nameless": rng.random() < 0.2,
            "hide_apple": rng.random() < 0.2,
            "page": rng.choice([1, 1, 1, 2, 3]),
            "page_size": rng.choice([1, 5, 50, 50]),
        }
        rename = {"filter": "device_filter", "sort": "sort_column", "direction": "sort_direction"}
        page, total = await db.get_devices_page(**{rename.get(k, k): v for k, v in q.items()})
        q["result"] = [[d.mac, d.last_rssi] for d in page]
        q["total"] = total
        export = await db.get_devices_export(q["include_ignored"], q["filter"], q["search"],
                                             q["sort"], q["direction"], q["exclude_randomized"])
        q["export"] = [d.mac for d in export]
        queries.append(q)

    lists = {
        "all": [d.mac for d in await db.get_all_devices(True)],
        "all_unignored": [d.mac for d in await db.get_all_devices(False)],
        "watched": [d.mac for d in await db.get_watched_devices()],
        "by_group": {str(g): [d.mac for d in await db.get_devices_by_group(g)] for g in range(1, len(groups) + 1)},
        "identity": [d.mac for d in await db.get_identity_members(1)],
        "notify": sorted(d.mac for d in await db.get_devices_with_notify_override()),
    }
    searches = []
    for _ in range(6):
        text = search_text(rng, words) if rng.random() < 0.6 else None
        lo = q_now - rng.choice([3_600_000, 86_400_000, 30 * 86_400_000]) if rng.random() < 0.5 else None
        hi = q_now - rng.choice([0, 60_000, 3_600_000]) if rng.random() < 0.3 else None
        hits = await db.search_devices(
            text, datetime.fromtimestamp(lo / 1000) if lo else None, datetime.fromtimestamp(hi / 1000) if hi else None)
        if lo or hi:
            # 2.1 leaves ties in sighting count unordered (plan §11 D11): pin them to address.
            hits = sorted(hits, key=lambda h: (-h["range_sightings"], h["mac"]))
        searches.append({"text": text, "from": lo, "to": hi, "result": [
            [h["mac"], h["range_sightings"],
             iso_ms(h["range_first"]) if h["range_first"] else None,
             iso_ms(h["range_last"]) if h["range_last"] else None] for h in hits]})
    priority = []
    for types in ([], ["phone"], ["unknown", "speaker", "audio"]):
        minutes = rng.choice([1, 60, 100_000])
        limit = rng.choice([2, 25])
        got = await db.get_priority_devices(tuple(types), minutes=minutes, limit=limit)
        priority.append({"types": types, "minutes": minutes, "limit_used": limit, "result": [d.mac for d in got]})
    return {"scenario": n, "groups": groups, "setup": setup, "now": q_now, "queries": queries,
            "lists": lists, "searches": searches, "priority": priority}


STATS_SCENARIOS = 50


async def run_stats_scenario(db, n: int, pool: dict, rng: random.Random) -> dict:
    """Devices heard over two weeks, then every statistic at a few moments."""
    t = START_MS + n * 86_400_000 + rng.randrange(86_400_000)
    macs = [random_mac(rng, rng.random() < 0.4) for _ in range(rng.randrange(5, 25))]
    setup = []
    for _ in range(rng.randrange(30, 120)):
        t += rng.choice([1_000, 60_000, 600_000, 3_600_000, 4 * 3_600_000, 20 * 3_600_000])
        Clock.now = datetime.fromtimestamp(t / 1000)
        if rng.random() < 0.15:
            macs.append(random_mac(rng, rng.random() < 0.4))
        mac = rng.choice(macs)
        obs = {
            "address": mac,
            "name": rng.choice(pool["names"]) if rng.random() < 0.4 else None,
            "rssi": rng.randrange(-100, -30) if rng.random() < 0.85 else None,
            "manufacturer_data": rng.choice(pool["mfg"]) if rng.random() < 0.4 else [],
        }
        await db.upsert_device(mac, friendly_name=obs["name"], rssi=obs["rssi"],
                               manufacturer_data={k: bytes.fromhex(v) for k, v in obs["manufacturer_data"]} or None)
        setup.append({"t": t, "op": "upsert", **obs})
        r = rng.random()
        if r < 0.05:
            await db.set_watched(mac, True)
            setup.append({"op": "watched", "address": mac})
        elif r < 0.1:
            await db.set_ignored(mac, True)
            setup.append({"op": "ignored", "address": mac})
        elif r < 0.15:
            ty = rng.choice(["phone", "laptop", "speaker", "smart", "unknown"])
            await db.set_device_type(mac, ty)
            setup.append({"op": "type", "address": mac, "value": ty})
        elif r < 0.18 and len(macs) > 1:
            group = rng.sample(macs, 2)
            await db.merge_devices_into_identity(group, "Merged")
            setup.append({"op": "merge", "addresses": group})
    checks = []
    for _ in range(3):
        q = t + rng.choice([500, 1_800_500, 7_200_500])
        Clock.now = datetime.fromtimestamp(q / 1000)
        window = rng.choice([60, 900, 86_400])
        limit = rng.choice([1, 5])
        days = rng.choice([1, 7, 14])
        top = sorted(set(macs))[:4]
        usual = rng.choice([3, 7])
        ring = await db.get_day_ring(top, usual_days=usual, now=Clock.now)
        target = rng.choice(macs)
        profile_days = rng.choice([3, 30])
        profile = await db.get_device_day_profile(target, days=profile_days, now=Clock.now)
        checks.append({
            "t": q,
            "dashboard": [await db._compute_dashboard_stats(True), await db._compute_dashboard_stats(False)],
            "global": [await db.get_global_stats(True), await db.get_global_stats(False)],
            "window": window, "limit": limit,
            "live": await db.get_live_stats(window, limit),
            "profile_days": days,
            "hourly_profile": await db.get_hourly_profile(days),
            "ring_addresses": top,
            "ring_usual_days": usual,
            "ring": {"hours": [{k: h[k] for k in ("h", "today", "usual", "new")} for h in ring["hours"]],
                     "presence": ring["presence"]},
            "day_profile_address": target,
            "day_profile_days": profile_days,
            "day_profile": {"first_day": profile["first_day"], "addresses": profile["addresses"],
                            "hours": [{k: h[k] for k in ("present", "rssi", "lo", "hi", "sightings")}
                                      for h in profile["hours"]]},
        })
    return {"scenario": n, "setup": setup, "checks": checks}


GROUP_SCENARIOS = 60


async def run_group_scenario(db, n: int, rng: random.Random) -> dict:
    """Group create, update (re-parent) and delete, with devices filed in them.

    Only one level of nesting is drawn: 2.1 does not check it, the port refuses deeper
    trees (plan §11 D12).
    """
    macs = [random_mac(rng, False) for _ in range(4)]
    for i, m in enumerate(macs):
        Clock.now = datetime.fromtimestamp((START_MS + i * 1000) / 1000)
        await db.upsert_device(m)
    steps = []
    for _ in range(rng.randrange(5, 20)):
        groups = await db.get_groups()
        tops = [g.id for g in groups if g.parent_id is None]
        parents_with_children = {g.parent_id for g in groups if g.parent_id is not None}
        op = rng.choice(["create", "create", "update", "delete", "file"]) if groups else "create"
        step = {"op": op}
        if op == "create":
            step["name"] = f"g{rng.randrange(1000)}"
            if step["name"] in {g.name for g in groups}:
                continue
            step["color"] = rng.choice(["#3b82f6", "#ff0000"])
            step["icon"] = rng.choice(["📁", "🚗"])
            step["parent_id"] = rng.choice(tops) if tops and rng.random() < 0.4 else None
            await db.create_group(step["name"], step["color"], step["icon"], step["parent_id"])
        elif op == "update":
            g = rng.choice(groups)
            options = [None] + ([] if g.id in parents_with_children else [t for t in tops if t != g.id])
            step.update({"id": g.id, "name": g.name + "x", "color": "#00ff00", "icon": g.icon,
                         "parent_id": rng.choice(options)})
            await db.update_group(g.id, step["name"], step["color"], step["icon"], step["parent_id"])
        elif op == "delete":
            step["id"] = rng.choice(groups).id
            await db.delete_group(step["id"])
        else:
            step["address"] = rng.choice(macs)
            step["id"] = rng.choice(groups).id
            await db.set_device_group(step["address"], step["id"])
        step["groups"] = [[g.id, g.name, g.color, g.icon, g.parent_id] for g in await db.get_groups()]
        step["filed"] = [[m, (await db.get_device(m)).group_id] for m in macs]
        steps.append(step)
    return {"scenario": n, "addresses": macs, "steps": steps}


ALERT_SCENARIOS = 60
ALERT_TYPES = ["drone", "flipper", "attack", "tracker", "phone"]


def alert_json(a: dict) -> list:
    return [a["id"], a["mac"], a.get("reason"), iso_ms(a["first_seen"]), iso_ms(a["last_seen"]),
            a.get("type", a.get("device_type")), a.get("friendly_name"), a.get("vendor")]


async def run_alert_scenario(db, n: int, pool: dict, rng: random.Random) -> dict:
    """Devices heard, retyped, watched and ignored; alerts recorded, dismissed and cleaned
    up; crowd buckets stored and read back."""
    t = START_MS + n * 86_400_000
    start = t
    macs = [random_mac(rng, rng.random() < 0.3) for _ in range(rng.randrange(3, 10))]
    steps = []
    for _ in range(rng.randrange(20, 60)):
        t += rng.choice([1_000, 20_000, 60_000, 400_000, 3_600_000])
        Clock.now = datetime.fromtimestamp(t / 1000)
        mac = rng.choice(macs)
        r = rng.random()
        step = {"t": t}
        if r < 0.45:
            name = rng.choice(pool["names"]) if rng.random() < 0.5 else None
            rssi = rng.randrange(-100, -30)
            await db.upsert_device(mac, friendly_name=name, rssi=rssi)
            step.update({"op": "upsert", "address": mac, "name": name, "rssi": rssi})
        elif r < 0.55:
            ty = rng.choice(ALERT_TYPES + [None])
            await db.set_device_type(mac, ty)
            step.update({"op": "type", "address": mac, "value": ty})
        elif r < 0.62:
            c = rng.choice(["low", "medium", "high", None])
            await db.set_device_confidence(mac, c)
            step.update({"op": "confidence", "address": mac, "value": c})
        elif r < 0.67:
            v = rng.random() < 0.7
            await db.set_watched(mac, v)
            step.update({"op": "watched", "address": mac, "value": v})
        elif r < 0.7:
            v = rng.random() < 0.5
            await db.set_ignored(mac, v)
            step.update({"op": "ignored", "address": mac, "value": v})
        elif r < 0.85:
            types = rng.sample(ALERT_TYPES, rng.choice([0, 2, 3, 4, 5]))
            regap = rng.choice([1, 5, 30])
            active = rng.choice([45, 7200, 86400])
            conf = rng.choice(["low", "medium", "high"])
            created = await db.record_type_alerts(types, regap, active, conf)
            step.update({"op": "record", "types": types, "regap": regap, "active": active,
                         "min_confidence": conf, "created": created})
        elif r < 0.93:
            opened = await db.get_open_type_alerts(50)
            aid = rng.choice(opened)["id"] if opened and rng.random() < 0.7 else None
            count = await db.dismiss_type_alert(aid)
            step.update({"op": "dismiss", "id": aid, "count": count})
        elif r < 0.96:
            days = rng.choice([0, 1])
            Clock.now = datetime.fromtimestamp((t + days * 3_600_000) / 1000)
            count = await db.cleanup_type_alerts(days)
            step.update({"op": "cleanup", "days": days, "count": count})
        else:
            minutes = rng.choice([1, 5, 10])
            b = t - t % (minutes * 60_000)
            counts = {"people": rng.randrange(0, 9), "devices": rng.randrange(0, 20), "addresses": rng.randrange(0, 40)}
            await db.save_crowd_bucket(minutes, datetime.fromtimestamp(b / 1000), counts)
            last = await db.get_last_crowd_bucket(minutes)
            got = await db.get_crowd_buckets(minutes, datetime.fromtimestamp(start / 1000))
            step.update({"op": "crowd", "minutes": minutes, "bucket": b, **counts,
                         "last": iso_ms(last), "buckets": [[iso_ms(g["bucket"]), g["people"], g["devices"],
                                                            g["addresses"]] for g in got]})
        if step.get("op") in ("record", "dismiss", "cleanup"):
            step["open"] = [alert_json(a) for a in await db.get_open_type_alerts(50)]
            step["drones"] = [[a["id"], a["mac"], a["rssi"]] for a in await db.get_open_drone_alerts(20)]
        steps.append(step)
    rows = await db.get_crowd_rows(datetime.fromtimestamp(start / 1000), datetime.fromtimestamp((t + 1000) / 1000))
    return {"scenario": n, "start": start, "steps": steps,
            "crowd_rows": sorted([m, round(ts * 1000), rssi, ty] for m, ts, rssi, ty in rows)}


MESH_SCENARIOS = 50
NETWORKS = ["meshtastic", "meshcore", "aprs"]
MESH_WORDS = ["hello", "Hola", "50%", "a_b", "back\\slash", "net", "QSL", "ÆØÅ", "ping"]


def iso_any(s) -> int | None:
    return None if s is None else iso_ms(str(s))


def mesh_message_row(r: dict) -> list:
    return [r["id"], iso_ms(r["received_at"]), r["network"], r["channel"], r["channel_idx"], r["sender_id"],
            r["sender_name"], r["text"], r["rssi"], r["snr"], r["hops"], r["repeats"], r["path"]]


def mesh_node_row(r: dict) -> list:
    return [r["network"], r["node"], r["name"], r["short_name"], r["role"], r["hw"], r["lat"], r["lon"],
            r["public_key"], iso_any(r["first_seen"]), iso_any(r["last_seen"]), r["packets"], r["rssi"],
            r["best_rssi"], r["snr"], r["hops"], r["min_hops"], r["battery"], r["voltage"], r["ch_util"],
            r["air_util"], r["temp"], r["humidity"], r["uptime"], iso_any(r["telemetry_at"])]


def maybe(rng: random.Random, value, p: float = 0.7):
    return value if rng.random() < p else None


async def mesh_step(db, rng: random.Random, t: int, nodes: list, ids: list) -> dict:
    """One random mesh operation at `t` (a whole minute plus 500 ms)."""
    now = datetime.fromtimestamp(t / 1000)
    net = rng.choice(NETWORKS)
    r = rng.random()
    if r < 0.3:
        m = types.SimpleNamespace(
            received_at=now, network=net, channel=rng.choice(["LongFast", "Public", "#test", "APRS"]),
            channel_idx=rng.randrange(0, 256), sender_id=maybe(rng, rng.choice(nodes)),
            sender_name=maybe(rng, rng.choice(MESH_WORDS)),
            text=" ".join(rng.sample(MESH_WORDS, rng.randrange(1, 4))),
            rssi=maybe(rng, float(rng.randrange(-130, -40))), snr=maybe(rng, rng.randrange(-80, 40) / 4),
            hops=maybe(rng, rng.randrange(0, 7)), path=maybe(rng, "a1,b2", 0.2))
        ids.append(await db.add_mesh_message(m))
        return {"op": "message", "id": ids[-1], **{k: v for k, v in vars(m).items() if k != "received_at"}}
    if r < 0.38 and ids:
        rid = rng.choice(ids)
        await db.count_mesh_repeat(rid)
        return {"op": "repeat", "id": rid}
    if r < 0.5:
        network = maybe(rng, net, 0.4)
        query = maybe(rng, rng.choice(MESH_WORDS + ["l", "%", "_", "\\"]), 0.5)
        before = maybe(rng, rng.choice(ids), 0.3) if ids else None
        limit = rng.choice([0, 3, 200, 5000])
        got = await db.get_mesh_messages(network, query, before, limit)
        since = t - rng.choice([60_000, 3_600_000, 86_400_000])
        counts = await db.get_mesh_counts(datetime.fromtimestamp(since / 1000))
        return {"op": "messages", "network": network, "query": query, "before": before, "limit": limit,
                "got": [mesh_message_row(x) for x in got], "since": since,
                "counts": sorted([k, v["messages"], v["senders"]] for k, v in counts.items())}
    if r < 0.55:
        days = rng.choice([0, 1, 2])
        return {"op": "prune_messages", "days": days, "count": await db.prune_mesh_messages(days)}
    if r < 0.65:
        rows = []
        for node in rng.sample(nodes, rng.randrange(1, min(4, len(nodes) + 1))):
            seen = t - rng.randrange(0, 3) * 86_400_000 - rng.randrange(0, 1000) * 60_000
            tele = {k: maybe(rng, rng.randrange(0, 1000) / 10, 0.4)
                    for k in ("battery", "voltage", "ch_util", "air_util", "temp", "humidity", "uptime")}
            rows.append({"network": net, "node": node, "name": maybe(rng, rng.choice(MESH_WORDS)),
                         "short_name": maybe(rng, "BW"), "role": maybe(rng, "client"), "hw": maybe(rng, "TBEAM", 0.3),
                         "lat": maybe(rng, rng.randrange(-900000, 900000) / 1e4), "lon": maybe(rng, rng.randrange(-1800000, 1800000) / 1e4),
                         "public_key": maybe(rng, "ab" * 32, 0.3), "first_seen": datetime.fromtimestamp((seen - 86_400_000) / 1000).isoformat(),
                         "last_seen": datetime.fromtimestamp(seen / 1000).isoformat(), "packets": rng.randrange(0, 500),
                         "rssi": maybe(rng, float(rng.randrange(-130, -40))), "best_rssi": maybe(rng, -50.0),
                         "snr": maybe(rng, 2.25), "hops": maybe(rng, rng.randrange(0, 7)), "min_hops": maybe(rng, 0),
                         **tele, "telemetry_at": maybe(rng, now.isoformat(), 0.3)})
        await db.save_mesh_nodes(rows)
        limit = rng.choice([2, 5000])
        out = [mesh_node_row(x) for x in await db.get_mesh_nodes(limit)]
        return {"op": "nodes", "rows": [mesh_node_row(x) for x in rows], "limit": limit, "got": out}
    if r < 0.7:
        days = rng.choice([0, 1, 2])
        return {"op": "prune_nodes", "days": days, "count": await db.prune_mesh_nodes(days)}
    if r < 0.77:
        rows = []
        for _ in range(rng.randrange(1, 4)):
            a, b = sorted(rng.sample(nodes + ["me"], 2))
            seen = t - rng.choice([0, 86_400_000, 29 * 86_400_000, 31 * 86_400_000])
            rows.append((net, a, b, rng.randrange(1, 50), datetime.fromtimestamp(seen / 1000).isoformat(), maybe(rng, 1.5)))
        await db.save_mesh_links(rows)
        got = [[x["network"], x["a"], x["b"], x["packets"], iso_ms(x["last_seen"]), x["snr"]] for x in await db.get_mesh_links()]
        return {"op": "links", "rows": [[n, a, b, p, iso_ms(ls), snr] for n, a, b, p, ls, snr in rows], "got": got}
    if r < 0.84:
        tele, pos = [], []
        for node in rng.sample(nodes, rng.randrange(1, 3)):
            at = t - rng.choice([0, 3_600_000, 31 * 86_400_000]) - rng.randrange(0, 60) * 1000
            ts = datetime.fromtimestamp(at / 1000).isoformat()
            tele.append((net, node, ts, *[maybe(rng, rng.randrange(0, 1000) / 10, 0.6) for _ in range(7)]))
            pos.append((net, node, ts, rng.randrange(-900000, 900000) / 1e4, rng.randrange(-1800000, 1800000) / 1e4))
        await db.save_mesh_telemetry(tele)
        await db.save_mesh_positions(pos)
        since = t - rng.choice([3_600_000, 40 * 86_400_000])
        when = datetime.fromtimestamp(since / 1000)
        key = lambda x: [x["ts"], x["network"], x["node"]]
        got_t = [[x["network"], x["node"], iso_ms(x["ts"]), x["battery"], x["voltage"], x["ch_util"], x["air_util"],
                  x["temp"], x["humidity"], x["uptime"]] for x in sorted(await db.get_mesh_telemetry(when), key=key)]
        got_p = [[x["network"], x["node"], iso_ms(x["ts"]), x["lat"], x["lon"]] for x in sorted(await db.get_mesh_positions(when), key=key)]
        return {"op": "telemetry", "telemetry": [[n, node_id, iso_ms(ts), *v] for n, node_id, ts, *v in tele],
                "positions": [[n, node_id, iso_ms(ts), la, lo] for n, node_id, ts, la, lo in pos],
                "since": since, "got_telemetry": got_t, "got_positions": got_p}
    hits, traffic = set(), {}
    for _ in range(rng.randrange(1, 8)):
        minute = (t - rng.choice([0, 60_000, 3_600_000, 5 * 3_600_000, 31 * 86_400_000])) // 60_000 * 60_000
        ts = datetime.fromtimestamp(minute / 1000).isoformat(timespec="minutes")
        hits.add((net, rng.choice(nodes), ts))
        rssi = maybe(rng, float(rng.randrange(-130, -40)))
        traffic[(net, ts)] = (rng.randrange(1, 9), rssi or 0.0, 1 if rssi is not None else 0, rssi, rssi,
                              2.5, 1)
    hits, traffic = sorted(hits), sorted((n, ts, *v) for (n, ts), v in traffic.items())
    await db.save_mesh_activity(hits, traffic)
    since = t - rng.choice([2 * 3_600_000, 86_400_000])
    when = datetime.fromtimestamp(since / 1000)
    act = await db.get_mesh_activity(when)
    node = rng.choice(nodes)
    return {"op": "activity", "hits": [[n, node_id, iso_ms(ts)] for n, node_id, ts in hits],
            "traffic": [[n, iso_ms(ts), *v] for n, ts, *v in traffic], "since": since, "node": [net, node],
            "got_hits": sorted([h["network"], h["node"], to_ms(h["ts"])] for h in act["hits"]),
            "got_traffic": sorted([x["network"], to_ms(x["ts"]), x["packets"], x["rssi_sum"], x["rssi_n"], x["rssi_min"],
                                   x["rssi_max"], x["snr_sum"], x["snr_n"]] for x in act["traffic"]),
            "got_messages": [[to_ms(m["ts"]), m["network"], m["sender_id"]] for m in act["messages"]],
            "hours": sorted(list(x) for x in await db.get_mesh_hours(when)),
            "node_hours": sorted(list(x) for x in await db.get_mesh_hours(when, net, node))}


async def run_mesh_scenario(db, n: int, rng: random.Random) -> dict:
    """Mesh messages, node book, links, telemetry, positions and activity over a few days."""
    t = START_MS + n * 86_400_000 + 500
    nodes = sorted({f"!{rng.randrange(1 << 32):08x}" for _ in range(rng.randrange(3, 7))})
    ids: list = []
    steps = []
    settings_in = {"meshtastic": rng.choice(["", " /dev/ttyUSB0 ", "tcp:" + "h" * 250]),
                   "meshcore": rng.choice(["", "tcp:10.0.0.2"]), "keep_days": rng.choice([0, 7, 99999]),
                   "sniffers": rng.sample(["", " a ", "b", "c", "d", "e"], rng.randrange(0, 6)),
                   "hashtags": rng.sample(["x", "#x", "  ", "#" + "y" * 50, "z"], rng.randrange(0, 5))}
    before = await db.get_mesh_settings()
    await db.set_mesh_settings(**settings_in)
    after = await db.get_mesh_settings()
    for _ in range(rng.randrange(20, 50)):
        t += rng.choice([60_000, 600_000, 3_600_000, 20 * 3_600_000])
        Clock.now = datetime.fromtimestamp(t / 1000)
        step = await mesh_step(db, rng, t, nodes, ids)
        step["t"] = t
        steps.append(step)
    return {"scenario": n, "settings_default": before, "settings_in": settings_in, "settings": after, "steps": steps}


RF_SCENARIOS = 40
RF_FREQS = ["433.92M", "868.3M", "315M", "433.92M + 868.3M"]
RF_KEYS = ["Acurite-Tower:1:42", "Nexus-TH:3:7", "TPMS:abc", "Oregon:9", "x"]
RF_CATS = ["car", "remote", "weather", "other"]


def dec(rng: random.Random, lo: int, hi: int) -> float:
    return rng.randrange(lo * 10, hi * 10) / 10


def rf_values(rng: random.Random) -> dict:
    out = {}
    for name, lo, hi in [("temperature", -30, 45), ("humidity", 0, 100), ("channel", 1, 4), ("rain_mm", 0, 99)]:
        if rng.random() < 0.6:
            out[name] = dec(rng, lo, hi)
    return out


def rf_event_row(e: dict) -> list:
    return [e["freq"], iso_any(e["started"]), iso_any(e["ended"]), e["baseline"], e["peak"], e["delta"],
            e["kind"]]


async def rf_step(db, rng: random.Random, t: int) -> dict:
    """One random sub-GHz operation at `t` (half a second past a whole second)."""
    now = datetime.fromtimestamp(t / 1000)
    since = t - rng.choice([60_000, 900_000, 3_600_000, 86_400_000, 40 * 86_400_000])
    r = rng.random()
    if r < 0.12:
        model, key = maybe(rng, rng.choice(["Acurite", "TPMS", "Nexus"])), maybe(rng, rng.choice(RF_KEYS))
        rssi, raw = maybe(rng, dec(rng, -30, 0)), {"model": model, "id": rng.randrange(256), "t": "é"}
        await db.log_rf_event(model, key, rssi, raw)
        return {"op": "log", "model": model, "key": key, "rssi": rssi, "raw": raw}
    if r < 0.15:
        n = rng.choice([3, 40, 5003])
        for k in range(n):
            await db.log_rf_event("burst", f"b{k}", -float(k % 90), {"k": k})
        return {"op": "burst", "n": n}
    if r < 0.25:
        limit = rng.choice([0, 3, 200, 6000])
        got = await db.get_rf_log(limit)
        return {"op": "log_read", "limit": limit,
                "got": [[x["id"], x["model"], x["device_key"], x["rssi"], x["raw"]] for x in got]}
    if r < 0.38:
        rows = []
        for _ in range(rng.randrange(0, 4)):
            start = t - 500 - (t - 500) % 300_000 - rng.choice([0, 300_000, 3 * 86_400_000, 8 * 86_400_000])
            rows.append([rng.choice(RF_FREQS), start, dec(rng, -110, -50), dec(rng, -100, -20),
                         rng.randrange(0, 600), rng.randrange(0, 40)])
        await db.save_rf_band_rows([(f, {"start": datetime.fromtimestamp(s / 1000), "avg": a, "max": m, "n": n,
                                         "decodes": d}) for f, s, a, m, n, d in rows])
        return {"op": "band", "rows": rows}
    if r < 0.46:
        got = await db.get_rf_band_history(datetime.fromtimestamp(since / 1000))
        got = sorted(([to_ms(x["start"]), x["freq"], x["avg"], x["max"], x["n"], x["decodes"]] for x in got),
                     key=lambda x: (x[0], x[1]))
        return {"op": "band_history", "since": since, "got": got}
    if r < 0.56:
        started = t - rng.choice([0, 60_000, 86_400_000, 29 * 86_400_000])
        ev = {"freq": rng.choice(RF_FREQS), "started": datetime.fromtimestamp(started / 1000),
              "ended": maybe(rng, datetime.fromtimestamp((started + 120_000) / 1000), 0.5),
              "baseline": maybe(rng, dec(rng, -110, -80), 0.9), "peak": maybe(rng, dec(rng, -80, -20), 0.9)}
        await db.save_rf_band_event(ev)
        return {"op": "band_event", "freq": ev["freq"], "started": started, "ended": to_ms(ev["ended"]),
                "baseline": ev["baseline"], "peak": ev["peak"]}
    if r < 0.64:
        limit = rng.choice([0, 2, 30])
        got = sorted((rf_event_row(e) for e in await db.get_rf_band_events(10**6)), key=lambda x: (-x[1], x[0]))
        return {"op": "band_events", "limit": limit, "got": got[:limit]}
    if r < 0.76:
        key, values, rssi = rng.choice(RF_KEYS), rf_values(rng), maybe(rng, dec(rng, -30, 0))
        db._rf_readings_pruned = -1e12
        await db.save_rf_reading(key, values, rssi, now)
        return {"op": "reading", "key": key, "values": values, "rssi": rssi}
    if r < 0.84:
        key = maybe(rng, rng.choice(RF_KEYS), 0.4)
        got = await db.get_rf_readings(datetime.fromtimestamp(since / 1000), key)
        got = sorted(([x["device_key"], to_ms(x["ts"]), x["values"], x["rssi"]] for x in got),
                     key=lambda x: (x[1], x[0]))
        return {"op": "readings", "since": since, "key": key, "got": got}
    if r < 0.94:
        key, cat, info = rng.choice(RF_KEYS), rng.choice(RF_CATS), maybe(rng, rng.choice(["21.5 °C", "ch 2", ""]))
        db._rf_hits_pruned = -1e12
        await db.save_rf_hit(key, cat, info, now)
        return {"op": "hit", "key": key, "cat": cat, "info": info}
    got = await db.get_rf_hits(datetime.fromtimestamp(since / 1000))
    got = sorted(([x["key"], to_ms(x["ts"]), x["cat"], x["info"]] for x in got), key=lambda x: (x[1], x[0]))
    return {"op": "hits", "since": since, "got": got}


async def run_rf_scenario(db, n: int, rng: random.Random) -> dict:
    """Sub-GHz settings, firehose log, band monitor, climate readings and day-ring hits."""
    t = START_MS + n * 86_400_000 + rng.randrange(0, 3_600) * 1000 + 500
    enabled, freqs = await db.get_rtl433_settings()
    default = {"enabled": enabled, "frequencies": freqs, "meters": await db.get_rtl433_meters()}
    settings_in = {"enabled": rng.random() < 0.5, "frequencies": rng.choice(["", "433.92M", "315M,915M"]),
                   "meters": rng.choice(["off", "eu", "na"])}
    await db.set_rtl433_settings(settings_in["enabled"], settings_in["frequencies"])
    await db.set_rtl433_meters(settings_in["meters"])
    enabled, freqs = await db.get_rtl433_settings()
    after = {"enabled": enabled, "frequencies": freqs, "meters": await db.get_rtl433_meters()}
    steps = []
    for _ in range(rng.randrange(30, 70)):
        t += rng.choice([37_000, 37_000, 300_000, 300_000, 900_000, 3_600_000, 2 * 86_400_000, 9 * 86_400_000])
        Clock.now = datetime.fromtimestamp(t / 1000)
        step = await rf_step(db, rng, t)
        step["t"] = t
        steps.append(step)
    return {"scenario": n, "settings_default": default, "settings_in": settings_in, "settings": after,
            "steps": steps}


IMPORT_ZONE = "Europe/Rome"
# 2026-10-24 22:00 UTC: local midnight two hours before the clocks go back (25 Oct 03:00 CEST).
IMPORT_START_MS = 1_792_879_200_000
SETTING_VALUES = {
    "ntfy_topic": ["", "bw-alerts"], "ntfy_enabled": ["0", "1", "yes"], "ntfy_server": ["", "https://n.example"],
    "ntfy_token": ["", "tk_123"], "notify_new_device": ["1"], "type_alert_types": ["", "drone,,flipper", "camera"],
    "watched_absence_minutes": ["45", " 12 ", "-5", "x"], "heartbeat_url": ["", "https://hb.example/x"],
    "heartbeat_interval": ["60", "1.5"], "prune_days": ["+30", "0"], "web_port": ["", "8080", "70000"],
    "min_alert_confidence": ["", "medium", "HIGH"], "watch_names": ["veh\n  \n *cam* \n", ""],
    "trusted_ssids": ["home\nwork\n"], "rf_jam_threshold_db": ["15"], "auth_enabled": ["1"],
    "auth_username": ["admin"], "auth_password_hash": ["abc"], "wigle_api_name": ["AID1"],
    "wigle_api_token": ["", "wt"], "site_token_hash": ["deadbeef"], "sites": ['[{"name": "b"}]'],
    "exclude_list": ["AA:BB:CC\n# x\n"], "mesh_config": ['{"region": "EU", "tx_key": "k1"}', "{bad"],
    "mesh_meshtastic": [" /dev/ttyUSB0 "], "mesh_keep_days": ["7", "x"], "mesh_sniffers": ["a\n\n b \n"],
    "mesh_hashtags": ["x #y  " + "z" * 50], "rtl433_enabled": ["0", "1"], "rtl433_frequencies": ["", "315M"],
    "rtl433_meters": ["eu", "us"], "classifier_version": ["7"], "hourly_seen_backfill": ["1"],
}


def local_ms(s) -> int | None:
    """2.1's naive local time as UTC ms; the repeated hour reads as its first pass (fold=0)."""
    if s is None:
        return None
    try:
        return to_ms(datetime.fromisoformat(str(s)))
    except ValueError:
        return None


def in_order_ms(values) -> list[int | None]:
    """Local times of rows 2.1 wrote in time order, in id order: a time in the repeated hour
    reads as its second pass (fold=1) once the row kept before it is past the first."""
    out, prev = [], None
    for s in values:
        first = local_ms(s)
        if first is not None:
            second = to_ms(datetime.fromisoformat(str(s)).replace(fold=1))
            if second != first and prev is not None and prev > first:
                first = second
            prev = first
        out.append(first)
    return out


def utc_ms(s) -> int | None:
    from datetime import timezone

    if s is None:
        return None
    try:
        return to_ms(datetime.fromisoformat(str(s)).replace(tzinfo=timezone.utc))
    except ValueError:
        return None


async def build_import_source(db, pool: dict, rng: random.Random) -> None:
    """A 2.1 database written by 2.1 itself over the end of summer time, plus rows that a
    long-lived 2.1 database can hold (orphans, unparsable values)."""
    import aiosqlite

    Clock.now = datetime.fromtimestamp(IMPORT_START_MS / 1000)
    # Two HomeKit categories on one device make 2.1's type depend on set order (the hash
    # seed, which `python -I` leaves random); the stored type is copied as is anyway.
    uuids = [u for u in pool["uuids"] if not any(x.startswith("hap-category:") for x in u)]
    for k, vals in SETTING_VALUES.items():
        if rng.random() < 0.85:
            await db.set_setting(k, rng.choice(vals))
    top = await db.create_group("Cars", "#ff0000", "🚗")
    sub = await db.create_group("Mine", parent_id=top.id)
    await db.create_group("Deep", parent_id=sub.id)
    irks = [bytes(rng.randrange(256) for _ in range(16)).hex() for _ in range(2)]
    for i, k in enumerate(irks):
        await db.add_irk_key(f"key{i}", k)
    await db.add_custom_type("my-type", "🛰", "Satellite")
    macs = [random_mac(rng, rng.random() < 0.6) for _ in range(12)] + [rpa_for(bytes.fromhex(irks[0]), rng)]
    ear = await db.create_ear("garden", "h" * 64, "abcd")
    nodes = sorted({f"!{rng.randrange(1 << 32):08x}" for _ in range(5)})
    ids: list = []
    t = IMPORT_START_MS + 500
    for _ in range(600):
        t += rng.choice([20_000, 60_000, 300_000, 600_000, 1_800_000])
        Clock.now = datetime.fromtimestamp(t / 1000)
        r = rng.random()
        mac = rng.choice(macs)
        if r < 0.55:
            rf_state = {"model": "Acurite-Tower", "temperature_C": rng.randrange(-50, 300) / 10} \
                if rng.random() < 0.05 else None
            await db.upsert_device(
                mac, vendor=rng.choice(pool["vendors"]) if rng.random() < 0.1 else None,
                friendly_name=rng.choice(pool["names"]) if rng.random() < 0.3 else None,
                rssi=rng.randrange(-95, -35) if rng.random() < 0.9 else None,
                service_uuids=rng.choice(uuids) + (["ble-sig:malformed"] if rng.random() < 0.05 else [])
                if rng.random() < 0.4 else None,
                bt_type="rf" if rf_state else rng.choice(["ble", "ble", "classic"]),
                manufacturer_data={k: bytes.fromhex(v) for k, v in rng.choice(pool["mfg"])}
                if rng.random() < 0.6 else None,
                service_data={k: bytes.fromhex(v) for k, v in rng.choice(pool["svc"])} if rng.random() < 0.4 else None,
                appearance=rng.choice([None, 64, 192]), rf_state=rf_state)
        elif r < 0.6:
            await db.set_watched(mac, rng.random() < 0.7)
            await db.set_device_group(mac, rng.choice([top.id, sub.id, None]))
            await db.set_device_notes(mac, rng.choice([None, "garage\nleft"]))
            await db.set_device_confidence(mac, rng.choice([None, "high"]))
            await db.set_device_notify(mac, "arrive", rng.choice([None, "off", "temp"]), 2)
        elif r < 0.63:
            await db.merge_devices_into_identity(rng.sample(macs, 2), rng.choice(["Pat", "Car"]))
        elif r < 0.68:
            await db.record_type_alerts(["phone", "audio", "tracker"], 5, 45, "low")
            if rng.random() < 0.3:
                await db.dismiss_type_alert(None)
        elif r < 0.72:
            await db.note_ear_contact(ear, "10.0.0.9", "ear/1.0", 3)
            await db.record_ear_heard([(mac, ear, rng.choice(["ble", "wifi"]), 0, -60, -50, 2)])
        elif r < 0.75:
            await db.save_crowd_bucket(rng.choice([1, 5, 10]), Clock.now.replace(second=0, microsecond=0),
                                       {"people": rng.randrange(9), "devices": rng.randrange(20),
                                        "addresses": rng.randrange(30)})
        elif r < 0.87:
            await rf_step(db, rng, t)
        else:
            await mesh_step(db, rng, t, nodes, ids)
    async with aiosqlite.connect(db.DB_PATH) as c:
        # CURRENT_TIMESTAMP columns hold the real clock: pin them so the fixture is reproducible.
        await c.execute("UPDATE identities SET created_at = '2026-10-24 21:00:00'")
        await c.execute("UPDATE irk_keys SET created_at = '2026-10-24 21:00:01'")
        await c.execute("DELETE FROM rf_log WHERE id NOT IN (SELECT id FROM rf_log ORDER BY id DESC LIMIT 200)")
        await c.execute("UPDATE rf_log SET timestamp = '2026-10-25 00:30:' || printf('%02d', id % 60)")
        await c.execute("INSERT INTO wigle_lookup_cache (mac, vendor, checked_at) VALUES "
                        "('00:11:22:33:44:55', 'Acme', '2026-10-25 01:15:00'), ('00:11:22:33:44:56', NULL, '2026-10-26 09:00:00')")
        await c.execute("INSERT INTO name_vendor_map (name, vendor) VALUES ('Pixel 9', 'Google')")
        # The clocks going back: the last sighting in the repeated hour steps back into it
        # (second pass), and two late messages land there after later ones (D16).
        await c.execute("UPDATE sightings SET timestamp = '2026-10-25T02:05:20.500000' WHERE id = "
                        "(SELECT id FROM sightings WHERE timestamp LIKE '2026-10-25T02%' ORDER BY id DESC LIMIT 1)")
        await c.execute("INSERT INTO mesh_messages (received_at, network, text, repeats) SELECT "
                        "'2026-10-25T02:40:00', network, 'late', 0 FROM mesh_messages ORDER BY id LIMIT 1")
        await c.execute("INSERT INTO mesh_messages (received_at, network, text, repeats) SELECT "
                        "'2026-10-25T02:20:00', network, 'later', 0 FROM mesh_messages ORDER BY id LIMIT 1")
        # What a long-lived 2.1 database can hold.
        await c.execute("INSERT INTO sightings (mac, timestamp, rssi) VALUES ('AA:AA:AA:AA:AA:AA', "
                        "'2026-10-25T10:00:00', -50), (?, 'yesterday', -40)", (macs[0],))
        await c.execute("INSERT INTO hourly_seen (hour, mac) VALUES ('2026-10-25T02', ?), ('garbage', ?)",
                        (macs[1], macs[1]))
        await c.execute("INSERT INTO devices (mac, bt_type, first_seen, last_seen, ignored, manufacturer_data,"
                        " service_uuids) VALUES ('ZZ:ZZ', 'zigbee', '2026-10-25T01:00:00', NULL, NULL, NULL, NULL),"
                        " ('11:22:33:44:55:66', NULL, 'never', '2026-10-25T02:30:00', 1, '{\"x\": \"00\"}', 'oops')")
        await c.execute("INSERT INTO ear_heard (mac, ear_id, listener, last_heard, hits) VALUES "
                        "(?, 99, 'ble', '2026-10-25T03:00:00', 1)", (macs[2],))
        await c.execute("INSERT INTO crowd_buckets (minutes, bucket, people, devices, addresses) VALUES "
                        "(7, '2026-10-25T03:00', 1, 1, 1)")
        await c.execute("INSERT INTO mesh_links (network, a, b, packets, last_seen) VALUES "
                        "('meshcore', 'zz', 'aa', 1, '2026-10-25T01:00:00')")
        await c.execute("INSERT INTO rf_readings (device_key, ts, values_json) VALUES "
                        "('bad', '2026-10-25T01:00:00', '{\"model\": \"x\"}')")
        await c.execute("INSERT INTO type_alerts (mac, reason, first_seen, last_seen) VALUES "
                        "('00:00:00:00:00:01', 'odd', '2026-10-25T01:00:00', '2026-10-25T01:00:00')")
        await c.execute("INSERT INTO device_groups (id, name, parent_id) VALUES (40, 'Loop', 40), (41, 'Lost', 77)")
        await c.commit()


def expected_rows(con) -> dict:
    """The v1 rows the import must produce, derived independently with Python's own clock."""
    q = lambda sql, *a: con.execute(sql, a).fetchall()  # noqa: E731
    out: dict = {}
    groups = {i: p for i, p in q("SELECT id, parent_id FROM device_groups")}
    out["device_groups"] = [[i, n, c or "#3b82f6", ic or "📁",
                             p if p is not None and p != i and p in groups and groups[p] is None else None]
                            for i, n, c, ic, p in q("SELECT id, name, color, icon, parent_id FROM device_groups ORDER BY id")]
    known = {m for (m,) in q("SELECT mac FROM devices WHERE bt_type IS NULL OR bt_type IN "
                             "('ble','classic','both','wifi','lan','rf','lora')")}
    kept = [(m, ts, r) for m, ts, r in q("SELECT mac, timestamp, rssi FROM sightings ORDER BY id")
            if m in known and local_ms(ts) is not None]
    out["sightings"] = sorted([m, ms, r] for (m, _, r), ms in zip(kept, in_order_ms(ts for _, ts, _ in kept)))
    hours = set()
    for h, m in q("SELECT hour, mac FROM hourly_seen"):
        ms = local_ms(h)
        if m in known and ms is not None:
            hours.add((ms - ms % 3_600_000, m))
    for m, ms, _ in out["sightings"]:
        hours.add((ms - ms % 3_600_000, m))
    out["hourly_seen"] = sorted(list(x) for x in hours)
    out["identities"] = [[i, n, utc_ms(c)] for i, n, c in q("SELECT id, name, created_at FROM identities ORDER BY id")]
    out["type_alerts"] = [[i, m, d, r or "type", local_ms(f), local_ms(la), local_ms(di)] for i, m, d, r, f, la, di in
                          q("SELECT id, mac, device_type, reason, first_seen, last_seen, dismissed_at FROM type_alerts "
                            "ORDER BY id") if (r or "type") in ("type", "watched")]
    out["ears"] = [[i, n, local_ms(c), local_ms(lc), a, sw, h] for i, n, c, lc, a, sw, h in
                   q("SELECT id, name, created_at, last_contact, last_address, software, heard_total FROM ears")]
    ears = {i for (i,) in q("SELECT id FROM ears")}
    out["ear_heard"] = sorted([m, e, li, local_ms(lh), lr, br, h] for m, e, li, lh, lr, br, h in
                              q("SELECT mac, ear_id, listener, last_heard, last_rssi, best_rssi, hits FROM ear_heard")
                              if m in known and e in ears)
    out["crowd_buckets"] = sorted([mi, local_ms(b), p, d, a] for mi, b, p, d, a in
                                  q("SELECT minutes, bucket, people, devices, addresses FROM crowd_buckets")
                                  if mi in (1, 5, 10))
    out["wigle_lookup_cache"] = [[m, v, utc_ms(c)] for m, v, c in
                                 q("SELECT mac, vendor, checked_at FROM wigle_lookup_cache ORDER BY mac")]
    out["rf_log"] = [[i, utc_ms(ts), m, k, r, json.loads(raw)] for i, ts, m, k, r, raw in
                     q("SELECT id, timestamp, model, device_key, rssi, raw_json FROM rf_log ORDER BY id")]
    out["rf_band"] = sorted([f, local_ms(b), a, mx, n, d] for f, b, a, mx, n, d in
                            q("SELECT freq, bucket, avg, max, n, decodes FROM rf_band"))
    out["rf_band_events"] = sorted([f, local_ms(s), local_ms(e), b, p] for f, s, e, b, p in
                                   q("SELECT freq, started, ended, baseline, peak FROM rf_band_events"))
    out["rf_hits"] = sorted([k, local_ms(ts), c, i] for k, ts, c, i in q("SELECT key, ts, cat, info FROM rf_hits"))
    readings = []
    for k, ts, v, r in q("SELECT device_key, ts, values_json, rssi FROM rf_readings"):
        vals = json.loads(v)
        if all(isinstance(x, (int, float)) and not isinstance(x, bool) for x in vals.values()):
            readings.append([k, local_ms(ts), vals, r])
    out["rf_readings"] = sorted(readings, key=lambda x: (x[0], x[1]))
    msgs = q("SELECT id, received_at, network, text, repeats FROM mesh_messages ORDER BY id")
    out["mesh_messages"] = [[i, ms, n, t, rp] for (i, _, n, t, rp), ms in
                            zip(msgs, in_order_ms(ra for _, ra, _, _, _ in msgs))]
    out["mesh_nodes"] = sorted([n, node, local_ms(f), local_ms(la), p, local_ms(ta)] for n, node, f, la, p, ta in
                               q("SELECT network, node, first_seen, last_seen, packets, telemetry_at FROM mesh_nodes"))
    out["mesh_hits"] = sorted([n, node, local_ms(ts)] for n, node, ts in q("SELECT network, node, ts FROM mesh_hits"))
    out["mesh_signal"] = sorted([n, local_ms(ts), p] for n, ts, p in q("SELECT network, ts, packets FROM mesh_signal"))
    out["mesh_links"] = sorted([n, a, b, p, local_ms(ls)] for n, a, b, p, ls in
                               q("SELECT network, a, b, packets, last_seen FROM mesh_links") if a < b)
    out["mesh_telemetry"] = sorted([n, node, local_ms(ts), b] for n, node, ts, b in
                                   q("SELECT network, node, ts, battery FROM mesh_telemetry"))
    out["mesh_positions"] = sorted([n, node, local_ms(ts), la, lo] for n, node, ts, la, lo in
                                   q("SELECT network, node, ts, lat, lon FROM mesh_positions"))
    out["counts"] = {t: q(f"SELECT count(*) FROM {t}")[0][0] for t in
                     ["devices", "sightings", "irk_keys", "custom_types", "name_vendor_map", "settings"]}
    return out


async def run_import_export(db, pool: dict, rng: random.Random, tmp: str) -> tuple[str, dict]:
    import sqlite3

    os.environ["TZ"] = IMPORT_ZONE
    time.tzset()
    try:
        db.DB_PATH = Path(tmp) / "v21.db"
        await db.init_db()
        await build_import_source(db, pool, rng)
        settings = dataclasses.asdict(await db.get_settings())
        mesh = await db.get_mesh_settings()
        enabled, freqs = await db.get_rtl433_settings()
        con = sqlite3.connect(db.DB_PATH)
        raw = {k: v for k, v in con.execute("SELECT key, value FROM settings")}
        devices = {}
        idents = dict(con.execute("SELECT id, name FROM identities"))
        for (mac,) in con.execute("SELECT mac FROM devices WHERE bt_type IS NULL OR bt_type IN "
                                  "('ble','classic','both','wifi','lan','rf','lora') ORDER BY mac"):
            try:
                dev = await db.get_device(mac)
            except ValueError:
                # 2.1 cannot read this row back; the import keeps it with the times it can parse.
                fs, ls = con.execute("SELECT first_seen, last_seen FROM devices WHERE mac = ?", (mac,)).fetchone()
                devices[mac] = {"unreadable": True, "first_seen_ms": local_ms(fs), "last_seen_ms": local_ms(ls)}
                continue
            snap = snapshot(dev, idents)
            snap.update(edit_snapshot(dev))
            snap["first_seen_ms"] = local_ms(con.execute("SELECT first_seen FROM devices WHERE mac = ?",
                                                         (mac,)).fetchone()[0])
            snap["group_id"] = dev.group_id
            devices[mac] = snap
        expected = {"zone": IMPORT_ZONE, "settings_21": settings, "mesh_21": mesh,
                    "rf_21": {"enabled": enabled, "frequencies": freqs, "meters": await db.get_rtl433_meters()},
                    "raw_settings": raw, "devices": devices, "rows": expected_rows(con)}
        dump = "\n".join(con.iterdump()) + "\n"
        con.close()
    finally:
        os.environ["TZ"] = "UTC"
        time.tzset()
    return dump, expected


async def main() -> None:
    import bluewatch.db as db

    db.datetime = frozen_datetime()
    db.set = FirstSeenSet
    pool = load_pool()
    rng = random.Random(SEED)
    lines = []
    with tempfile.TemporaryDirectory() as tmp:
        for n in range(SCENARIOS):
            db.DB_PATH = Path(tmp) / f"s{n}.db"
            await db.init_db()
            lines.append(json.dumps(await run_scenario(db, n, pool, rng), sort_keys=True))
    (OUT / "store_devices.jsonl").write_text("\n".join(lines) + "\n")

    rng = random.Random(SEED + 1)
    lines = []
    with tempfile.TemporaryDirectory() as tmp:
        for n in range(EDIT_SCENARIOS):
            db.DB_PATH = Path(tmp) / f"e{n}.db"
            await db.init_db()
            lines.append(json.dumps(await run_edit_scenario(db, n, pool, rng), sort_keys=True))
    (OUT / "store_edits.jsonl").write_text("\n".join(lines) + "\n")

    rng = random.Random(SEED + 2)
    lines = []
    with tempfile.TemporaryDirectory() as tmp:
        for n in range(SIGHTING_SCENARIOS):
            db.DB_PATH = Path(tmp) / f"g{n}.db"
            await db.init_db()
            lines.append(json.dumps(await run_sighting_scenario(db, n, rng), sort_keys=True))
    (OUT / "store_sightings.jsonl").write_text("\n".join(lines) + "\n")

    rng = random.Random(SEED + 3)
    lines = []
    with tempfile.TemporaryDirectory() as tmp:
        for n in range(LIST_SCENARIOS):
            db.DB_PATH = Path(tmp) / f"l{n}.db"
            await db.init_db()
            lines.append(json.dumps(await run_list_scenario(db, n, pool, rng), sort_keys=True))
    (OUT / "store_lists.jsonl").write_text("\n".join(lines) + "\n")

    rng = random.Random(SEED + 4)
    lines = []
    with tempfile.TemporaryDirectory() as tmp:
        for n in range(STATS_SCENARIOS):
            db.DB_PATH = Path(tmp) / f"t{n}.db"
            await db.init_db()
            lines.append(json.dumps(await run_stats_scenario(db, n, pool, rng), sort_keys=True))
    (OUT / "store_stats.jsonl").write_text("\n".join(lines) + "\n")

    rng = random.Random(SEED + 5)
    lines = []
    with tempfile.TemporaryDirectory() as tmp:
        db.DB_PATH = Path(tmp) / "defaults.db"
        await db.init_db()
        defaults = dataclasses.asdict(await db.get_settings())
        lines.append(json.dumps({"settings_defaults": defaults}, sort_keys=True, ensure_ascii=False))
        for n in range(GROUP_SCENARIOS):
            db.DB_PATH = Path(tmp) / f"c{n}.db"
            await db.init_db()
            lines.append(json.dumps(await run_group_scenario(db, n, rng), sort_keys=True, ensure_ascii=False))
    (OUT / "store_config.jsonl").write_text("\n".join(lines) + "\n")

    rng = random.Random(SEED + 6)
    lines = []
    with tempfile.TemporaryDirectory() as tmp:
        for n in range(ALERT_SCENARIOS):
            db.DB_PATH = Path(tmp) / f"a{n}.db"
            await db.init_db()
            lines.append(json.dumps(await run_alert_scenario(db, n, pool, rng), sort_keys=True, ensure_ascii=False))
    (OUT / "store_alerts.jsonl").write_text("\n".join(lines) + "\n")

    rng = random.Random(SEED + 7)
    lines = []
    with tempfile.TemporaryDirectory() as tmp:
        for n in range(MESH_SCENARIOS):
            db.DB_PATH = Path(tmp) / f"m{n}.db"
            await db.init_db()
            lines.append(json.dumps(await run_mesh_scenario(db, n, rng), sort_keys=True, ensure_ascii=False))
    (OUT / "store_mesh.jsonl").write_text("\n".join(lines) + "\n")

    rng = random.Random(SEED + 8)
    lines = []
    with tempfile.TemporaryDirectory() as tmp:
        for n in range(RF_SCENARIOS):
            db.DB_PATH = Path(tmp) / f"r{n}.db"
            await db.init_db()
            lines.append(json.dumps(await run_rf_scenario(db, n, rng), sort_keys=True, ensure_ascii=False))
    (OUT / "store_rf.jsonl").write_text("\n".join(lines) + "\n")

    rng = random.Random(SEED + 9)
    with tempfile.TemporaryDirectory() as tmp:
        dump, expected = await run_import_export(db, pool, rng, tmp)
    (OUT / "import_v21.sql").write_text(dump)
    (OUT / "import_v21.json").write_text(json.dumps(expected, sort_keys=True, ensure_ascii=False, indent=1) + "\n")


asyncio.run(main())
