//! Classifier, advertising/sensor/Fast Pair/LoRaWAN/mesh decoders, RPA/IRK resolution;
//! embedded, versioned data tables.
//!
//! See `RUST_PORT_PLAN.md` §3 for this crate's role. Every decoder here parses untrusted
//! radio input, so indexing and unchecked arithmetic are denied crate-wide.
#![deny(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

pub mod adv;
mod bytes;
pub mod classify;
mod companies;
pub mod fastpair;
pub mod lorawan;
pub mod mesh;
mod printable;
mod py;
pub mod rpa;
mod sensor;

// Dev-dependencies used only by the integration tests; silences `unused_crate_dependencies`
// for the unit-test build of this crate.
#[cfg(test)]
use serde_json as _;
