//! Row-by-row conversion of the streamed 2.1 tables.
//!
//! Each [`Table`] names its 2.1 columns (key columns first, for keyset paging) and turns
//! one row into the v1 statements that store it. Rows whose required values do not parse
//! are skipped with a reason; foreign keys are resolved in SQL, so a row pointing at a
//! device or ear that 2.1 no longer has is skipped too.

use bw_decode::Irk;
use bw_model::device::MALFORMED_TAG;
use bw_model::{
    Confidence, LinkMethod, MeshNetwork, NotifyMode, Radio, RfCategory, RfValues, UtcMs,
};
use rusqlite::types::Value;
use serde::de::{Deserializer, MapAccess, Visitor};

use super::time::{LocalClock, LocalTime};
use crate::SecretBox;
use crate::irk::IRK_CONTEXT;

/// One v1 statement. `miss` names why a row is skipped when the statement changes nothing.
pub(crate) struct Stmt {
    pub(crate) sql: &'static str,
    pub(crate) params: Vec<Value>,
    pub(crate) miss: Option<&'static str>,
}

/// What one 2.1 row becomes.
pub(crate) enum Converted {
    /// Statements; the first decides whether the row counts as written.
    Write(Vec<Stmt>),
    /// Left out, with the reason.
    Skip(&'static str),
}

/// What conversion needs besides the row.
pub(crate) struct Conv<'a> {
    pub(crate) clock: &'a dyn LocalClock,
    pub(crate) secrets: &'a SecretBox,
    pub(crate) now: UtcMs,
}

/// A streamed 2.1 table.
pub(crate) struct Table {
    /// The 2.1 table, and the name progress is reported under.
    pub(crate) name: &'static str,
    /// Columns read, key columns first.
    pub(crate) columns: &'static [&'static str],
    /// How many leading columns form the key.
    pub(crate) key: usize,
    pub(crate) convert: fn(&Conv<'_>, &[Value]) -> Converted,
}

const BAD_TIME: &str = "time does not parse";
const BAD_VALUE: &str = "value does not parse";
const NO_DEVICE: &str = "device no longer stored";
const DUPLICATE: &str = "duplicate after time conversion";
const HOUR_MS: i64 = 3_600_000;

fn stmt(sql: &'static str, params: Vec<Value>, miss: Option<&'static str>) -> Converted {
    Converted::Write(vec![Stmt { sql, params, miss }])
}

// Lenient readers: 2.1's columns are dynamically typed.

pub(crate) fn int(v: &Value) -> Option<i64> {
    match v {
        Value::Integer(i) => Some(*i),
        Value::Real(f) if f.fract() == 0.0 => format!("{f:.0}").parse().ok(),
        Value::Text(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn real(v: &Value) -> Option<f64> {
    match v {
        Value::Real(f) => Some(*f),
        Value::Integer(i) => i.to_string().parse().ok(),
        Value::Text(s) => s.trim().parse().ok(),
        _ => None,
    }
}

pub(crate) fn text(v: &Value) -> Option<String> {
    match v {
        Value::Text(s) => Some(s.clone()),
        Value::Integer(i) => Some(i.to_string()),
        Value::Real(f) => Some(f.to_string()),
        _ => None,
    }
}

fn opt<T: Into<Value>>(v: Option<T>) -> Value {
    v.map_or(Value::Null, Into::into)
}

fn flag(v: &Value) -> i64 {
    i64::from(int(v).is_some_and(|i| i != 0))
}

fn count(v: &Value) -> i64 {
    int(v).unwrap_or_default().max(0)
}

impl Conv<'_> {
    /// A local wall-clock time, as UTC ms.
    fn local(&self, v: &Value) -> Option<i64> {
        let t = LocalTime::parse(&text(v)?)?;
        self.clock.to_utc(&t).map(UtcMs::as_millis)
    }

    /// A local wall-clock time, as UTC ms for its first and second pass (equal outside an
    /// hour repeated when the clocks go back).
    fn local_passes(&self, v: &Value) -> Option<(i64, i64)> {
        let t = LocalTime::parse(&text(v)?)?;
        let (first, second) = self.clock.passes(&t)?;
        Some((first.as_millis(), second.as_millis()))
    }

    /// A `CURRENT_TIMESTAMP` (UTC) time, as ms.
    fn utc(v: &Value) -> Option<i64> {
        LocalTime::parse(&text(v)?)?.as_utc().map(UtcMs::as_millis)
    }
}

fn floor_hour(ms: i64) -> i64 {
    ms - ms.rem_euclid(HOUR_MS)
}

// JSON objects in the order 2.1 wrote them (first heard first).

struct Pairs(Vec<(String, String)>);

impl<'de> serde::Deserialize<'de> for Pairs {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Pairs;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("an object of strings")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Pairs, A::Error> {
                let mut out = Vec::new();
                while let Some(kv) = m.next_entry::<String, String>()? {
                    out.push(kv);
                }
                Ok(Pairs(out))
            }
        }
        d.deserialize_map(V)
    }
}

