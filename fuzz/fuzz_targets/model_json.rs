//! Deserializes untrusted JSON into `bw-model` wire types. Must never panic.
#![no_main]

use bw_model::{BdAddr, DurationMs, UtcMs};
use libfuzzer_sys::fuzz_target;
use serde::de::DeserializeOwned;

/// Borrowed, streamed and `Value` deserialization must agree, so types that only work with
/// zero-copy input are caught.
fn same_on_every_path<T: DeserializeOwned + PartialEq + core::fmt::Debug>(data: &[u8]) {
    let slice = serde_json::from_slice::<T>(data).ok();
    let reader = serde_json::from_reader::<_, T>(data).ok();
    assert_eq!(slice, reader, "from_slice and from_reader disagree");
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(data) {
        assert_eq!(
            slice,
            serde_json::from_value::<T>(v).ok(),
            "from_slice and from_value disagree"
        );
    }
}

fuzz_target!(|data: &[u8]| {
    // Rejected input is the expected outcome for most cases; only panics are findings.
    if let Ok(t) = serde_json::from_slice::<UtcMs>(data) {
        assert!(
            (UtcMs::MIN..=UtcMs::MAX).contains(&t),
            "UtcMs outside ADR-028 range"
        );
        let round = serde_json::to_vec(&t)
            .ok()
            .and_then(|v| serde_json::from_slice::<UtcMs>(&v).ok());
        assert_eq!(round, Some(t), "UtcMs JSON round trip changed the value");
    }
    if let Ok(d) = serde_json::from_slice::<DurationMs>(data) {
        let round = serde_json::to_vec(&d)
            .ok()
            .and_then(|v| serde_json::from_slice::<DurationMs>(&v).ok());
        assert_eq!(
            round,
            Some(d),
            "DurationMs JSON round trip changed the value"
        );
    }
    if let Ok(a) = serde_json::from_slice::<BdAddr>(data) {
        let round = serde_json::to_vec(&a)
            .ok()
            .and_then(|v| serde_json::from_slice::<BdAddr>(&v).ok());
        assert_eq!(round, Some(a), "BdAddr JSON round trip changed the value");
    }
    same_on_every_path::<UtcMs>(data);
    same_on_every_path::<DurationMs>(data);
    same_on_every_path::<BdAddr>(data);
});
