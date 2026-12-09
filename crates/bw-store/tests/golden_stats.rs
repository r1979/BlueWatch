//! Statistics parity with Python 2.1 (`tests/golden/store_stats.jsonl`).
//!
//! The fixture runs with TZ=UTC, so local days and hours are UTC ones here. The day ring's
//! and day profile's hourly figures are rebuilt from the bucket primitives the way the UI
//! will fold them.

use std::path::PathBuf;

use bw_model::UtcMs;
use bw_store::{DashboardStats, DbKey, GlobalStats, LiveStats, Observation, Options, Store};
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

const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 86_400_000;

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .filter_map(|i| s.get(i..i + 2).and_then(|d| u8::from_str_radix(d, 16).ok()))
        .collect()
}

fn ms(v: i64) -> UtcMs {
    utc(v)
}

/// Hour bounds from `start` (a whole hour) for `hours` hours.
fn hour_bounds(start: i64, hours: i64) -> Vec<UtcMs> {
    (0..=hours).map(|i| ms(start + i * HOUR_MS)).collect()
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

fn setup(store: &Store, sc: &Value) -> TestResult {
    let mut now = UtcMs::MIN;
    for step in sc["setup"].as_array().into_iter().flatten() {
        let a = step["address"].as_str().unwrap_or_default();
        match step["op"].as_str().unwrap_or_default() {
            "upsert" => {
                now = ms(step["t"].as_i64().unwrap_or_default());
                let obs = Observation {
                    address: a.to_owned(),
                    name: step["name"].as_str().map(str::to_owned),
                    rssi: step["rssi"].as_i64(),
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
            "watched" => store.set_watched(a, true)?,
            "ignored" => store.set_ignored(a, true)?,
            "type" => store.set_device_type(a, step["value"].as_str())?,
            "merge" => {
                let group: Vec<&str> = step["addresses"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                store.merge_devices_into_identity(&group, "Merged", now)?;
            }
            other => return Err(format!("unknown setup op {other}").into()),
        }
    }
    Ok(())
}

fn dashboard(d: DashboardStats) -> Value {
    let f = d.filter_counts;
    json!({
        "total": d.total, "randomized_count": d.randomized_count, "active_today": d.active_today,
        "new_past_hour": d.new_past_hour,
        "filter_counts": {"all": f.all, "watched": f.watched, "phone": f.phone, "laptop": f.laptop,
                          "audio": f.audio, "smart": f.smart, "unknown": f.unknown},
    })
}

fn global(g: GlobalStats) -> Value {
    json!({"total_devices": g.total_devices, "active_today": g.active_today, "total_sightings": g.total_sightings})
}

fn live(l: &LiveStats) -> Value {
    json!({
        "total_devices": l.total_devices, "active_now": l.active_now, "new_today": l.new_today,
        "new_today_fixed": l.new_today_fixed,
        "most_seen": l.most_seen.iter().map(|m| json!({
            "mac": m.address, "vendor": m.vendor, "friendly_name": m.friendly_name,
            "total_sightings": m.total_sightings,
        })).collect::<Vec<_>>(),
    })
}

/// 2.1 `get_hourly_profile`: device-hours per hour of day since the hour `days` back, per day.
fn hourly_profile(store: &Store, now: i64, days: i64) -> Res<Value> {
    let start = (now - days * DAY_MS).div_euclid(HOUR_MS) * HOUR_MS;
    let hours = now.div_euclid(HOUR_MS) * HOUR_MS / HOUR_MS - start / HOUR_MS + 1;
    let mut out = [0_u64; 24];
    for (i, c) in store
        .presence_buckets(&hour_bounds(start, hours))?
        .iter()
        .enumerate()
    {
        let h = usize::try_from((start / HOUR_MS + i64::try_from(i)?).rem_euclid(24))?;
        if let Some(slot) = out.get_mut(h) {
            *slot += c;
        }
    }
    #[expect(clippy::cast_precision_loss, reason = "small counts")]
    Ok(Value::from(
        out.iter()
            .map(|&c| c as f64 / days as f64)
            .collect::<Vec<_>>(),
    ))
}

/// The hourly part of 2.1 `get_day_ring`: today against the median of earlier days.
fn day_ring(store: &Store, now: i64, usual_days: i64, addresses: &[&str]) -> Res<Value> {
    let day = now.div_euclid(DAY_MS);
    let hour_now = (now - day * DAY_MS) / HOUR_MS;
    let span = hour_bounds((day - usual_days) * DAY_MS, (usual_days + 1) * 24);
    let counts = store.presence_buckets(&span)?;
    let per_day: Vec<&[u64]> = counts.chunks(24).collect();
    let (earlier, today) = per_day.split_at(per_day.len() - 1);
    let earlier: Vec<&&[u64]> = earlier
        .iter()
        .filter(|d| d.iter().any(|&c| c > 0))
        .collect();
    let today_bounds = hour_bounds(day * DAY_MS, 24);
    let fresh = store.first_seen_buckets(&today_bounds)?;
    let mut hours = Vec::new();
    for h in 0..24_usize {
        let mut vals: Vec<u64> = earlier.iter().filter_map(|d| d.get(h).copied()).collect();
        vals.sort_unstable();
        let shown = i64::try_from(h)? <= hour_now;
        hours.push(json!({
            "h": h,
            "today": shown.then(|| today.first().and_then(|t| t.get(h)).copied().unwrap_or(0)),
            "usual": vals.get(vals.len() / 2),
            "new": shown.then(|| fresh.get(h).copied().unwrap_or(0)),
        }));
    }
    let presence: serde_json::Map<String, Value> = store
        .presence_by_address(addresses, &today_bounds)?
        .into_iter()
        .map(|(a, p)| (a, Value::from(p)))
        .collect();
    Ok(json!({"hours": hours, "presence": presence}))
}

/// The hourly part of 2.1 `get_device_day_profile`.
fn day_profile(store: &Store, now: i64, address: &str, days: i64) -> Res<Value> {
    let first_day = (now - (days - 1) * DAY_MS).div_euclid(DAY_MS);
    let buckets =
        store.identity_sighting_buckets(address, &hour_bounds(first_day * DAY_MS, days * 24))?;
    let days_n = usize::try_from(days)?;
    let mut hours = Vec::new();
    for h in 0..24 {
        let cells: Vec<_> = (0..days_n)
            .filter_map(|d| buckets.get(d * 24 + h))
            .collect();
        hours.push(json!({
            "present": cells.iter().map(|b| b.count > 0).collect::<Vec<_>>(),
            "rssi": cells.iter().map(|b| b.avg_rssi).collect::<Vec<_>>(),
            "lo": cells.iter().filter_map(|b| b.min_rssi).min(),
            "hi": cells.iter().filter_map(|b| b.max_rssi).max(),
            "sightings": cells.iter().map(|b| b.count).sum::<u64>(),
        }));
    }
    let addresses = store
        .get_device(address)?
        .and_then(|d| d.identity_mac_count)
        .unwrap_or(1);
    Ok(json!({"first_day": date(first_day), "addresses": addresses, "hours": hours}))
}

fn check(store: &Store, c: &Value) -> Res<(Value, Value)> {
    let now = c["t"].as_i64().unwrap_or_default();
    let today = ms(now.div_euclid(DAY_MS) * DAY_MS);
    let window = c["window"].as_i64().unwrap_or_default();
    let limit = u32::try_from(c["limit"].as_u64().unwrap_or_default())?;
    let ring_addresses: Vec<&str> = c["ring_addresses"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let got = json!({
        "dashboard": [dashboard(store.dashboard_stats(true, today, ms(now))?),
                      dashboard(store.dashboard_stats(false, today, ms(now))?)],
        "global": [global(store.global_stats(true, today)?), global(store.global_stats(false, today)?)],
        "live": live(&store.live_stats(ms(now - window * 1000), today, limit)?),
        "hourly_profile": hourly_profile(store, now, c["profile_days"].as_i64().unwrap_or(1))?,
        "ring": day_ring(store, now, c["ring_usual_days"].as_i64().unwrap_or(7), &ring_addresses)?,
        "day_profile": day_profile(
            store,
            now,
            c["day_profile_address"].as_str().unwrap_or_default(),
            c["day_profile_days"].as_i64().unwrap_or(1),
        )?,
    });
    let keys = [
        "dashboard",
        "global",
        "live",
        "hourly_profile",
        "ring",
        "day_profile",
    ];
    let want = Value::Object(
        keys.iter()
            .map(|k| ((*k).to_owned(), c[*k].clone()))
            .collect(),
    );
    Ok((want, got))
}

#[test]
fn stats_match_python() -> TestResult {
    let text = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/store_stats.jsonl"),
    )?;
    let dir = tempfile::tempdir()?;
    let (mut checks, mut failures) = (0_usize, Vec::new());
    for line in text.lines() {
        let sc: Value = serde_json::from_str(line)?;
        let n = sc["scenario"].as_i64().unwrap_or_default();
        let store = Store::open(
            dir.path().join(format!("t{n}.db")),
            &DbKey::generate()?,
            Options::default(),
        )?;
        setup(&store, &sc)?;
        for (i, c) in sc["checks"].as_array().into_iter().flatten().enumerate() {
            checks += 1;
            let (want, got) = check(&store, c)?;
            if want != got {
                for k in want.as_object().into_iter().flat_map(serde_json::Map::keys) {
                    if want[k] != got[k] {
                        failures.push(format!(
                            "scenario {n} check {i} {k}:\n  want {}\n  got  {}",
                            want[k], got[k]
                        ));
                    }
                }
            }
        }
    }
    assert!(checks >= 150, "corpus too small: {checks}");
    assert!(
        failures.is_empty(),
        "{} differences in {checks} checks:\n{}",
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