fn pairs(v: &Value) -> Vec<(String, String)> {
    text(v)
        .and_then(|s| serde_json::from_str::<Pairs>(&s).ok())
        .map(|p| p.0)
        .unwrap_or_default()
}

fn manufacturer_json(v: &Value) -> String {
    let list: Vec<(u16, String)> = pairs(v)
        .into_iter()
        .filter_map(|(k, hex)| Some((k.parse().ok()?, hex)))
        .collect();
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_owned())
}

fn service_data_json(v: &Value) -> String {
    serde_json::to_string(&pairs(v)).unwrap_or_else(|_| "[]".to_owned())
}

fn uuids_json(v: &Value) -> String {
    let mut list: Vec<String> = text(v)
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    list.retain(|u| u != MALFORMED_TAG);
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_owned())
}

/// A JSON value 2.1 stored as text, if it parses and is not null.
fn json(v: &Value) -> Option<String> {
    let s = text(v)?;
    let parsed: serde_json::Value = serde_json::from_str(&s).ok()?;
    (!parsed.is_null()).then(|| parsed.to_string())
}

fn conf(v: &Value) -> Value {
    opt(text(v)
        .as_deref()
        .and_then(Confidence::parse)
        .map(|c| c.as_str().to_owned()))
}

fn notify(v: &Value) -> Value {
    opt(text(v)
        .as_deref()
        .and_then(NotifyMode::parse)
        .map(|n| n.as_str().to_owned()))
}

fn network(v: &Value) -> Option<String> {
    text(v)
        .as_deref()
        .and_then(MeshNetwork::parse)
        .map(|n| n.as_str().to_owned())
}

// Devices.

const DEVICE_COLUMNS: &[&str] = &[
    "mac",
    "bt_type",
    "vendor",
    "friendly_name",
    "device_type",
    "auto_type",
    "auto_confidence",
    "manual_confidence",
    "ignored",
    "watched",
    "first_seen",
    "last_seen",
    "total_sightings",
    "service_uuids",
    "device_class",
    "manufacturer_data",
    "service_data",
    "appearance",
    "name_conflict_at",
    "name_conflict_name",
    "malformed_hits",
    "malformed_at",
    "group_id",
    "notes",
    "new_device_notified",
    "notify_arrive",
    "notify_arrive_expires_at",
    "notify_depart",
    "notify_depart_expires_at",
    "identity_id",
    "identity_link_method",
    "apple_activity",
    "apple_activity_at",
    "samsung_status",
    "samsung_status_at",
    "fastpair_battery",
    "fastpair_battery_at",
    "drone_state",
    "drone_state_at",
    "rf_state",
    "rf_state_at",
    "dult_state",
    "dult_state_at",
    "adv_state",
    "adv_state_at",
];

/// Live-state columns (value index) and their v1 kind.
const LIVE: &[(usize, &str)] = &[
    (31, "apple_activity"),
    (33, "samsung_status"),
    (35, "fastpair_battery"),
    (37, "drone"),
    (39, "rf"),
    (41, "dult"),
    (43, "adv"),
];

