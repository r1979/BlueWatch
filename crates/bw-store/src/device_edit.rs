//! Changes an operator makes to devices (2.1 `db.set_*`, identity merge, forget).

use bw_model::{Confidence, NotifyMode, UtcMs};
use rusqlite::{OptionalExtension as _, Transaction, params};

use crate::{Error, Result, Store};

const DAY_MS: i64 = 86_400_000;

/// Which notification a per-device override applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyEvent {
    /// The device arrives.
    Arrive,
    /// The device departs.
    Depart,
}

/// A per-device notification override.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyOverride {
    /// Never notify.
    Off,
    /// Always notify.
    Always,
    /// Notify until this instant, then fall back to the default.
    Until(UtcMs),
}

/// The text as given, or `None` when it is blank.
fn blank_to_none(s: Option<&str>) -> Option<String> {
    s.filter(|s| !s.trim().is_empty()).map(str::to_owned)
}

fn set_column<T: rusqlite::ToSql + Send + 'static>(
    store: &Store,
    sql: &'static str,
    address: &str,
    value: T,
) -> Result<()> {
    let address = address.to_owned();
    store.write(move |t| {
        t.execute(sql, params![value, address])?;
        Ok(())
    })
}

fn identity_by_name(t: &Transaction<'_>, name: &str) -> Result<Option<i64>> {
    Ok(t.query_row(
        "SELECT id FROM identities WHERE name = ?1 COLLATE NOCASE ORDER BY id LIMIT 1",
        [name],
        |r| r.get(0),
    )
    .optional()?)
}

