//! Sticky dashboard alerts and crowd counts (2.1 `db.record_type_alerts`,
//! `get_open_type_alerts`, `get_open_drone_alerts`, `dismiss_type_alert`,
//! `cleanup_type_alerts`, the day profile's alert list, `get_crowd_rows`,
//! `get_crowd_buckets`, `get_last_crowd_bucket`, `save_crowd_bucket`).

use bw_model::{AlertReason, Confidence, CrowdCounts, CrowdRow, TypeAlert, UtcMs};
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension as _, Row, params, params_from_iter};

use crate::sightings::{bucket_of, check_bounds};
use crate::{Error, Result, Store};

/// Crowd bucket sizes, minutes.
pub const CROWD_BUCKET_MINUTES: [u32; 3] = [1, 5, 10];

/// What makes a device alert, besides being watched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertRule {
    /// Device types that alert.
    pub types: Vec<String>,
    /// Least confidence an automatic type needs (drones and manual types always alert).
    pub min_confidence: Confidence,
    /// A dismissed alert's device returning after this long away opens a new one, ms.
    pub regap_ms: i64,
}

const ALERT_COLUMNS: &str = "a.id, a.address, a.device_type, \
     COALESCE(d.device_type, d.auto_type, a.device_type), a.reason, a.first_ms, a.last_ms, \
     a.dismissed_ms, d.friendly_name, d.vendor, d.watched \
     FROM type_alerts a LEFT JOIN devices d ON d.address = a.address";

fn alert_from_row(r: &Row<'_>) -> rusqlite::Result<(TypeAlert, String)> {
    let reason: String = r.get(4)?;
    Ok((
        TypeAlert {
            id: r.get(0)?,
            address: r.get(1)?,
            alerted_type: r.get(2)?,
            current_type: r.get(3)?,
            reason: AlertReason::Type,
            first: UtcMs::from_millis(r.get(5)?),
            last: UtcMs::from_millis(r.get(6)?),
            dismissed: r.get::<_, Option<i64>>(7)?.map(UtcMs::from_millis),
            friendly_name: r.get(8)?,
            vendor: r.get(9)?,
            watched: r.get::<_, Option<i64>>(10)?.map(|w| w != 0),
        },
        reason,
    ))
}

fn alerts(c: &Connection, filter: &str, args: &[Value]) -> Result<Vec<TypeAlert>> {
    let mut st = c.prepare_cached(&format!("SELECT {ALERT_COLUMNS} {filter}"))?;
    let rows = st.query_map(params_from_iter(args), alert_from_row)?;
    rows.map(|r| {
        let (mut a, reason) = r?;
        a.reason = AlertReason::parse(&reason)
            .ok_or_else(|| Error::Corrupt("type_alerts.reason".into()))?;
        Ok(a)
    })
    .collect()
}

fn marks(n: usize) -> String {
    vec!["?"; n].join(", ")
}

/// A device to alert on: address, watched, type, last seen.
type Alerting = (String, bool, Option<String>, i64);

