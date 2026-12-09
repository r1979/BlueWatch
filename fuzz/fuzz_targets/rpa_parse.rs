//! Parses untrusted text as an IRK and as a Bluetooth address, and resolves the pair.
//! Must never panic; parsed values must survive a text round trip.
#![no_main]

use bw_decode::rpa::{Irk, resolves};
use bw_model::BdAddr;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = core::str::from_utf8(data) else {
        return;
    };
    // The IRK and the address come from the two halves of the input, split at the first '|'.
    let (irk_text, addr_text) = text.split_once('|').unwrap_or((text, text));
    let irk = Irk::parse_hex(irk_text);
    let addr = BdAddr::parse(addr_text);
    if let Ok(k) = &irk {
        assert_eq!(
            Irk::parse_hex(&k.to_hex()).as_ref(),
            Ok(k),
            "IRK hex round trip"
        );
    }
    if let Ok(a) = addr {
        assert_eq!(
            BdAddr::parse(&a.to_string()),
            Ok(a),
            "address text round trip"
        );
    }
    if let (Ok(k), Ok(a)) = (&irk, addr) {
        // Only consistency matters here; parity with 2.1 is checked in the golden test.
        if resolves(k, a) {
            assert!(a.is_rpa(), "a non-RPA resolved");
        }
    }
});
