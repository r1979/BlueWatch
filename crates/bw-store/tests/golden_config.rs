//! Groups and settings parity with Python 2.1 (`tests/golden/store_config.jsonl`).

use std::path::PathBuf;

use bw_model::{DeviceGroup, Settings, UtcMs};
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

/// 2.1's defaults, less what the port keeps as secrets or in bw-auth (plan §11 S1, S6),
/// with its newline-separated lists as lists.
fn v1_defaults(py: &Value) -> Value {
    let mut m = py.as_object().cloned().unwrap_or_default();
    for k in [
        "auth_enabled",
        "auth_username",
        "auth_password_hash",
        "ntfy_token",
    ] {
        m.remove(k);
    }
    for k in ["watch_names", "trusted_ssids"] {
        let list: Vec<&str> = m
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .lines()
            .collect();
        m.insert(k.to_owned(), json!(list));
    }
    Value::Object(m)
}

fn group_json(g: &DeviceGroup) -> Value {
    json!([g.id, g.name, g.color, g.icon, g.parent_id])
}

#[test]
fn config_matches_python() -> TestResult {
    let text = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/store_config.jsonl"),
    )?;
    let mut lines = text.lines();
    let defaults: Value = serde_json::from_str(lines.next().ok_or("empty fixture")?)?;
    assert_eq!(
        serde_json::to_value(Settings::default())?,
        v1_defaults(&defaults["settings_defaults"])
    );

    let dir = tempfile::tempdir()?;
    let (mut steps, mut failures) = (0_usize, Vec::new());
    for line in lines {
        let sc: Value = serde_json::from_str(line)?;
        let n = sc["scenario"].as_i64().unwrap_or_default();
        let store = Store::open(
            dir.path().join(format!("c{n}.db")),
            &DbKey::generate()?,
            Options::default(),
        )?;
        let addresses: Vec<&str> = sc["addresses"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        for (i, a) in (0_i64..).zip(&addresses) {
            let obs = Observation {
                address: (*a).to_owned(),
                ..Observation::default()
            };
            store.upsert_device(obs, utc(i * 1000))?;
        }
        for (i, step) in sc["steps"].as_array().into_iter().flatten().enumerate() {
            steps += 1;
            let s = |k: &str| step[k].as_str().unwrap_or_default().to_owned();
            let id = step["id"].as_i64().unwrap_or_default();
            match step["op"].as_str().unwrap_or_default() {
                "create" => {
                    store.create_group(
                        &s("name"),
                        &s("color"),
                        &s("icon"),
                        step["parent_id"].as_i64(),
                    )?;
                }
                "update" => store.update_group(&DeviceGroup {
                    id,
                    name: s("name"),
                    color: s("color"),
                    icon: s("icon"),
                    parent_id: step["parent_id"].as_i64(),
                })?,
                "delete" => store.delete_group(id)?,
                _ => store.set_device_group(&s("address"), Some(id))?,
            }
            let mut filed = Vec::new();
            for a in &addresses {
                filed.push(json!([a, store.get_device(a)?.and_then(|d| d.group_id)]));
            }
            let got = json!({"groups": store.groups()?.iter().map(group_json).collect::<Vec<_>>(), "filed": filed});
            let want = json!({"groups": step["groups"], "filed": step["filed"]});
            if got != want {
                failures.push(format!(
                    "scenario {n} step {i} {}:\n  want {want}\n  got  {got}",
                    step["op"]
                ));
            }
        }
    }
    assert!(steps > 500, "corpus too small: {steps}");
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
