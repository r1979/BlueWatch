//! Parses untrusted text as an IRK and as a Bluetooth address, and resolves the pair.
//! Must never panic; a parsed value must survive a text round trip.
#![no_main]

use bw_decode::rpa::{BdAddr, Irk, resolves};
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
        let hex: String = k.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(Irk::parse_hex(&hex).as_ref(), Ok(k), "IRK hex round trip");
    }
    if let (Ok(k), Ok(a)) = (&irk, addr) {
        // Only the result's consistency matters here; parity is checked against 2.1 in tests.
        if resolves(k, a) {
            assert!(a.is_rpa(), "a non-RPA resolved");
        }
    }
});
