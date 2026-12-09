//! Mesh storage parity with Python 2.1 (`tests/golden/store_mesh.jsonl`).
//!
//! The fixture runs with TZ=UTC, so local days and hours are UTC ones here.

use std::path::PathBuf;

use bw_model::{
    MeshHit, MeshLink, MeshMessage, MeshNetwork, MeshNodeRecord, MeshPosition, MeshSettings,
    MeshTelemetry, MeshTelemetryReading, MeshTraffic, StoredMeshMessage, UtcMs,
};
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

const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 86_400_000;

fn ms(v: i64) -> UtcMs {
    utc(v)
}

fn net(v: &Value) -> Res<MeshNetwork> {
    Ok(MeshNetwork::parse(v.as_str().unwrap_or_default()).ok_or("network")?)
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

fn u32_of(v: &Value) -> Option<u32> {
    v.as_u64().and_then(|n| u32::try_from(n).ok())
}

fn tele(v: &[Value]) -> MeshTelemetry {
    let f = |i: usize| v.get(i).and_then(Value::as_f64);
    MeshTelemetry {
        battery: f(0),
        voltage: f(1),
        ch_util: f(2),
        air_util: f(3),
        temp: f(4),
        humidity: f(5),
        uptime: f(6),
    }
}

fn message_json(m: &StoredMeshMessage) -> Value {
    let x = &m.message;
    json!([
        m.id,
        m.received.as_millis(),
        x.network.as_str(),
        x.channel,
        x.channel_idx,
        x.sender_id,
        x.sender_name,
        x.text,
        x.rssi,
        x.snr,
        x.hops,
        m.repeats,
        x.path
    ])
}

fn node_from(v: &Value) -> Res<MeshNodeRecord> {
    let a = v.as_array().ok_or("node row")?;
    let g = |i: usize| a.get(i).cloned().unwrap_or(Value::Null);
    Ok(MeshNodeRecord {
        network: net(&g(0))?,
        node: g(1).as_str().unwrap_or_default().to_owned(),
        name: text(&g(2)),
        short_name: text(&g(3)),
        role: text(&g(4)),
        hw: text(&g(5)),
        lat: g(6).as_f64(),
        lon: g(7).as_f64(),
        public_key: text(&g(8)),
        first_seen: g(9).as_i64().map(ms),
        last_seen: g(10).as_i64().map(ms),
        packets: g(11).as_u64().unwrap_or_default(),
        rssi: g(12).as_f64(),
        best_rssi: g(13).as_f64(),
        snr: g(14).as_f64(),
        hops: u32_of(&g(15)),
        min_hops: u32_of(&g(16)),
        telemetry: tele(a.get(17..24).unwrap_or_default()),
        telemetry_at: g(24).as_i64().map(ms),
    })
}

fn node_json(n: &MeshNodeRecord) -> Value {
    let t = &n.telemetry;
    json!([
        n.network.as_str(),
        n.node,
        n.name,
        n.short_name,
        n.role,
        n.hw,
        n.lat,
        n.lon,
        n.public_key,
        n.first_seen.map(UtcMs::as_millis),
        n.last_seen.map(UtcMs::as_millis),
        n.packets,
        n.rssi,
        n.best_rssi,
        n.snr,
        n.hops,
        n.min_hops,
        t.battery,
        t.voltage,
        t.ch_util,
        t.air_util,
        t.temp,
        t.humidity,
        t.uptime,
        n.telemetry_at.map(UtcMs::as_millis)
    ])
}

/// `YYYY-MM-DD` and hour of a UTC instant (H. Hinnant's civil-from-days).
fn date_hour(at: i64) -> (String, i64) {
    let z = at.div_euclid(DAY_MS) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        format!("{y:04}-{m:02}-{d:02}"),
        at.rem_euclid(DAY_MS) / HOUR_MS,
    )
}

/// 2.1's `get_mesh_hours` rows from hour buckets starting at `since`.
fn hours(
    store: &Store,
    since: i64,
    until: i64,
    node: Option<(MeshNetwork, &str)>,
) -> Res<Vec<Value>> {
    let mut bounds = vec![ms(since)];
    let mut h = (since / HOUR_MS + 1) * HOUR_MS;
    while h <= until + HOUR_MS {
        bounds.push(ms(h));
        h += HOUR_MS;
    }
    let mut out = Vec::new();
    for (network, counts) in store.mesh_hour_buckets(&bounds, node)? {
        for (b, n) in bounds.iter().zip(counts).filter(|(_, n)| *n > 0) {
            let (d, hour) = date_hour(b.as_millis());
            out.push(json!([network.as_str(), d, hour, n]));
        }
    }
    out.sort_by_key(|v| (v[0].to_string(), v[1].to_string(), v[2].as_i64()));
    Ok(out)
}

