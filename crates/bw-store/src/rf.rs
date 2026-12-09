//! Sub-GHz storage (2.1 `db.get_rtl433_settings`, `set_rtl433_settings`, `get_rtl433_meters`,
//! `set_rtl433_meters`, `log_rf_event`, `get_rf_log`, the band monitor's buckets and events,
//! climate readings and the RF day ring's hits).
//!
//! The firehose log keeps the newest [`RF_LOG_MAX_ROWS`]; band buckets keep
//! [`RF_BAND_KEEP_DAYS`], band events four times that, readings [`RF_READING_KEEP_DAYS`] and
//! hits [`RF_HIT_KEEP_DAYS`]. Each save drops older rows. Rows with the same time come back
//! ordered by their key (plan §11 D15). Never-store lists are the caller's to apply.

use bw_model::{
    RfBandEvent, RfBandRow, RfCategory, RfHit, RfLogEntry, RfReading, RfSettings, RfValues, UtcMs,
};
use rusqlite::{Row, params};

use crate::{Error, Result, Store};

/// Settings key of the [`RfSettings`].
pub const RF_SETTINGS_KEY: &str = "rf";
/// Raw decodes kept in the firehose log.
pub const RF_LOG_MAX_ROWS: i64 = 5000;
/// Days band buckets are kept (band events: four times this).
pub const RF_BAND_KEEP_DAYS: i64 = 7;
/// Days climate readings are kept.
pub const RF_READING_KEEP_DAYS: i64 = 8;
/// Minutes per climate-reading bucket.
pub const RF_READING_BUCKET_MINUTES: i64 = 5;
/// Days day-ring hits are kept.
pub const RF_HIT_KEEP_DAYS: i64 = 30;

/// A raw `rf_log` row: id, time, model, key, signal, JSON.
type LogRow = (
    i64,
    i64,
    Option<String>,
    Option<String>,
    Option<f64>,
    String,
);

const DAY_MS: i64 = 86_400_000;
const MINUTE_MS: i64 = 60_000;

fn floor(at: UtcMs, minutes: i64) -> i64 {
    let step = minutes * MINUTE_MS;
    at.as_millis() - at.as_millis().rem_euclid(step)
}

fn days_before(now: UtcMs, days: i64) -> i64 {
    now.as_millis() - days * DAY_MS
}

fn count(v: i64) -> u64 {
    v.unsigned_abs()
}

