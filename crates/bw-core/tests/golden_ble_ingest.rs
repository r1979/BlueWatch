//! End-to-end slice with 2.1 parity: fake BLE source → `ingest_ble` → real (SQLCipher) store,
//! checked against `tests/golden/store_devices.jsonl`.
//!
//! Each fixture scenario is replayed in order, twice. BLE observations (no radio other than
//! BLE, no device class, no sub-GHz state) go through the fake radio and the ingest loop; any
//! other observation is written straight to the store, as its own radio would.
//! - Step by step: every BLE observation is its own ingest run, and the device must read back
//!   exactly as 2.1 stored it after that step.
//! - Batched: consecutive BLE observations share one run (one source, one channel), which must
//!   report 2.1's count of new devices; the run's last address must read back as 2.1 stored it.
//!   Earlier addresses in the run are not compared at the end: a later step for another address
//!   can rightly change them (identity linking), and the fixture only records the stepped one.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use bw_core::{IngestStats, Vendors, ingest_ble};
use bw_decode::Irk;
use bw_model::{BdAddr, Confidence, Device, LinkMethod, Radio, UtcMs};
use bw_radio_ble::{Advertisement, FakeSource};
use bw_store::{DbKey, Observation, Options, Store};
use serde_json::{Value, json};
use thiserror as _;
use tokio::sync::watch;
use zeroize::Zeroizing;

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

fn pairs<T>(o: &Value, k: &str, key: impl Fn(&Value) -> Option<T>) -> Vec<(T, Vec<u8>)> {
    o[k].as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| Some((key(&p[0])?, hex(p[1].as_str()?))))
        .collect()
}

