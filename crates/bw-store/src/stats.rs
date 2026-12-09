//! Dashboard and live statistics (2.1 `db.get_dashboard_stats`, `get_global_stats`,
//! `get_live_stats`, `get_hourly_profile`), and the per-bucket counts the day ring and the
//! statistics graphs are built from.
//!
//! The store keeps UTC only (plan §2.5): "today" is a `today_start` the caller computes in
//! local time, and hour-of-day figures come from bucket bounds the caller computes the same
//! way. Hourly presence is kept per UTC hour, so a bucket counts the stored hours that start
//! inside it.

use bw_model::UtcMs;
use rusqlite::{Connection, params};

use crate::sightings::{bucket_of, check_bounds};
use crate::{Result, Store};

const HOUR_MS: i64 = 3_600_000;

/// Per-filter counts of the device list (randomized addresses left out).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FilterCounts {
    /// Every device.
    pub all: u64,
    /// Devices of interest.
    pub watched: u64,
    /// Phones.
    pub phone: u64,
    /// Laptops and computers.
    pub laptop: u64,
    /// Headphones and speakers.
    pub audio: u64,
    /// Smart-home devices.
    pub smart: u64,
    /// Not classified.
    pub unknown: u64,
}

/// Dashboard header figures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DashboardStats {
    /// Fixed-address devices.
    pub total: u64,
    /// Randomized-address devices.
    pub randomized_count: u64,
    /// Fixed-address devices heard since the start of today.
    pub active_today: u64,
    /// Fixed-address devices first heard in the past hour.
    pub new_past_hour: u64,
    /// Counts per list filter.
    pub filter_counts: FilterCounts,
}

/// Totals over every device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GlobalStats {
    /// Devices.
    pub total_devices: u64,
    /// Heard since the start of today.
    pub active_today: u64,
    /// Sightings recorded.
    pub total_sightings: u64,
}

/// A device that is around now and has been heard the most overall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MostSeen {
    /// Address.
    pub address: String,
    /// Vendor.
    pub vendor: Option<String>,
    /// Name.
    pub friendly_name: Option<String>,
    /// Sightings recorded.
    pub total_sightings: u64,
}

/// The "nearby now" view's figures.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LiveStats {
    /// Devices.
    pub total_devices: u64,
    /// Heard within the window.
    pub active_now: u64,
    /// First heard since the start of today.
    pub new_today: u64,
    /// ... with a fixed address.
    pub new_today_fixed: u64,
    /// The most-heard devices around now.
    pub most_seen: Vec<MostSeen>,
}

fn n(v: Option<i64>) -> u64 {
    v.and_then(|v| u64::try_from(v).ok()).unwrap_or(0)
}

