//! DTOs and domain types (serde, no I/O).
//!
//! See `RUST_PORT_PLAN.md` §3 for this crate's role.
#![deny(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

mod addr;
pub mod adv;
mod device_type;
mod hex;
pub mod live;
pub mod mesh;
mod time;

pub use addr::{BdAddr, BdAddrParseError};
pub use adv::AdvBlock;
pub use device_type::{Confidence, DeviceType};
pub use hex::hex_byte;
pub use live::{AppleActivity, DroneRemoteId, SamsungStatus};
pub use mesh::{MeshMessage, MeshNetwork, MeshNode, MeshPacketKey};
pub use time::{DurationMs, OutOfRange, UtcMs};
