//! DTOs and domain types (serde, no I/O).
//!
//! See `RUST_PORT_PLAN.md` §3 for this crate's role.
#![warn(missing_docs)]

pub mod adv;
pub mod alert;
pub mod device;
mod device_type;
pub mod live;
pub mod mesh;
pub mod rf;
pub mod settings;
mod time;

pub use adv::AdvBlock;
pub use alert::{AlertReason, CrowdCounts, CrowdRow, TypeAlert};
pub use device::{
    Device, LinkMethod, LiveKind, LiveState, NotifyMode, Radio, Sighting, SightingBucket,
};
pub use device_type::{Confidence, DeviceType};
pub use live::{AppleActivity, DroneRemoteId, DultState, SamsungStatus};
pub use mesh::{
    MeshHit, MeshLink, MeshMessage, MeshNetwork, MeshNode, MeshNodeRecord, MeshPacketKey,
    MeshPosition, MeshSettings, MeshTelemetry, MeshTelemetryReading, MeshTraffic,
    StoredMeshMessage,
};
pub use rf::{
    MeterRegion, RfBandEvent, RfBandRow, RfCategory, RfHit, RfLogEntry, RfReading, RfSettings,
    RfValues,
};
pub use settings::{DeviceGroup, Settings};
pub use time::UtcMs;
