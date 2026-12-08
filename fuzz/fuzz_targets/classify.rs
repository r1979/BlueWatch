//! The classifier on arbitrary input: never panics, and only "unknown" lacks a confidence.
#![no_main]

use arbitrary::Arbitrary;
use bw_decode::classify::{ClassifyInput, classify_device_detail, surveillance_evidence};
use bw_model::DeviceType;
use libfuzzer_sys::fuzz_target;

const COMPANIES: [u16; 10] = [
    0x004C, 0x0006, 0x0075, 0x08AA, 0x058E, 0x011B, 0x034D, 0x09C8, 0x0E29, 0x1234,
];
const UUIDS: [&str; 10] = [
    "0000fe2c-0000-1000-8000-00805f9b34fb",
    "0000fffa-0000-1000-8000-00805f9b34fb",
    "fcb2",
    "feaa",
    "fd69",
    "3101",
    "3080",
    "e8ccbb38-9532-46a8-9fe5-1814df172e6f",
    "hap-category:lock",
    "wifi-sig:pwnagotchi",
];

#[derive(Arbitrary, Debug)]
struct Input {
    vendor: Option<String>,
    name: Option<String>,
    uuids: Vec<(Option<u8>, String)>,
    device_class: Option<u32>,
    mfg: Vec<(u8, Option<u16>, Vec<u8>)>,
    appearance: Option<u32>,
    svc: Vec<(Option<u8>, String, Vec<u8>)>,
    mac: Option<String>,
}

fuzz_target!(|input: Input| {
    let known = |i: Option<u8>, raw: String| match i {
        Some(i) => UUIDS[usize::from(i) % UUIDS.len()].to_owned(),
        None => raw,
    };
    let uuids: Vec<String> = input
        .uuids
        .into_iter()
        .map(|(i, raw)| known(i, raw))
        .collect();
    let mfg: Vec<(u16, Vec<u8>)> = input
        .mfg
        .into_iter()
        .map(|(i, raw, v)| {
            (
                raw.unwrap_or(COMPANIES[usize::from(i) % COMPANIES.len()]),
                v,
            )
        })
        .collect();
    let svc: Vec<(String, Vec<u8>)> = input
        .svc
        .into_iter()
        .map(|(i, raw, v)| (known(i, raw), v))
        .collect();
    let input = ClassifyInput {
        vendor: input.vendor.as_deref(),
        name: input.name.as_deref(),
        service_uuids: &uuids,
        device_class: input.device_class,
        manufacturer_data: &mfg,
        appearance: input.appearance,
        service_data: &svc,
        mac: input.mac.as_deref(),
    };
    let got = classify_device_detail(&input);
    assert_eq!(
        got.confidence.is_none(),
        got.device_type == DeviceType::Unknown
    );
    assert_eq!(
        got.reason.is_empty(),
        got.device_type == DeviceType::Unknown
    );
    if let Some(ev) = surveillance_evidence(&input) {
        assert!(!ev.evidence.is_empty());
    }
});