fn uuids(o: &Value) -> Vec<String> {
    o["service_uuids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(s)
        .collect()
}

/// The fixture's observation, as the store's golden test builds it.
fn observation(o: &Value) -> Observation {
    Observation {
        address: s(&o["address"]).unwrap_or_default(),
        vendor: s(&o["vendor"]),
        name: s(&o["name"]),
        rssi: o["rssi"].as_i64(),
        service_uuids: uuids(o),
        radio: o["radio"].as_str().and_then(Radio::parse),
        device_class: o["device_class"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok()),
        manufacturer_data: pairs(o, "manufacturer_data", |v| u16::try_from(v.as_u64()?).ok()),
        service_data: pairs(o, "service_data", |v| v.as_str().map(str::to_owned)),
        appearance: o["appearance"].as_u64().and_then(|v| u32::try_from(v).ok()),
        rf_state: Some(o["rf_state"].clone()).filter(|v| !v.is_null()),
    }
}

/// The same observation as a BLE radio would report it, if it is one.
fn advertisement(o: &Value, t: UtcMs) -> Option<Advertisement> {
    let ble = matches!(o["radio"].as_str(), None | Some("ble"))
        && o["device_class"].is_null()
        && o["rf_state"].is_null();
    if !ble {
        return None;
    }
    let text = o["address"].as_str()?;
    let address = BdAddr::parse(text).ok().filter(|a| a.to_string() == text)?;
    let rssi = match o["rssi"].as_i64() {
        Some(r) => Some(i16::try_from(r).ok()?),
        None => None,
    };
    let appearance = match o["appearance"].as_u64() {
        Some(a) => Some(u16::try_from(a).ok()?),
        None => None,
    };
    Some(Advertisement {
        address,
        name: s(&o["name"]),
        rssi,
        service_uuids: uuids(o),
        manufacturer_data: pairs(o, "manufacturer_data", |v| u16::try_from(v.as_u64()?).ok()),
        service_data: pairs(o, "service_data", |v| v.as_str().map(str::to_owned)),
        appearance,
        heard_at: t,
    })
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

/// Vendors as the fixture recorded them for this run (2.1's OUI lookup at scan time).
struct FixtureVendors(HashMap<BdAddr, String>);

impl Vendors for FixtureVendors {
    fn vendor(&self, address: BdAddr) -> Option<String> {
        self.0.get(&address).cloned()
    }
}

/// One run of consecutive BLE steps waiting to go through the ingest loop.
#[derive(Default)]
struct Run<'a> {
    ads: Vec<Advertisement>,
    vendors: HashMap<BdAddr, Option<String>>,
    /// The run's last step: its address must match the fixture's device after it.
    last: Option<(BdAddr, &'a Value)>,
    new_devices: u64,
}

impl<'a> Run<'a> {
    /// Takes the step, or hands it back when its vendor differs from an earlier one for the
    /// same address in this run (the fake lookup has one answer per address).
    fn try_push(
        &mut self,
        ad: Advertisement,
        vendor: Option<String>,
        step: &'a Value,
    ) -> Option<Advertisement> {
        if self.vendors.get(&ad.address).is_some_and(|v| *v != vendor) {
            return Some(ad);
        }
        self.vendors.insert(ad.address, vendor);
        self.last = Some((ad.address, step));
        if step["is_new"].as_bool() == Some(true) {
            self.new_devices = self.new_devices.saturating_add(1);
        }
        self.ads.push(ad);
        None
    }
}

/// Sends the run through the fake radio and the ingest loop and checks the result; returns
/// how many steps it carried.
async fn flush(
    store: &Arc<Store>,
    run: Run<'_>,
    scenario: i64,
    failures: &mut Vec<String>,
) -> Result<usize, Box<dyn std::error::Error>> {
    if run.ads.is_empty() {
        return Ok(0);
    }
    let n = run.ads.len();
    let vendors = FixtureVendors(
        run.vendors
            .into_iter()
            .filter_map(|(a, v)| Some((a, v?)))
            .collect(),
    );
    let (_stop_tx, stop) = watch::channel(false);
    let stats = ingest_ble(
        FakeSource::new(run.ads),
        Arc::clone(store),
        Arc::new(vendors),
        stop,
    )
    .await?;
    let want_stats = IngestStats {
        stored: u64::try_from(n)?,
        new_devices: run.new_devices,
    };
    if stats != want_stats {
        failures.push(format!(
            "scenario {scenario}: stats {stats:?}, want {want_stats:?}"
        ));
    }
    let identities: HashMap<i64, String> = store.read(|c| {
        let mut st = c.prepare("SELECT id, name FROM identities")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    })?;
    if let Some((addr, step)) = run.last {
        let d = store
            .get_device(&addr.to_string())?
            .ok_or("device missing")?;
        let got = snapshot(&d, &identities);
        if got != step["device"] {
            failures.push(format!(
                "scenario {scenario} ({addr}):\n  want {}\n  got  {got}",
                step["device"]
            ));
        }
    }
    Ok(n)
}

/// A fresh store with the scenario's IRKs and taught name vendors, as 2.1 had them.
fn store_for(sc: &Value, dir: &std::path::Path) -> Result<Arc<Store>, Box<dyn std::error::Error>> {
    let n = sc["scenario"].as_i64().unwrap_or_default();
    let store = Store::open(
        dir.join(format!("s{n}.db")),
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
    Ok(Arc::new(store))
}

/// Replays every scenario; `batched` lets consecutive BLE steps share one ingest run.
async fn replay(batched: bool) -> TestResult {
    let text = std::fs::read_to_string(fixture())?;
    let dir = tempfile::tempdir()?;
    let (mut through_radio, mut direct) = (0_usize, 0_usize);
    let mut failures = Vec::new();
    let scenarios: Vec<Value> = text
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    for sc in &scenarios {
        let n = sc["scenario"].as_i64().unwrap_or_default();
        let store = store_for(sc, dir.path())?;
        let mut run = Run::default();
        for step in sc["steps"].as_array().into_iter().flatten() {
            let t = UtcMs::from_millis(step["t"].as_i64().unwrap_or_default()).ok_or("time")?;
            let obs = &step["obs"];
            if let Some(ad) = advertisement(obs, t) {
                if let Some(ad) = run.try_push(ad, s(&obs["vendor"]), step) {
                    through_radio +=
                        flush(&store, std::mem::take(&mut run), n, &mut failures).await?;
                    // A fresh run takes any step.
                    let _none = run.try_push(ad, s(&obs["vendor"]), step);
                }
                if !batched {
                    through_radio +=
                        flush(&store, std::mem::take(&mut run), n, &mut failures).await?;
                }
            } else {
                through_radio += flush(&store, std::mem::take(&mut run), n, &mut failures).await?;
                let st = Arc::clone(&store);
                let o = observation(obs);
                tokio::task::spawn_blocking(move || st.upsert_device(o, t)).await??;
                direct += 1;
            }
        }
        through_radio += flush(&store, run, n, &mut failures).await?;
    }
    assert!(
        through_radio == 375,
        "BLE steps through the radio: {through_radio}, want 375 (direct {direct})"
    );
    assert!(
        failures.is_empty(),
        "{} mismatches (batched {batched}, {through_radio} steps through the radio, {direct} direct):\n{}",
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

#[tokio::test]
async fn step_by_step_matches_python() -> TestResult {
    replay(false).await
}

#[tokio::test]
async fn batched_matches_python() -> TestResult {
    replay(true).await
}
