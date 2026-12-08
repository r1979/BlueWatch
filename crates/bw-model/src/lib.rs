//! DTOs and domain types (serde, no I/O).
//!
//! See `RUST_PORT_PLAN.md` §3 for this crate's role.
#![warn(missing_docs)]

pub mod adv;
mod time;

pub use adv::AdvBlock;
pub use time::UtcMs;
