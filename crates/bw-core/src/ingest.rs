//! BLE ingest: radio source → store (2.1 `daemon._ingest_scanned`, BLE path).
//!
//! The source runs as its own task and sends into a bounded channel; this loop stores each
//! advertisement in order through [`Store::upsert_device`], which also classifies the device
//! (the decoders run inside the store, as in 2.1). Store writes block, so each runs on the
//! blocking pool. Shutdown: the caller sets `stop`, the source stops sending and drops its
//! end, and the loop stores what is already queued and returns.
//!
//! Not yet ported here: never-store lists, live push, notifications and the WiGLE vendor
//! fallback.

use std::sync::Arc;

use bw_model::BdAddr;
use bw_radio_ble::{Advertisement, AdvertisementSource};
use bw_store::{Observation, Store};
use tokio::sync::{mpsc, watch};

/// Capacity of the channel between a radio source and the ingest loop. A full channel makes
/// the source wait (back-pressure) instead of growing memory.
pub const CHANNEL_CAPACITY: usize = 256;

/// Vendor lookup by address (2.1 `scanner._get_vendor`: the OUI registry).
pub trait Vendors: Send + Sync + 'static {
    /// The vendor registered for `address`, if any.
    fn vendor(&self, address: BdAddr) -> Option<String>;
}

/// No vendor registry: every lookup is empty.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoVendors;

impl Vendors for NoVendors {
    fn vendor(&self, _address: BdAddr) -> Option<String> {
        None
    }
}

/// What one ingest run stored.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct IngestStats {
    /// Advertisements stored.
    pub stored: u64,
    /// Of those, first sightings of an address.
    pub new_devices: u64,
}

