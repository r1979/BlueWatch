//! Operator edits parity with Python 2.1 (`tests/golden/store_edits.jsonl`): upserts
//! interleaved with every setter, merge, unmerge and forget, compared after each step.

use std::path::PathBuf;

use bw_model::{Confidence, Device, LinkMethod, NotifyMode, UtcMs};
use bw_store::{DbKey, NotifyEvent, NotifyOverride, Observation, Options, Store};
use serde_json::{Map, Value, json};

use bw_decode as _;
use chacha20poly1305 as _;
use getrandom as _;
use hkdf as _;
use hmac as _;
use r2d2 as _;
use r2d2_sqlite as _;
use refinery as _;
use rusqlite as _;
use serde as _;
use sha2 as _;
use thiserror as _;
use zeroize as _;

/// An instant from test data. Test data stays inside [`UtcMs`]'s range (ADR-028); a value
/// outside it is a broken test and fails it.
#[expect(clippy::unwrap_used, reason = "out-of-range test data is a test bug")]
fn utc(ms: i64) -> UtcMs {
    UtcMs::from_millis(ms).unwrap()
}

type TestResult = Result<(), Box<dyn std::error::Error>>;

const HOUR_MS: i64 = 3_600_000;

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .filter_map(|i| s.get(i..i + 2).and_then(|d| u8::from_str_radix(d, 16).ok()))
        .collect()
}

fn snapshot(d: Option<Device>) -> Value {
    let Some(d) = d else { return Value::Null };
    let ms = |t: Option<UtcMs>| t.map(UtcMs::as_millis);
    json!({
        "vendor": d.vendor,
        "friendly_name": d.friendly_name,
        "device_type": d.device_type,
        "manual_confidence": d.manual_confidence.map(Confidence::as_str),
        "ignored": d.ignored,
        "watched": d.watched,
        "notes": d.notes,
        "new_device_notified": d.new_device_notified,
        "notify_arrive": d.notify_arrive.map(NotifyMode::as_str),
        "notify_arrive_expires_ms": ms(d.notify_arrive_expires),
        "notify_depart": d.notify_depart.map(NotifyMode::as_str),
        "notify_depart_expires_ms": ms(d.notify_depart_expires),
        "identity_link_method": d.identity_link_method.map(LinkMethod::as_str),
        "identity_mac_count": d.identity_mac_count,
        "total_sightings": d.total_sightings,
        "last_seen_ms": ms(d.last_seen),
    })
}

fn str_of(v: &Value) -> Option<&str> {
    v.as_str()
}

fn apply(
    store: &Store,
    step: &Value,
    now: UtcMs,
) -> Result<Option<u64>, Box<dyn std::error::Error>> {
    let addr = step["address"].as_str().unwrap_or_default();
    let value = &step["value"];
    match step["op"].as_str().unwrap_or_default() {
        "upsert" => {
            let obs = Observation {
                address: addr.to_owned(),
                name: str_of(&step["name"]).map(str::to_owned),
                rssi: Some(-60),
                manufacturer_data: step["manufacturer_data"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| {
                        Some((u16::try_from(p[0].as_u64()?).ok()?, hex(p[1].as_str()?)))
                    })
                    .collect(),
                ..Observation::default()
            };
            store.upsert_device(obs, now)?;
        }
        "set_friendly_name" => store.set_friendly_name(addr, str_of(value))?,
        "set_ignored" => store.set_ignored(addr, value.as_bool().unwrap_or_default())?,
        "set_watched" => store.set_watched(addr, value.as_bool().unwrap_or_default())?,
        "set_device_type" => store.set_device_type(addr, str_of(value))?,
        "set_device_confidence" => {
            store.set_device_confidence(addr, str_of(value).and_then(Confidence::parse))?;
        }
        "set_device_vendor" => store.set_device_vendor(addr, str_of(value))?,
        "set_device_notes" => store.set_device_notes(addr, str_of(value))?,
        "mark_new_device_notified" => store.mark_new_device_notified(addr)?,
        "set_device_notify" => {
            let event = match step["event"].as_str() {
                Some("arrive") => NotifyEvent::Arrive,
                _ => NotifyEvent::Depart,
            };
            let setting = match step["mode"].as_str() {
                Some("off") => Some(NotifyOverride::Off),
                Some("always") => Some(NotifyOverride::Always),
                Some("temp") => {
                    let h = step["hours"].as_i64().unwrap_or_default();
                    Some(NotifyOverride::Until(utc(now.as_millis() + h * HOUR_MS)))
                }
                _ => None,
            };
            store.set_device_notify(addr, event, setting, now)?;
        }
        "merge" => {
            let group: Vec<&str> = step["addresses"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            store.merge_devices_into_identity(
                &group,
                step["name"].as_str().unwrap_or_default(),
                now,
            )?;
        }
        "unmerge" => store.unmerge_device(addr)?,
        "forget" => {
            let days = u32::try_from(step["days"].as_u64().unwrap_or_default())?;
            return Ok(Some(store.forget_inactive_devices(days, now)?));
        }
        other => return Err(format!("unknown op {other}").into()),
    }
    Ok(None)
}

#[test]
fn edits_match_python() -> TestResult {
    let text = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/store_edits.jsonl"),
    )?;
    let dir = tempfile::tempdir()?;
    let (mut steps, mut failures) = (0_usize, Vec::new());
    for line in text.lines() {
        let sc: Value = serde_json::from_str(line)?;
        let n = sc["scenario"].as_i64().unwrap_or_default();
        let store = Store::open(
            dir.path().join(format!("e{n}.db")),
            &DbKey::generate()?,
            Options::default(),
        )?;
        for (i, step) in sc["steps"].as_array().into_iter().flatten().enumerate() {
            steps += 1;
            let now = utc(step["t"].as_i64().unwrap_or_default());
            let result = apply(&store, step, now)?;
            let mut devices = Map::new();
            for addr in step["devices"].as_object().into_iter().flat_map(Map::keys) {
                devices.insert(addr.clone(), snapshot(store.get_device(addr)?));
            }
            let (vendor_map, hourly): (Vec<(String, String)>, i64) = store.read(|c| {
                let mut st = c.prepare("SELECT name, vendor FROM name_vendor_map ORDER BY name")?;
                let map = st
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<_, _>>()?;
                Ok((
                    map,
                    c.query_row("SELECT count(*) FROM hourly_seen", [], |r| r.get(0))?,
                ))
            })?;
            let got = json!({
                "devices": devices,
                "vendor_map": vendor_map,
                "hourly_rows": hourly,
                "result": result,
            });
            let want = json!({
                "devices": step["devices"],
                "vendor_map": step["vendor_map"],
                "hourly_rows": step["hourly_rows"],
                "result": step.get("result").cloned().unwrap_or(Value::Null),
            });
            if got != want {
                failures.push(format!(
                    "scenario {n} step {i} {}:\n  want {want}\n  got  {got}",
                    step["op"]
                ));
            }
        }
    }
    assert!(steps > 1000, "corpus too small: {steps}");
    assert!(
        failures.is_empty(),
        "{} of {steps} steps differ:\n{}",
        failures.len(),
        failures
            .iter()
            .take(4)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    Ok(())
}
