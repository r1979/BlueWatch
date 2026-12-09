//! 2.1 import parity (`tests/golden/import_v21.sql`, `import_v21.json`).
//!
//! The source is a database Python 2.1 wrote itself in Europe/Rome over the night the clocks
//! went back, plus rows a long-lived 2.1 database can hold. The expected rows were derived
//! from it with Python's own time-zone handling; here it is imported (stopped once and
//! resumed) and every table, device and setting is compared.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bluewatch_import::{ZoneClock, run};
use bw_model::{
    Confidence, LinkMethod, MeshSettings, MeterRegion, NotifyMode, RfSettings, Settings, UtcMs,
};
use bw_store::{
    DbKey, Error, KeyProvider as _, KeyfileProvider, LEGACY_SETTINGS_KEY, MESH_TX_KEY_SECRET,
    Options, Store,
};
use serde_json::{Value, json};

use clap as _;
use jiff as _;
use thiserror as _;

/// An instant from test data. Test data stays inside [`UtcMs`]'s range (ADR-028); a value
/// outside it is a broken test and fails it.
#[expect(clippy::unwrap_used, reason = "out-of-range test data is a test bug")]
fn utc(ms: i64) -> UtcMs {
    UtcMs::from_millis(ms).unwrap()
}

type TestResult = Result<(), Box<dyn std::error::Error>>;
type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn golden(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/golden")
        .join(name)
}

/// Writes the 2.1 dump to a plain SQLite file.
fn source(dir: &Path) -> Res<PathBuf> {
    let path = dir.join("bluewatch.db");
    let conn = rusqlite::Connection::open(&path)?;
    conn.execute_batch(&std::fs::read_to_string(golden("import_v21.sql"))?)?;
    Ok(path)
}

/// Numbers compare as numbers whatever their JSON spelling (`21` and `21.0`).
fn norm(v: Value) -> Value {
    match v {
        Value::Number(n) => n.as_f64().map_or(Value::Null, |f| json!(f)),
        Value::Array(a) => Value::Array(a.into_iter().map(norm).collect()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, norm(v))).collect()),
        v => v,
    }
}

fn sorted(rows: Vec<Value>) -> Vec<Value> {
    let mut rows: Vec<Value> = rows.into_iter().map(norm).collect();
    rows.sort_by_key(Value::to_string);
    rows
}

fn cell(v: rusqlite::types::Value) -> Value {
    use rusqlite::types::Value as V;
    match v {
        V::Null | V::Blob(_) => Value::Null,
        V::Integer(i) => json!(i),
        V::Real(f) => json!(f),
        V::Text(s) => serde_json::from_str::<Value>(&s)
            .ok()
            .filter(Value::is_object)
            .unwrap_or(Value::String(s)),
    }
}

