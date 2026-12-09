//! Sub-GHz storage parity with Python 2.1 (`tests/golden/store_rf.jsonl`).
//!
//! The fixture runs with TZ=UTC, so 2.1's local buckets are UTC ones here. Rows with the
//! same time are compared in key order (plan §11 D15); the exporter sorts 2.1's answers so.

use std::path::PathBuf;

use bw_model::{MeterRegion, RfBandEvent, RfBandRow, RfCategory, RfSettings, RfValues, UtcMs};
use bw_store::{DbKey, Options, Store};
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

fn ms(v: &Value) -> UtcMs {
    utc(v.as_i64().unwrap_or_default())
}

fn limit(v: &Value) -> Res<u32> {
    Ok(u32::try_from(v.as_u64().unwrap_or_default())?)
}

fn settings_from(v: &Value) -> Res<RfSettings> {
    Ok(RfSettings {
        enabled: v["enabled"].as_bool().ok_or("enabled")?,
        frequencies: v["frequencies"].as_str().ok_or("frequencies")?.to_owned(),
        meters: MeterRegion::parse(v["meters"].as_str().ok_or("meters")?).ok_or("region")?,
    })
}

fn log_step(store: &Store, s: &Value, t: UtcMs) -> Res<Value> {
    Ok(match s["op"].as_str().unwrap_or_default() {
        "log" => {
            store.log_rf_event(
                t,
                s["model"].as_str(),
                s["key"].as_str(),
                s["rssi"].as_f64(),
                &s["raw"],
            )?;
            json!({})
        }
        "burst" => {
            for k in 0..s["n"].as_i64().unwrap_or_default() {
                let rssi = -f64::from(u8::try_from(k % 90)?);
                store.log_rf_event(
                    t,
                    Some("burst"),
                    Some(&format!("b{k}")),
                    Some(rssi),
                    &json!({"k": k}),
                )?;
            }
            json!({})
        }
        _ => {
            let got: Vec<Value> = store
                .rf_log(limit(&s["limit"])?)?
                .into_iter()
                .map(|x| json!([x.id, x.model, x.device_key, x.rssi, x.raw]))
                .collect();
            json!({"got": got})
        }
    })
}

fn band_step(store: &Store, s: &Value, t: UtcMs) -> Res<Value> {
    Ok(match s["op"].as_str().unwrap_or_default() {
        "band" => {
            let rows: Vec<RfBandRow> = s["rows"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|r| RfBandRow {
                    freq: r[0].as_str().unwrap_or_default().to_owned(),
                    start: ms(&r[1]),
                    avg: r[2].as_f64(),
                    max: r[3].as_f64(),
                    n: r[4].as_u64().unwrap_or_default(),
                    decodes: r[5].as_u64().unwrap_or_default(),
                })
                .collect();
            store.save_rf_band_rows(&rows, t)?;
            json!({})
        }
        "band_history" => {
            let got: Vec<Value> = store
                .rf_band_history(ms(&s["since"]))?
                .into_iter()
                .map(|x| json!([x.start.as_millis(), x.freq, x.avg, x.max, x.n, x.decodes]))
                .collect();
            json!({"got": got})
        }
        "band_event" => {
            let e = RfBandEvent {
                freq: s["freq"].as_str().unwrap_or_default().to_owned(),
                started: ms(&s["started"]),
                ended: s["ended"].as_i64().map(utc),
                baseline: s["baseline"].as_f64(),
                peak: s["peak"].as_f64(),
            };
            store.save_rf_band_event(&e, t)?;
            json!({})
        }
        _ => {
            let got: Vec<Value> = store
                .rf_band_events(limit(&s["limit"])?)?
                .into_iter()
                .map(|e| {
                    let kind = if e.is_broadband() {
                        "broadband"
                    } else {
                        "band"
                    };
                    json!([
                        e.freq,
                        e.started.as_millis(),
                        e.ended.map(UtcMs::as_millis),
                        e.baseline,
                        e.peak,
                        e.delta(),
                        kind
                    ])
                })
                .collect();
            json!({"got": got})
        }
    })
}

fn sensor_step(store: &Store, s: &Value, t: UtcMs) -> Res<Value> {
    Ok(match s["op"].as_str().unwrap_or_default() {
        "reading" => {
            let values: RfValues = serde_json::from_value(s["values"].clone())?;
            store.save_rf_reading(
                s["key"].as_str().unwrap_or_default(),
                &values,
                s["rssi"].as_f64(),
                t,
            )?;
            json!({})
        }
        "readings" => {
            let got: Vec<Value> = store
                .rf_readings(ms(&s["since"]), s["key"].as_str())?
                .into_iter()
                .map(|x| json!([x.device_key, x.at.as_millis(), x.values, x.rssi]))
                .collect();
            json!({"got": got})
        }
        "hit" => {
            let cat = RfCategory::parse(s["cat"].as_str().unwrap_or_default()).ok_or("cat")?;
            store.save_rf_hit(
                s["key"].as_str().unwrap_or_default(),
                cat,
                s["info"].as_str(),
                t,
            )?;
            json!({})
        }
        _ => {
            let got: Vec<Value> = store
                .rf_hits(ms(&s["since"]))?
                .into_iter()
                .map(|x| json!([x.key, x.at.as_millis(), x.cat.as_str(), x.info]))
                .collect();
            json!({"got": got})
        }
    })
}

fn step(store: &Store, s: &Value) -> Res<Value> {
    let t = ms(&s["t"]);
    match s["op"].as_str().unwrap_or_default() {
        "log" | "burst" | "log_read" => log_step(store, s, t),
        "band" | "band_history" | "band_event" | "band_events" => band_step(store, s, t),
        _ => sensor_step(store, s, t),
    }
}

#[test]
fn rf_matches_python() -> TestResult {
    let text = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/store_rf.jsonl"),
    )?;
    let dir = tempfile::tempdir()?;
    let (mut steps, mut failures) = (0_usize, Vec::new());
    for line in text.lines() {
        let sc: Value = serde_json::from_str(line)?;
        let n = sc["scenario"].as_i64().unwrap_or_default();
        let store = Store::open(
            dir.path().join(format!("r{n}.db")),
            &DbKey::generate()?,
            Options::default(),
        )?;
        if store.rf_settings()? != settings_from(&sc["settings_default"])? {
            failures.push(format!("scenario {n}: default settings"));
        }
        let saved = store.set_rf_settings(&settings_from(&sc["settings_in"])?)?;
        if saved != settings_from(&sc["settings"])? || store.rf_settings()? != saved {
            failures.push(format!(
                "scenario {n}: settings {saved:?} want {}",
                sc["settings"]
            ));
        }
        for (i, s) in sc["steps"].as_array().into_iter().flatten().enumerate() {
            steps += 1;
            let got = step(&store, s)?;
            let want: serde_json::Map<String, Value> = got
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, _)| (k.clone(), s[k].clone()))
                .collect();
            let want = Value::Object(want);
            if got != want {
                failures.push(format!(
                    "scenario {n} step {i} {}:\n  want {want}\n  got  {got}",
                    s["op"]
                ));
            }
        }
    }
    assert!(steps > 1500, "corpus too small: {steps}");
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
