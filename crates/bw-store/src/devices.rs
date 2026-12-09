//! Devices and their sightings (2.1 `db.upsert_device`, `get_device`).
//!
//! One observation is applied in a single transaction: the device row is created or
//! merged, identity links are made (IRK proof first, then name, then advertisement shape),
//! the sighting and the hourly presence are recorded, and the automatic type is refreshed.
//! Never-store lists are the caller's to apply before calling.

use bw_decode::classify::{
    ClassifyInput, RotationCandidate, behavioral_fingerprint, classify_device_detail,
    decode_apple_activity, decode_drone_remote_id, decode_dult_state, decode_samsung_status,
    identify_apple_model, identify_apple_unknown_label, identify_ibeacon_label, is_randomized_mac,
    name_hint, pick_rotation_match, vendor_from_manufacturer_data,
};
use bw_decode::fastpair::{decode_fastpair_battery, identify_fastpair_device};
use bw_decode::{Advert, decode_adv_state};
use bw_decode::{Irk, resolves};
use bw_model::BdAddr;
use bw_model::device::{MALFORMED_TAG, malformed_is_repeated};
use bw_model::{Confidence, Device, LinkMethod, LiveKind, LiveState, NotifyMode, Radio, UtcMs};
use rusqlite::{OptionalExtension as _, Row, Transaction, params};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::irk::IRK_CONTEXT;
use crate::{Error, Result, SecretBox, Store};

const HOUR_MS: i64 = 3_600_000;
/// A rotation handover is looked for among addresses that went quiet this long ago at most...
const ROTATION_WINDOW_MS: i64 = 20 * 60 * 1000;
/// ... and at least this long ago.
const ROTATION_GRACE_MS: i64 = 10 * 1000;
const ROTATION_MAX_CANDIDATES: i64 = 50;

/// What one advertisement (or Classic inquiry, Wi-Fi frame, `rtl_433` line) said about an
/// address.
#[derive(Debug, Clone, Default)]
pub struct Observation {
    /// Address heard.
    pub address: String,
    /// Vendor from the OUI registry, if any.
    pub vendor: Option<String>,
    /// Advertised name.
    pub name: Option<String>,
    /// Signal strength.
    pub rssi: Option<i64>,
    /// Service UUIDs (and pseudo-UUIDs such as [`MALFORMED_TAG`]).
    pub service_uuids: Vec<String>,
    /// Radio; `None` means BLE.
    pub radio: Option<Radio>,
    /// Classic device class.
    pub device_class: Option<u32>,
    /// Manufacturer data, in the order received.
    pub manufacturer_data: Vec<(u16, Vec<u8>)>,
    /// Service data, in the order received.
    pub service_data: Vec<(String, Vec<u8>)>,
    /// GAP appearance.
    pub appearance: Option<u32>,
    /// Decoded sub-GHz reading.
    pub rf_state: Option<Value>,
}

/// An observation after the name, vendor and live-state fallbacks.
struct Enriched {
    obs: Observation,
    name: Option<String>,
    vendor: Option<String>,
    malformed: bool,
    live: Vec<(LiveKind, Value)>,
}

fn non_empty(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.is_empty())
}