fn rows(store: &Store, sql: &str) -> Res<Vec<Value>> {
    let sql = sql.to_owned();
    Ok(store.read(move |c| {
        let mut st = c.prepare(&sql)?;
        let n = st.column_count();
        let rows = st.query_map([], |r| {
            (0..n)
                .map(|i| r.get::<_, rusqlite::types::Value>(i).map(cell))
                .collect::<rusqlite::Result<Vec<_>>>()
                .map(Value::Array)
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })?)
}

const TABLES: &[(&str, &str)] = &[
    (
        "device_groups",
        "SELECT id, name, color, icon, parent_id FROM device_groups",
    ),
    (
        "sightings",
        "SELECT d.address, s.at_ms, s.rssi FROM sightings s JOIN devices d ON d.id = s.device_id",
    ),
    (
        "hourly_seen",
        "SELECT h.hour_ms, d.address FROM hourly_seen h JOIN devices d ON d.id = h.device_id",
    ),
    ("identities", "SELECT id, name, created_ms FROM identities"),
    (
        "type_alerts",
        "SELECT id, address, device_type, reason, first_ms, last_ms, dismissed_ms FROM type_alerts",
    ),
    (
        "ears",
        "SELECT id, name, created_ms, last_contact_ms, last_address, software, heard_total FROM ears",
    ),
    (
        "ear_heard",
        "SELECT d.address, e.ear_id, e.listener, e.last_heard_ms, e.last_rssi, e.best_rssi, e.hits \
         FROM ear_heard e JOIN devices d ON d.id = e.device_id",
    ),
    (
        "crowd_buckets",
        "SELECT minutes, bucket_ms, people, devices, addresses FROM crowd_buckets",
    ),
    (
        "wigle_lookup_cache",
        "SELECT address, vendor, checked_ms FROM wigle_lookup_cache",
    ),
    (
        "rf_log",
        "SELECT id, at_ms, model, device_key, rssi, raw_json FROM rf_log",
    ),
    (
        "rf_band",
        "SELECT freq, bucket_ms, avg, max, n, decodes FROM rf_band",
    ),
    (
        "rf_band_events",
        "SELECT freq, started_ms, ended_ms, baseline, peak FROM rf_band_events",
    ),
    ("rf_hits", "SELECT key, at_ms, cat, info FROM rf_hits"),
    (
        "rf_readings",
        "SELECT device_key, at_ms, values_json, rssi FROM rf_readings",
    ),
    (
        "mesh_messages",
        "SELECT id, received_ms, network, text, repeats FROM mesh_messages",
    ),
    (
        "mesh_nodes",
        "SELECT network, node, first_seen_ms, last_seen_ms, packets, telemetry_ms FROM mesh_nodes",
    ),
    ("mesh_hits", "SELECT network, node, at_ms FROM mesh_hits"),
    (
        "mesh_signal",
        "SELECT network, at_ms, packets FROM mesh_signal",
    ),
    (
        "mesh_links",
        "SELECT network, a, b, packets, last_seen_ms FROM mesh_links",
    ),
    (
        "mesh_telemetry",
        "SELECT network, node, at_ms, battery FROM mesh_telemetry",
    ),
    (
        "mesh_positions",
        "SELECT network, node, at_ms, lat, lon FROM mesh_positions",
    ),
];

fn hex_str(b: &[u8]) -> String {
    use std::fmt::Write as _;
    b.iter().fold(String::new(), |mut s, x| {
        let _ok = write!(s, "{x:02x}").is_ok();
        s
    })
}

fn device_json(d: &bw_model::Device, identities: &HashMap<i64, String>) -> Value {
    let ms = |t: Option<UtcMs>| t.map(UtcMs::as_millis);
    let live: serde_json::Map<String, Value> = [
        "apple_activity",
        "samsung_status",
        "fastpair_battery",
        "drone",
        "rf",
        "dult",
        "adv",
    ]
    .iter()
    .map(|k| {
        let v = d.live.iter().find(|l| l.kind.as_str() == *k);
        ((*k).to_owned(), v.map_or(Value::Null, |l| l.value.clone()))
    })
    .collect();
    json!({
        "vendor": d.vendor, "friendly_name": d.friendly_name, "radio": d.radio.as_str(),
        "auto_type": d.auto_type, "auto_confidence": d.auto_confidence.map(Confidence::as_str),
        "first_seen_ms": ms(d.first_seen), "last_seen_ms": ms(d.last_seen),
        "total_sightings": d.total_sightings, "service_uuids": d.service_uuids,
        "manufacturer_data": d.manufacturer_data.iter().map(|(k, v)| json!([k, hex_str(v)])).collect::<Vec<_>>(),
        "service_data": d.service_data.iter().map(|(k, v)| json!([k, hex_str(v)])).collect::<Vec<_>>(),
        "device_class": d.device_class, "appearance": d.appearance,
        "name_conflict_ms": ms(d.name_conflict_at), "name_conflict_name": d.name_conflict_name,
        "identity": d.identity_id.and_then(|i| identities.get(&i).cloned()),
        "identity_link_method": d.identity_link_method.map(LinkMethod::as_str),
        "identity_mac_count": d.identity_mac_count, "live": live,
        "device_type": d.device_type, "manual_confidence": d.manual_confidence.map(Confidence::as_str),
        "ignored": d.ignored, "watched": d.watched, "notes": d.notes,
        "new_device_notified": d.new_device_notified,
        "notify_arrive": d.notify_arrive.map(NotifyMode::as_str),
        "notify_arrive_expires_ms": ms(d.notify_arrive_expires),
        "notify_depart": d.notify_depart.map(NotifyMode::as_str),
        "notify_depart_expires_ms": ms(d.notify_depart_expires),
        "group_id": d.group_id,
    })
}

fn opt_text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}

fn lines(v: &Value) -> Vec<String> {
    v.as_str()
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

fn n32(v: &Value) -> u32 {
    u32::try_from(v.as_i64().unwrap_or_default().max(0)).unwrap_or(u32::MAX)
}

/// 2.1's `get_settings()` answer in v1 terms.
fn settings_from_21(s: &Value) -> Settings {
    Settings {
        ntfy_topic: opt_text(&s["ntfy_topic"]),
        ntfy_enabled: s["ntfy_enabled"] == true,
        ntfy_server: opt_text(&s["ntfy_server"]),
        notify_new_device: s["notify_new_device"] == true,
        type_alert_types: s["type_alert_types"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| t.as_str().map(str::to_owned))
            .collect(),
        notify_watched_return: s["notify_watched_return"] == true,
        notify_watched_leave: s["notify_watched_leave"] == true,
        notify_watched_approach: s["notify_watched_approach"] == true,
        watched_absence_minutes: n32(&s["watched_absence_minutes"]),
        watched_return_minutes: n32(&s["watched_return_minutes"]),
        new_device_threshold_minutes: n32(&s["new_device_threshold_minutes"]),
        heartbeat_url: opt_text(&s["heartbeat_url"]),
        heartbeat_interval: n32(&s["heartbeat_interval"]),
        prune_days: n32(&s["prune_days"]),
        prune_min_sightings: n32(&s["prune_min_sightings"]),
        device_retention_days: n32(&s["device_retention_days"]),
        web_port: s["web_port"]
            .as_u64()
            .and_then(|p| u16::try_from(p).ok())
            .filter(|p| *p > 0),
        ble_spam_alert_enabled: s["ble_spam_alert_enabled"] == true,
        ble_spam_threshold: n32(&s["ble_spam_threshold"]),
        ble_spam_window_seconds: n32(&s["ble_spam_window_seconds"]),
        tracker_follow_alert_enabled: s["tracker_follow_alert_enabled"] == true,
        drone_alert_enabled: s["drone_alert_enabled"] == true,
        min_alert_confidence: s["min_alert_confidence"]
            .as_str()
            .and_then(Confidence::parse)
            .unwrap_or(Confidence::Low),
        watch_names: lines(&s["watch_names"]),
        tracker_follow_min_sightings: n32(&s["tracker_follow_min_sightings"]),
        tracker_follow_min_minutes: n32(&s["tracker_follow_min_minutes"]),
        tracker_follow_max_gap_minutes: n32(&s["tracker_follow_max_gap_minutes"]),
        trusted_ssids: lines(&s["trusted_ssids"]),
        trusted_learn_days: n32(&s["trusted_learn_days"]),
        rf_jam_alert_enabled: s["rf_jam_alert_enabled"] == true,
        rf_jam_threshold_db: n32(&s["rf_jam_threshold_db"]),
        rf_jam_minutes: n32(&s["rf_jam_minutes"]),
    }
}

fn check_settings(store: &Store, want: &Value, failures: &mut Vec<String>) -> TestResult {
    if store.settings()? != settings_from_21(&want["settings_21"]) {
        failures.push(format!("settings: {:?}", store.settings()?));
    }
    let mesh: MeshSettings = serde_json::from_value(want["mesh_21"].clone())?;
    if store.mesh_settings()? != mesh.normalized() {
        failures.push(format!("mesh settings: {:?}", store.mesh_settings()?));
    }
    let rf = &want["rf_21"];
    let rf = RfSettings {
        enabled: rf["enabled"] == true,
        frequencies: rf["frequencies"].as_str().unwrap_or_default().to_owned(),
        meters: MeterRegion::parse(rf["meters"].as_str().unwrap_or_default()).ok_or("meters")?,
    };
    if store.rf_settings()? != rf {
        failures.push(format!("rf settings: {:?}", store.rf_settings()?));
    }
    let raw = &want["raw_settings"];
    let mut secrets: Vec<(String, String)> = [
        "ntfy_token",
        "wigle_api_name",
        "wigle_api_token",
        "site_token_hash",
    ]
    .iter()
    .filter_map(|k| opt_text(&raw[*k]).map(|v| ((*k).to_owned(), v)))
    .collect();
    if let Some(cfg) = raw["mesh_config"].as_str()
        && let Ok(cfg) = serde_json::from_str::<Value>(cfg)
        && let Some(key) = opt_text(&cfg["tx_key"])
    {
        secrets.push((MESH_TX_KEY_SECRET.to_owned(), key));
    }
    secrets.sort();
    let mut got = Vec::new();
    for (name, _) in store.secret_names()? {
        let v = store.secret(&name)?.ok_or("secret")?;
        got.push((name, String::from_utf8(v.to_vec())?));
    }
    got.sort();
    if got != secrets {
        failures.push(format!(
            "secrets {:?}",
            got.iter().map(|g| &g.0).collect::<Vec<_>>()
        ));
    }
    let legacy: HashMap<String, String> = store.setting(LEGACY_SETTINGS_KEY)?.unwrap_or_default();
    for key in ["sites", "exclude_list", "mesh_config"] {
        if raw.get(key).is_some() != legacy.contains_key(key) {
            failures.push(format!("legacy {key}"));
        }
    }
    if legacy.contains_key("auth_password_hash") || legacy.contains_key("ntfy_token") {
        failures.push("legacy holds a credential".into());
    }
    Ok(())
}

fn check_devices(store: &Store, want: &Value, failures: &mut Vec<String>) -> TestResult {
    let identities: HashMap<i64, String> = rows(store, "SELECT id, name FROM identities")?
        .into_iter()
        .filter_map(|r| Some((r[0].as_i64()?, r[1].as_str()?.to_owned())))
        .collect();
    let devices = want["devices"].as_object().ok_or("devices")?;
    for (mac, w) in devices {
        let Some(d) = store.get_device(mac)? else {
            failures.push(format!("device {mac} missing"));
            continue;
        };
        let got = device_json(&d, &identities);
        let fields: Vec<&String> = w.as_object().ok_or("device")?.keys().collect();
        for f in fields.into_iter().filter(|f| *f != "unreadable") {
            if norm(got[f].clone()) != norm(w[f].clone()) {
                failures.push(format!("device {mac} {f}: want {} got {}", w[f], got[f]));
            }
        }
    }
    let count = rows(store, "SELECT count(*) FROM devices")?;
    if count.first().and_then(|r| r[0].as_u64()) != Some(u64::try_from(devices.len())?) {
        failures.push(format!("{count:?} devices, want {}", devices.len()));
    }
    Ok(())
}

fn open(dir: &Path) -> Res<Store> {
    let key = KeyfileProvider::new(dir.join("key")).key()?;
    Ok(Store::open(dir.join("v3.db"), &key, Options::default())?)
}

#[test]
fn import_matches_python() -> TestResult {
    let want: Value = serde_json::from_str(&std::fs::read_to_string(golden("import_v21.json"))?)?;
    let dir = tempfile::tempdir()?;
    let src = source(dir.path())?;
    let before = std::fs::read(&src)?;
    let clock = ZoneClock::new(want["zone"].as_str())?;
    // Stop after three batches, then resume with the command-line entry point.
    {
        let store = open(dir.path())?;
        let mut calls = 0;
        let r = store.import_v21(&src, &clock, utc(0), &mut |_| {
            calls += 1;
            calls < 3
        });
        assert!(matches!(r, Err(Error::Import(_))), "{r:?}");
    }
    let mut log = Vec::new();
    let report = run(
        &src,
        &dir.path().join("v3.db"),
        &dir.path().join("key"),
        &clock,
        &mut log,
    )?;
    assert_eq!(std::fs::read(&src)?, before, "the source was written to");
    let store = open(dir.path())?;
    assert_eq!(store.import_report()?.as_ref(), Some(&report));
    assert!(matches!(
        store.import_v21(&src, &clock, utc(0), &mut |_| true),
        Err(Error::Import(_))
    ));
    let mut failures = Vec::new();
    for (name, sql) in TABLES {
        let got = sorted(rows(&store, sql)?);
        let expected = sorted(want["rows"][*name].as_array().cloned().unwrap_or_default());
        if got != expected {
            failures.push(format!(
                "{name}: {} rows, want {}; first difference {:?}",
                got.len(),
                expected.len(),
                got.iter().zip(&expected).find(|(g, e)| g != e)
            ));
        }
    }
    check_settings(&store, &want, &mut failures)?;
    check_devices(&store, &want, &mut failures)?;
    for (table, n) in want["rows"]["counts"].as_object().ok_or("counts")? {
        if ["irk_keys", "custom_types", "name_vendor_map"].contains(&table.as_str()) {
            let got = rows(&store, &format!("SELECT count(*) FROM {table}"))?;
            if got.first().map(|r| &r[0]) != Some(n) {
                failures.push(format!("{table}: {got:?} want {n}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

#[test]
fn refuses_a_used_target_and_a_foreign_source() -> TestResult {
    let dir = tempfile::tempdir()?;
    let src = source(dir.path())?;
    let clock = ZoneClock::new(Some("UTC"))?;
    let store = Store::open(
        dir.path().join("used.db"),
        &DbKey::generate()?,
        Options::default(),
    )?;
    store.set_setting("x", &1)?;
    let r = store.import_v21(&src, &clock, utc(0), &mut |_| true);
    assert!(matches!(r, Err(Error::Import(m)) if m.contains("not empty")));
    let other = dir.path().join("other.db");
    rusqlite::Connection::open(&other)?.execute_batch("CREATE TABLE devices (mac TEXT);")?;
    let fresh = Store::open(
        dir.path().join("fresh.db"),
        &DbKey::generate()?,
        Options::default(),
    )?;
    let r = fresh.import_v21(&other, &clock, utc(0), &mut |_| true);
    assert!(matches!(r, Err(Error::Import(m)) if m.contains("not a Python 2.1 database")));
    Ok(())
}

#[test]
fn refuses_to_resume_from_a_changed_source() -> TestResult {
    let dir = tempfile::tempdir()?;
    let src = source(dir.path())?;
    let clock = ZoneClock::new(Some("UTC"))?;
    let store = Store::open(
        dir.path().join("t.db"),
        &DbKey::generate()?,
        Options::default(),
    )?;
    let r = store.import_v21(&src, &clock, utc(0), &mut |_| false);
    assert!(matches!(r, Err(Error::Import(_))));
    rusqlite::Connection::open(&src)?
        .execute_batch("INSERT INTO custom_types VALUES ('a', 'b', 'c');")?;
    let r = store.import_v21(&src, &clock, utc(0), &mut |_| true);
    assert!(matches!(r, Err(Error::Import(m)) if m.contains("changed")));
    Ok(())
}

#[test]
fn command_line_imports_and_reports() -> TestResult {
    let dir = tempfile::tempdir()?;
    let src = source(dir.path())?;
    let exe = env!("CARGO_BIN_EXE_bluewatch-import");
    let args = |tz: &str| {
        let mut c = std::process::Command::new(exe);
        c.arg("--source")
            .arg(&src)
            .arg("--target")
            .arg(dir.path().join("cli.db"))
            .arg("--key-file")
            .arg(dir.path().join("cli.key"))
            .arg("--tz")
            .arg(tz);
        c
    };
    let bad = args("Mars/Olympus").output()?;
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("time zone"));
    let ok = args("Europe/Rome").output()?;
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let out = String::from_utf8_lossy(&ok.stdout);
    assert!(out.contains("sightings") && out.contains("passwords are not imported"));
    let again = args("Europe/Rome").output()?;
    assert!(String::from_utf8_lossy(&again.stderr).contains("already holds"));
    Ok(())
}
