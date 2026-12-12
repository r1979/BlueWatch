//! BlueZ over D-Bus (bluer): monitor-mode discovery, GATT probe, adapter power by address.
//!
//! See `RUST_PORT_PLAN.md` §3 for this crate's role. So far it holds what the rest of the
//! daemon consumes: one heard advertisement ([`Advertisement`]), the source trait
//! ([`AdvertisementSource`]) and a fake that replays a fixed list ([`FakeSource`]). The
//! bluer implementation comes later behind the same trait.
#![deny(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::future::Future;

use bw_model::{BdAddr, UtcMs};
use tokio::sync::{mpsc, watch};

/// One advertisement as heard: the BLE fields of 2.1's `scanner.ScannedDevice`, with the
/// address parsed and the time it was heard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advertisement {
    /// Address heard.
    pub address: BdAddr,
    /// Advertised name.
    pub name: Option<String>,
    /// Signal strength in dBm.
    pub rssi: Option<i16>,
    /// Service UUIDs, as BlueZ reports them.
    pub service_uuids: Vec<String>,
    /// Manufacturer data, in the order received.
    pub manufacturer_data: Vec<(u16, Vec<u8>)>,
    /// Service data, in the order received.
    pub service_data: Vec<(String, Vec<u8>)>,
    /// GAP appearance (AD type 0x19).
    pub appearance: Option<u16>,
    /// When it was heard.
    pub heard_at: UtcMs,
}

/// Source errors.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The consumer dropped its end of the channel while the source was still sending.
    #[error("advertisement consumer is gone")]
    ConsumerGone,
}

/// A radio that hears advertisements.
pub trait AdvertisementSource: Send + 'static {
    /// Sends what it hears to `sink` until it runs out or `stop` becomes `true`, then returns.
    /// Returning drops `sink`, which tells the consumer that nothing more will come.
    ///
    /// # Errors
    /// [`Error::ConsumerGone`] when the consumer stopped listening first; an implementation
    /// may add its own radio errors.
    fn run(
        self,
        sink: mpsc::Sender<Advertisement>,
        stop: watch::Receiver<bool>,
    ) -> impl Future<Output = Result<(), Error>> + Send;
}

/// Replays a fixed list of advertisements, in order (tests and replay).
#[derive(Debug, Clone, Default)]
pub struct FakeSource {
    ads: Vec<Advertisement>,
}

impl FakeSource {
    /// A source that will send `ads` in order and then end.
    pub fn new(ads: impl IntoIterator<Item = Advertisement>) -> Self {
        Self {
            ads: ads.into_iter().collect(),
        }
    }
}

impl AdvertisementSource for FakeSource {
    async fn run(
        self,
        sink: mpsc::Sender<Advertisement>,
        mut stop: watch::Receiver<bool>,
    ) -> Result<(), Error> {
        for ad in self.ads {
            if *stop.borrow_and_update() {
                break;
            }
            // Cancelling the send on stop drops this one advertisement, which is what stopping
            // means; nothing else is lost.
            tokio::select! {
                sent = sink.send(ad) => sent.map_err(|_| Error::ConsumerGone)?,
                _ = stop.changed() => break,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ad(n: u8) -> Advertisement {
        Advertisement {
            address: BdAddr::from_octets([0xC0, 0, 0, 0, 0, n]),
            name: None,
            rssi: Some(-60),
            service_uuids: Vec::new(),
            manufacturer_data: Vec::new(),
            service_data: Vec::new(),
            appearance: None,
            heard_at: UtcMs::MIN,
        }
    }

    #[tokio::test]
    async fn replays_in_order_then_ends() -> Result<(), Error> {
        let (tx, mut rx) = mpsc::channel(8);
        let (_stop_tx, stop) = watch::channel(false);
        FakeSource::new([ad(1), ad(2), ad(3)]).run(tx, stop).await?;
        let mut got = Vec::new();
        while let Some(a) = rx.recv().await {
            got.push(a);
        }
        assert_eq!(got, vec![ad(1), ad(2), ad(3)]);
        Ok(())
    }

    #[tokio::test]
    async fn stop_before_start_sends_nothing() -> Result<(), Error> {
        let (tx, mut rx) = mpsc::channel(8);
        let (_stop_tx, stop) = watch::channel(true);
        FakeSource::new([ad(1)]).run(tx, stop).await?;
        assert!(rx.recv().await.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn stop_while_blocked_on_a_full_channel() -> Result<(), Error> {
        let (tx, mut rx) = mpsc::channel(1);
        let (stop_tx, stop) = watch::channel(false);
        let run = tokio::spawn(FakeSource::new([ad(1), ad(2), ad(3)]).run(tx, stop));
        // Wait until the first is queued; the second then blocks on the full channel (or the
        // stop is seen before it is sent: the outcome is the same).
        while rx.is_empty() {
            tokio::task::yield_now().await;
        }
        let _sent = stop_tx.send(true).is_ok();
        let res = run.await;
        assert!(matches!(res, Ok(Ok(()))), "{res:?}");
        assert_eq!(rx.recv().await, Some(ad(1)));
        assert!(rx.recv().await.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn consumer_gone_is_an_error() {
        let (tx, rx) = mpsc::channel(1);
        drop(rx);
        let (_stop_tx, stop) = watch::channel(false);
        let res = FakeSource::new([ad(1)]).run(tx, stop).await;
        assert!(matches!(res, Err(Error::ConsumerGone)));
        assert_eq!(
            Error::ConsumerGone.to_string(),
            "advertisement consumer is gone"
        );
    }
}
