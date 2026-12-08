//! The classifier on arbitrary input: never panics, and only "unknown" lacks a confidence.
#![no_main]

use arbitrary::Arbitrary;
use bw_decode::classify::{
    ClassifyInput, RotationCandidate, behavioral_fingerprint, classify_device_detail,
    decode_apple_activity, decode_drone_remote_id, decode_samsung_status, get_uuid_names,
    pick_rotation_match, surveillance_evidence,
};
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
    rotation: Vec<(Option<f64>, Option<i64>)>,
    new_rssi: Option<i64>,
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
    let (rotation, new_rssi) = (input.rotation, input.new_rssi);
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
    let cands: Vec<RotationCandidate> = rotation
        .iter()
        .map(|&(gap_s, last_rssi)| RotationCandidate { gap_s, last_rssi })
        .collect();
    if let Some(i) = pick_rotation_match(&cands, new_rssi) {
        assert!(i < cands.len());
    }
    let got = classify_device_detail(&input);
    let _ = decode_drone_remote_id(&svc);
    let _ = decode_apple_activity(&mfg);
    let _ = decode_samsung_status(&mfg);
    let _ = behavioral_fingerprint(&uuids, &mfg, &svc, input.appearance);
    let _ = get_uuid_names(&uuids);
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
