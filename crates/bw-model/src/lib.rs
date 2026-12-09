//! DTOs and domain types (serde, no I/O).
//!
//! See `RUST_PORT_PLAN.md` §3 for this crate's role.
#![deny(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

mod addr;
mod time;

pub use addr::{BdAddr, BdAddrParseError};
pub use time::{DurationMs, OutOfRange, UtcMs};
