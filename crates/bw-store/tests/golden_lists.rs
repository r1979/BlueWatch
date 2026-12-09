//! Device-list parity with Python 2.1 (`tests/golden/store_lists.jsonl`): a populated
//! database, then pages, exports, fixed lists, searches and priority lists.

use std::path::PathBuf;

use bw_model::{Device, Radio, UtcMs};
use bw_store::{
    DbKey, DeviceQuery, NotifyEvent, NotifyOverride, Observation, Options, SortColumn, Store,
    TypeFilter,
};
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

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .filter_map(|i| s.get(i..i + 2).and_then(|d| u8::from_str_radix(d, 16).ok()))
        .collect()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

fn addrs(v: &[Device]) -> Value {
    Value::from(v.iter().map(|d| d.address.clone()).collect::<Vec<_>>())
}

fn setup(store: &Store, sc: &Value) -> TestResult {
    let groups: Vec<String> = serde_json::from_value(sc["groups"].clone())?;
    store.write(move |t| {
        for g in &groups {
            t.execute("INSERT INTO device_groups (name) VALUES (?1)", [g])?;
        }
        Ok(())
    })?;
    let mut now = UtcMs::MIN;
    for step in sc["setup"].as_array().into_iter().flatten() {
        let a = s(&step["address"]);
        match s(&step["op"]) {
            "upsert" => {
                now = utc(step["t"].as_i64().unwrap_or_default());
                let obs = Observation {
                    address: a.to_owned(),
                    vendor: step["vendor"].as_str().map(str::to_owned),
                    name: step["name"].as_str().map(str::to_owned),
                    rssi: step["rssi"].as_i64(),
                    radio: step["radio"].as_str().and_then(Radio::parse),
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
            "group" => store.set_device_group(a, step["group"].as_i64())?,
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
            "notify" => store.set_device_notify(
                a,
                NotifyEvent::Arrive,
                Some(NotifyOverride::Always),
                now,
            )?,
            other => return Err(format!("unknown setup op {other}").into()),
        }
    }
    Ok(())
}

fn query_of(q: &Value) -> DeviceQuery {
    let flag = |k: &str| q[k].as_bool().unwrap_or_default();
    DeviceQuery {
        include_ignored: flag("include_ignored"),
        filter: match s(&q["filter"]) {
            "watched" => TypeFilter::Watched,
            "phone" => TypeFilter::Phone,
            "laptop" => TypeFilter::Laptop,
            "audio" => TypeFilter::Audio,
            "smart" => TypeFilter::Smart,
            "unknown" => TypeFilter::Unknown,
            _ => TypeFilter::All,
        },
        search: q["search"].as_str().map(str::to_owned),
        sort: match s(&q["sort"]) {
            "class" => SortColumn::Class,
            "mac" => SortColumn::Address,
            "vendor" => SortColumn::Vendor,
            "identifier" => SortColumn::Identifier,
            "sightings" => SortColumn::Sightings,
            "first_seen" => SortColumn::FirstSeen,
            "rssi" => SortColumn::Rssi,
            "group" => SortColumn::Group,
            _ => SortColumn::LastSeen,
        },
        descending: s(&q["direction"]) != "asc",
        exclude_randomized: flag("exclude_randomized"),
        group_ids: q["group_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_i64)
            .collect(),
        show_all: flag("show_all"),
        hide_classified: flag("hide_classified"),
        hide_grouped: flag("hide_grouped"),
        active_within_ms: q["active_within_seconds"].as_i64().map(|s| s * 1000),
        first_seen_within_ms: match q["first_seen_filter"].as_str() {
            Some("6h") => Some(6 * HOUR_MS),
            Some("12h") => Some(12 * HOUR_MS),
            Some("24h") => Some(24 * HOUR_MS),
            Some("48h") => Some(48 * HOUR_MS),
            Some("7d") => Some(7 * 24 * HOUR_MS),
            Some("30d") => Some(30 * 24 * HOUR_MS),
            _ => None,
        },
        hide_nameless: flag("hide_nameless"),
        hide_apple: flag("hide_apple"),
    }
}

/// 2.1's export takes only these six filters; the rest stay at their defaults.
fn export_query(dq: &DeviceQuery) -> DeviceQuery {
    DeviceQuery {
        include_ignored: dq.include_ignored,
        filter: dq.filter,
        search: dq.search.clone(),
        sort: dq.sort,
        descending: dq.descending,
        exclude_randomized: dq.exclude_randomized,
        ..DeviceQuery::default()
    }
}

fn compare(failures: &mut Vec<String>, what: &str, want: &Value, got: &Value) {
    if want != got {
        failures.push(format!("{what}:\n  want {want}\n  got  {got}"));
    }
}

fn check(store: &Store, sc: &Value, n: i64, failures: &mut Vec<String>) -> Res<usize> {
    let now = utc(sc["now"].as_i64().unwrap_or_default());
    let mut checks = 0;
    for (i, q) in sc["queries"].as_array().into_iter().flatten().enumerate() {
        let dq = query_of(q);
        let page = u32::try_from(q["page"].as_u64().unwrap_or(1))?;
        let size = u32::try_from(q["page_size"].as_u64().unwrap_or(50))?;
        let (rows, total) = store.devices_page(&dq, page, size, now)?;
        let got = json!({
            "result": rows.iter().map(|r| json!([r.device.address, r.last_rssi])).collect::<Vec<_>>(),
            "total": total,
            "export": addrs(&store.devices_export(&export_query(&dq), now)?),
        });
        let want = json!({"result": q["result"], "total": q["total"], "export": q["export"]});
        compare(
            failures,
            &format!("scenario {n} query {i} {q}"),
            &want,
            &got,
        );
        checks += 1;
    }
    let lists = &sc["lists"];
    let mut notify: Vec<String> = store
        .devices_with_notify_override()?
        .into_iter()
        .map(|d| d.address)
        .collect();
    notify.sort();
    let mut by_group = serde_json::Map::new();
    for g in lists["by_group"]
        .as_object()
        .into_iter()
        .flat_map(serde_json::Map::keys)
    {
        by_group.insert(g.clone(), addrs(&store.devices_by_group(g.parse()?)?));
    }
    let got = json!({
        "all": addrs(&store.all_devices(true)?),
        "all_unignored": addrs(&store.all_devices(false)?),
        "watched": addrs(&store.watched_devices()?),
        "by_group": by_group,
        "identity": addrs(&store.identity_members(1)?),
        "notify": notify,
    });
    compare(failures, &format!("scenario {n} lists"), lists, &got);
    for (i, sq) in sc["searches"].as_array().into_iter().flatten().enumerate() {
        let hits = store.search_devices(
            sq["text"].as_str(),
            sq["from"].as_i64().map(utc),
            sq["to"].as_i64().map(utc),
        )?;
        let got = Value::from(
            hits.iter()
                .map(|h| {
                    json!([
                        h.device.address,
                        h.range_sightings,
                        h.range_first.map(UtcMs::as_millis),
                        h.range_last.map(UtcMs::as_millis)
                    ])
                })
                .collect::<Vec<_>>(),
        );
        compare(
            failures,
            &format!("scenario {n} search {i} {sq}"),
            &sq["result"],
            &got,
        );
        checks += 1;
    }
    for (i, p) in sc["priority"].as_array().into_iter().flatten().enumerate() {
        let types: Vec<&str> = p["types"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let since = utc(now.as_millis() - p["minutes"].as_i64().unwrap_or_default() * 60_000);
        let limit = usize::try_from(p["limit_used"].as_u64().unwrap_or(25))?;
        compare(
            failures,
            &format!("scenario {n} priority {i}"),
            &p["result"],
            &addrs(&store.priority_devices(&types, since, limit)?),
        );
        checks += 1;
    }
    Ok(checks + 1)
}

#[test]
fn lists_match_python() -> TestResult {
    let text = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/store_lists.jsonl"),
    )?;
    let dir = tempfile::tempdir()?;
    let (mut checks, mut failures) = (0_usize, Vec::new());
    for line in text.lines() {
        let sc: Value = serde_json::from_str(line)?;
        let n = sc["scenario"].as_i64().unwrap_or_default();
        let store = Store::open(
            dir.path().join(format!("l{n}.db")),
            &DbKey::generate()?,
            Options::default(),
        )?;
        setup(&store, &sc)?;
        checks += check(&store, &sc, n, &mut failures)?;
    }
    assert!(checks > 1000, "corpus too small: {checks}");
    assert!(
        failures.is_empty(),
        "{} of {checks} checks differ:\n{}",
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
