//! Classifier, advertising/sensor/Fast Pair/LoRaWAN/mesh decoders, RPA/IRK resolution; embedded, versioned data tables.
//!
//! See `RUST_PORT_PLAN.md` §3 for this crate's role.
#![deny(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

mod adv;
mod bytes;
pub mod classify;
mod companies;
pub mod fastpair;
pub mod lorawan;
pub mod mesh;
mod printable;
mod py;
mod rpa;
mod sensor;

pub use adv::{Advert, Block, BlockKind, Chip, decode_adv_state};
pub use rpa::{Irk, IrkParseError, ah, resolves};

// Dev-dependencies used only by the integration tests; silences `unused_crate_dependencies`
// for the unit-test build of this crate.
#[cfg(test)]
use toml as _;