fn enrich(mut obs: Observation) -> Enriched {
    let malformed = obs.service_uuids.iter().any(|u| u == MALFORMED_TAG);
    // Like the dict a scanner builds: one entry per key, the last payload, first position.
    let mut mfg = Vec::new();
    merge_pairs(&mut mfg, &obs.manufacturer_data);
    obs.manufacturer_data = mfg;
    let mut svc = Vec::new();
    merge_pairs(&mut svc, &obs.service_data);
    obs.service_data = svc;
    obs.service_uuids.retain(|u| u != MALFORMED_TAG);
    let mut name = non_empty(obs.name.take());
    let mut vendor = non_empty(obs.vendor.take());
    if name.as_deref() == Some("ING-Find My") {
        name = Some("Apple Find My - ING".to_owned());
    }
    let mfg = obs.manufacturer_data.as_slice();
    let svc = obs.service_data.as_slice();
    if name.is_none() {
        name = identify_apple_model(mfg).map(|(n, _)| n.to_owned());
    }
    if let Some(m) = identify_fastpair_device(svc) {
        name = name.or_else(|| Some(m.name.to_owned()));
        if vendor.is_none() {
            vendor = m.manufacturer.map(str::to_owned);
        }
    }
    if name.is_none() {
        name = identify_ibeacon_label(mfg).map(str::to_owned);
    }
    if name.is_none() {
        name = identify_apple_unknown_label(mfg).map(str::to_owned);
    }

    let mut live = Vec::new();
    let mut put = |kind: LiveKind, v: Option<Value>| {
        if let Some(v) = v {
            live.push((kind, v));
        }
    };
    put(
        LiveKind::AppleActivity,
        decode_apple_activity(mfg).and_then(|a| serde_json::to_value(a).ok()),
    );
    put(
        LiveKind::SamsungStatus,
        decode_samsung_status(mfg).and_then(|a| serde_json::to_value(a).ok()),
    );
    put(
        LiveKind::FastpairBattery,
        decode_fastpair_battery(svc).map(|b| {
            Value::Object(
                b.into_iter()
                    .map(|c| (c.label, json!({"charging": c.charging, "pct": c.pct})))
                    .collect(),
            )
        }),
    );
    put(
        LiveKind::Drone,
        decode_drone_remote_id(svc).and_then(|a| serde_json::to_value(a).ok()),
    );
    put(
        LiveKind::Dult,
        decode_dult_state(svc).and_then(|a| serde_json::to_value(a).ok()),
    );
    if !mfg.is_empty() || !svc.is_empty() {
        let mfg: Vec<(u16, &[u8])> = mfg.iter().map(|(id, d)| (*id, d.as_slice())).collect();
        let svc: Vec<(&str, &[u8])> = svc
            .iter()
            .map(|(k, d)| (k.as_str(), d.as_slice()))
            .collect();
        let uuids: Vec<&str> = obs.service_uuids.iter().map(String::as_str).collect();
        let blocks = decode_adv_state(&Advert {
            manufacturer_data: &mfg,
            service_data: &svc,
            service_uuids: &uuids,
            name: name.as_deref(),
        });
        if name.is_none() {
            name = name_hint(&blocks).map(str::to_owned);
        }
        if !blocks.is_empty() {
            put(LiveKind::Adv, serde_json::to_value(&blocks).ok());
        }
    }
    put(
        LiveKind::Rf,
        obs.rf_state
            .take()
            .filter(|v| !matches!(v, Value::Null) && v.as_object().is_none_or(|o| !o.is_empty())),
    );
    live.sort_by_key(|(k, _)| *k);
    Enriched {
        obs,
        name,
        vendor,
        malformed,
        live,
    }
}

// --- JSON columns ------------------------------------------------------------------------------

fn hex(b: &[u8]) -> String {
    use core::fmt::Write as _;
    b.iter()
        .fold(String::with_capacity(b.len() * 2), |mut s, x| {
            let _ok = write!(s, "{x:02x}").is_ok();
            s
        })
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| s.get(i..i + 2).and_then(|d| u8::from_str_radix(d, 16).ok()))
        .collect()
}

fn mfg_json(m: &[(u16, Vec<u8>)]) -> String {
    Value::Array(m.iter().map(|(k, v)| json!([k, hex(v)])).collect()).to_string()
}

fn svc_json(m: &[(String, Vec<u8>)]) -> String {
    Value::Array(m.iter().map(|(k, v)| json!([k, hex(v)])).collect()).to_string()
}

fn corrupt(col: &str) -> Error {
    Error::Corrupt(format!("devices.{col}"))
}