const DEVICE_INSERT: &str = "INSERT INTO devices (address, radio, vendor, friendly_name, \
     device_type, auto_type, auto_confidence, manual_confidence, ignored, watched, first_seen_ms, \
     last_seen_ms, total_sightings, service_uuids_json, device_class, manufacturer_json, \
     service_data_json, appearance, name_conflict_ms, name_conflict_name, malformed_hits, \
     malformed_ms, group_id, notes, new_device_notified, notify_arrive, notify_arrive_expires_ms, \
     notify_depart, notify_depart_expires_ms, identity_id, identity_link_method) VALUES \
     (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, \
     ?21, ?22, (SELECT id FROM device_groups WHERE id = ?23), ?24, ?25, ?26, ?27, ?28, ?29, \
     (SELECT id FROM identities WHERE id = ?30), ?31)";

const LIVE_INSERT: &str = "INSERT INTO device_live (device_id, kind, value_json, at_ms) \
     SELECT id, ?2, ?3, ?4 FROM devices WHERE address = ?1";

fn device(c: &Conv<'_>, r: &[Value]) -> Converted {
    let Some(address) = text(&r[0]).filter(|a| !a.is_empty()) else {
        return Converted::Skip(BAD_VALUE);
    };
    let radio = match text(&r[1]) {
        None => Radio::Ble,
        Some(s) => match Radio::parse(&s) {
            Some(radio) => radio,
            None => return Converted::Skip(BAD_VALUE),
        },
    };
    let last_seen = c.local(&r[11]);
    let identity = int(&r[29]);
    let link = if identity.is_some() {
        opt(text(&r[30])
            .as_deref()
            .and_then(LinkMethod::parse)
            .map(|m| m.as_str().to_owned()))
    } else {
        Value::Null
    };
    let params = vec![
        Value::Text(address.clone()),
        Value::Text(radio.as_str().to_owned()),
        opt(text(&r[2])),
        opt(text(&r[3])),
        opt(text(&r[4])),
        opt(text(&r[5])),
        conf(&r[6]),
        conf(&r[7]),
        flag(&r[8]).into(),
        flag(&r[9]).into(),
        opt(c.local(&r[10])),
        opt(last_seen),
        count(&r[12]).into(),
        uuids_json(&r[13]).into(),
        opt(int(&r[14])),
        manufacturer_json(&r[15]).into(),
        service_data_json(&r[16]).into(),
        opt(int(&r[17])),
        opt(c.local(&r[18])),
        opt(text(&r[19])),
        count(&r[20]).into(),
        opt(c.local(&r[21])),
        opt(int(&r[22])),
        opt(text(&r[23])),
        int(&r[24]).map_or(1, |i| i64::from(i != 0)).into(),
        notify(&r[25]),
        opt(c.local(&r[26])),
        notify(&r[27]),
        opt(c.local(&r[28])),
        opt(identity),
        link,
    ];
    let mut out = vec![Stmt {
        sql: DEVICE_INSERT,
        params,
        miss: None,
    }];
    for &(i, kind) in LIVE {
        let (Some(value), Some(at)) = (json(&r[i]), c.local(&r[i + 1]).or(last_seen)) else {
            continue;
        };
        out.push(Stmt {
            sql: LIVE_INSERT,
            params: vec![
                Value::Text(address.clone()),
                Value::Text(kind.to_owned()),
                value.into(),
                at.into(),
            ],
            miss: None,
        });
    }
    Converted::Write(out)
}

fn sighting(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(id), Some(mac), Some((first, second))) =
        (int(&r[0]), text(&r[1]), c.local_passes(&r[2]))
    else {
        return Converted::Skip(BAD_TIME);
    };
    // 2.1 wrote sightings in time order, so a repeated-hour time is its second pass once
    // the sighting imported before it is already past the first (D16).
    stmt(
        "INSERT INTO sightings (id, device_id, at_ms, rssi) \
         SELECT ?1, id, CASE WHEN ?5 > ?3 AND \
         (SELECT at_ms FROM sightings ORDER BY id DESC LIMIT 1) > ?3 THEN ?5 ELSE ?3 END, \
         ?4 FROM devices WHERE address = ?2",
        vec![
            id.into(),
            mac.into(),
            first.into(),
            opt(int(&r[3])),
            second.into(),
        ],
        Some(NO_DEVICE),
    )
}

