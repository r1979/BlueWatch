//! IRK and address parsers on arbitrary text, then resolution on whatever parses.
#![no_main]

use bw_decode::rpa::{BdAddr, Irk, resolve};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = core::str::from_utf8(data) else {
        return;
    };
    let (left, right) = text.split_once('|').unwrap_or((text, text));
    if let (Ok(irk), Ok(addr)) = (left.parse::<Irk>(), right.parse::<BdAddr>()) {
        let resolved = resolve(&irk, addr);
        assert!(!resolved || addr.is_resolvable_private());
        assert_eq!(addr.to_string().parse::<BdAddr>(), Ok(addr));
    }
});