fn parse_mfg(s: &str) -> Result<Vec<(u16, Vec<u8>)>> {
    let v: Vec<(u16, String)> =
        serde_json::from_str(s).map_err(|_| corrupt("manufacturer_json"))?;
    v.into_iter()
        .map(|(k, h)| {
            unhex(&h)
                .map(|b| (k, b))
                .ok_or_else(|| corrupt("manufacturer_json"))
        })
        .collect()
}

fn parse_svc(s: &str) -> Result<Vec<(String, Vec<u8>)>> {
    let v: Vec<(String, String)> =
        serde_json::from_str(s).map_err(|_| corrupt("service_data_json"))?;
    v.into_iter()
        .map(|(k, h)| {
            unhex(&h)
                .map(|b| (k, b))
                .ok_or_else(|| corrupt("service_data_json"))
        })
        .collect()
}

fn parse_uuids(s: &str) -> Result<Vec<String>> {
    serde_json::from_str(s).map_err(|_| corrupt("service_uuids_json"))
}

/// Merges `new` into `old` like a Python dict update: known keys keep their place and take
/// the new payload, new keys are appended.
fn merge_pairs<K: PartialEq + Clone>(old: &mut Vec<(K, Vec<u8>)>, new: &[(K, Vec<u8>)]) {
    for (k, v) in new {
        if let Some(slot) = old.iter_mut().find(|(ok, _)| ok == k) {
            slot.1.clone_from(v);
        } else {
            old.push((k.clone(), v.clone()));
        }
    }
}

// --- Reading ----------------------------------------------------------------------------------

const DEVICE_COLUMNS: &str = "d.id, d.address, d.radio, d.vendor, d.friendly_name, d.device_type, \
    d.auto_type, d.auto_confidence, d.manual_confidence, d.ignored, d.watched, d.first_seen_ms, \
    d.last_seen_ms, d.total_sightings, d.service_uuids_json, d.device_class, d.manufacturer_json, \
    d.service_data_json, d.appearance, d.name_conflict_ms, d.name_conflict_name, d.malformed_hits, \
    d.group_id, d.notes, d.new_device_notified, d.notify_arrive, d.notify_arrive_expires_ms, \
    d.notify_depart, d.notify_depart_expires_ms, d.identity_id, d.identity_link_method, \
    d.randomized, \
    (SELECT count(*) FROM devices d2 WHERE d2.identity_id = d.identity_id), \
    (SELECT sum(d2.total_sightings) FROM devices d2 WHERE d2.identity_id = d.identity_id), \
    (SELECT min(d2.first_seen_ms) FROM devices d2 WHERE d2.identity_id = d.identity_id)";

fn opt_enum<T>(
    row: &Row<'_>,
    i: usize,
    col: &str,
    parse: fn(&str) -> Option<T>,
) -> Result<Option<T>> {
    row.get::<_, Option<String>>(i)?
        .map(|s| parse(&s).ok_or_else(|| corrupt(col)))
        .transpose()
}