fn hourly(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(hour), Some(mac)) = (c.local(&r[0]), text(&r[1])) else {
        return Converted::Skip(BAD_TIME);
    };
    stmt(
        "INSERT OR IGNORE INTO hourly_seen (hour_ms, device_id) \
         SELECT ?1, id FROM devices WHERE address = ?2",
        vec![floor_hour(hour).into(), mac.into()],
        Some("device no longer stored, or hour already stored"),
    )
}

fn identity(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(id), Some(name)) = (int(&r[0]), text(&r[1])) else {
        return Converted::Skip(BAD_VALUE);
    };
    let created = Conv::utc(&r[2]).unwrap_or(c.now.as_millis());
    stmt(
        "INSERT INTO identities (id, name, created_ms) VALUES (?1, ?2, ?3)",
        vec![id.into(), name.into(), created.into()],
        None,
    )
}

fn name_vendor(_: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(name), Some(vendor)) = (text(&r[0]), text(&r[1])) else {
        return Converted::Skip(BAD_VALUE);
    };
    stmt(
        "INSERT OR IGNORE INTO name_vendor_map (name, vendor) VALUES (?1, ?2)",
        vec![name.into(), vendor.into()],
        Some("name already mapped"),
    )
}

fn custom_type(_: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(key), Some(icon), Some(label)) = (text(&r[0]), text(&r[1]), text(&r[2])) else {
        return Converted::Skip(BAD_VALUE);
    };
    stmt(
        "INSERT INTO custom_types (key, icon, label) VALUES (?1, ?2, ?3)",
        vec![key.into(), icon.into(), label.into()],
        None,
    )
}

fn irk(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(id), Some(label)) = (int(&r[0]), text(&r[1])) else {
        return Converted::Skip(BAD_VALUE);
    };
    let Some(key) = text(&r[2]).and_then(|h| Irk::parse_hex(&h).ok()) else {
        return Converted::Skip(BAD_VALUE);
    };
    let bytes = key.to_bytes();
    let Ok(sealed) = c.secrets.seal(IRK_CONTEXT, &*bytes) else {
        return Converted::Skip("could not be sealed");
    };
    let tag = c.secrets.tag(&*bytes).to_vec();
    let created = Conv::utc(&r[3]).unwrap_or(c.now.as_millis());
    stmt(
        "INSERT OR IGNORE INTO irk_keys (id, label, irk_sealed, irk_tag, created_ms) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        vec![
            id.into(),
            label.into(),
            sealed.into(),
            tag.into(),
            created.into(),
        ],
        Some("key already stored"),
    )
}

fn type_alert(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(id), Some(mac), Some(first), Some(last)) =
        (int(&r[0]), text(&r[1]), c.local(&r[4]), c.local(&r[5]))
    else {
        return Converted::Skip(BAD_TIME);
    };
    let reason = match text(&r[3]).as_deref() {
        None | Some("type") => "type",
        Some("watched") => "watched",
        Some(_) => return Converted::Skip(BAD_VALUE),
    };
    stmt(
        "INSERT INTO type_alerts (id, address, device_type, reason, first_ms, last_ms, \
         dismissed_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        vec![
            id.into(),
            mac.into(),
            opt(text(&r[2])),
            reason.to_owned().into(),
            first.into(),
            last.into(),
            opt(c.local(&r[6])),
        ],
        None,
    )
}

fn wigle(c: &Conv<'_>, r: &[Value]) -> Converted {
    let Some(mac) = text(&r[0]) else {
        return Converted::Skip(BAD_VALUE);
    };
    let checked = Conv::utc(&r[2]).unwrap_or(c.now.as_millis());
    stmt(
        "INSERT INTO wigle_lookup_cache (address, vendor, checked_ms) VALUES (?1, ?2, ?3)",
        vec![mac.into(), opt(text(&r[1])), checked.into()],
        None,
    )
}

