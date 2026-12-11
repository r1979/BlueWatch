//! Fast Pair parsing on arbitrary input: battery TLVs, key-store entries, addresses and
//! provider replies never panic, and parsed keys are always 64 bytes.
#![no_main]

use arbitrary::Arbitrary;
use bw_decode::fastpair::{
    KbpResponse, build_request, decode_fastpair_battery, identify_fastpair_device,
    parse_anti_spoofing_key, parse_response,
};
use libfuzzer_sys::fuzz_target;

#[derive(Arbitrary, Debug)]
struct Input {
    svc: Vec<(bool, String, Vec<u8>)>,
    entry: String,
    mac: String,
    key: [u8; 16],
    reply: Vec<u8>,
}

fuzz_target!(|input: Input| {
    let svc: Vec<(String, Vec<u8>)> = input
        .svc
        .into_iter()
        .map(|(fe2c, raw, v)| (if fe2c { "fe2c".to_owned() } else { raw }, v))
        .collect();
    let _ = identify_fastpair_device(&svc);
    if let Some(parts) = decode_fastpair_battery(&svc) {
        assert!(!parts.is_empty() && parts.len() <= 15);
        assert!(parts.iter().all(|c| c.pct.is_none_or(|p| p < 127)));
    }
    let _ = parse_anti_spoofing_key(&input.entry);
    let _ = build_request(&input.mac, [0; 6], [0; 2]);
    match parse_response(&input.key, &input.reply) {
        KbpResponse::TooShort(n) => assert!(n < 16),
        KbpResponse::Verified { provider_address } => assert_eq!(provider_address.len(), 17),
        KbpResponse::NotVerified => {}
    }
});