fn signed(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

fn json<T: serde::Serialize>(what: &str, v: &T) -> Result<String> {
    serde_json::to_string(v).map_err(|_| Error::Corrupt(format!("{what} json")))
}

fn band_row(r: &Row<'_>) -> rusqlite::Result<RfBandRow> {
    Ok(RfBandRow {
        freq: r.get(0)?,
        start: UtcMs::from_millis(r.get(1)?),
        avg: r.get(2)?,
        max: r.get(3)?,
        n: count(r.get(4)?),
        decodes: count(r.get(5)?),
    })
}

fn band_event(r: &Row<'_>) -> rusqlite::Result<RfBandEvent> {
    Ok(RfBandEvent {
        freq: r.get(0)?,
        started: UtcMs::from_millis(r.get(1)?),
        ended: r.get::<_, Option<i64>>(2)?.map(UtcMs::from_millis),
        baseline: r.get(3)?,
        peak: r.get(4)?,
    })
}

impl Store {
    /// The sub-GHz settings (2.1's defaults until set).
    ///
    /// # Errors
    /// As [`Store::setting`].
    pub fn rf_settings(&self) -> Result<RfSettings> {
        Ok(self.setting(RF_SETTINGS_KEY)?.unwrap_or_default())
    }

    /// Stores the sub-GHz settings; an empty hop list becomes the default one.
    ///
    /// # Errors
    /// As [`Store::set_setting`].
    pub fn set_rf_settings(&self, settings: &RfSettings) -> Result<RfSettings> {
        let s = settings.normalized();
        self.set_setting(RF_SETTINGS_KEY, &s)?;
        Ok(s)
    }

    /// Appends one raw `rtl_433` decode heard at `at`, keeping the newest
    /// [`RF_LOG_MAX_ROWS`]. Returns its id.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn log_rf_event(
        &self,
        at: UtcMs,
        model: Option<&str>,
        device_key: Option<&str>,
        rssi: Option<f64>,
        raw: &serde_json::Value,
    ) -> Result<i64> {
        let raw = json("rf_log", raw)?;
        let model = model.map(str::to_owned);
        let key = device_key.map(str::to_owned);
        self.write(move |t| {
            t.execute(
                "INSERT INTO rf_log (at_ms, model, device_key, rssi, raw_json) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![at.as_millis(), model, key, rssi, raw],
            )?;
            let id = t.last_insert_rowid();
            t.execute(
                "DELETE FROM rf_log WHERE id <= \
                 (SELECT id FROM rf_log ORDER BY id DESC LIMIT 1 OFFSET ?1)",
                [RF_LOG_MAX_ROWS],
            )?;
            Ok(id)
        })
    }

    /// Newest-first raw decodes, at most `limit`.
    ///
    /// # Errors
    /// [`Error::Sql`]; [`Error::Corrupt`] for a stored line that is not JSON.
    pub fn rf_log(&self, limit: u32) -> Result<Vec<RfLogEntry>> {
        let rows: Vec<LogRow> = self.read(|c| {
            let mut st = c.prepare(
                "SELECT id, at_ms, model, device_key, rssi, raw_json FROM rf_log \
                     ORDER BY id DESC LIMIT ?1",
            )?;
            let rows = st.query_map([limit], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })?;
        rows.into_iter()
            .map(|(id, at, model, device_key, rssi, raw)| {
                let raw = serde_json::from_str(&raw)
                    .map_err(|_| Error::Corrupt(format!("rf_log {id} json")))?;
                Ok(RfLogEntry {
                    id,
                    at: UtcMs::from_millis(at),
                    model,
                    device_key,
                    rssi,
                    raw,
                })
            })
            .collect()
    }

    /// Stores finished band-monitor buckets (a bucket stored again is replaced) and drops
    /// buckets older than [`RF_BAND_KEEP_DAYS`] before `now`.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn save_rf_band_rows(&self, rows: &[RfBandRow], now: UtcMs) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let rows = rows.to_vec();
        self.write(move |t| {
            let mut st = t.prepare(
                "INSERT OR REPLACE INTO rf_band (freq, bucket_ms, avg, max, n, decodes) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for r in &rows {
                st.execute(params![
                    r.freq,
                    r.start.as_millis(),
                    r.avg,
                    r.max,
                    signed(r.n),
                    signed(r.decodes)
                ])?;
            }
            t.execute(
                "DELETE FROM rf_band WHERE bucket_ms < ?1",
                [days_before(now, RF_BAND_KEEP_DAYS)],
            )?;
            Ok(())
        })
    }

    /// Band buckets starting at or after `since`, oldest first.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn rf_band_history(&self, since: UtcMs) -> Result<Vec<RfBandRow>> {
        self.read(|c| {
            let mut st = c.prepare(
                "SELECT freq, bucket_ms, avg, max, n, decodes FROM rf_band \
                 WHERE bucket_ms >= ?1 ORDER BY bucket_ms, freq",
            )?;
            let rows = st.query_map([since.as_millis()], band_row)?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Stores a band event (one stored again with the same band and start is replaced) and
    /// drops events started more than four times [`RF_BAND_KEEP_DAYS`] before `now`.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn save_rf_band_event(&self, event: &RfBandEvent, now: UtcMs) -> Result<()> {
        let e = event.clone();
        self.write(move |t| {
            t.execute(
                "INSERT OR REPLACE INTO rf_band_events (freq, started_ms, ended_ms, baseline, peak) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    e.freq,
                    e.started.as_millis(),
                    e.ended.map(UtcMs::as_millis),
                    e.baseline,
                    e.peak
                ],
            )?;
            t.execute(
                "DELETE FROM rf_band_events WHERE started_ms < ?1",
                [days_before(now, RF_BAND_KEEP_DAYS * 4)],
            )?;
            Ok(())
        })
    }

    /// The newest band events, at most `limit`.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn rf_band_events(&self, limit: u32) -> Result<Vec<RfBandEvent>> {
        self.read(|c| {
            let mut st = c.prepare(
                "SELECT freq, started_ms, ended_ms, baseline, peak FROM rf_band_events \
                 ORDER BY started_ms DESC, freq LIMIT ?1",
            )?;
            let rows = st.query_map([limit], band_event)?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Stores a climate reading heard at `now`; the newest per sensor per
    /// [`RF_READING_BUCKET_MINUTES`] wins. Drops readings older than
    /// [`RF_READING_KEEP_DAYS`] before `now`.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn save_rf_reading(
        &self,
        device_key: &str,
        values: &RfValues,
        rssi: Option<f64>,
        now: UtcMs,
    ) -> Result<()> {
        let values = json("rf_readings", values)?;
        let key = device_key.to_owned();
        self.write(move |t| {
            t.execute(
                "INSERT OR REPLACE INTO rf_readings (device_key, at_ms, values_json, rssi) \
                 VALUES (?1, ?2, ?3, ?4)",
                params![key, floor(now, RF_READING_BUCKET_MINUTES), values, rssi],
            )?;
            t.execute(
                "DELETE FROM rf_readings WHERE at_ms < ?1",
                [days_before(now, RF_READING_KEEP_DAYS)],
            )?;
            Ok(())
        })
    }

    /// Climate readings at or after `since`, of one sensor or all, oldest first.
    ///
    /// # Errors
    /// [`Error::Sql`]; [`Error::Corrupt`] for stored values that do not parse.
    pub fn rf_readings(&self, since: UtcMs, device_key: Option<&str>) -> Result<Vec<RfReading>> {
        let rows: Vec<(String, i64, String, Option<f64>)> = self.read(|c| {
            let mut st = c.prepare(
                "SELECT device_key, at_ms, values_json, rssi FROM rf_readings \
                 WHERE at_ms >= ?1 AND (?2 IS NULL OR device_key = ?2) \
                 ORDER BY at_ms, device_key",
            )?;
            let rows = st.query_map(params![since.as_millis(), device_key], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })?;
        rows.into_iter()
            .map(|(device_key, at, values, rssi)| {
                let values = serde_json::from_str(&values)
                    .map_err(|_| Error::Corrupt(format!("rf_readings {device_key} json")))?;
                Ok(RfReading {
                    device_key,
                    at: UtcMs::from_millis(at),
                    values,
                    rssi,
                })
            })
            .collect()
    }

    /// Records an `rtl_433` device heard at `now` in its category's bucket
    /// ([`RfCategory::bucket_minutes`]); the newest in a bucket wins. Drops hits older than
    /// [`RF_HIT_KEEP_DAYS`] before `now`.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn save_rf_hit(
        &self,
        key: &str,
        cat: RfCategory,
        info: Option<&str>,
        now: UtcMs,
    ) -> Result<()> {
        let key = key.to_owned();
        let info = info.map(str::to_owned);
        self.write(move |t| {
            t.execute(
                "INSERT OR REPLACE INTO rf_hits (key, at_ms, cat, info) VALUES (?1, ?2, ?3, ?4)",
                params![key, floor(now, cat.bucket_minutes()), cat.as_str(), info],
            )?;
            t.execute(
                "DELETE FROM rf_hits WHERE at_ms < ?1",
                [days_before(now, RF_HIT_KEEP_DAYS)],
            )?;
            Ok(())
        })
    }

    /// Day-ring hits at or after `since`, oldest first.
    ///
    /// # Errors
    /// [`Error::Sql`]; [`Error::Corrupt`] for an unknown stored category.
    pub fn rf_hits(&self, since: UtcMs) -> Result<Vec<RfHit>> {
        let rows: Vec<(String, i64, String, Option<String>)> = self.read(|c| {
            let mut st = c.prepare(
                "SELECT key, at_ms, cat, info FROM rf_hits WHERE at_ms >= ?1 ORDER BY at_ms, key",
            )?;
            let rows = st.query_map([since.as_millis()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })?;
        rows.into_iter()
            .map(|(key, at, cat, info)| {
                let cat = RfCategory::parse(&cat)
                    .ok_or_else(|| Error::Corrupt(format!("rf_hits category {cat:?}")))?;
                Ok(RfHit {
                    key,
                    at: UtcMs::from_millis(at),
                    cat,
                    info,
                })
            })
            .collect()
    }
}
