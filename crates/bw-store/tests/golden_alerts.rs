//! Alerts and crowd-bucket parity with Python 2.1 (`tests/golden/store_alerts.jsonl`).

use std::path::PathBuf;

use bw_model::{Confidence, CrowdCounts, TypeAlert, UtcMs};
use bw_store::{AlertRule, DbKey, Observation, Options, Store};
use serde_json::{Value, json};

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
type Res<T> = Result<T, Box<dyn std::error::Error>>;

const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 86_400_000;

fn ms(v: i64) -> UtcMs {
    utc(v)
}

fn alert_json(a: &TypeAlert) -> Value {
    json!([
        a.id,
        a.address,
        a.reason.as_str(),
        a.first.as_millis(),
        a.last.as_millis(),
        a.current_type,
        a.friendly_name,
        a.vendor
    ])
}

/// Runs one step; returns what it checks, to compare with the fixture.
fn step(store: &Store, s: &Value, start: i64) -> Res<Value> {
    let t = s["t"].as_i64().unwrap_or_default();
    let a = s["address"].as_str().unwrap_or_default();
    let mut got = json!({});
    match s["op"].as_str().unwrap_or_default() {
        "upsert" => {
            let obs = Observation {
                address: a.to_owned(),
                name: s["name"].as_str().map(str::to_owned),
                rssi: s["rssi"].as_i64(),
                ..Observation::default()
            };
            store.upsert_device(obs, ms(t))?;
        }
        "type" => store.set_device_type(a, s["value"].as_str())?,
        "confidence" => {
            store.set_device_confidence(a, s["value"].as_str().and_then(Confidence::parse))?;
        }
        "watched" => store.set_watched(a, s["value"].as_bool().unwrap_or_default())?,
        "ignored" => store.set_ignored(a, s["value"].as_bool().unwrap_or_default())?,
        "record" => {
            let rule = AlertRule {
                types: s["types"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
                min_confidence: s["min_confidence"]
                    .as_str()
                    .and_then(Confidence::parse)
                    .ok_or("confidence")?,
                regap_ms: s["regap"].as_i64().unwrap_or_default() * MINUTE_MS,
            };
            let active = s["active"].as_i64().unwrap_or_default() * 1000;
            got["created"] = json!(store.record_type_alerts(&rule, ms(t - active))?);
        }
        "dismiss" => got["count"] = json!(store.dismiss_type_alert(s["id"].as_i64(), ms(t))?),
        "cleanup" => {
            // 2.1 ran this `days` hours on, with a `days`-day cutoff.
            let days = s["days"].as_i64().unwrap_or_default();
            got["count"] =
                json!(store.cleanup_type_alerts(ms(t + days * 3_600_000 - days * DAY_MS))?);
        }
        _ => {
            let minutes = u32::try_from(s["minutes"].as_u64().unwrap_or_default())?;
            let n = |k: &str| s[k].as_u64().unwrap_or_default();
            let counts = CrowdCounts {
                people: n("people"),
                devices: n("devices"),
                addresses: n("addresses"),
            };
            store.save_crowd_bucket(
                minutes,
                ms(s["bucket"].as_i64().unwrap_or_default()),
                counts,
            )?;
            got["last"] = json!(store.last_crowd_bucket(minutes)?.map(UtcMs::as_millis));
            got["buckets"] = store
                .crowd_buckets(minutes, ms(start))?
                .iter()
                .map(|(b, c)| json!([b.as_millis(), c.people, c.devices, c.addresses]))
                .collect();
        }
    }
    if s.get("open").is_some() {
        got["open"] = store
            .open_type_alerts(50, false)?
            .iter()
            .map(alert_json)
            .collect();
        let mut drones = Vec::new();
        for d in store.open_type_alerts(20, true)? {
            drones.push(json!([d.id, d.address, store.last_rssi(&d.address)?]));
        }
        got["drones"] = json!(drones);
    }
    Ok(got)
}

#[test]
fn alerts_match_python() -> TestResult {
    let text = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/store_alerts.jsonl"),
    )?;
    let dir = tempfile::tempdir()?;
    let (mut steps, mut failures) = (0_usize, Vec::new());
    for line in text.lines() {
        let sc: Value = serde_json::from_str(line)?;
        let n = sc["scenario"].as_i64().unwrap_or_default();
        let start = sc["start"].as_i64().unwrap_or_default();
        let store = Store::open(
            dir.path().join(format!("a{n}.db")),
            &DbKey::generate()?,
            Options::default(),
        )?;
        let mut last = start;
        for (i, s) in sc["steps"].as_array().into_iter().flatten().enumerate() {
            steps += 1;
            last = s["t"].as_i64().unwrap_or(last);
            let got = step(&store, s, start)?;
            let want: serde_json::Map<String, Value> = got
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, _)| (k.clone(), s[k].clone()))
                .collect();
            if got != Value::Object(want.clone()) {
                failures.push(format!(
                    "scenario {n} step {i} {}:\n  want {}\n  got  {got}",
                    s["op"],
                    Value::Object(want)
                ));
            }
        }
        let mut rows: Vec<Value> = store
            .crowd_rows(ms(start), ms(last + 1000))?
            .into_iter()
            .map(|r| json!([r.address, r.at.as_millis(), r.rssi, r.device_type]))
            .collect();
        rows.sort_by_key(Value::to_string);
        let mut want: Vec<Value> = sc["crowd_rows"].as_array().cloned().unwrap_or_default();
        want.sort_by_key(Value::to_string);
        if rows != want {
            failures.push(format!(
                "scenario {n} crowd rows:\n  want {want:?}\n  got  {rows:?}"
            ));
        }
    }
    assert!(steps > 2000, "corpus too small: {steps}");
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
