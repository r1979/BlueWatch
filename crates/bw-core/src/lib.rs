//! Supervisor, event bus, alerts, crowd, perimeter, rollups, misuse limits and the outbound policy module.
//!
//! See `RUST_PORT_PLAN.md` §3 for this crate's role. So far it holds the first end-to-end
//! slice: [`ingest_ble`] takes advertisements from a radio source and stores them.

mod ingest;

pub use ingest::{
    CHANNEL_CAPACITY, Error, IngestStats, NoVendors, Vendors, ingest_ble, observation,
};

#[cfg(test)]
mod dev_deps {
    // Used only by the integration tests.
    use bw_decode as _;
    use serde_json as _;
    use tempfile as _;
    use zeroize as _;
}