fn count(c: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<u64> {
    Ok(n(c.query_row(sql, args, |r| r.get(0))?))
}

impl Store {
    /// Dashboard header figures; `include_ignored` false leaves hidden devices out.
    ///
    /// # Errors
    /// [`crate::Error::Sql`].
    pub fn dashboard_stats(
        &self,
        include_ignored: bool,
        today_start: UtcMs,
        now: UtcMs,
    ) -> Result<DashboardStats> {
        self.read(move |c| {
            let row = c.query_row(
                "WITH f AS MATERIALIZED (SELECT last_seen_ms, first_seen_ms, watched, randomized, \
                 coalesce(device_type, auto_type, 'unknown') AS ty FROM devices WHERE ignored = 0 OR ?1) \
                 SELECT sum(NOT randomized), sum(randomized), \
                 sum(NOT randomized AND last_seen_ms >= ?2), sum(NOT randomized AND first_seen_ms >= ?3), \
                 sum(NOT randomized AND watched = 1), sum(NOT randomized AND ty = 'phone'), \
                 sum(NOT randomized AND ty IN ('laptop', 'computer')), \
                 sum(NOT randomized AND ty IN ('audio', 'speaker')), sum(NOT randomized AND ty = 'smart'), \
                 sum(NOT randomized AND ty = 'unknown') FROM f",
                params![include_ignored, today_start.as_millis(), now.as_millis().saturating_sub(HOUR_MS)],
                |r| {
                    let mut v = [0_u64; 10];
                    for (i, slot) in v.iter_mut().enumerate() {
                        *slot = n(r.get(i)?);
                    }
                    Ok(v)
                },
            )?;
            let [total, randomized_count, active_today, new_past_hour, watched, phone, laptop, audio, smart, unknown] =
                row;
            Ok(DashboardStats {
                total,
                randomized_count,
                active_today,
                new_past_hour,
                filter_counts: FilterCounts { all: total, watched, phone, laptop, audio, smart, unknown },
            })
        })
    }

    /// Totals over every device; `include_ignored` false leaves hidden devices out.
    ///
    /// # Errors
    /// [`crate::Error::Sql`].
    pub fn global_stats(&self, include_ignored: bool, today_start: UtcMs) -> Result<GlobalStats> {
        self.read(move |c| {
            Ok(c.query_row(
                "SELECT count(*), sum(last_seen_ms >= ?2), sum(total_sightings) FROM devices WHERE ignored = 0 OR ?1",
                params![include_ignored, today_start.as_millis()],
                |r| {
                    Ok(GlobalStats {
                        total_devices: n(r.get(0)?),
                        active_today: n(r.get(1)?),
                        total_sightings: n(r.get(2)?),
                    })
                },
            )?)
        })
    }

    /// The "nearby now" figures: devices heard since `active_since`, and of those the
    /// `most_seen_limit` heard the most overall.
    ///
    /// # Errors
    /// [`crate::Error::Sql`].
    pub fn live_stats(
        &self,
        active_since: UtcMs,
        today_start: UtcMs,
        most_seen_limit: u32,
    ) -> Result<LiveStats> {
        self.read(move |c| {
            let since = active_since.as_millis();
            let today = today_start.as_millis();
            let mut st = c.prepare_cached(
                "SELECT address, vendor, friendly_name, total_sightings FROM devices WHERE last_seen_ms >= ?1 \
                 ORDER BY total_sightings DESC, last_seen_ms DESC, id LIMIT ?2",
            )?;
            let most_seen = st
                .query_map(params![since, most_seen_limit], |r| {
                    Ok(MostSeen {
                        address: r.get(0)?,
                        vendor: r.get(1)?,
                        friendly_name: r.get(2)?,
                        total_sightings: n(r.get(3)?),
                    })
                })?
                .filter(|m| m.as_ref().map_or(true, |m| m.total_sightings > 0))
                .collect::<Result<_, _>>()?;
            Ok(LiveStats {
                total_devices: count(c, "SELECT count(*) FROM devices", [])?,
                active_now: count(c, "SELECT count(*) FROM devices WHERE last_seen_ms >= ?1", [since])?,
                new_today: count(c, "SELECT count(*) FROM devices WHERE first_seen_ms >= ?1", [today])?,
                new_today_fixed: count(
                    c,
                    "SELECT count(*) FROM devices WHERE first_seen_ms >= ?1 AND randomized = 0",
                    [today],
                )?,
                most_seen,
            })
        })
    }

    /// Device-hours of presence per bucket: each stored (device, UTC hour) counts in the
    /// bucket its hour starts in. With hour-long buckets, devices heard per hour.
    ///
    /// # Errors
    /// [`crate::Error::Invalid`] for bounds not strictly ascending; [`crate::Error::Sql`].
    pub fn presence_buckets(&self, bounds: &[UtcMs]) -> Result<Vec<u64>> {
        check_bounds(bounds)?;
        self.read(|c| {
            buckets(
                c,
                "SELECT hour_ms, count(*) FROM hourly_seen WHERE hour_ms >= ?1 AND hour_ms < ?2 GROUP BY hour_ms",
                bounds,
            )
        })
    }

    /// Devices first heard per bucket.
    ///
    /// # Errors
    /// [`crate::Error::Invalid`] for bounds not strictly ascending; [`crate::Error::Sql`].
    pub fn first_seen_buckets(&self, bounds: &[UtcMs]) -> Result<Vec<u64>> {
        check_bounds(bounds)?;
        self.read(|c| {
            buckets(
                c,
                "SELECT first_seen_ms, count(*) FROM devices WHERE first_seen_ms >= ?1 AND first_seen_ms < ?2 \
                 GROUP BY first_seen_ms",
                bounds,
            )
        })
    }

    /// For each address (in the order given), whether it was present in each bucket.
    ///
    /// # Errors
    /// [`crate::Error::Invalid`] for bounds not strictly ascending; [`crate::Error::Sql`].
    pub fn presence_by_address(
        &self,
        addresses: &[&str],
        bounds: &[UtcMs],
    ) -> Result<Vec<(String, Vec<bool>)>> {
        check_bounds(bounds)?;
        let (Some(first), Some(last)) = (bounds.first().copied(), bounds.last().copied()) else {
            return Ok(addresses
                .iter()
                .map(|&a| (a.to_owned(), Vec::new()))
                .collect());
        };
        let addresses: Vec<String> = addresses.iter().map(|&a| a.to_owned()).collect();
        self.read(move |c| {
            let mut st = c.prepare_cached(
                "SELECT h.hour_ms FROM hourly_seen h JOIN devices d ON d.id = h.device_id \
                 WHERE d.address = ?1 AND h.hour_ms >= ?2 AND h.hour_ms < ?3",
            )?;
            let mut out = Vec::with_capacity(addresses.len());
            for a in addresses {
                let mut present = vec![false; bounds.len().saturating_sub(1)];
                let hours = st.query_map(params![a, first.as_millis(), last.as_millis()], |r| {
                    r.get::<_, i64>(0)
                })?;
                for h in hours {
                    if let Some(slot) =
                        bucket_of(bounds, UtcMs::from_millis(h?)).and_then(|i| present.get_mut(i))
                    {
                        *slot = true;
                    }
                }
                out.push((a, present));
            }
            Ok(out)
        })
    }
}

fn buckets(c: &Connection, sql: &str, bounds: &[UtcMs]) -> Result<Vec<u64>> {
    let (Some(first), Some(last)) = (bounds.first(), bounds.last()) else {
        return Ok(Vec::new());
    };
    let mut out = vec![0_u64; bounds.len().saturating_sub(1)];
    let mut st = c.prepare_cached(sql)?;
    let mut rows = st.query(params![first.as_millis(), last.as_millis()])?;
    while let Some(r) = rows.next()? {
        if let Some(slot) =
            bucket_of(bounds, UtcMs::from_millis(r.get(0)?)).and_then(|i| out.get_mut(i))
        {
            *slot = slot.saturating_add(n(r.get(1)?));
        }
    }
    Ok(out)
}
