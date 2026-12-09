//! Decodes an arbitrary advertisement with every advdecode/sensordecode decoder.
//! Must never panic, and every block must serialize to 2.1's JSON shape.
//!
//! Input layout (all lengths one byte, truncated input ends the field list):
//! `n_mfg, (company_le16, len, bytes)*, n_svc, (uuid16_le16, len, bytes)*, name bytes...`
#![no_main]

use bw_decode::{Advert, decode_adv_state};
use libfuzzer_sys::fuzz_target;

/// Takes `n` bytes from the front of `data`.
fn take<'a>(data: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (head, tail) = data.split_at_checked(n)?;
    *data = tail;
    Some(head)
}

fn entries<'a>(data: &mut &'a [u8]) -> Vec<(u16, &'a [u8])> {
    let mut out = Vec::new();
    let Some(&[count]) = take(data, 1) else {
        return out;
    };
    for _ in 0..count {
        let Some(&[lo, hi, len]) = take(data, 3) else {
            break;
        };
        let Some(bytes) = take(data, usize::from(len)) else {
            break;
        };
        out.push((u16::from_le_bytes([lo, hi]), bytes));
    }
    out
}

fuzz_target!(|data: &[u8]| {
    let mut rest = data;
    let mfg = entries(&mut rest);
    let svc_raw = entries(&mut rest);
    let keys: Vec<String> = svc_raw
        .iter()
        .map(|(u, _)| format!("0000{u:04x}-0000-1000-8000-00805f9b34fb"))
        .collect();
    let svc: Vec<(&str, &[u8])> = keys
        .iter()
        .map(String::as_str)
        .zip(svc_raw.iter().map(|(_, b)| *b))
        .collect();
    let name = core::str::from_utf8(rest).ok();
    let blocks = decode_adv_state(&Advert {
        manufacturer_data: &mfg,
        service_data: &svc,
        service_uuids: &["fe03"],
        name,
    });
    for block in blocks {
        assert!(!block.title.is_empty(), "block without a title");
        assert!(
            serde_json::to_value(&block).is_ok(),
            "block does not serialize"
        );
    }
});