fn ear(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(id), Some(name), Some(hash), Some(created)) =
        (int(&r[0]), text(&r[1]), text(&r[2]), c.local(&r[5]))
    else {
        return Converted::Skip(BAD_TIME);
    };
    stmt(
        "INSERT INTO ears (id, name, token_hash, token_hint, enabled, created_ms, \
         last_contact_ms, last_address, software, heard_total, zone, ring, rssi_offsets_json) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        vec![
            id.into(),
            name.into(),
            hash.into(),
            opt(text(&r[3])),
            int(&r[4]).map_or(1, |i| i64::from(i != 0)).into(),
            created.into(),
            opt(c.local(&r[6])),
            opt(text(&r[7])),
            opt(text(&r[8])),
            count(&r[9]).into(),
            opt(text(&r[10])),
            opt(text(&r[11])),
            opt(json(&r[12])),
        ],
        None,
    )
}

fn ear_heard(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(mac), Some(ear), Some(listener), Some(at)) =
        (text(&r[0]), int(&r[1]), text(&r[2]), c.local(&r[3]))
    else {
        return Converted::Skip(BAD_TIME);
    };
    stmt(
        "INSERT OR IGNORE INTO ear_heard (device_id, ear_id, listener, last_heard_ms, last_rssi, \
         best_rssi, hits) SELECT d.id, e.id, ?3, ?4, ?5, ?6, ?7 FROM devices d, ears e \
         WHERE d.address = ?1 AND e.id = ?2",
        vec![
            mac.into(),
            ear.into(),
            listener.into(),
            at.into(),
            opt(int(&r[4])),
            opt(int(&r[5])),
            count(&r[6]).into(),
        ],
        Some("device or ear no longer stored"),
    )
}

fn crowd(c: &Conv<'_>, r: &[Value]) -> Converted {
    let Some(minutes) = int(&r[0]).filter(|m| [1, 5, 10].contains(m)) else {
        return Converted::Skip(BAD_VALUE);
    };
    let Some(at) = c.local(&r[1]) else {
        return Converted::Skip(BAD_TIME);
    };
    stmt(
        "INSERT OR IGNORE INTO crowd_buckets (minutes, bucket_ms, people, devices, addresses) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        vec![
            minutes.into(),
            at.into(),
            count(&r[2]).into(),
            count(&r[3]).into(),
            count(&r[4]).into(),
        ],
        Some(DUPLICATE),
    )
}

fn rf_log(_: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(id), Some(at)) = (int(&r[0]), Conv::utc(&r[1])) else {
        return Converted::Skip(BAD_TIME);
    };
    let Some(raw) = text(&r[5]).filter(|s| serde_json::from_str::<serde_json::Value>(s).is_ok())
    else {
        return Converted::Skip(BAD_VALUE);
    };
    stmt(
        "INSERT INTO rf_log (id, at_ms, model, device_key, rssi, raw_json) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        vec![
            id.into(),
            at.into(),
            opt(text(&r[2])),
            opt(text(&r[3])),
            opt(real(&r[4])),
            raw.into(),
        ],
        None,
    )
}

fn rf_band(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(freq), Some(at)) = (text(&r[0]), c.local(&r[1])) else {
        return Converted::Skip(BAD_TIME);
    };
    stmt(
        "INSERT OR IGNORE INTO rf_band (freq, bucket_ms, avg, max, n, decodes) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        vec![
            freq.into(),
            at.into(),
            opt(real(&r[2])),
            opt(real(&r[3])),
            count(&r[4]).into(),
            count(&r[5]).into(),
        ],
        Some(DUPLICATE),
    )
}

fn rf_band_event(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(freq), Some(at)) = (text(&r[0]), c.local(&r[1])) else {
        return Converted::Skip(BAD_TIME);
    };
    stmt(
        "INSERT OR IGNORE INTO rf_band_events (freq, started_ms, ended_ms, baseline, peak) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        vec![
            freq.into(),
            at.into(),
            opt(c.local(&r[2])),
            opt(real(&r[3])),
            opt(real(&r[4])),
        ],
        Some(DUPLICATE),
    )
}

