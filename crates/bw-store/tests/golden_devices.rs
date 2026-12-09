//! Device upsert parity with Python 2.1 (`tests/golden/store_devices.jsonl`).
//!
//! Each scenario replays a sequence of observations against a fresh store with the 2.1
//! clock, and compares the device read back after every step.

use std::collections::HashMap;
use std::path::PathBuf;

use bw_decode::Irk;
use bw_model::{Confidence, Device, LinkMethod, Radio, UtcMs};
use bw_store::{DbKey, Observation, Options, Store};
use serde_json::{Value, json};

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
use zeroize::Zeroizing;

/// An instant from test data. Test data stays inside [`UtcMs`]'s range (ADR-028); a value
/// outside it is a broken test and fails it.
#[expect(clippy::unwrap_used, reason = "out-of-range test data is a test bug")]
fn utc(ms: i64) -> UtcMs {
    UtcMs::from_millis(ms).unwrap()
}

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/store_devices.jsonl")
}

fn s(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .filter_map(|i| s.get(i..i + 2).and_then(|d| u8::from_str_radix(d, 16).ok()))
        .collect()
}

fn hex_str(b: &[u8]) -> String {
    use std::fmt::Write as _;
    b.iter().fold(String::new(), |mut s, x| {
        let _ok = write!(s, "{x:02x}").is_ok();
        s
    })
}

fn observation(o: &Value) -> Observation {
    let arr = |k: &str| o[k].as_array().cloned().unwrap_or_default();
    Observation {
        address: s(&o["address"]).unwrap_or_default(),
        vendor: s(&o["vendor"]),
        name: s(&o["name"]),
        rssi: o["rssi"].as_i64(),
        service_uuids: arr("service_uuids").iter().filter_map(s).collect(),
        radio: o["radio"].as_str().and_then(Radio::parse),
        device_class: o["device_class"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok()),
        manufacturer_data: arr("manufacturer_data")
            .iter()
            .filter_map(|p| Some((u16::try_from(p[0].as_u64()?).ok()?, hex(p[1].as_str()?))))
            .collect(),
        service_data: arr("service_data")
            .iter()
            .filter_map(|p| Some((p[0].as_str()?.to_owned(), hex(p[1].as_str()?))))
            .collect(),
        appearance: o["appearance"].as_u64().and_then(|v| u32::try_from(v).ok()),
        rf_state: Some(o["rf_state"].clone()).filter(|v| !v.is_null()),
    }
}

fn snapshot(d: &Device, identities: &HashMap<i64, String>) -> Value {
    let ms = |t: Option<UtcMs>| t.map(UtcMs::as_millis);
    let mut live = serde_json::Map::new();
    for k in [
        "apple_activity",
        "samsung_status",
        "fastpair_battery",
        "drone",
        "rf",
        "dult",
        "adv",
    ] {
        let v = d
            .live
            .iter()
            .find(|l| l.kind.as_str() == k)
            .map_or(Value::Null, |l| l.value.clone());
        live.insert(k.to_owned(), v);
    }
    json!({
        "vendor": d.vendor,
        "friendly_name": d.friendly_name,
        "radio": d.radio.as_str(),
        "auto_type": d.auto_type,
        "auto_confidence": d.auto_confidence.map(Confidence::as_str),
        "first_seen_ms": ms(d.first_seen),
        "last_seen_ms": ms(d.last_seen),
        "total_sightings": d.total_sightings,
        "service_uuids": d.service_uuids,
        "manufacturer_data": d.manufacturer_data.iter().map(|(k, v)| json!([k, hex_str(v)])).collect::<Vec<_>>(),
        "service_data": d.service_data.iter().map(|(k, v)| json!([k, hex_str(v)])).collect::<Vec<_>>(),
        "device_class": d.device_class,
        "appearance": d.appearance,
        "name_conflict_ms": ms(d.name_conflict_at),
        "name_conflict_name": d.name_conflict_name,
        "identity": d.identity_id.and_then(|i| identities.get(&i).cloned()),
        "identity_link_method": d.identity_link_method.map(LinkMethod::as_str),
        "identity_mac_count": d.identity_mac_count,
        "live": live,
    })
}

#[test]
fn upsert_matches_python() -> TestResult {
    let text = std::fs::read_to_string(fixture())?;
    let dir = tempfile::tempdir()?;
    let mut steps = 0_usize;
    let mut failures = Vec::new();
    for line in text.lines() {
        let sc: Value = serde_json::from_str(line)?;
        let n = sc["scenario"].as_i64().unwrap_or_default();
        let store = Store::open(
            dir.path().join(format!("s{n}.db")),
            &DbKey::generate()?,
            Options::default(),
        )?;
        for k in sc["irks"].as_array().into_iter().flatten() {
            let bytes: [u8; 16] = hex(k[1].as_str().unwrap_or_default())
                .try_into()
                .map_err(|_| "irk length")?;
            store.add_irk_key(
                k[0].as_str().unwrap_or_default(),
                &Irk::from_bytes(Zeroizing::new(bytes)),
                UtcMs::MIN,
            )?;
        }
        let map: Vec<(String, String)> = serde_json::from_value(sc["vendor_map"].clone())?;
        store.write(move |t| {
            for (name, vendor) in &map {
                t.execute(
                    "INSERT INTO name_vendor_map (name, vendor) VALUES (?1, ?2) \
                     ON CONFLICT(name) DO UPDATE SET vendor = excluded.vendor",
                    [name, vendor],
                )?;
            }
            Ok(())
        })?;
        for (i, step) in sc["steps"].as_array().into_iter().flatten().enumerate() {
            steps += 1;
            let now = utc(step["t"].as_i64().unwrap_or_default());
            let (_, is_new) = store.upsert_device(observation(&step["obs"]), now)?;
            let addr = step["obs"]["address"].as_str().unwrap_or_default();
            let d = store.get_device(addr)?.ok_or("device missing")?;
            let identities: HashMap<i64, String> = store.read(|c| {
                let mut st = c.prepare("SELECT id, name FROM identities")?;
                let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                Ok(rows.collect::<Result<_, _>>()?)
            })?;
            let got = snapshot(&d, &identities);
            let want = &step["device"];
            if is_new != step["is_new"].as_bool().unwrap_or_default() || &got != want {
                failures.push(format!(
                    "scenario {n} step {i} ({addr}):\n  want {want}\n  got  {got}\n  new {is_new}"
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
            .take(5)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    Ok(())
}
