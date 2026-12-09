//! Sightings (2.1 `db.get_sightings`, `get_rssi_history`, distributions, prune).
//!
//! The store keeps UTC only (plan §2.5). Where 2.1 grouped by local hour, weekday or date
//! in SQL, [`Store::sighting_buckets`] counts into bucket boundaries the caller computes in
//! local time (DST included) and folds as it needs.

use bw_model::{Sighting, SightingBucket, UtcMs};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::{Error, Result, Store};

const DAY_MS: i64 = 86_400_000;

fn device_id(c: &Connection, address: &str) -> Result<Option<i64>> {
    Ok(c.query_row(
        "SELECT id FROM devices WHERE address = ?1",
        [address],
        |r| r.get(0),
    )
    .optional()?)
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Mean rounded half to even, as Python's `round` does.
fn mean(sum: i64, n: i64) -> Option<i64> {
    if n == 0 {
        return None;
    }
    #[expect(clippy::cast_precision_loss, reason = "RSSI sums far below 2^52")]
    let m = (sum as f64 / n as f64).round_ties_even();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a mean of RSSI values fits"
    )]
    Some(m as i64)
}

impl Store {
    /// An address's sightings after `since`, oldest first.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn sightings(&self, address: &str, since: UtcMs) -> Result<Vec<Sighting>> {
        self.read(|c| {
            let Some(id) = device_id(c, address)? else { return Ok(Vec::new()) };
            let mut st = c.prepare_cached(
                "SELECT at_ms, rssi FROM sightings WHERE device_id = ?1 AND at_ms > ?2 ORDER BY at_ms, id",
            )?;
            let rows = st.query_map(params![id, since.as_millis()], |r| {
                Ok(Sighting { at: UtcMs::from_millis(r.get(0)?), rssi: r.get(1)? })
            })?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }

    /// An address's sightings after `since` that carry an RSSI, oldest first (charting).
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn rssi_history(&self, address: &str, since: UtcMs) -> Result<Vec<Sighting>> {
        let mut v = self.sightings(address, since)?;
        v.retain(|s| s.rssi.is_some());
        Ok(v)
    }

    /// The RSSI of an address's latest sighting.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn last_rssi(&self, address: &str) -> Result<Option<i64>> {
        self.read(|c| {
            let Some(id) = device_id(c, address)? else { return Ok(None) };
            Ok(c.query_row(
                "SELECT rssi FROM sightings WHERE device_id = ?1 ORDER BY at_ms DESC, id DESC LIMIT 1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .flatten())
        })
    }

    /// Counts an address's sightings into buckets: bucket `i` holds `[bounds[i],
    /// bounds[i + 1])`, so `n` ascending bounds give `n - 1` buckets.
    ///
    /// # Errors
    /// [`Error::Invalid`] for bounds not strictly ascending; [`Error::Sql`].
    pub fn sighting_buckets(&self, address: &str, bounds: &[UtcMs]) -> Result<Vec<SightingBucket>> {
        if bounds.windows(2).any(|w| matches!(w, [a, b] if a >= b)) {
            return Err(Error::Invalid("bucket bounds not strictly ascending"));
        }
        let (Some(first), Some(last)) = (bounds.first(), bounds.last()) else {
            return Ok(Vec::new());
        };
        let n = bounds.len().saturating_sub(1);
        let mut sums = vec![(0_u64, 0_i64, 0_i64); n];
        self.read(|c| {
            let Some(id) = device_id(c, address)? else { return Ok(()) };
            let mut st = c.prepare_cached(
                "SELECT at_ms, rssi FROM sightings WHERE device_id = ?1 AND at_ms >= ?2 AND at_ms < ?3",
            )?;
            let mut rows = st.query(params![id, first.as_millis(), last.as_millis()])?;
            while let Some(r) = rows.next()? {
                let at = UtcMs::from_millis(r.get(0)?);
                let i = bounds.partition_point(|b| *b <= at).saturating_sub(1);
                if let Some(slot) = sums.get_mut(i) {
                    slot.0 = slot.0.saturating_add(1);
                    if let Some(rssi) = r.get::<_, Option<i64>>(1)? {
                        slot.1 = slot.1.saturating_add(rssi);
                        slot.2 = slot.2.saturating_add(1);
                    }
                }
            }
            Ok(())
        })?;
        Ok(sums
            .into_iter()
            .map(|(count, sum, n)| SightingBucket {
                count,
                avg_rssi: mean(sum, n),
            })
            .collect())
    }

    /// Every sighting of the given addresses (after `since`, when set), by address then
    /// time: the raw detail behind a device export.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn sightings_for_export(
        &self,
        addresses: &[&str],
        since: Option<UtcMs>,
    ) -> Result<Vec<(String, Sighting)>> {
        let mut sorted: Vec<&str> = addresses.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let since = since.map_or(i64::MIN, UtcMs::as_millis);
        self.read(|c| {
            let mut st = c.prepare_cached(
                "SELECT s.at_ms, s.rssi FROM sightings s JOIN devices d ON d.id = s.device_id \
                 WHERE d.address = ?1 AND s.at_ms > ?2 ORDER BY s.at_ms, s.id",
            )?;
            let mut out = Vec::new();
            for a in sorted {
                let rows = st.query_map(params![a, since], |r| {
                    Ok(Sighting {
                        at: UtcMs::from_millis(r.get(0)?),
                        rssi: r.get(1)?,
                    })
                })?;
                for s in rows {
                    out.push((a.to_owned(), s?));
                }
            }
            Ok(out)
        })
    }

    /// The oldest sighting kept.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn oldest_sighting(&self) -> Result<Option<UtcMs>> {
        self.read(|c| {
            Ok(c.query_row("SELECT min(at_ms) FROM sightings", [], |r| {
                r.get::<_, Option<i64>>(0)
            })?
            .map(UtcMs::from_millis))
        })
    }

    /// Every heard address with its last sighting time.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn last_seen_map(&self) -> Result<Vec<(String, UtcMs)>> {
        self.read(|c| {
            let mut st = c.prepare_cached(
                "SELECT address, last_seen_ms FROM devices WHERE last_seen_ms IS NOT NULL ORDER BY address",
            )?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, UtcMs::from_millis(r.get(1)?))))?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }

    /// Deletes sightings older than `before`; returns how many.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn cleanup_old_sightings(&self, before: UtcMs) -> Result<u64> {
        self.write(move |t| {
            Ok(count(t.execute(
                "DELETE FROM sightings WHERE at_ms < ?1",
                [before.as_millis()],
            )?))
        })
    }

    /// Deletes devices (and their sightings) not heard for `days` days that have fewer
    /// than `min_sightings` sightings, keeping watched and grouped ones. Hourly presence
    /// stays. Returns how many were deleted.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn prune_stale_devices(&self, days: u32, min_sightings: u64, now: UtcMs) -> Result<u64> {
        if days == 0 || min_sightings == 0 {
            return Ok(0);
        }
        let cutoff = now
            .as_millis()
            .saturating_sub(i64::from(days).saturating_mul(DAY_MS));
        let min = i64::try_from(min_sightings).unwrap_or(i64::MAX);
        self.write(move |t| {
            Ok(count(t.execute(
                "DELETE FROM devices WHERE watched = 0 AND group_id IS NULL AND last_seen_ms < ?1 \
                 AND total_sightings < ?2",
                params![cutoff, min],
            )?))
        })
    }
}