fn count(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

fn device_from_row(row: &Row<'_>) -> Result<Device> {
    let total_sightings = count(row.get(13)?);
    let malformed_hits = count(row.get(21)?);
    let mut service_uuids = parse_uuids(&row.get::<_, String>(14)?)?;
    service_uuids.retain(|u| u != MALFORMED_TAG);
    if malformed_is_repeated(malformed_hits, total_sightings) {
        service_uuids.push(MALFORMED_TAG.to_owned());
    }
    let identity_id: Option<i64> = row.get(29)?;
    Ok(Device {
        id: row.get(0)?,
        address: row.get(1)?,
        radio: Radio::parse(&row.get::<_, String>(2)?).ok_or_else(|| corrupt("radio"))?,
        vendor: row.get(3)?,
        friendly_name: row.get(4)?,
        device_type: row.get(5)?,
        auto_type: row.get(6)?,
        auto_confidence: opt_enum(row, 7, "auto_confidence", Confidence::parse)?,
        manual_confidence: opt_enum(row, 8, "manual_confidence", Confidence::parse)?,
        ignored: row.get(9)?,
        watched: row.get(10)?,
        first_seen: crate::utc_opt(row.get(11)?)?,
        last_seen: crate::utc_opt(row.get(12)?)?,
        total_sightings,
        service_uuids,
        device_class: row.get(15)?,
        manufacturer_data: parse_mfg(&row.get::<_, String>(16)?)?,
        service_data: parse_svc(&row.get::<_, String>(17)?)?,
        appearance: row.get(18)?,
        name_conflict_at: crate::utc_opt(row.get(19)?)?,
        name_conflict_name: row.get(20)?,
        malformed_hits,
        group_id: row.get(22)?,
        notes: row.get(23)?,
        new_device_notified: row.get(24)?,
        notify_arrive: opt_enum(row, 25, "notify_arrive", NotifyMode::parse)?,
        notify_arrive_expires: crate::utc_opt(row.get(26)?)?,
        notify_depart: opt_enum(row, 27, "notify_depart", NotifyMode::parse)?,
        notify_depart_expires: crate::utc_opt(row.get(28)?)?,
        identity_id,
        identity_link_method: opt_enum(row, 30, "identity_link_method", LinkMethod::parse)?,
        randomized: row.get(31)?,
        live: Vec::new(),
        identity_mac_count: identity_id.and(row.get::<_, Option<i64>>(32)?).map(count),
        identity_total_sightings: identity_id.and(row.get::<_, Option<i64>>(33)?).map(count),
        identity_first_seen: identity_id.and(crate::utc_opt(row.get(34)?)?),
    })
}

fn load_live(conn: &rusqlite::Connection, device_id: i64) -> Result<Vec<LiveState>> {
    let mut st = conn.prepare_cached(
        "SELECT kind, value_json, at_ms FROM device_live WHERE device_id = ?1 ORDER BY kind",
    )?;
    let rows = st.query_map([device_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    let mut out = Vec::new();
    for r in rows {
        let (kind, value, at) = r?;
        out.push(LiveState {
            kind: LiveKind::parse(&kind)
                .ok_or_else(|| Error::Corrupt("device_live.kind".into()))?,
            value: serde_json::from_str(&value)
                .map_err(|_| Error::Corrupt("device_live.value_json".into()))?,
            at: crate::utc(at)?,
        });
    }
    out.sort_by_key(|l| l.kind);
    Ok(out)
}

pub(crate) fn get_device(conn: &rusqlite::Connection, address: &str) -> Result<Option<Device>> {
    let sql = format!("SELECT {DEVICE_COLUMNS} FROM devices d WHERE d.address = ?1");
    let mut st = conn.prepare_cached(&sql)?;
    let Some(mut d) = st
        .query_row([address], |r| Ok(device_from_row(r)))
        .optional()?
        .transpose()?
    else {
        return Ok(None);
    };
    d.live = load_live(conn, d.id)?;
    Ok(Some(d))
}

// --- Writing ----------------------------------------------------------------------------------

fn mapped_vendor(t: &Transaction<'_>, name: &str) -> Result<Option<String>> {
    Ok(t.query_row(
        "SELECT vendor FROM name_vendor_map WHERE name = ?1 COLLATE NOCASE",
        [name],
        |r| r.get(0),
    )
    .optional()?)
}

/// A vendor taught for this name, else the first registered company in the manufacturer data.
fn fallback_vendor(
    t: &Transaction<'_>,
    name: Option<&str>,
    mfg: &[(u16, Vec<u8>)],
) -> Result<Option<String>> {
    if let Some(v) = name
        .map(|n| mapped_vendor(t, n))
        .transpose()?
        .flatten()
        .filter(|v| !v.is_empty())
    {
        return Ok(Some(v));
    }
    Ok(vendor_from_manufacturer_data(mfg).map(str::to_owned))
}

fn identity_by_name(t: &Transaction<'_>, name: &str) -> Result<Option<i64>> {
    Ok(t.query_row(
        "SELECT id FROM identities WHERE name = ?1 COLLATE NOCASE ORDER BY id LIMIT 1",
        [name],
        |r| r.get(0),
    )
    .optional()?)
}

fn new_identity(t: &Transaction<'_>, name: &str, now: i64) -> Result<i64> {
    t.execute(
        "INSERT INTO identities (name, created_ms) VALUES (?1, ?2)",
        params![name, now],
    )?;
    Ok(t.last_insert_rowid())
}

fn link(t: &Transaction<'_>, device_id: i64, identity: i64, how: LinkMethod) -> Result<()> {
    t.execute(
        "UPDATE devices SET identity_id = ?1, identity_link_method = ?2 WHERE id = ?3",
        params![identity, how.as_str(), device_id],
    )?;
    Ok(())
}

/// The identity of the first IRK (newest first) that resolves `address`, created on its
/// first match.
fn irk_identity(
    t: &Transaction<'_>,
    secrets: &SecretBox,
    address: &str,
    now: i64,
) -> Result<Option<i64>> {
    if !is_randomized_mac(address) {
        return Ok(None);
    }
    let Ok(addr) = address.parse::<BdAddr>() else {
        return Ok(None);
    };
    let mut st = t.prepare_cached("SELECT label, irk_sealed FROM irk_keys ORDER BY id DESC")?;
    let mut keys = Vec::new();
    for r in st.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
    })? {
        let (label, sealed) = r?;
        let raw = secrets.open(IRK_CONTEXT, &sealed)?;
        let bytes: [u8; 16] = raw
            .as_slice()
            .try_into()
            .map_err(|_| Error::Corrupt("irk_keys.irk_sealed".into()))?;
        keys.push((label, Irk::from_bytes(Zeroizing::new(bytes))));
    }
    // Newest key first, as 2.1 tried them.
    let Some((label, _)) = keys.iter().find(|(_, irk)| resolves(irk, addr)) else {
        return Ok(None);
    };
    let name = format!("IRK: {label}");
    match identity_by_name(t, &name)? {
        Some(id) => Ok(Some(id)),
        None => new_identity(t, &name, now).map(Some),
    }
}

fn write_live(
    t: &Transaction<'_>,
    device_id: i64,
    live: &[(LiveKind, Value)],
    now: i64,
) -> Result<()> {
    let mut st = t.prepare_cached(
        "INSERT INTO device_live (device_id, kind, value_json, at_ms) VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT (device_id, kind) DO UPDATE SET value_json = excluded.value_json, at_ms = excluded.at_ms",
    )?;
    for (kind, v) in live {
        st.execute(params![device_id, kind.as_str(), v.to_string(), now])?;
    }
    Ok(())
}

struct Existing {
    id: i64,
    name: Option<String>,
    vendor: Option<String>,
    radio: Radio,
    service_uuids: Vec<String>,
    mfg: Vec<(u16, Vec<u8>)>,
    svc: Vec<(String, Vec<u8>)>,
    device_class: Option<u32>,
    appearance: Option<u32>,
    identity_id: Option<i64>,
}

fn existing(t: &Transaction<'_>, address: &str) -> Result<Option<Existing>> {
    let row = t
        .query_row(
            "SELECT id, friendly_name, vendor, radio, service_uuids_json, manufacturer_json, \
             service_data_json, device_class, appearance, identity_id FROM devices WHERE address = ?1",
            [address],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, Option<u32>>(7)?,
                    r.get::<_, Option<u32>>(8)?,
                    r.get::<_, Option<i64>>(9)?,
                ))
            },
        )
        .optional()?;
    row.map(
        |(id, name, vendor, radio, uu, mfg, svc, device_class, appearance, identity_id)| {
            Ok(Existing {
                id,
                name,
                vendor,
                radio: Radio::parse(&radio).ok_or_else(|| corrupt("radio"))?,
                service_uuids: parse_uuids(&uu)?,
                mfg: parse_mfg(&mfg)?,
                svc: parse_svc(&svc)?,
                device_class,
                appearance,
                identity_id,
            })
        },
    )
    .transpose()
}

