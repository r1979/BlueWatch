//! Classifies an arbitrary observation. Must never panic, and only "unknown" may come without a
//! confidence or a reason.
//!
//! Input layout (lengths one byte; a truncated input ends the field list):
//! `n_mfg, (company_le16, len, bytes)*, n_svc, (key_len, key, len, bytes)*,
//!  device_class_le32, appearance_le32, then NUL-separated UTF-8: vendor, name, mac, uuid*`.
//! A field that is empty, or a number that is `u32::MAX`, is absent.
#![no_main]

use bw_decode::{DeviceType, Observation, classify};
use libfuzzer_sys::fuzz_target;

/// Takes `n` bytes from the front of `data`.
fn take<'a>(data: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (head, tail) = data.split_at_checked(n)?;
    *data = tail;
    Some(head)
}

fn byte(data: &mut &[u8]) -> Option<u8> {
    take(data, 1).and_then(|b| b.first().copied())
}

fn number(data: &mut &[u8]) -> Option<i64> {
    let raw = u32::from_le_bytes(take(data, 4)?.try_into().ok()?);
    (raw != u32::MAX).then_some(i64::from(raw as i32))
}

fuzz_target!(|data: &[u8]| {
    let mut rest = data;
    let mut mfg: Vec<(u16, &[u8])> = Vec::new();
    for _ in 0..byte(&mut rest).unwrap_or(0) {
        let Some(&[lo, hi, len]) = take(&mut rest, 3) else {
            break;
        };
        let Some(bytes) = take(&mut rest, usize::from(len)) else {
            break;
        };
        mfg.push((u16::from_le_bytes([lo, hi]), bytes));
    }
    let mut svc: Vec<(&str, &[u8])> = Vec::new();
    for _ in 0..byte(&mut rest).unwrap_or(0) {
        let Some(key_len) = byte(&mut rest) else {
            break;
        };
        let Some(key) =
            take(&mut rest, usize::from(key_len)).and_then(|k| core::str::from_utf8(k).ok())
        else {
            break;
        };
        let Some(len) = byte(&mut rest) else { break };
        let Some(bytes) = take(&mut rest, usize::from(len)) else {
            break;
        };
        svc.push((key, bytes));
    }
    let device_class = number(&mut rest);
    let appearance = number(&mut rest);
    let text = core::str::from_utf8(rest).unwrap_or_default();
    let mut fields = text.split('\0');
    let mut field = || fields.next().filter(|f| !f.is_empty());
    let (vendor, name, mac) = (field(), field(), field());
    let uuids: Vec<&str> = fields.collect();
    let c = classify(&Observation {
        vendor,
        name,
        service_uuids: &uuids,
        device_class,
        manufacturer_data: &mfg,
        appearance,
        service_data: &svc,
        mac,
    });
    let unknown = c.device_type == DeviceType::Unknown;
    assert_eq!(c.confidence.is_none(), unknown, "confidence");
    assert_eq!(c.reason.is_empty(), unknown, "reason");
});
