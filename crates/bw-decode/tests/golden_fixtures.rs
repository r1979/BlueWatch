//! Checks that the Python 2.1 golden fixtures (spike S13) are present and well-formed.
//! The parity assertions against the Rust decoders are added in P1 as each decoder lands.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] fns; a failure is the test result"
)]
#![expect(
    clippy::disallowed_methods,
    reason = "the test harness reads fixture files; the I/O ban applies to bw-decode itself"
)]

use bw_decode as _;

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