fn update_existing(
    t: &Transaction<'_>,
    e: &Enriched,
    ex: Existing,
    irk: Option<i64>,
    now: i64,
) -> Result<i64> {
    let obs = &e.obs;
    t.execute(
        "UPDATE devices SET last_seen_ms = ?1, total_sightings = total_sightings + 1 WHERE id = ?2",
        params![now, ex.id],
    )?;
    if let Some(n) = &e.name {
        match ex.name.as_deref().filter(|o| !o.is_empty()) {
            None => {
                t.execute(
                    "UPDATE devices SET friendly_name = ?1 WHERE id = ?2",
                    params![n, ex.id],
                )?;
            }
            Some(old) if old != n => {
                t.execute(
                    "UPDATE devices SET name_conflict_ms = ?1, name_conflict_name = ?2 WHERE id = ?3",
                    params![now, n, ex.id],
                )?;
            }
            Some(_) => {}
        }
    }
    if ex.vendor.as_deref().is_none_or(str::is_empty) {
        let lookup = e
            .name
            .as_deref()
            .or(ex.name.as_deref().filter(|n| !n.is_empty()));
        let vendor = match &e.vendor {
            Some(v) => Some(v.clone()),
            None => fallback_vendor(t, lookup, &obs.manufacturer_data)?,
        };
        if let Some(v) = vendor.filter(|v| !v.is_empty()) {
            t.execute(
                "UPDATE devices SET vendor = ?1 WHERE id = ?2",
                params![v, ex.id],
            )?;
        }
    }
    if !obs.service_uuids.is_empty() {
        let mut merged: Vec<String> = Vec::new();
        for u in ex.service_uuids.iter().chain(&obs.service_uuids) {
            if u != MALFORMED_TAG && !merged.contains(u) {
                merged.push(u.clone());
            }
        }
        t.execute(
            "UPDATE devices SET service_uuids_json = ?1 WHERE id = ?2",
            params![Value::from(merged).to_string(), ex.id],
        )?;
    }
    if !obs.manufacturer_data.is_empty() {
        let mut m = ex.mfg;
        merge_pairs(&mut m, &obs.manufacturer_data);
        t.execute(
            "UPDATE devices SET manufacturer_json = ?1 WHERE id = ?2",
            params![mfg_json(&m), ex.id],
        )?;
    }
    if !obs.service_data.is_empty() {
        let mut m = ex.svc;
        merge_pairs(&mut m, &obs.service_data);
        t.execute(
            "UPDATE devices SET service_data_json = ?1 WHERE id = ?2",
            params![svc_json(&m), ex.id],
        )?;
    }
    let radio = obs.radio.unwrap_or(Radio::Ble);
    if matches!(
        (radio, ex.radio),
        (Radio::Classic, Radio::Ble) | (Radio::Ble, Radio::Classic)
    ) {
        t.execute("UPDATE devices SET radio = 'both' WHERE id = ?1", [ex.id])?;
    }
    if let Some(dc) = obs.device_class.filter(|&c| c != 0)
        && ex.device_class.is_none_or(|c| c == 0)
    {
        t.execute(
            "UPDATE devices SET device_class = ?1 WHERE id = ?2",
            params![dc, ex.id],
        )?;
    }
    if let (Some(a), None) = (obs.appearance, ex.appearance) {
        t.execute(
            "UPDATE devices SET appearance = ?1 WHERE id = ?2",
            params![a, ex.id],
        )?;
    }
    write_live(t, ex.id, &e.live, now)?;
    if let Some(irk) = irk.filter(|&i| Some(i) != ex.identity_id) {
        link(t, ex.id, irk, LinkMethod::Irk)?;
    }
    Ok(ex.id)
}

