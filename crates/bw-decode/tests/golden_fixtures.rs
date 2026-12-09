//! Golden parity with Python 2.1 (fixtures from spike S13, `tests/golden/`).
//! Every fixture case must be reproduced unless listed in `tests/golden/exclusions.toml`.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] fns; a failure is the test result"
)]

// Integration tests link every dependency of the crate; mark the ones this file does not use.
use aes as _;
use bw_model as _;
use ctr as _;
use ed25519_dalek as _;
use hmac as _;
use proptest as _;
use regex as _;
use sha2 as _;
use thiserror as _;

use std::fs;
use std::path::PathBuf;

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden")
}

fn load(name: &str) -> Vec<serde_json::Value> {
    let text = fs::read_to_string(golden_dir().join(name)).unwrap();
    text.lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .collect()
}

#[test]
fn every_fixture_has_fn_input_output() {
    for (file, min_cases) in [
        ("rpa.jsonl", 300),
        ("advdecode.jsonl", 500),
        ("classifier.jsonl", 2500),
        ("fastpair.jsonl", 1500),
        ("lorawan.jsonl", 1500),
        ("mesh.jsonl", 2500),
    ] {
        let rows = load(file);
        assert!(rows.len() >= min_cases, "{file}: {} cases", rows.len());
        for row in &rows {
            let obj = row.as_object().unwrap();
            assert!(
                obj.contains_key("fn") && obj.contains_key("input") && obj.contains_key("output")
            );
        }
    }
}

#[test]
fn rpa_fixture_contains_core_spec_vector() {
    let rows = load("rpa.jsonl");
    let spec = rows
        .iter()
        .find(|r| r["fn"] == "ah" && r["input"]["irk"] == "ec0234a357c8ad05341010a60a397d9b")
        .unwrap();
    assert_eq!(spec["input"]["prand"], "708194");
    assert_eq!(spec["output"], "0dfbaa");
}

mod rpa_parity {
    use super::load;
    use bw_decode::rpa::{BdAddr, Irk, ah, resolve};

    fn irk(hex: &serde_json::Value) -> Irk {
        hex.as_str().unwrap().parse().unwrap()
    }

    #[test]
    fn every_rpa_case_matches_python() {
        let mut checked = 0;
        for row in load("rpa.jsonl") {
            let input = &row["input"];
            match row["fn"].as_str().unwrap() {
                "ah" => {
                    let p = input["prand"].as_str().unwrap();
                    let prand = [0, 2, 4].map(|i| u8::from_str_radix(&p[i..i + 2], 16).unwrap());
                    let [h0, h1, h2] = ah(&irk(&input["irk"]), prand);
                    let got = format!("{h0:02x}{h1:02x}{h2:02x}");
                    assert_eq!(got, row["output"].as_str().unwrap());
                }
                "resolve_rpa" => {
                    let addr: BdAddr = input["mac"].as_str().unwrap().parse().unwrap();
                    assert_eq!(
                        resolve(&irk(&input["irk"]), addr),
                        row["output"].as_bool().unwrap(),
                        "{row}"
                    );
                }
                "parse_irk_hex" => {
                    let got = input.as_str().unwrap().parse::<Irk>();
                    match row["output"].get("ok").and_then(serde_json::Value::as_str) {
                        Some(hex) => assert_eq!(
                            got.unwrap().as_bytes(),
                            irk(&serde_json::json!(hex)).as_bytes()
                        ),
                        None => assert!(got.is_err(), "{row}"),
                    }
                }
                other => panic!("unknown rpa fixture fn {other}"),
            }
            checked += 1;
        }
        assert!(checked >= 300);
    }
}

