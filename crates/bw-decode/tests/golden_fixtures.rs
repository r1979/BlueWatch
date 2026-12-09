//! Parity with Python 2.1 through the golden fixtures (spike S13, AGENTS.md B§2.1, B§2.6).
//!
//! Every case of a ported fixture is run through the Rust port and must match 2.1, unless
//! `tests/golden/exclusions.toml` lists it with a plan §11 issue. Fixtures whose module is not
//! ported yet are only checked for shape; each port moves its file into `PORTED`.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers outside #[test] fns; a failure is the test result"
)]
#![expect(
    clippy::disallowed_methods,
    reason = "the test harness reads fixture files; the I/O ban applies to bw-decode itself"
)]

// Dependencies of the library or of other test targets; unused in this one.
use aes as _;
use proptest as _;
use serde as _;
use subtle as _;
use thiserror as _;
use zeroize::Zeroizing;

use bw_decode::{Advert, Irk, Observation, ah, classify, decode_adv_state, resolves};
use bw_model::BdAddr;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

/// Fixtures with a Rust port, compared case by case.
const PORTED: &[&str] = &["rpa.jsonl", "advdecode.jsonl", "classifier.jsonl"];
/// Fixtures still waiting for their port, with the minimum case count they must keep.
const SHAPE_ONLY: &[(&str, usize)] = &[];

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden")
}

/// `(1-based line, row)` for every case in a fixture file.
fn load(name: &str) -> Vec<(usize, Value)> {
    let text = fs::read_to_string(golden_dir().join(name)).unwrap();
    text.lines()
        .enumerate()
        .map(|(i, l)| (i + 1, serde_json::from_str::<Value>(l).unwrap()))
        .collect()
}

/// Excluded `(file, line)` pairs. Every entry must name an existing case, a plan §11 issue
/// and a reason.
fn exclusions() -> BTreeSet<(String, usize)> {
    let text = fs::read_to_string(golden_dir().join("exclusions.toml")).unwrap();
    let doc: toml::Table = toml::from_str(&text).unwrap();
    let Some(entries) = doc.get("exclude") else {
        return BTreeSet::new();
    };
    let mut out = BTreeSet::new();
    let mut case_counts = std::collections::BTreeMap::new();
    for (i, e) in entries
        .as_array()
        .unwrap_or_else(|| panic!("exclusions.toml: `exclude` must be an array of tables"))
        .iter()
        .enumerate()
    {
        let field = |key: &str| {
            e.get(key)
                .unwrap_or_else(|| panic!("exclusions.toml entry {}: missing `{key}`", i + 1))
        };
        let text = |key: &str| {
            field(key).as_str().unwrap_or_else(|| {
                panic!("exclusions.toml entry {}: `{key}` must be a string", i + 1)
            })
        };
        let file = text("file").to_owned();
        let line = field("line")
            .as_integer()
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or_else(|| {
                panic!(
                    "exclusions.toml entry {}: `line` must be a positive integer",
                    i + 1
                )
            });
        assert!(
            !text("issue").is_empty(),
            "{file}:{line}: exclusion without issue"
        );
        assert!(
            !text("reason").is_empty(),
            "{file}:{line}: exclusion without reason"
        );
        assert!(
            line >= 1
                && line
                    <= *case_counts
                        .entry(file.clone())
                        .or_insert_with(|| load(&file).len()),
            "{file}:{line}: no such case"
        );
        assert!(
            out.insert((file.clone(), line)),
            "{file}:{line}: excluded twice"
        );
    }
    out
}

/// Decodes a fixture's hex field; `at` names the case (`file:line`) in the panic message.
fn hex<const N: usize>(s: &str, at: &str) -> [u8; N] {
    assert!(
        s.len() == 2 * N && s.is_ascii(),
        "{at}: expected {N} bytes of hex, got {s:?}"
    );
    let mut out = [0_u8; N];
    for (byte, pair) in out.iter_mut().zip(s.as_bytes().chunks_exact(2)) {
        let pair = std::str::from_utf8(pair).unwrap();
        *byte = u8::from_str_radix(pair, 16)
            .unwrap_or_else(|e| panic!("{at}: {pair:?} is not hex: {e}"));
    }
    out
}

/// Bytes from a fixture's plain hex string (any length).
fn hex_bytes(s: &str, at: &str) -> Vec<u8> {
    assert!(
        s.len().is_multiple_of(2) && s.is_ascii(),
        "{at}: odd or non-ASCII hex {s:?}"
    );
    s.as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let pair = std::str::from_utf8(pair).unwrap();
            u8::from_str_radix(pair, 16)
                .unwrap_or_else(|e| panic!("{at}: {pair:?} is not hex: {e}"))
        })
        .collect()
}

/// `decode_adv_state` on a fixture input; 2.1 returned `None` for no blocks.
/// Manufacturer data, service data and service UUIDs of a fixture input, in fixture order.
struct Fields {
    mfg: Vec<(u16, Vec<u8>)>,
    svc: Vec<(String, Vec<u8>)>,
    uuids: Vec<String>,
}

