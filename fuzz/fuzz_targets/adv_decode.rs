//! Every advertisement decoder on arbitrary manufacturer and service data.
#![no_main]

use arbitrary::Arbitrary;
use bw_decode::adv::{Advert, decode_adv_state};
use libfuzzer_sys::fuzz_target;

const UUIDS: [&str; 12] = [
    "fcd2", "fff6", "feaa", "fd5a", "fe03", "fd6f", "181a", "fe95", "fdcd", "fd3d", "0d00", "fe2c",
];
const COMPANIES: [u16; 12] = [
    0x004C, 0x0006, 0x0171, 0x0499, 0x0702, 0x0969, 0x00DC, 0xEC88, 0x8801, 0x0001, 0x01C2, 0x1234,
];
const NAMES: [&str; 6] = ["sps", "tps", "TP357 (1A2B)", "Aranet4 1", "GVH5101", ""];

#[derive(Arbitrary, Debug)]
struct Input {
    mfg: Vec<(u8, Vec<u8>)>,
    svc: Vec<(u8, Vec<u8>)>,
    uuids: Vec<u8>,
    name: Option<u8>,
    raw_company: Option<u16>,
}

fuzz_target!(|input: Input| {
    let pick = |i: u8, n: usize| usize::from(i) % n;
    let mut mfg: Vec<(u16, Vec<u8>)> = input
        .mfg
        .into_iter()
        .map(|(i, v)| (COMPANIES[pick(i, COMPANIES.len())], v))
        .collect();
    if let Some(c) = input.raw_company {
        mfg.push((c, vec![0; 7]));
    }
    let svc: Vec<(String, Vec<u8>)> = input
        .svc
        .into_iter()
        .map(|(i, v)| (UUIDS[pick(i, UUIDS.len())].to_owned(), v))
        .collect();
    let uuids: Vec<String> = input
        .uuids
        .iter()
        .map(|&i| UUIDS[pick(i, UUIDS.len())].to_owned())
        .collect();
    let adv = Advert {
        manufacturer_data: &mfg,
        service_data: &svc,
        service_uuids: &uuids,
        name: input.name.map(|i| NAMES[pick(i, NAMES.len())]),
    };
    for block in decode_adv_state(&adv) {
        assert!(!block.title.is_empty());
    }
});