fn insert_new(t: &Transaction<'_>, e: &Enriched, irk: Option<i64>, now: i64) -> Result<i64> {
    let obs = &e.obs;
    let vendor = match &e.vendor {
        Some(v) => Some(v.clone()),
        None => fallback_vendor(t, e.name.as_deref(), &obs.manufacturer_data)?,
    };
    t.execute(
        "INSERT INTO devices (address, radio, vendor, friendly_name, first_seen_ms, last_seen_ms, \
         total_sightings, service_uuids_json, device_class, manufacturer_json, service_data_json, \
         appearance, new_device_notified) VALUES (?1, ?2, ?3, ?4, ?5, ?5, 1, ?6, ?7, ?8, ?9, ?10, 0)",
        params![
            obs.address,
            obs.radio.unwrap_or(Radio::Ble).as_str(),
            vendor,
            e.name,
            now,
            Value::from(obs.service_uuids.clone()).to_string(),
            obs.device_class,
            mfg_json(&obs.manufacturer_data),
            svc_json(&obs.service_data),
            obs.appearance,
        ],
    )?;
    let id = t.last_insert_rowid();
    write_live(t, id, &e.live, now)?;

    let randomized = is_randomized_mac(&obs.address);
    let mut linked = false;
    if let Some(irk) = irk {
        link(t, id, irk, LinkMethod::Irk)?;
        linked = true;
    } else if let (Some(name), true) = (&e.name, randomized) {
        if let Some(identity) = identity_by_name(t, name)? {
            link(t, id, identity, LinkMethod::Name)?;
            linked = true;
        } else {
            let sibling: Option<(i64, String)> = t
                .query_row(
                    "SELECT id, address FROM devices WHERE friendly_name = ?1 COLLATE NOCASE \
                     AND id != ?2 AND identity_id IS NULL ORDER BY id LIMIT 1",
                    params![name, id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((sib, _)) = sibling.filter(|(_, a)| is_randomized_mac(a)) {
                let identity = new_identity(t, name, now)?;
                link(t, id, identity, LinkMethod::Name)?;
                link(t, sib, identity, LinkMethod::Name)?;
                linked = true;
            }
        }
    }
    if !linked && randomized {
        link_by_fingerprint(t, e, id, vendor.as_deref(), now)?;
    }
    Ok(id)
}

/// Nameless rotation fallback: another randomized address with the same advertisement shape
/// that went quiet 10 s to 20 min ago, picked by `pick_rotation_match`.
fn link_by_fingerprint(
    t: &Transaction<'_>,
    e: &Enriched,
    id: i64,
    vendor: Option<&str>,
    now: i64,
) -> Result<()> {
    let obs = &e.obs;
    let Some(fp) = behavioral_fingerprint(
        &obs.service_uuids,
        &obs.manufacturer_data,
        &obs.service_data,
        obs.appearance,
    ) else {
        return Ok(());
    };
    let mut st = t.prepare_cached(
        "SELECT id, address, identity_id, last_seen_ms, service_uuids_json, manufacturer_json, \
         service_data_json, appearance FROM devices \
         WHERE id != ?1 AND last_seen_ms >= ?2 AND last_seen_ms <= ?3 \
         ORDER BY last_seen_ms DESC, id DESC LIMIT ?4",
    )?;
    let rows = st
        .query_map(
            params![
                id,
                now - ROTATION_WINDOW_MS,
                now - ROTATION_GRACE_MS,
                ROTATION_MAX_CANDIDATES
            ],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, Option<u32>>(7)?,
                ))
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    let mut same = Vec::new();
    let mut cands = Vec::new();
    for (cid, addr, identity, last_seen, uu, mfg, svc, app) in rows {
        if !is_randomized_mac(&addr) {
            continue;
        }
        let cfp = behavioral_fingerprint(
            &parse_uuids(&uu)?,
            &parse_mfg(&mfg)?,
            &parse_svc(&svc)?,
            app,
        );
        if cfp.as_deref() != Some(fp.as_str()) {
            continue;
        }
        let last_rssi: Option<i64> = t
            .query_row(
                "SELECT rssi FROM sightings WHERE device_id = ?1 ORDER BY at_ms DESC, id DESC LIMIT 1",
                [cid],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        #[expect(clippy::cast_precision_loss, reason = "gaps far below 2^52 ms")]
        let gap_s = (now - last_seen) as f64 / 1000.0;
        cands.push(RotationCandidate {
            gap_s: Some(gap_s),
            last_rssi,
        });
        same.push((cid, identity));
    }
    let Some(&(cid, identity)) = pick_rotation_match(&cands, obs.rssi).and_then(|i| same.get(i))
    else {
        return Ok(());
    };
    let target = if let Some(identity) = identity {
        identity
    } else {
        let label = vendor.map_or_else(
            || "Fingerprint-linked device".to_owned(),
            |v| format!("{v} device (fingerprint-linked)"),
        );
        let identity = new_identity(t, &label, now)?;
        link(t, cid, identity, LinkMethod::Fingerprint)?;
        identity
    };
    link(t, id, target, LinkMethod::Fingerprint)
}

/// Re-runs the classifier on the stored device and keeps its answer.
fn refresh_auto_type(t: &Transaction<'_>, address: &str) -> Result<()> {
    let Some(d) = get_device(t, address)? else {
        return Ok(());
    };
    let c = classify_device_detail(&ClassifyInput {
        vendor: d.vendor.as_deref(),
        name: d.friendly_name.as_deref(),
        service_uuids: &d.service_uuids,
        device_class: d.device_class,
        manufacturer_data: &d.manufacturer_data,
        appearance: d.appearance,
        service_data: &d.service_data,
        mac: Some(&d.address),
    });
    let ty = c.device_type.as_str();
    let grade = c.confidence.map(Confidence::as_str);
    if d.auto_type.as_deref() != Some(ty) || d.auto_confidence.map(Confidence::as_str) != grade {
        t.execute(
            "UPDATE devices SET auto_type = ?1, auto_confidence = ?2 WHERE id = ?3",
            params![ty, grade, d.id],
        )?;
    }
    Ok(())
}

impl Store {
    /// Records one observation of an address; returns the device as stored afterwards and
    /// whether this was its first sighting.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Seal`] for an IRK that no longer opens, [`Error::Corrupt`].
    pub fn upsert_device(&self, obs: Observation, now: UtcMs) -> Result<(Device, bool)> {
        let secrets = self.secrets().clone();
        let e = enrich(obs);
        self.write(move |t| {
            let now = now.as_millis();
            let address = e.obs.address.clone();
            let irk = irk_identity(t, &secrets, &address, now)?;
            let (id, is_new) = match existing(t, &address)? {
                Some(ex) => (update_existing(t, &e, ex, irk, now)?, false),
                None => (insert_new(t, &e, irk, now)?, true),
            };
            t.execute(
                "INSERT INTO sightings (device_id, at_ms, rssi) VALUES (?1, ?2, ?3)",
                params![id, now, e.obs.rssi],
            )?;
            t.execute(
                "INSERT OR IGNORE INTO hourly_seen (hour_ms, device_id) VALUES (?1, ?2)",
                params![now - now.rem_euclid(HOUR_MS), id],
            )?;
            if e.malformed {
                t.execute(
                    "UPDATE devices SET malformed_hits = malformed_hits + 1, malformed_ms = ?1 WHERE id = ?2",
                    params![now, id],
                )?;
            }
            refresh_auto_type(t, &address)?;
            let d = get_device(t, &address)?.ok_or_else(|| Error::Corrupt("devices: row vanished".into()))?;
            Ok((d, is_new))
        })
    }

    /// The device stored for `address`.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn get_device(&self, address: &str) -> Result<Option<Device>> {
        self.read(|c| get_device(c, address))
    }
}