impl Store {
    /// Sets the name shown for a device.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn set_friendly_name(&self, address: &str, name: Option<&str>) -> Result<()> {
        set_column(
            self,
            "UPDATE devices SET friendly_name = ?1 WHERE address = ?2",
            address,
            blank_to_none(name),
        )
    }

    /// Hides a device from lists, or shows it again.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn set_ignored(&self, address: &str, ignored: bool) -> Result<()> {
        set_column(
            self,
            "UPDATE devices SET ignored = ?1 WHERE address = ?2",
            address,
            ignored,
        )
    }

    /// Marks a device of interest, or clears the mark.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn set_watched(&self, address: &str, watched: bool) -> Result<()> {
        set_column(
            self,
            "UPDATE devices SET watched = ?1 WHERE address = ?2",
            address,
            watched,
        )
    }

    /// Sets the type by hand (`None`: back to the classifier's).
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn set_device_type(&self, address: &str, device_type: Option<&str>) -> Result<()> {
        set_column(
            self,
            "UPDATE devices SET device_type = ?1 WHERE address = ?2",
            address,
            blank_to_none(device_type),
        )
    }

    /// Sets the confidence by hand (`None`: back to the classifier's).
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn set_device_confidence(
        &self,
        address: &str,
        confidence: Option<Confidence>,
    ) -> Result<()> {
        set_column(
            self,
            "UPDATE devices SET manual_confidence = ?1 WHERE address = ?2",
            address,
            confidence.map(Confidence::as_str),
        )
    }

    /// Sets the vendor by hand, on every address of the device's identity. A vendor set on
    /// a named device is also remembered for that name, so other devices advertising it
    /// get the vendor when first heard.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn set_device_vendor(&self, address: &str, vendor: Option<&str>) -> Result<()> {
        let vendor = blank_to_none(vendor.map(str::trim));
        let address = address.to_owned();
        self.write(move |t| {
            let row: Option<(Option<i64>, Option<String>)> = t
                .query_row(
                    "SELECT identity_id, friendly_name FROM devices WHERE address = ?1",
                    [&address],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let (identity, name) = row.unwrap_or_default();
            if let Some(identity) = identity {
                t.execute(
                    "UPDATE devices SET vendor = ?1 WHERE identity_id = ?2",
                    params![vendor, identity],
                )?;
            } else {
                t.execute(
                    "UPDATE devices SET vendor = ?1 WHERE address = ?2",
                    params![vendor, address],
                )?;
            }
            if let (Some(name), Some(vendor)) = (name.filter(|n| !n.is_empty()), &vendor) {
                t.execute(
                    "INSERT INTO name_vendor_map (name, vendor) VALUES (?1, ?2) \
                     ON CONFLICT (name) DO UPDATE SET vendor = excluded.vendor",
                    params![name, vendor],
                )?;
            }
            Ok(())
        })
    }

    /// Sets operator notes (blank clears them).
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn set_device_notes(&self, address: &str, notes: Option<&str>) -> Result<()> {
        let notes = blank_to_none(notes);
        set_column(
            self,
            "UPDATE devices SET notes = ?1 WHERE address = ?2",
            address,
            notes,
        )
    }

    /// Records that the new-device notification went out.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn mark_new_device_notified(&self, address: &str) -> Result<()> {
        set_column(
            self,
            "UPDATE devices SET new_device_notified = ?1 WHERE address = ?2",
            address,
            true,
        )
    }

    /// Puts a device in a group (`None`: out of any).
    ///
    /// # Errors
    /// [`Error::Sql`], including a group that does not exist.
    pub fn set_device_group(&self, address: &str, group: Option<i64>) -> Result<()> {
        set_column(
            self,
            "UPDATE devices SET group_id = ?1 WHERE address = ?2",
            address,
            group,
        )
    }

    /// Sets (or with `None` clears) a notification override. An address not heard yet gets
    /// a placeholder row, so a known device can be watched for before it first advertises.
    ///
    /// # Errors
    /// [`Error::Invalid`] for an expiry not after `now`; [`Error::Sql`].
    pub fn set_device_notify(
        &self,
        address: &str,
        event: NotifyEvent,
        setting: Option<NotifyOverride>,
        now: UtcMs,
    ) -> Result<()> {
        let (mode, expires) = match setting {
            None => (None, None),
            Some(NotifyOverride::Off) => (Some(NotifyMode::Off), None),
            Some(NotifyOverride::Always) => (Some(NotifyMode::Always), None),
            Some(NotifyOverride::Until(t)) if t > now => {
                (Some(NotifyMode::Temp), Some(t.as_millis()))
            }
            Some(NotifyOverride::Until(_)) => {
                return Err(Error::Invalid("notify expiry not in the future"));
            }
        };
        let sql = match event {
            NotifyEvent::Arrive => {
                "UPDATE devices SET notify_arrive = ?1, notify_arrive_expires_ms = ?2 WHERE address = ?3"
            }
            NotifyEvent::Depart => {
                "UPDATE devices SET notify_depart = ?1, notify_depart_expires_ms = ?2 WHERE address = ?3"
            }
        };
        let address = address.to_owned();
        self.write(move |t| {
            t.execute(
                "INSERT OR IGNORE INTO devices (address) VALUES (?1)",
                [&address],
            )?;
            t.execute(sql, params![mode.map(NotifyMode::as_str), expires, address])?;
            Ok(())
        })
    }

    /// The identity with this name (case-insensitive), if any.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn find_identity_by_name(&self, name: &str) -> Result<Option<i64>> {
        self.read(|c| {
            Ok(c.query_row(
                "SELECT id FROM identities WHERE name = ?1 COLLATE NOCASE ORDER BY id LIMIT 1",
                [name],
                |r| r.get(0),
            )
            .optional()?)
        })
    }

    /// Merges addresses into the identity named `name` (created if none has that name, case
    /// ignored); returns its id. The link counts as made by hand.
    ///
    /// # Errors
    /// [`Error::Invalid`] for no address; [`Error::Sql`].
    pub fn merge_devices_into_identity(
        &self,
        addresses: &[&str],
        name: &str,
        now: UtcMs,
    ) -> Result<i64> {
        if addresses.is_empty() {
            return Err(Error::Invalid("no address to merge"));
        }
        let addresses: Vec<String> = addresses.iter().map(|&a| a.to_owned()).collect();
        let name = name.to_owned();
        self.write(move |t| {
            let id = if let Some(id) = identity_by_name(t, &name)? {
                id
            } else {
                t.execute(
                    "INSERT INTO identities (name, created_ms) VALUES (?1, ?2)",
                    params![name, now.as_millis()],
                )?;
                t.last_insert_rowid()
            };
            let mut st = t.prepare_cached(
                "UPDATE devices SET identity_id = ?1, identity_link_method = NULL WHERE address = ?2",
            )?;
            for a in &addresses {
                st.execute(params![id, a])?;
            }
            Ok(id)
        })
    }

    /// Detaches an address from its identity (the identity stays, possibly empty).
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn unmerge_device(&self, address: &str) -> Result<()> {
        set_column(
            self,
            "UPDATE devices SET identity_id = NULL, identity_link_method = ?1 WHERE address = ?2",
            address,
            None::<String>,
        )
    }

    /// Deletes devices (and their sightings) not heard for `days` days, keeping anything
    /// the operator marked: watched, grouped, named, annotated or in an identity. Hourly
    /// presence stays, so history keeps its counts. Returns how many were deleted.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn forget_inactive_devices(&self, days: u32, now: UtcMs) -> Result<u64> {
        if days == 0 {
            return Ok(0);
        }
        let cutoff = now
            .as_millis()
            .saturating_sub(i64::from(days).saturating_mul(DAY_MS));
        self.write(move |t| {
            let n = t.execute(
                "DELETE FROM devices WHERE last_seen_ms < ?1 AND watched = 0 AND group_id IS NULL \
                 AND identity_id IS NULL AND coalesce(friendly_name, '') = '' \
                 AND coalesce(notes, '') = ''",
                [cutoff],
            )?;
            Ok(u64::try_from(n).unwrap_or(u64::MAX))
        })
    }
}