impl Fields {
    fn parse(input: &Value, at: &str) -> Self {
        let mfg = input["manufacturer_data"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| {
                let id = u16::from_str_radix(k.trim_start_matches("0x"), 16)
                    .unwrap_or_else(|e| panic!("{at}: company id {k:?}: {e}"));
                (id, hex_bytes(v.as_str().unwrap(), at))
            })
            .collect();
        let svc = input["service_data"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| (k.clone(), hex_bytes(v.as_str().unwrap(), at)))
            .collect();
        let uuids = input["service_uuids"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|u| u.as_str().unwrap().to_owned())
            .collect();
        Self { mfg, svc, uuids }
    }

    fn mfg(&self) -> Vec<(u16, &[u8])> {
        self.mfg.iter().map(|(k, v)| (*k, v.as_slice())).collect()
    }

    fn svc(&self) -> Vec<(&str, &[u8])> {
        self.svc
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_slice()))
            .collect()
    }

    fn uuids(&self) -> Vec<&str> {
        self.uuids.iter().map(String::as_str).collect()
    }
}

fn adv_state(input: &Value, at: &str) -> Value {
    let f = Fields::parse(input, at);
    let blocks = decode_adv_state(&Advert {
        manufacturer_data: &f.mfg(),
        service_data: &f.svc(),
        service_uuids: &f.uuids(),
        name: input["name"].as_str(),
    });
    if blocks.is_empty() {
        Value::Null
    } else {
        serde_json::to_value(blocks).unwrap()
    }
}

fn classify_detail(input: &Value, at: &str) -> Value {
    let f = Fields::parse(input, at);
    let int = |key: &str| {
        let v = &input[key];
        (!v.is_null()).then(|| v.as_i64().unwrap_or_else(|| panic!("{at}: {key} {v}")))
    };
    let c = classify(&Observation {
        vendor: input["vendor"].as_str(),
        name: input["name"].as_str(),
        service_uuids: &f.uuids(),
        device_class: int("device_class"),
        manufacturer_data: &f.mfg(),
        appearance: int("appearance"),
        service_data: &f.svc(),
        mac: input["mac"].as_str(),
    });
    serde_json::json!([c.device_type, c.confidence, c.reason])
}

fn port(case: &Value, at: &str) -> Value {
    let input = &case["input"];
    match case["fn"].as_str().unwrap() {
        "ah" => {
            let irk = Irk::from_bytes(Zeroizing::new(hex(input["irk"].as_str().unwrap(), at)));
            let [a, b, c] = ah(&irk, hex(input["prand"].as_str().unwrap(), at));
            Value::from(format!("{a:02x}{b:02x}{c:02x}"))
        }
        // 2.1 took the MAC as a string and returned false for anything unparsable.
        "resolve_rpa" => {
            let irk = Irk::from_bytes(Zeroizing::new(hex(input["irk"].as_str().unwrap(), at)));
            Value::from(
                BdAddr::parse(input["mac"].as_str().unwrap()).is_ok_and(|a| resolves(&irk, a)),
            )
        }
        "parse_irk_hex" => match Irk::parse_hex(input.as_str().unwrap()) {
            Ok(irk) => serde_json::json!({ "ok": irk.to_hex().as_str() }),
            // 2.1 raised ValueError for every failure, so parity cannot tell the kinds apart;
            // the unit tests in rpa.rs check Length vs NotHex exactly.
            Err(_) => serde_json::json!({ "err": "ValueError" }),
        },
        "decode_adv_state" => adv_state(input, at),
        "classify_device_detail" => classify_detail(input, at),
        other => panic!("{at}: fixture function {other} has no port"),
    }
}

#[test]
fn ported_fixtures_match_python_2_1() {
    const SHOWN: usize = 10;
    let excluded = exclusions();
    let mut mismatches = Vec::new();
    for file in PORTED {
        let mut compared = 0_usize;
        for (line, case) in load(file) {
            if excluded.contains(&((*file).to_owned(), line)) {
                continue;
            }
            let at = format!("{file}:{line}");
            let got = port(&case, &at);
            if got != case["output"] {
                mismatches.push(format!(
                    "{at}: port gave {got}, 2.1 gave {}",
                    case["output"]
                ));
            }
            compared += 1;
        }
        assert!(compared > 0, "{file}: no case compared");
    }
    // Every mismatch is counted, so a port's whole diff is visible in one run.
    assert!(
        mismatches.is_empty(),
        "{} case(s) differ from 2.1; first {}:\n{}",
        mismatches.len(),
        SHOWN.min(mismatches.len()),
        mismatches
            .iter()
            .take(SHOWN)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn unported_fixtures_keep_their_shape() {
    for &(file, min_cases) in SHAPE_ONLY {
        let rows = load(file);
        assert!(rows.len() >= min_cases, "{file}: {} cases", rows.len());
        for (line, row) in &rows {
            let obj = row.as_object().unwrap();
            assert!(
                obj.contains_key("fn") && obj.contains_key("input") && obj.contains_key("output"),
                "{file}:{line}"
            );
        }
    }
}

#[test]
fn rpa_fixture_contains_core_spec_vector() {
    let rows = load("rpa.jsonl");
    let (_, spec) = rows
        .iter()
        .find(|(_, r)| r["fn"] == "ah" && r["input"]["irk"] == "ec0234a357c8ad05341010a60a397d9b")
        .unwrap();
    assert_eq!(spec["input"]["prand"], "708194");
    assert_eq!(spec["output"], "0dfbaa");
}