/// The devices to alert on, by row.
fn alerting(c: &Connection, rule: &AlertRule, active_since: UtcMs) -> Result<Vec<Alerting>> {
    let mut args = vec![Value::Integer(active_since.as_millis())];
    let mut condition = "watched = 1".to_owned();
    if !rule.types.is_empty() {
        let floor: Vec<Value> = [Confidence::Low, Confidence::Medium, Confidence::High]
            .into_iter()
            .filter(|c| *c >= rule.min_confidence)
            .map(|c| Value::Text(c.as_str().to_owned()))
            .collect();
        let (t, f) = (marks(rule.types.len()), marks(floor.len()));
        condition = format!(
            "watched = 1 OR (COALESCE(device_type, auto_type) IN ({t}) \
             AND (manual_confidence IN ({f}) OR (manual_confidence IS NULL \
             AND (device_type IS NOT NULL OR auto_type = 'drone' OR auto_confidence IS NULL \
             OR auto_confidence IN ({f})))) \
             AND (total_sightings >= 2 OR auto_type = 'drone' OR device_type IS NOT NULL \
             OR manual_confidence IS NOT NULL))"
        );
        args.extend(rule.types.iter().map(|t| Value::Text(t.clone())));
        args.extend(floor.iter().cloned());
        args.extend(floor);
    }
    let mut st = c.prepare(&format!(
        "SELECT address, watched, COALESCE(device_type, auto_type), last_seen_ms FROM devices \
         WHERE ignored = 0 AND last_seen_ms >= ? AND ({condition}) ORDER BY id"
    ))?;
    let rows = st.query_map(params_from_iter(args), |r| {
        Ok((r.get(0)?, r.get::<_, i64>(1)? != 0, r.get(2)?, r.get(3)?))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn check_minutes(minutes: u32) -> Result<()> {
    if CROWD_BUCKET_MINUTES.contains(&minutes) {
        Ok(())
    } else {
        Err(Error::Invalid(
            "crowd bucket size must be 1, 5 or 10 minutes",
        ))
    }
}

impl Store {
    /// Opens or refreshes the alerts for watched and alert-type devices heard since
    /// `active_since`. A dismissed alert stays dismissed while its device stays around.
    /// Returns how many alerts opened.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn record_type_alerts(&self, rule: &AlertRule, active_since: UtcMs) -> Result<u64> {
        let rule = rule.clone();
        self.write(move |t| {
            let mut created = 0;
            for (address, watched, ty, last) in alerting(t, &rule, active_since)? {
                let latest: Option<(i64, i64, Option<i64>)> = t
                    .query_row(
                        "SELECT id, last_ms, dismissed_ms FROM type_alerts WHERE address = ?1 ORDER BY id DESC LIMIT 1",
                        [&address],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;
                match latest {
                    Some((id, prev, dismissed)) if dismissed.is_none() || last - prev < rule.regap_ms => {
                        t.execute("UPDATE type_alerts SET last_ms = ?1 WHERE id = ?2", params![last, id])?;
                    }
                    _ => {
                        let reason = if watched { AlertReason::Watched } else { AlertReason::Type };
                        t.execute(
                            "INSERT INTO type_alerts (address, device_type, reason, first_ms, last_ms) \
                             VALUES (?1, ?2, ?3, ?4, ?4)",
                            params![address, ty, reason.as_str(), last],
                        )?;
                        created += 1;
                    }
                }
            }
            Ok(created)
        })
    }

    /// Open alerts, latest first; `drones_only` keeps those whose device is a drone.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn open_type_alerts(&self, limit: u32, drones_only: bool) -> Result<Vec<TypeAlert>> {
        let drone = if drones_only {
            " AND COALESCE(d.device_type, d.auto_type, a.device_type) = 'drone'"
        } else {
            ""
        };
        self.read(|c| {
            alerts(
                c,
                &format!(
                    "WHERE a.dismissed_ms IS NULL{drone} ORDER BY a.last_ms DESC, a.id DESC LIMIT ?"
                ),
                &[Value::Integer(limit.into())],
            )
        })
    }

    /// Alerts opened since `start`, oldest first (the day profile's list).
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn alerts_since(&self, start: UtcMs) -> Result<Vec<TypeAlert>> {
        self.read(|c| {
            alerts(
                c,
                "WHERE a.first_ms >= ? ORDER BY a.first_ms, a.id",
                &[Value::Integer(start.as_millis())],
            )
        })
    }

    /// Open alerts per device group.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn open_alerts_by_group(&self) -> Result<Vec<(i64, u64)>> {
        self.read(|c| {
            let mut st = c.prepare_cached(
                "SELECT d.group_id, COUNT(*) FROM type_alerts a JOIN devices d ON d.address = a.address \
                 WHERE a.dismissed_ms IS NULL AND d.group_id IS NOT NULL GROUP BY d.group_id ORDER BY d.group_id",
            )?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)?.unsigned_abs())))?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }

    /// Dismisses one open alert, or every open one. Returns how many.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn dismiss_type_alert(&self, id: Option<i64>, now: UtcMs) -> Result<u64> {
        self.write(move |t| {
            let n = match id {
                None => t.execute("UPDATE type_alerts SET dismissed_ms = ?1 WHERE dismissed_ms IS NULL", [now.as_millis()])?,
                Some(id) => t.execute(
                    "UPDATE type_alerts SET dismissed_ms = ?1 WHERE id = ?2 AND dismissed_ms IS NULL",
                    params![now.as_millis(), id],
                )?,
            };
            Ok(n as u64)
        })
    }

    /// Deletes alerts dismissed before `before`. Returns how many.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn cleanup_type_alerts(&self, before: UtcMs) -> Result<u64> {
        self.write(move |t| {
            let n = t.execute(
                "DELETE FROM type_alerts WHERE dismissed_ms IS NOT NULL AND dismissed_ms < ?1",
                [before.as_millis()],
            )?;
            Ok(n as u64)
        })
    }

    /// Every sighting in `[start, end)` with its device's type, for the crowd estimate.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn crowd_rows(&self, start: UtcMs, end: UtcMs) -> Result<Vec<CrowdRow>> {
        self.read(|c| {
            let mut st = c.prepare_cached(
                "SELECT d.address, s.at_ms, s.rssi, COALESCE(d.device_type, d.auto_type, 'unknown') \
                 FROM sightings s JOIN devices d ON d.id = s.device_id \
                 WHERE s.at_ms >= ?1 AND s.at_ms < ?2 ORDER BY s.at_ms, s.id",
            )?;
            let rows = st.query_map([start.as_millis(), end.as_millis()], |r| {
                Ok(CrowdRow { address: r.get(0)?, at: UtcMs::from_millis(r.get(1)?), rssi: r.get(2)?, device_type: r.get(3)? })
            })?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }

    /// Stores one crowd bucket (replacing it).
    ///
    /// # Errors
    /// [`Error::Invalid`] for another bucket size; [`Error::Sql`].
    pub fn save_crowd_bucket(
        &self,
        minutes: u32,
        bucket: UtcMs,
        counts: CrowdCounts,
    ) -> Result<()> {
        check_minutes(minutes)?;
        let n = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
        self.write(move |t| {
            t.execute(
                "INSERT OR REPLACE INTO crowd_buckets (minutes, bucket_ms, people, devices, addresses) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![minutes, bucket.as_millis(), n(counts.people), n(counts.devices), n(counts.addresses)],
            )?;
            Ok(())
        })
    }

    /// The latest stored bucket of a size.
    ///
    /// # Errors
    /// [`Error::Invalid`] for another bucket size; [`Error::Sql`].
    pub fn last_crowd_bucket(&self, minutes: u32) -> Result<Option<UtcMs>> {
        check_minutes(minutes)?;
        self.read(|c| {
            let v: Option<i64> = c.query_row(
                "SELECT MAX(bucket_ms) FROM crowd_buckets WHERE minutes = ?1",
                [minutes],
                |r| r.get(0),
            )?;
            Ok(v.map(UtcMs::from_millis))
        })
    }

    /// Buckets of a size from `since`, oldest first.
    ///
    /// # Errors
    /// [`Error::Invalid`] for another bucket size; [`Error::Sql`].
    pub fn crowd_buckets(&self, minutes: u32, since: UtcMs) -> Result<Vec<(UtcMs, CrowdCounts)>> {
        check_minutes(minutes)?;
        self.read(|c| {
            let mut st = c.prepare_cached(
                "SELECT bucket_ms, people, devices, addresses FROM crowd_buckets \
                 WHERE minutes = ?1 AND bucket_ms >= ?2 ORDER BY bucket_ms",
            )?;
            let rows = st.query_map(params![minutes, since.as_millis()], |r| {
                let n = |i| r.get::<_, i64>(i).map(i64::unsigned_abs);
                Ok((
                    UtcMs::from_millis(r.get(0)?),
                    CrowdCounts {
                        people: n(1)?,
                        devices: n(2)?,
                        addresses: n(3)?,
                    },
                ))
            })?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }

    /// Most people of any 10-minute bucket starting in each `[bounds[i], bounds[i + 1])`
    /// (the day ring's people line).
    ///
    /// # Errors
    /// [`Error::Invalid`] for bounds not strictly increasing; [`Error::Sql`].
    pub fn peak_people(&self, bounds: &[UtcMs]) -> Result<Vec<u64>> {
        check_bounds(bounds)?;
        let mut out = vec![0; bounds.len().saturating_sub(1)];
        let (Some(first), Some(last)) = (bounds.first(), bounds.last()) else {
            return Ok(out);
        };
        let rows: Vec<(i64, i64)> = self.read(|c| {
            let mut st = c.prepare_cached(
                "SELECT bucket_ms, people FROM crowd_buckets WHERE minutes = 10 AND bucket_ms >= ?1 AND bucket_ms < ?2",
            )?;
            let rows = st.query_map([first.as_millis(), last.as_millis()], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<Result<_, _>>()?)
        })?;
        for (at, people) in rows {
            if let Some(slot) =
                bucket_of(bounds, UtcMs::from_millis(at)).and_then(|i| out.get_mut(i))
            {
                *slot = (*slot).max(people.unsigned_abs());
            }
        }
        Ok(out)
    }
}