/// Ingest errors.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The radio source failed.
    #[error("radio source: {0}")]
    Source(#[from] bw_radio_ble::Error),
    /// Storing an advertisement failed; the run stops at the first failure.
    #[error("store: {0}")]
    Store(#[from] bw_store::Error),
    /// The source task or a store write panicked or was cancelled.
    #[error("task: {0}")]
    Task(#[from] tokio::task::JoinError),
}

/// The store's observation for one advertisement (2.1 passes the same fields to
/// `db.upsert_device` for a BLE device).
#[must_use]
pub fn observation(ad: Advertisement, vendor: Option<String>) -> Observation {
    Observation {
        address: ad.address.to_string(),
        vendor,
        name: ad.name,
        rssi: ad.rssi.map(i64::from),
        service_uuids: ad.service_uuids,
        radio: None,
        device_class: None,
        manufacturer_data: ad.manufacturer_data,
        service_data: ad.service_data,
        appearance: ad.appearance.map(u32::from),
        rf_state: None,
    }
}

/// Runs `source` and stores what it hears until it ends or `stop` becomes `true`; then stores
/// what is still queued and returns the counts.
///
/// # Errors
/// [`Error::Store`] at the first write that fails (the source is then stopped);
/// [`Error::Source`] when the source fails; [`Error::Task`] when a task panics.
pub async fn ingest_ble<S, V>(
    source: S,
    store: Arc<Store>,
    vendors: Arc<V>,
    stop: watch::Receiver<bool>,
) -> Result<IngestStats, Error>
where
    S: AdvertisementSource,
    V: Vendors + ?Sized,
{
    let (tx, mut rx) = mpsc::channel(CHANNEL_CAPACITY);
    let producer = tokio::spawn(source.run(tx, stop));
    let mut stats = IngestStats::default();
    let mut failed = None;
    while let Some(ad) = rx.recv().await {
        let at = ad.heard_at;
        let vendor = vendors.vendor(ad.address);
        let obs = observation(ad, vendor);
        let db = Arc::clone(&store);
        match tokio::task::spawn_blocking(move || db.upsert_device(obs, at)).await? {
            Ok((_, is_new)) => {
                stats.stored = stats.stored.saturating_add(1);
                if is_new {
                    stats.new_devices = stats.new_devices.saturating_add(1);
                }
            }
            Err(e) => {
                failed = Some(e);
                break;
            }
        }
    }
    // A source still sending now gets `ConsumerGone` and returns.
    drop(rx);
    let source_result = producer.await?;
    if let Some(e) = failed {
        return Err(e.into());
    }
    source_result?;
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bw_model::UtcMs;
    use bw_radio_ble::FakeSource;
    use bw_store::{DbKey, Options};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn ad(last: u8, ms: i64) -> Result<Advertisement, &'static str> {
        Ok(Advertisement {
            address: BdAddr::from_octets([0x00, 0x1A, 0x7D, 0xDA, 0x71, last]),
            name: Some("Thing".to_owned()),
            rssi: Some(-71),
            service_uuids: vec!["0000180f-0000-1000-8000-00805f9b34fb".to_owned()],
            manufacturer_data: vec![(0x004c, vec![0x10, 0x05])],
            service_data: vec![(
                "0000fe2c-0000-1000-8000-00805f9b34fb".to_owned(),
                vec![1, 2, 3],
            )],
            appearance: Some(0x00c0),
            heard_at: UtcMs::from_millis(ms).ok_or("time")?,
        })
    }

    struct OneVendor;
    impl Vendors for OneVendor {
        fn vendor(&self, _address: BdAddr) -> Option<String> {
            Some("Acme".to_owned())
        }
    }

    #[test]
    fn observation_carries_every_field() -> TestResult {
        let o = observation(ad(1, 1_780_000_000_000)?, Some("Acme".to_owned()));
        assert_eq!(o.address, "00:1A:7D:DA:71:01");
        assert_eq!(o.vendor.as_deref(), Some("Acme"));
        assert_eq!(o.name.as_deref(), Some("Thing"));
        assert_eq!(o.rssi, Some(-71));
        assert_eq!(o.service_uuids.len(), 1);
        assert_eq!(o.manufacturer_data, vec![(0x004c, vec![0x10, 0x05])]);
        assert_eq!(o.service_data.len(), 1);
        assert_eq!(o.appearance, Some(0x00c0));
        assert!(o.radio.is_none() && o.device_class.is_none() && o.rf_state.is_none());
        assert!(NoVendors.vendor(BdAddr::from_octets([0; 6])).is_none());
        Ok(())
    }

    #[tokio::test]
    async fn stores_in_order_and_counts() -> TestResult {
        let dir = tempfile::tempdir()?;
        let store = Arc::new(Store::open(
            dir.path().join("t.db"),
            &DbKey::generate()?,
            Options::default(),
        )?);
        let ads = vec![
            ad(1, 1_780_000_000_000)?,
            ad(2, 1_780_000_001_000)?,
            ad(1, 1_780_000_002_000)?,
        ];
        let (_stop_tx, stop) = watch::channel(false);
        let stats = ingest_ble(
            FakeSource::new(ads),
            Arc::clone(&store),
            Arc::new(OneVendor),
            stop,
        )
        .await?;
        assert_eq!(
            stats,
            IngestStats {
                stored: 3,
                new_devices: 2
            }
        );
        let d = store.get_device("00:1A:7D:DA:71:01")?.ok_or("missing")?;
        assert_eq!(d.total_sightings, 2);
        assert_eq!(d.vendor.as_deref(), Some("Acme"));
        assert_eq!(d.last_seen.map(UtcMs::as_millis), Some(1_780_000_002_000));
        Ok(())
    }

    #[tokio::test]
    async fn stop_ends_the_run() -> TestResult {
        let dir = tempfile::tempdir()?;
        let store = Arc::new(Store::open(
            dir.path().join("t.db"),
            &DbKey::generate()?,
            Options::default(),
        )?);
        let (_stop_tx, stop) = watch::channel(true);
        let stats = ingest_ble(
            FakeSource::new([ad(1, 1_780_000_000_000)?]),
            store,
            Arc::new(NoVendors),
            stop,
        )
        .await?;
        assert_eq!(stats, IngestStats::default());
        Ok(())
    }

    /// A source that fails after sending one advertisement.
    struct Failing(Advertisement);
    impl AdvertisementSource for Failing {
        async fn run(
            self,
            sink: mpsc::Sender<Advertisement>,
            _stop: watch::Receiver<bool>,
        ) -> Result<(), bw_radio_ble::Error> {
            sink.send(self.0)
                .await
                .map_err(|_| bw_radio_ble::Error::ConsumerGone)?;
            Err(bw_radio_ble::Error::ConsumerGone)
        }
    }

    #[tokio::test]
    async fn source_error_is_returned_after_storing_what_came() -> TestResult {
        let dir = tempfile::tempdir()?;
        let store = Arc::new(Store::open(
            dir.path().join("t.db"),
            &DbKey::generate()?,
            Options::default(),
        )?);
        let (_stop_tx, stop) = watch::channel(false);
        let res = ingest_ble(
            Failing(ad(1, 1_780_000_000_000)?),
            Arc::clone(&store),
            Arc::new(NoVendors),
            stop,
        )
        .await;
        assert!(matches!(res, Err(Error::Source(_))), "{res:?}");
        assert!(store.get_device("00:1A:7D:DA:71:01")?.is_some());
        Ok(())
    }
}
