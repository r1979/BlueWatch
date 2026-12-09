//! DTOs and domain types (serde, no I/O).
//!
//! See `RUST_PORT_PLAN.md` §3 for this crate's role.

mod time;

pub use time::{DurationMs, OutOfRange, UtcMs};
