//! Sightings parity with Python 2.1 (`tests/golden/store_sightings.jsonl`).
//!
//! 2.1 groups by local hour, weekday and date in SQL; the fixture runs with TZ=UTC, so
//! here the buckets are UTC hours and days, folded the way a UI would fold local ones.

use std::path::PathBuf;

use bw_model::{Sighting, UtcMs};
use bw_store::{DbKey, Observation, Options, Store};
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

const MINUTE_MS: i64 = 60_000;
const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 86_400_000;

fn pairs(v: &[Sighting]) -> Value {
    Value::from(
        v.iter()
            .map(|s| json!([s.at.as_millis(), s.rssi]))
            .collect::<Vec<_>>(),
    )
}

/// Bounds covering `(cutoff, now]` split on multiples of `step`, with each bucket's
/// starting `step` index.
fn bounds(cutoff: i64, now: i64, step: i64) -> (Vec<UtcMs>, Vec<i64>) {
    let mut b = vec![cutoff + 1];
    let mut k = (cutoff + 1).div_euclid(step) + 1;
    while k * step <= now {
        b.push(k * step);
        k += 1;
    }
    b.push(now + 1);
    let labels = b
        .iter()
        .take(b.len() - 1)
        .map(|x| x.div_euclid(step))
        .collect();
    (b.into_iter().map(utc).collect(), labels)
}

/// `YYYY-MM-DD` of a day number since the epoch (H. Hinnant's civil-from-days).
fn date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn query(
    store: &Store,
    step: &Value,
    addresses: &[&str],
) -> Result<Value, Box<dyn std::error::Error>> {
    let addr = step["address"].as_str().unwrap_or_default();
    let now = step["t"].as_i64().unwrap_or_default();
    let days = step["days"].as_i64().unwrap_or_default();
    let cutoff = now - days * DAY_MS;
    let since = utc(cutoff);
    let mut newest_first = store.sightings(addr, since)?;
    newest_first.reverse();
    let recent = store.sightings(
        addr,
        utc(now - step["minutes"].as_i64().unwrap_or_default() * MINUTE_MS),
    )?;

    let (hb, hl) = bounds(cutoff, now, HOUR_MS);
    let mut hourly = [0_u64; 24];
    let mut weekday = [0_u64; 7];
    for (b, h) in store.sighting_buckets(addr, &hb)?.iter().zip(&hl) {
        if let Some(slot) = hourly.get_mut(usize::try_from(h.rem_euclid(24))?) {
            *slot += b.count;
        }
        if let Some(slot) = weekday.get_mut(usize::try_from((h.div_euclid(24) + 3).rem_euclid(7))?)
        {
            *slot += b.count;
        }
    }
    let nonzero = |a: &[u64]| -> Value {
        Value::from(
            a.iter()
                .enumerate()
                .filter(|(_, c)| **c > 0)
                .map(|(i, c)| json!([i, c]))
                .collect::<Vec<_>>(),
        )
    };
    let (db, dl) = bounds(cutoff, now, DAY_MS);
    let daily: Vec<Value> = store
        .sighting_buckets(addr, &db)?
        .iter()
        .zip(&dl)
        .filter(|(b, _)| b.count > 0)
        .map(|(b, d)| json!([date(*d), b.count, b.avg_rssi]))
        .collect();
    let export_since = step["export_days"].as_i64().map(|d| utc(now - d * DAY_MS));
    let export: Vec<Value> = store
        .sightings_for_export(addresses, export_since)?
        .into_iter()
        .map(|(a, s)| json!([a, s.at.as_millis(), s.rssi]))
        .collect();
    Ok(json!({
        "sightings": pairs(&newest_first),
        "rssi_history": pairs(&store.rssi_history(addr, since)?),
        "recent": pairs(&recent),
        "hourly": nonzero(&hourly),
        "weekday": nonzero(&weekday),
        "daily": daily,
        "last_rssi": store.last_rssi(addr)?,
        "export": export,
        "oldest": store.oldest_sighting()?.map(UtcMs::as_millis),
        "last_seen": store.last_seen_map()?.into_iter().map(|(a, t)| json!([a, t.as_millis()])).collect::<Vec<_>>(),
    }))
}

#[test]
fn sightings_match_python() -> TestResult {
    let text = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/store_sightings.jsonl"),
    )?;
    let dir = tempfile::tempdir()?;
    let (mut steps, mut failures) = (0_usize, Vec::new());
    for line in text.lines() {
        let sc: Value = serde_json::from_str(line)?;
        let n = sc["scenario"].as_i64().unwrap_or_default();
        let addresses: Vec<&str> = sc["addresses"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let store = Store::open(
            dir.path().join(format!("g{n}.db")),
            &DbKey::generate()?,
            Options::default(),
        )?;
        for (i, step) in sc["steps"].as_array().into_iter().flatten().enumerate() {
            steps += 1;
            let addr = step["address"].as_str().unwrap_or_default();
            let now = utc(step["t"].as_i64().unwrap_or_default());
            let days = || u32::try_from(step["days"].as_u64().unwrap_or_default());
            let (want, got) = match step["op"].as_str().unwrap_or_default() {
                "upsert" => {
                    let obs = Observation {
                        address: addr.to_owned(),
                        rssi: step["rssi"].as_i64(),
                        ..Observation::default()
                    };
                    store.upsert_device(obs, now)?;
                    continue;
                }
                "cleanup" => {
                    let before = utc(now.as_millis() - i64::from(days()?) * DAY_MS);
                    (
                        step["result"].clone(),
                        json!(store.cleanup_old_sightings(before)?),
                    )
                }
                "prune" => {
                    if step["watched"].as_bool() == Some(true) {
                        store.set_watched(addr, true)?;
                    }
                    let min = step["min_sightings"].as_u64().unwrap_or_default();
                    (
                        step["result"].clone(),
                        json!(store.prune_stale_devices(days()?, min, now)?),
                    )
                }
                _ => {
                    let keys = [
                        "sightings",
                        "rssi_history",
                        "recent",
                        "hourly",
                        "weekday",
                        "daily",
                        "last_rssi",
                        "export",
                        "oldest",
                        "last_seen",
                    ];
                    let want = Value::Object(
                        keys.iter()
                            .map(|k| ((*k).to_owned(), step[*k].clone()))
                            .collect(),
                    );
                    (want, query(&store, step, &addresses)?)
                }
            };
            if want != got {
                failures.push(format!(
                    "scenario {n} step {i} {}:\n  want {want}\n  got  {got}",
                    step["op"]
                ));
            }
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