fn rf_hit(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(key), Some(at)) = (text(&r[0]), c.local(&r[1])) else {
        return Converted::Skip(BAD_TIME);
    };
    let Some(cat) = text(&r[2]).as_deref().and_then(RfCategory::parse) else {
        return Converted::Skip(BAD_VALUE);
    };
    stmt(
        "INSERT OR IGNORE INTO rf_hits (key, at_ms, cat, info) VALUES (?1, ?2, ?3, ?4)",
        vec![
            key.into(),
            at.into(),
            cat.as_str().to_owned().into(),
            opt(text(&r[3])),
        ],
        Some(DUPLICATE),
    )
}

fn rf_reading(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(key), Some(at)) = (text(&r[0]), c.local(&r[1])) else {
        return Converted::Skip(BAD_TIME);
    };
    let values = text(&r[2])
        .and_then(|s| serde_json::from_str::<RfValues>(&s).ok())
        .and_then(|v| serde_json::to_string(&v).ok());
    let Some(values) = values else {
        return Converted::Skip(BAD_VALUE);
    };
    stmt(
        "INSERT OR IGNORE INTO rf_readings (device_key, at_ms, values_json, rssi) \
         VALUES (?1, ?2, ?3, ?4)",
        vec![key.into(), at.into(), values.into(), opt(real(&r[3]))],
        Some(DUPLICATE),
    )
}

fn mesh_message(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(id), Some((first, second))) = (int(&r[0]), c.local_passes(&r[1])) else {
        return Converted::Skip(BAD_TIME);
    };
    let (Some(net), Some(body)) = (network(&r[2]), text(&r[7])) else {
        return Converted::Skip(BAD_VALUE);
    };
    // Received in time order: as for sightings, a repeated-hour time is its second pass
    // once the message imported before it is already past the first (D16).
    stmt(
        "INSERT INTO mesh_messages (id, received_ms, network, channel, channel_idx, sender_id, \
         sender_name, text, rssi, snr, hops, repeats, path) \
         VALUES (?1, CASE WHEN ?14 > ?2 AND \
         (SELECT received_ms FROM mesh_messages ORDER BY id DESC LIMIT 1) > ?2 \
         THEN ?14 ELSE ?2 END, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        vec![
            id.into(),
            first.into(),
            net.into(),
            opt(text(&r[3])),
            opt(int(&r[4])),
            opt(text(&r[5])),
            opt(text(&r[6])),
            body.into(),
            opt(real(&r[8])),
            opt(real(&r[9])),
            opt(int(&r[10])),
            count(&r[11]).into(),
            opt(text(&r[12])),
            second.into(),
        ],
        None,
    )
}

fn mesh_node(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(net), Some(node)) = (network(&r[0]), text(&r[1])) else {
        return Converted::Skip(BAD_VALUE);
    };
    let mut params = vec![net.into(), node.into()];
    params.extend([2, 3, 4, 5].map(|i| opt(text(&r[i]))));
    params.extend([6, 7].map(|i| opt(real(&r[i]))));
    params.push(opt(text(&r[8])));
    params.extend([9, 10].map(|i| opt(c.local(&r[i]))));
    params.push(count(&r[11]).into());
    params.extend([12, 13, 14].map(|i| opt(real(&r[i]))));
    params.extend([15, 16].map(|i| opt(int(&r[i]))));
    params.extend((17..24).map(|i| opt(real(&r[i]))));
    params.push(opt(c.local(&r[24])));
    stmt(
        "INSERT INTO mesh_nodes (network, node, name, short_name, role, hw, lat, lon, public_key, \
         first_seen_ms, last_seen_ms, packets, rssi, best_rssi, snr, hops, min_hops, battery, \
         voltage, ch_util, air_util, temp, humidity, uptime, telemetry_ms) VALUES (?1, ?2, ?3, \
         ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, \
         ?23, ?24, ?25)",
        params,
        None,
    )
}

fn mesh_hit(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(net), Some(node), Some(at)) = (network(&r[0]), text(&r[1]), c.local(&r[2])) else {
        return Converted::Skip(BAD_TIME);
    };
    stmt(
        "INSERT OR IGNORE INTO mesh_hits (network, node, at_ms) VALUES (?1, ?2, ?3)",
        vec![net.into(), node.into(), at.into()],
        Some(DUPLICATE),
    )
}

