//! Classifier, advertising/sensor/Fast Pair/LoRaWAN/mesh decoders, RPA/IRK resolution; embedded, versioned data tables.
//!
//! See `RUST_PORT_PLAN.md` §3 for this crate's role.
#![deny(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

mod adv;
mod classify;
mod py;
mod pyre;
mod rpa;
mod sensor;
mod tables;

pub use adv::{Advert, Block, BlockKind, Chip, decode_adv_state};
pub use classify::{Classification, Confidence, DeviceType, Observation, classify};
pub use rpa::{Irk, IrkParseError, ah, resolves};

// Dev-dependencies used only by the integration tests; silences `unused_crate_dependencies`
// for the unit-test build of this crate.
#[cfg(test)]
use toml as _;