fn sorted(mut v: Vec<Value>) -> Vec<Value> {
    v.sort_by_key(Value::to_string);
    v
}

fn messages_step(store: &Store, s: &Value) -> Res<Value> {
    let network = s["network"].as_str().and_then(MeshNetwork::parse);
    let limit = u32_of(&s["limit"]).unwrap_or_default();
    let got = store.mesh_messages(network, s["query"].as_str(), s["before"].as_i64(), limit)?;
    let counts: Vec<Value> = store
        .mesh_counts(ms(s["since"].as_i64().unwrap_or_default()))?
        .iter()
        .map(|(n, m, x)| json!([n.as_str(), m, x]))
        .collect();
    Ok(json!({"got": got.iter().map(message_json).collect::<Vec<_>>(), "counts": counts}))
}

fn nodes_step(store: &Store, s: &Value) -> Res<Value> {
    let rows = s["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .map(node_from)
        .collect::<Res<Vec<_>>>()?;
    store.save_mesh_nodes(&rows)?;
    let limit = u32_of(&s["limit"]).ok_or("limit")?;
    let got: Vec<Value> = store.mesh_nodes(limit)?.iter().map(node_json).collect();
    Ok(json!({"got": got}))
}

fn links_step(store: &Store, s: &Value, t: i64) -> Res<Value> {
    let mut links = Vec::new();
    for r in s["rows"].as_array().into_iter().flatten() {
        links.push(MeshLink {
            network: net(&r[0])?,
            a: r[1].as_str().unwrap_or_default().to_owned(),
            b: r[2].as_str().unwrap_or_default().to_owned(),
            packets: r[3].as_u64().unwrap_or_default(),
            last_seen: ms(r[4].as_i64().unwrap_or_default()),
            snr: r[5].as_f64(),
        });
    }
    store.save_mesh_links(&links, ms(t))?;
    let got: Vec<Value> = store
        .mesh_links()?
        .iter()
        .map(|l| {
            json!([
                l.network.as_str(),
                l.a,
                l.b,
                l.packets,
                l.last_seen.as_millis(),
                l.snr
            ])
        })
        .collect();
    Ok(json!({"got": got}))
}

fn telemetry_step(store: &Store, s: &Value, t: i64) -> Res<Value> {
    let (mut readings, mut positions) = (Vec::new(), Vec::new());
    for r in s["telemetry"].as_array().into_iter().flatten() {
        let a = r.as_array().ok_or("row")?;
        readings.push(MeshTelemetryReading {
            network: net(&r[0])?,
            node: r[1].as_str().unwrap_or_default().to_owned(),
            at: ms(r[2].as_i64().unwrap_or_default()),
            telemetry: tele(a.get(3..10).unwrap_or_default()),
        });
    }
    for r in s["positions"].as_array().into_iter().flatten() {
        positions.push(MeshPosition {
            network: net(&r[0])?,
            node: r[1].as_str().unwrap_or_default().to_owned(),
            at: ms(r[2].as_i64().unwrap_or_default()),
            lat: r[3].as_f64().unwrap_or_default(),
            lon: r[4].as_f64().unwrap_or_default(),
        });
    }
    store.save_mesh_telemetry(&readings, ms(t))?;
    store.save_mesh_positions(&positions, ms(t))?;
    let since = ms(s["since"].as_i64().unwrap_or_default());
    let got_t: Vec<Value> = store
        .mesh_telemetry(since)?
        .iter()
        .map(|x| {
            let m = &x.telemetry;
            json!([
                x.network.as_str(),
                x.node,
                x.at.as_millis(),
                m.battery,
                m.voltage,
                m.ch_util,
                m.air_util,
                m.temp,
                m.humidity,
                m.uptime
            ])
        })
        .collect();
    let got_p: Vec<Value> = store
        .mesh_positions(since)?
        .iter()
        .map(|p| json!([p.network.as_str(), p.node, p.at.as_millis(), p.lat, p.lon]))
        .collect();
    Ok(json!({"got_telemetry": got_t, "got_positions": got_p}))
}

fn activity_step(store: &Store, s: &Value, t: i64) -> Res<Value> {
    let mut hits = Vec::new();
    for r in s["hits"].as_array().into_iter().flatten() {
        hits.push(MeshHit {
            network: net(&r[0])?,
            node: r[1].as_str().unwrap_or_default().to_owned(),
            at: ms(r[2].as_i64().unwrap_or_default()),
        });
    }
    let mut traffic = Vec::new();
    for r in s["traffic"].as_array().into_iter().flatten() {
        traffic.push(MeshTraffic {
            network: net(&r[0])?,
            at: ms(r[1].as_i64().unwrap_or_default()),
            packets: r[2].as_u64().unwrap_or_default(),
            rssi_sum: r[3].as_f64().unwrap_or_default(),
            rssi_n: r[4].as_u64().unwrap_or_default(),
            rssi_min: r[5].as_f64(),
            rssi_max: r[6].as_f64(),
            snr_sum: r[7].as_f64().unwrap_or_default(),
            snr_n: r[8].as_u64().unwrap_or_default(),
        });
    }
    store.save_mesh_activity(&hits, &traffic, ms(t))?;
    let since = s["since"].as_i64().unwrap_or_default();
    let act = store.mesh_activity(ms(since))?;
    let node_net = net(&s["node"][0])?;
    let node = s["node"][1].as_str().unwrap_or_default();
    Ok(json!({
        "got_hits": sorted(act.hits.iter().map(|h| json!([h.network.as_str(), h.node, h.at.as_millis()])).collect()),
        "got_traffic": sorted(act.traffic.iter().map(|x| json!([x.network.as_str(), x.at.as_millis(), x.packets,
            x.rssi_sum, x.rssi_n, x.rssi_min, x.rssi_max, x.snr_sum, x.snr_n])).collect()),
        "got_messages": act.messages.iter().map(|m| json!([m.received.as_millis(), m.message.network.as_str(),
            m.message.sender_id])).collect::<Vec<_>>(),
        "hours": hours(store, since, t, None)?,
        "node_hours": hours(store, since, t, Some((node_net, node)))?,
    }))
}

/// Runs one step; returns what it checks, to compare with the fixture.
fn step(store: &Store, s: &Value) -> Res<Value> {
    let t = s["t"].as_i64().unwrap_or_default();
    let prune = |days: i64| {
        if days > 0 {
            Some(ms(t - days * DAY_MS))
        } else {
            None
        }
    };
    Ok(match s["op"].as_str().unwrap_or_default() {
        "message" => {
            let m = MeshMessage {
                network: net(&s["network"])?,
                channel: s["channel"].as_str().unwrap_or_default().to_owned(),
                channel_idx: u8::try_from(s["channel_idx"].as_u64().unwrap_or_default())?,
                text: s["text"].as_str().unwrap_or_default().to_owned(),
                sender_id: text(&s["sender_id"]),
                sender_name: text(&s["sender_name"]),
                rssi: s["rssi"].as_f64(),
                snr: s["snr"].as_f64(),
                hops: u32_of(&s["hops"]),
                path: text(&s["path"]),
            };
            json!({"id": store.add_mesh_message(&m, ms(t))?})
        }
        "repeat" => {
            store.count_mesh_repeat(s["id"].as_i64().unwrap_or_default())?;
            json!({})
        }
        "messages" => messages_step(store, s)?,
        "prune_messages" => {
            let n = prune(s["days"].as_i64().unwrap_or_default())
                .map(|b| store.prune_mesh_messages(b))
                .transpose()?;
            json!({"count": n.unwrap_or_default()})
        }
        "prune_nodes" => {
            let n = prune(s["days"].as_i64().unwrap_or_default())
                .map(|b| store.prune_mesh_nodes(b))
                .transpose()?;
            json!({"count": n.unwrap_or_default()})
        }
        "nodes" => nodes_step(store, s)?,
        "links" => links_step(store, s, t)?,
        "telemetry" => telemetry_step(store, s, t)?,
        _ => activity_step(store, s, t)?,
    })
}

fn settings_from(v: &Value) -> Res<MeshSettings> {
    let mut v = v.clone();
    if let Some(k) = v["keep_days"].as_i64() {
        v["keep_days"] = json!(u32::try_from(k.clamp(0, i64::from(u32::MAX)))?);
    }
    Ok(serde_json::from_value(v)?)
}

#[test]
fn mesh_matches_python() -> TestResult {
    let text = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/store_mesh.jsonl"),
    )?;
    let dir = tempfile::tempdir()?;
    let (mut steps, mut failures) = (0_usize, Vec::new());
    for line in text.lines() {
        let sc: Value = serde_json::from_str(line)?;
        let n = sc["scenario"].as_i64().unwrap_or_default();
        let store = Store::open(
            dir.path().join(format!("m{n}.db")),
            &DbKey::generate()?,
            Options::default(),
        )?;
        if store.mesh_settings()? != settings_from(&sc["settings_default"])? {
            failures.push(format!("scenario {n}: default settings"));
        }
        let saved = store.set_mesh_settings(&settings_from(&sc["settings_in"])?)?;
        if saved != settings_from(&sc["settings"])? || store.mesh_settings()? != saved {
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
