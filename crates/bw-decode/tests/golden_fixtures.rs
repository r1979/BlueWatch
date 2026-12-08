//! Golden parity with Python 2.1 (fixtures from spike S13, `tests/golden/`).
//! Every fixture case must be reproduced unless listed in `tests/golden/exclusions.toml`.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] fns; a failure is the test result"
)]

// Integration tests link every dependency of the crate; mark the ones this file does not use.
use aes as _;
use proptest as _;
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