mod advdecode_parity {
    use super::load;
    use bw_decode::adv::{Advert, decode_adv_state};
    use serde_json::Value;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn every_advdecode_case_matches_python() {
        let rows = load("advdecode.jsonl");
        let mut decoded = 0;
        for row in &rows {
            let input = &row["input"];
            let mfg: Vec<(u16, Vec<u8>)> = input["manufacturer_data"]
                .as_object()
                .map(|m| {
                    m.iter()
                        .map(|(k, v)| {
                            (
                                u16::from_str_radix(&k[2..], 16).unwrap(),
                                hex(v.as_str().unwrap()),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            let svc: Vec<(String, Vec<u8>)> = input["service_data"]
                .as_object()
                .map(|m| {
                    m.iter()
                        .map(|(k, v)| (k.clone(), hex(v.as_str().unwrap())))
                        .collect()
                })
                .unwrap_or_default();
            let uuids: Vec<String> = input["service_uuids"]
                .as_array()
                .map(|a| a.iter().map(|u| u.as_str().unwrap().to_owned()).collect())
                .unwrap_or_default();
            let adv = Advert {
                manufacturer_data: &mfg,
                service_data: &svc,
                service_uuids: &uuids,
                name: input["name"].as_str(),
            };
            let blocks = decode_adv_state(&adv);
            let got = if blocks.is_empty() {
                Value::Null
            } else {
                serde_json::to_value(&blocks).unwrap()
            };
            assert_eq!(got, row["output"], "input: {input}");
            decoded += usize::from(!blocks.is_empty());
        }
        assert!(
            rows.len() >= 600 && decoded >= 300,
            "{} cases, {decoded} decoded",
            rows.len()
        );
    }
}

mod classifier_parity {
    use super::load;
    use bw_decode::classify::{ClassifyInput, classify_device_detail};
    use serde_json::{Value, json};

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn opt_u32(v: &Value) -> Option<u32> {
        v.as_u64().map(|n| u32::try_from(n).unwrap())
    }

    #[test]
    fn every_classifier_case_matches_python() {
        let rows = load("classifier.jsonl");
        let mut outputs = std::collections::BTreeSet::new();
        let rows: Vec<_> = rows
            .iter()
            .filter(|r| r["fn"] == "classify_device_detail")
            .collect();
        for row in &rows {
            let input = &row["input"];
            let mfg: Vec<(u16, Vec<u8>)> = input["manufacturer_data"]
                .as_object()
                .map(|m| {
                    m.iter()
                        .map(|(k, v)| {
                            (
                                u16::from_str_radix(&k[2..], 16).unwrap(),
                                hex(v.as_str().unwrap()),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            let svc: Vec<(String, Vec<u8>)> = input["service_data"]
                .as_object()
                .map(|m| {
                    m.iter()
                        .map(|(k, v)| (k.clone(), hex(v.as_str().unwrap())))
                        .collect()
                })
                .unwrap_or_default();
            let uuids: Vec<String> = input["service_uuids"]
                .as_array()
                .map(|a| a.iter().map(|u| u.as_str().unwrap().to_owned()).collect())
                .unwrap_or_default();
            let got = classify_device_detail(&ClassifyInput {
                vendor: input["vendor"].as_str(),
                name: input["name"].as_str(),
                service_uuids: &uuids,
                device_class: opt_u32(&input["device_class"]),
                manufacturer_data: &mfg,
                appearance: opt_u32(&input["appearance"]),
                service_data: &svc,
                mac: input["mac"].as_str(),
            });
            let got = json!([
                got.device_type.as_str(),
                got.confidence.map(bw_model::Confidence::as_str),
                got.reason
            ]);
            assert_eq!(got, row["output"], "input: {input}");
            outputs.insert(got.to_string());
        }
        assert!(rows.len() >= 5000, "{} cases", rows.len());
        assert!(outputs.len() >= 200, "{} distinct outputs", outputs.len());
    }
}

mod classifier_helpers_parity {
    use super::load;
    use bw_decode::classify::{
        RotationCandidate, behavioral_fingerprint, decode_apple_activity, decode_drone_remote_id,
        decode_dult_state, decode_samsung_status, get_uuid_names, identify_apple_model,
        identify_apple_unknown_label, identify_ibeacon_label, pick_rotation_match,
        vendor_from_manufacturer_data,
    };
    use serde_json::{Value, json};

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn mfg(v: &Value) -> Vec<(u16, Vec<u8>)> {
        v.as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| {
                        (
                            u16::from_str_radix(&k[2..], 16).unwrap(),
                            hex(v.as_str().unwrap()),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn svc(v: &Value) -> Vec<(String, Vec<u8>)> {
        v.as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| (k.clone(), hex(v.as_str().unwrap())))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn strings(v: &Value) -> Vec<String> {
        v.as_array()
            .map(|a| a.iter().map(|u| u.as_str().unwrap().to_owned()).collect())
            .unwrap_or_default()
    }

    /// `{"$float": "1.5"}` back to a JSON number, recursively.
    fn unfloat(v: &Value) -> Value {
        match v {
            Value::Object(m) if m.len() == 1 && m.contains_key("$float") => {
                let f: f64 = m["$float"].as_str().unwrap().parse().unwrap();
                serde_json::json!(f)
            }
            Value::Object(m) => {
                Value::Object(m.iter().map(|(k, v)| (k.clone(), unfloat(v))).collect())
            }
            Value::Array(a) => Value::Array(a.iter().map(unfloat).collect()),
            other => other.clone(),
        }
    }

    fn number(v: &Value) -> Option<f64> {
        unfloat(v).as_f64()
    }

    #[test]
    fn every_classifier_helper_case_matches_python() {
        let rows = load("classifier.jsonl");
        let mut checked = std::collections::BTreeMap::<String, usize>::new();
        for row in rows.iter().filter(|r| r["fn"] != "classify_device_detail") {
            let input = &row["input"];
            let fname = row["fn"].as_str().unwrap();
            let got = match fname {
                "decode_drone_remote_id" => {
                    serde_json::to_value(decode_drone_remote_id(&svc(&input["service_data"])))
                        .unwrap()
                }
                "decode_apple_activity" => {
                    serde_json::to_value(decode_apple_activity(&mfg(&input["manufacturer_data"])))
                        .unwrap()
                }
                "decode_samsung_status" => {
                    serde_json::to_value(decode_samsung_status(&mfg(&input["manufacturer_data"])))
                        .unwrap()
                }
                "behavioral_fingerprint" => serde_json::to_value(behavioral_fingerprint(
                    &strings(&input["service_uuids"]),
                    &mfg(&input["manufacturer_data"]),
                    &svc(&input["service_data"]),
                    input["appearance"]
                        .as_u64()
                        .map(|a| u32::try_from(a).unwrap()),
                ))
                .unwrap(),
                "get_uuid_names" => {
                    serde_json::to_value(get_uuid_names(&strings(&input["service_uuids"]))).unwrap()
                }
                "pick_rotation_match" => {
                    let cands: Vec<RotationCandidate> = input["candidates"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|c| RotationCandidate {
                            gap_s: number(&c["gap_s"]),
                            last_rssi: c["last_rssi"].as_i64(),
                        })
                        .collect();
                    serde_json::to_value(pick_rotation_match(&cands, input["new_rssi"].as_i64()))
                        .unwrap()
                }
                "identify_apple_model" => json!(
                    identify_apple_model(&mfg(&input["manufacturer_data"]))
                        .map(|(name, ty)| json!([name, ty]))
                ),
                "identify_apple_unknown_label" => {
                    json!(identify_apple_unknown_label(&mfg(
                        &input["manufacturer_data"]
                    )))
                }
                "identify_ibeacon_label" => {
                    json!(identify_ibeacon_label(&mfg(&input["manufacturer_data"])))
                }
                "vendor_from_manufacturer_data" => {
                    json!(vendor_from_manufacturer_data(&mfg(
                        &input["manufacturer_data"]
                    )))
                }
                "decode_dult_state" => json!(decode_dult_state(&svc(&input["service_data"]))),
                other => panic!("unknown classifier fixture fn {other}"),
            };
            assert_eq!(got, unfloat(&row["output"]), "{fname} input: {input}");
            *checked.entry(fname.to_owned()).or_default() += 1;
        }
        assert_eq!(checked.len(), 11, "{checked:?}");
        assert!(checked.values().all(|&n| n >= 100), "{checked:?}");
    }
}

mod fastpair_parity {
    use super::load;
    use bw_decode::fastpair::{
        BatteryComponent, FastPairModel, KbpResponse, build_request, decode_fastpair_battery,
        derive_aes_key, encrypt_block, identify_fastpair_device, lookup_fastpair_model,
        parse_anti_spoofing_key, parse_response,
    };
    use serde_json::{Map, Value, json};

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn bytes_json(b: &[u8]) -> Value {
        json!({ "$bytes": b.iter().fold(String::new(), |acc, x| acc + &format!("{x:02x}")) })
    }

    fn svc(v: &Value) -> Vec<(String, Vec<u8>)> {
        v.as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| (k.clone(), hex(v.as_str().unwrap())))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn model_json(m: Option<&FastPairModel>) -> Value {
        m.map_or(Value::Null, |m| {
            json!({"name": m.name, "manufacturer": m.manufacturer, "device_type_raw": m.device_type_raw})
        })
    }

    fn battery_json(b: Option<Vec<BatteryComponent>>) -> Value {
        b.map_or(Value::Null, |b| {
            Value::Object(
                b.into_iter()
                    .map(|c| (c.label, json!({"charging": c.charging, "pct": c.pct})))
                    .collect::<Map<_, _>>(),
            )
        })
    }

    fn arr<const N: usize>(v: &Value) -> [u8; N] {
        hex(v.as_str().unwrap()).try_into().unwrap()
    }

    #[test]
    fn every_fastpair_case_matches_python() {
        let rows = load("fastpair.jsonl");
        let mut checked = std::collections::BTreeMap::<String, usize>::new();
        for row in &rows {
            let input = &row["input"];
            let fname = row["fn"].as_str().unwrap();
            let got = match fname {
                "lookup_fastpair_model" => model_json(lookup_fastpair_model(
                    input["model_id_hex"].as_str().unwrap(),
                )),
                "identify_fastpair_device" => {
                    model_json(identify_fastpair_device(&svc(&input["service_data"])))
                }
                "decode_fastpair_battery" => {
                    battery_json(decode_fastpair_battery(&svc(&input["service_data"])))
                }
                "parse_anti_spoofing_key" => {
                    parse_anti_spoofing_key(input["entry"].as_str().unwrap())
                        .map_or(Value::Null, |k| bytes_json(&k))
                }
                "derive_aes_key" => bytes_json(&derive_aes_key(&hex(input["shared_secret"]
                    .as_str()
                    .unwrap()))),
                "aes_ecb_encrypt_block" => {
                    let (key, block) = (arr::<16>(&input["key"]), arr::<16>(&input["block"]));
                    let wire = encrypt_block(&key, &block);
                    // The reply path decrypts the same way: check it round-trips too.
                    let mut reply = block;
                    reply[0] = 1;
                    assert!(matches!(
                        parse_response(&key, &encrypt_block(&key, &reply)),
                        KbpResponse::Verified { .. }
                    ));
                    bytes_json(&wire)
                }
                "build_request" => build_request(
                    input["provider_mac"].as_str().unwrap(),
                    arr::<6>(&input["padding"]),
                    arr::<2>(&input["salt"]),
                )
                .map_or(Value::Null, |r| bytes_json(&r)),
                other => panic!("unknown fastpair fixture fn {other}"),
            };
            assert_eq!(got, row["output"], "{fname} input: {input}");
            *checked.entry(fname.to_owned()).or_default() += 1;
        }
        assert_eq!(checked.len(), 7, "{checked:?}");
    }
}

mod lorawan_parity {
    use super::load;
    use bw_decode::lorawan::{Hit, OperatorWatch, devaddr_type, operator_for, parse};
    use serde_json::{Value, json};

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    /// A number, a `{"$float"}`, `true`/`false` (Python bools are ints) or null.
    fn number(v: &Value) -> Option<f64> {
        match v {
            Value::Bool(b) => Some(f64::from(u8::from(*b))),
            Value::Object(m) => m["$float"].as_str().unwrap().parse().ok(),
            other => other.as_f64(),
        }
    }

    fn hit_json(h: Option<Hit>) -> Value {
        h.map_or(Value::Null, |h| {
            json!({
                "key": h.key, "name": h.name, "netid": h.netid, "rssi": h.rssi,
                "state": {
                    "netid": h.state.netid, "operator": h.state.operator,
                    "devaddr_type": h.state.devaddr_type,
                    "devices_last_hour": h.state.devices_last_hour,
                    "certainty": h.state.certainty,
                },
            })
        })
    }

    #[test]
    fn every_lorawan_case_matches_python() {
        let rows = load("lorawan.jsonl");
        let mut checked = std::collections::BTreeMap::<String, usize>::new();
        for row in &rows {
            let input = &row["input"];
            let fname = row["fn"].as_str().unwrap();
            let addr = || u32::try_from(input["addr"].as_u64().unwrap()).unwrap();
            let got = match fname {
                "devaddr_type" => json!(devaddr_type(addr())),
                "operator_for" => operator_for(addr()).map_or(Value::Null, |op| {
                    json!({"netid": op.netid, "name": op.name, "prefix": op.prefix, "bits": op.bits})
                }),
                "parse" => parse(&hex(input["raw"].as_str().unwrap())).map_or(Value::Null, |f| {
                    json!({"devaddr": f.devaddr, "uplink": f.uplink, "fcnt": f.fcnt})
                }),
                "OperatorWatch.feed" => {
                    let mut watch = OperatorWatch::new();
                    Value::Array(
                        input["steps"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|st| {
                                hit_json(watch.feed(
                                    &hex(st["raw"].as_str().unwrap()),
                                    number(&st["rssi"]),
                                    number(&st["now"]).unwrap(),
                                ))
                            })
                            .collect(),
                    )
                }
                other => panic!("unknown lorawan fixture fn {other}"),
            };
            assert_eq!(got, row["output"], "{fname} input: {input}");
            *checked.entry(fname.to_owned()).or_default() += 1;
        }
        assert_eq!(checked.len(), 4, "{checked:?}");
    }
}

mod mesh_parity {
    use super::load;
    use bw_decode::mesh::{
        MeshCoreDecoder, MeshtasticDecoder, clean, decode_lora_aprs, meshcore_advert,
        meshcore_flood_path, split_meshcore_text,
    };
    use bw_model::{MeshMessage, MeshNode, MeshPacketKey};
    use serde_json::{Value, json};

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn number(v: &Value) -> Option<f64> {
        match v {
            Value::Object(m) => m["$float"].as_str().unwrap().parse().ok(),
            other => other.as_f64(),
        }
    }

    /// Every number (and `{"$float"}`) as an `f64`, so Python ints and floats compare with
    /// Rust's `f64` fields by value.
    fn norm(v: &Value) -> Value {
        match v {
            Value::Number(n) => json!(n.as_f64().unwrap()),
            Value::Object(m) if m.contains_key("$float") => json!(number(v).unwrap()),
            Value::Object(m) => {
                Value::Object(m.iter().map(|(k, v)| (k.clone(), norm(v))).collect())
            }
            Value::Array(a) => Value::Array(a.iter().map(norm).collect()),
            other => other.clone(),
        }
    }

    fn msg_json(m: Option<MeshMessage>) -> Value {
        m.map_or(Value::Null, |m| serde_json::to_value(m).unwrap())
    }

    fn node_json(n: Option<MeshNode>) -> Value {
        n.map_or(Value::Null, |n| {
            let packet = match n.packet {
                MeshPacketKey::Meshtastic { sender, id } => json!([sender, id]),
                MeshPacketKey::Meshcore(b) => {
                    json!({"$bytes": b.iter().fold(String::new(), |acc, x| acc + &format!("{x:02x}"))})
                }
            };
            let mut v = serde_json::to_value(n).unwrap();
            v["packet"] = packet;
            v
        })
    }

    fn strs(v: &Value) -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn every_mesh_case_matches_python() {
        let rows = load("mesh.jsonl");
        let mut checked = std::collections::BTreeMap::<String, usize>::new();
        for row in &rows {
            let input = &row["input"];
            let fname = row["fn"].as_str().unwrap();
            let raw = || hex(input["raw"].as_str().unwrap());
            let got = match fname {
                "clean" => json!(clean(input["text"].as_str().unwrap())),
                "split_meshcore_text" => {
                    let (name, body) = split_meshcore_text(input["text"].as_str().unwrap());
                    json!([name, body])
                }
                "meshcore_advert" => node_json(meshcore_advert(&raw())),
                "meshcore_flood_path" => json!(meshcore_flood_path(&raw())),
                "decode_lora_aprs" => msg_json(decode_lora_aprs(&raw(), None, None)),
                "MeshtasticDecoder" => {
                    let mut d = MeshtasticDecoder::new(&strs(&input["extra"]));
                    let steps = input["steps"].as_array().unwrap();
                    Value::Array(
                        steps
                            .iter()
                            .map(|st| {
                                let raw = hex(st["raw"].as_str().unwrap());
                                let node = node_json(d.node(&raw));
                                let dec = d.decode(&raw, number(&st["rssi"]), number(&st["snr"]));
                                json!({"decode": msg_json(dec), "node": node})
                            })
                            .collect(),
                    )
                }
                "MeshCoreDecoder" => {
                    let mut d = MeshCoreDecoder::new(&strs(&input["hashtags"]));
                    let steps = input["steps"].as_array().unwrap();
                    Value::Array(
                        steps
                            .iter()
                            .map(|st| {
                                let raw = hex(st["raw"].as_str().unwrap());
                                msg_json(d.decode(&raw, number(&st["rssi"]), number(&st["snr"])))
                            })
                            .collect(),
                    )
                }
                other => panic!("unknown mesh fixture fn {other}"),
            };
            assert_eq!(norm(&got), norm(&row["output"]), "{fname} input: {input}");
            *checked.entry(fname.to_owned()).or_default() += 1;
        }
        assert_eq!(checked.len(), 7, "{checked:?}");
    }
}
