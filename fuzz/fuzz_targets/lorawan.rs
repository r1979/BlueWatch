//! LoRaWAN frames and the operator watch on arbitrary input: never panics, and every hit
//! names a known operator with at least one device.
#![no_main]

use arbitrary::Arbitrary;
use bw_decode::lorawan::{OperatorWatch, operator_for, parse};
use libfuzzer_sys::fuzz_target;

#[derive(Arbitrary, Debug)]
struct Step {
    raw: Vec<u8>,
    rssi: Option<f64>,
    dt: u16,
}

fuzz_target!(|steps: Vec<Step>| {
    let mut watch = OperatorWatch::new();
    let mut now = 1.7e9;
    for step in steps {
        now += f64::from(step.dt);
        if let Some(frame) = parse(&step.raw) {
            assert!(step.raw.len() >= 12);
            let _ = operator_for(frame.devaddr);
        }
        if let Some(hit) = watch.feed(&step.raw, step.rssi, now) {
            assert!(hit.state.devices_last_hour >= 1);
            assert!(hit.key.starts_with("lorawan:"));
        }
    }
});