fn mesh_signal(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(net), Some(at)) = (network(&r[0]), c.local(&r[1])) else {
        return Converted::Skip(BAD_TIME);
    };
    stmt(
        "INSERT OR IGNORE INTO mesh_signal (network, at_ms, packets, rssi_sum, rssi_n, rssi_min, \
         rssi_max, snr_sum, snr_n) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        vec![
            net.into(),
            at.into(),
            count(&r[2]).into(),
            real(&r[3]).unwrap_or_default().into(),
            count(&r[4]).into(),
            opt(real(&r[5])),
            opt(real(&r[6])),
            real(&r[7]).unwrap_or_default().into(),
            count(&r[8]).into(),
        ],
        Some(DUPLICATE),
    )
}

fn mesh_link(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(net), Some(a), Some(b)) = (network(&r[0]), text(&r[1]), text(&r[2])) else {
        return Converted::Skip(BAD_VALUE);
    };
    if a >= b {
        return Converted::Skip("link ends out of order");
    }
    stmt(
        "INSERT INTO mesh_links (network, a, b, packets, last_seen_ms, snr) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        vec![
            net.into(),
            a.into(),
            b.into(),
            count(&r[3]).into(),
            opt(c.local(&r[4])),
            opt(real(&r[5])),
        ],
        None,
    )
}

fn mesh_telemetry(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(net), Some(node), Some(at)) = (network(&r[0]), text(&r[1]), c.local(&r[2])) else {
        return Converted::Skip(BAD_TIME);
    };
    let mut params = vec![net.into(), node.into(), at.into()];
    params.extend((3..10).map(|i| opt(real(&r[i]))));
    stmt(
        "INSERT OR IGNORE INTO mesh_telemetry (network, node, at_ms, battery, voltage, ch_util, \
         air_util, temp, humidity, uptime) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params,
        Some(DUPLICATE),
    )
}

fn mesh_position(c: &Conv<'_>, r: &[Value]) -> Converted {
    let (Some(net), Some(node), Some(at)) = (network(&r[0]), text(&r[1]), c.local(&r[2])) else {
        return Converted::Skip(BAD_TIME);
    };
    let (Some(lat), Some(lon)) = (real(&r[3]), real(&r[4])) else {
        return Converted::Skip(BAD_VALUE);
    };
    stmt(
        "INSERT OR IGNORE INTO mesh_positions (network, node, at_ms, lat, lon) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        vec![net.into(), node.into(), at.into(), lat.into(), lon.into()],
        Some(DUPLICATE),
    )
}

macro_rules! table {
    ($name:literal, $key:literal, [$($col:literal),* $(,)?], $f:path) => {
        Table { name: $name, columns: &[$($col),*], key: $key, convert: $f }
    };
}

/// The streamed tables, in an order that keeps foreign keys resolvable.
pub(crate) const TABLES: &[Table] = &[
    table!("identities", 1, ["id", "name", "created_at"], identity),
    Table {
        name: "devices",
        columns: DEVICE_COLUMNS,
        key: 1,
        convert: device,
    },
    table!("sightings", 1, ["id", "mac", "timestamp", "rssi"], sighting),
    table!("hourly_seen", 2, ["hour", "mac"], hourly),
    table!("name_vendor_map", 1, ["name", "vendor"], name_vendor),
    table!("custom_types", 1, ["key", "icon", "label"], custom_type),
    table!("irk_keys", 1, ["id", "label", "irk_hex", "created_at"], irk),
    table!(
        "type_alerts",
        1,
        [
            "id",
            "mac",
            "device_type",
            "reason",
            "first_seen",
            "last_seen",
            "dismissed_at"
        ],
        type_alert
    ),
    table!(
        "wigle_lookup_cache",
        1,
        ["mac", "vendor", "checked_at"],
        wigle
    ),
    table!(
        "ears",
        1,
        [
            "id",
            "name",
            "token_hash",
            "token_hint",
            "enabled",
            "created_at",
            "last_contact",
            "last_address",
            "software",
            "heard_total",
            "zone",
            "ring",
            "rssi_offsets"
        ],
        ear
    ),
    table!(
        "ear_heard",
        3,
        [
            "mac",
            "ear_id",
            "listener",
            "last_heard",
            "last_rssi",
            "best_rssi",
            "hits"
        ],
        ear_heard
    ),
    table!(
        "crowd_buckets",
        2,
        ["minutes", "bucket", "people", "devices", "addresses"],
        crowd
    ),
    table!(
        "rf_log",
        1,
        ["id", "timestamp", "model", "device_key", "rssi", "raw_json"],
        rf_log
    ),
    table!(
        "rf_band",
        2,
        ["freq", "bucket", "avg", "max", "n", "decodes"],
        rf_band
    ),
    table!(
        "rf_band_events",
        2,
        ["freq", "started", "ended", "baseline", "peak"],
        rf_band_event
    ),
    table!("rf_hits", 2, ["key", "ts", "cat", "info"], rf_hit),
    table!(
        "rf_readings",
        2,
        ["device_key", "ts", "values_json", "rssi"],
        rf_reading
    ),
    table!(
        "mesh_messages",
        1,
        [
            "id",
            "received_at",
            "network",
            "channel",
            "channel_idx",
            "sender_id",
            "sender_name",
            "text",
            "rssi",
            "snr",
            "hops",
            "repeats",
            "path"
        ],
        mesh_message
    ),
    table!(
        "mesh_nodes",
        2,
        [
            "network",
            "node",
            "name",
            "short_name",
            "role",
            "hw",
            "lat",
            "lon",
            "public_key",
            "first_seen",
            "last_seen",
            "packets",
            "rssi",
            "best_rssi",
            "snr",
            "hops",
            "min_hops",
            "battery",
            "voltage",
            "ch_util",
            "air_util",
            "temp",
            "humidity",
            "uptime",
            "telemetry_at"
        ],
        mesh_node
    ),
    table!("mesh_hits", 3, ["network", "node", "ts"], mesh_hit),
    table!(
        "mesh_signal",
        2,
        [
            "network", "ts", "packets", "rssi_sum", "rssi_n", "rssi_min", "rssi_max", "snr_sum",
            "snr_n"
        ],
        mesh_signal
    ),
    table!(
        "mesh_links",
        3,
        ["network", "a", "b", "packets", "last_seen", "snr"],
        mesh_link
    ),
    table!(
        "mesh_telemetry",
        3,
        [
            "network", "node", "ts", "battery", "voltage", "ch_util", "air_util", "temp",
            "humidity", "uptime"
        ],
        mesh_telemetry
    ),
    table!(
        "mesh_positions",
        3,
        ["network", "node", "ts", "lat", "lon"],
        mesh_position
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readers_accept_2_1_dynamic_types() {
        assert_eq!(int(&Value::Text(" 7 ".into())), Some(7));
        assert_eq!(int(&Value::Real(3.0)), Some(3));
        assert_eq!(int(&Value::Real(3.5)), None);
        assert_eq!(int(&Value::Null), None);
        assert_eq!(real(&Value::Integer(-4)), Some(-4.0));
        assert_eq!(real(&Value::Text("x".into())), None);
        assert_eq!(text(&Value::Real(1.5)).as_deref(), Some("1.5"));
        assert_eq!(text(&Value::Blob(vec![1])), None);
        assert_eq!(flag(&Value::Null), 0);
        assert_eq!(count(&Value::Integer(-3)), 0);
        assert_eq!(floor_hour(-1), -HOUR_MS);
    }

    #[test]
    fn device_json_keeps_first_heard_order() {
        let m = Value::Text(r#"{"76": "02", "6": "ff", "x": "00"}"#.into());
        assert_eq!(manufacturer_json(&m), r#"[[76,"02"],[6,"ff"]]"#);
        let s = Value::Text(r#"{"fd5a": "01", "180f": "64"}"#.into());
        assert_eq!(service_data_json(&s), r#"[["fd5a","01"],["180f","64"]]"#);
        assert_eq!(service_data_json(&Value::Text("[1]".into())), "[]");
        let u = Value::Text(format!(r#"["180f", "{MALFORMED_TAG}"]"#));
        assert_eq!(uuids_json(&u), r#"["180f"]"#);
        assert_eq!(json(&Value::Text("null".into())), None);
    }
}
