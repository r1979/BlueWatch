//! Groups, settings and secrets (2.1 `db.get_groups`..`delete_group`, `get_settings`,
//! `get_raw_setting`, `set_setting`, and the credentials 2.1 kept in plaintext settings).
//!
//! Settings are JSON values under a key, each owned by the module that uses it. Secrets are
//! sealed with the at-rest key, bound to their name (ADR-024), and never listed with values.

use bw_model::settings::{DEFAULT_GROUP_COLOR, DEFAULT_GROUP_ICON};
use bw_model::{DeviceGroup, Settings, UtcMs};
use rusqlite::{ErrorCode, OptionalExtension as _, Row, Transaction, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use zeroize::Zeroizing;

use crate::{Error, Result, Store};

/// Key the [`Settings`] are kept under.
pub const SETTINGS_KEY: &str = "settings";

pub(crate) fn secret_context(name: &str) -> String {
    format!("secret:{name}")
}

fn group_from_row(r: &Row<'_>) -> rusqlite::Result<DeviceGroup> {
    Ok(DeviceGroup {
        id: r.get(0)?,
        name: r.get(1)?,
        color: r.get(2)?,
        icon: r.get(3)?,
        parent_id: r.get(4)?,
    })
}

const GROUP_COLUMNS: &str = "id, name, color, icon, parent_id";

/// A parent must be a top-level category other than the group itself.
fn check_parent(t: &Transaction<'_>, group: Option<i64>, parent: Option<i64>) -> Result<()> {
    let Some(parent) = parent else { return Ok(()) };
    if Some(parent) == group {
        return Err(Error::Invalid("a group cannot be its own parent"));
    }
    let grandparent: Option<Option<i64>> = t
        .query_row(
            "SELECT parent_id FROM device_groups WHERE id = ?1",
            [parent],
            |r| r.get(0),
        )
        .optional()?;
    match grandparent {
        None => Err(Error::Invalid("parent group does not exist")),
        Some(Some(_)) => Err(Error::Invalid("parent group is itself a subcategory")),
        Some(None) => {
            if let Some(g) = group {
                let has_children = t
                    .query_row(
                        "SELECT 1 FROM device_groups WHERE parent_id = ?1 LIMIT 1",
                        [g],
                        |_| Ok(()),
                    )
                    .optional()?
                    .is_some();
                if has_children {
                    return Err(Error::Invalid(
                        "a group with subcategories cannot become one",
                    ));
                }
            }
            Ok(())
        }
    }
}

fn name_taken(e: rusqlite::Error) -> Error {
    match e {
        rusqlite::Error::SqliteFailure(f, _) if f.code == ErrorCode::ConstraintViolation => {
            Error::Invalid("group name taken")
        }
        e => Error::Sql(e),
    }
}

impl Store {
    /// Every group, by name.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn groups(&self) -> Result<Vec<DeviceGroup>> {
        self.read(|c| {
            let mut st = c.prepare_cached(&format!(
                "SELECT {GROUP_COLUMNS} FROM device_groups ORDER BY name"
            ))?;
            Ok(st
                .query_map([], group_from_row)?
                .collect::<Result<_, _>>()?)
        })
    }

    /// One group.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn group(&self, id: i64) -> Result<Option<DeviceGroup>> {
        self.read(|c| {
            Ok(c.query_row(
                &format!("SELECT {GROUP_COLUMNS} FROM device_groups WHERE id = ?1"),
                [id],
                group_from_row,
            )
            .optional()?)
        })
    }

    /// Creates a group (blank colour or icon: the default).
    ///
    /// # Errors
    /// [`Error::Invalid`] for a taken name or a parent that is not a top-level category;
    /// [`Error::Sql`].
    pub fn create_group(
        &self,
        name: &str,
        color: &str,
        icon: &str,
        parent_id: Option<i64>,
    ) -> Result<DeviceGroup> {
        let g = DeviceGroup {
            id: 0,
            name: name.to_owned(),
            color: if color.is_empty() {
                DEFAULT_GROUP_COLOR
            } else {
                color
            }
            .to_owned(),
            icon: if icon.is_empty() {
                DEFAULT_GROUP_ICON
            } else {
                icon
            }
            .to_owned(),
            parent_id,
        };
        self.write(move |t| {
            check_parent(t, None, g.parent_id)?;
            t.execute(
                "INSERT INTO device_groups (name, color, icon, parent_id) VALUES (?1, ?2, ?3, ?4)",
                params![g.name, g.color, g.icon, g.parent_id],
            )
            .map_err(name_taken)?;
            Ok(DeviceGroup {
                id: t.last_insert_rowid(),
                ..g
            })
        })
    }

    /// Changes a group, re-parenting included.
    ///
    /// # Errors
    /// As [`Store::create_group`].
    pub fn update_group(&self, group: &DeviceGroup) -> Result<()> {
        let g = group.clone();
        self.write(move |t| {
            check_parent(t, Some(g.id), g.parent_id)?;
            t.execute(
                "UPDATE device_groups SET name = ?1, color = ?2, icon = ?3, parent_id = ?4 WHERE id = ?5",
                params![g.name, g.color, g.icon, g.parent_id, g.id],
            )
            .map_err(name_taken)?;
            Ok(())
        })
    }

    /// Deletes a group: its devices become ungrouped, its subcategories top-level.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn delete_group(&self, id: i64) -> Result<()> {
        self.write(move |t| {
            t.execute("DELETE FROM device_groups WHERE id = ?1", [id])?;
            Ok(())
        })
    }

    /// The value stored under `key`.
    ///
    /// # Errors
    /// [`Error::Sql`]; [`Error::Corrupt`] for a value that does not read as `T`.
    pub fn setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let raw: Option<String> = self.read(|c| {
            Ok(c.query_row(
                "SELECT value_json FROM settings WHERE key = ?1",
                [key],
                |r| r.get(0),
            )
            .optional()?)
        })?;
        raw.map(|s| serde_json::from_str(&s).map_err(|_| Error::Corrupt(format!("settings.{key}"))))
            .transpose()
    }

    /// Stores `value` under `key`.
    ///
    /// # Errors
    /// [`Error::Sql`]; [`Error::Corrupt`] for a value that does not serialize.
    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let json =
            serde_json::to_string(value).map_err(|_| Error::Corrupt(format!("settings.{key}")))?;
        let key = key.to_owned();
        self.write(move |t| {
            t.execute(
                "INSERT INTO settings (key, value_json) VALUES (?1, ?2) \
                 ON CONFLICT (key) DO UPDATE SET value_json = excluded.value_json",
                params![key, json],
            )?;
            Ok(())
        })
    }

    /// Removes the value under `key`.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn delete_setting(&self, key: &str) -> Result<()> {
        let key = key.to_owned();
        self.write(move |t| {
            t.execute("DELETE FROM settings WHERE key = ?1", [key])?;
            Ok(())
        })
    }

    /// The operator settings (defaults for anything never set).
    ///
    /// # Errors
    /// As [`Store::setting`].
    pub fn settings(&self) -> Result<Settings> {
        Ok(self.setting(SETTINGS_KEY)?.unwrap_or_default())
    }

    /// Stores the operator settings.
    ///
    /// # Errors
    /// As [`Store::set_setting`].
    pub fn update_settings(&self, settings: &Settings) -> Result<()> {
        self.set_setting(SETTINGS_KEY, settings)
    }

    /// Seals and stores a secret.
    ///
    /// # Errors
    /// [`Error::Seal`], [`Error::Sql`].
    pub fn set_secret(&self, name: &str, value: &[u8], now: UtcMs) -> Result<()> {
        let sealed = self.secrets().seal(&secret_context(name), value)?;
        let name = name.to_owned();
        self.write(move |t| {
            t.execute(
                "INSERT INTO secrets (name, sealed, updated_ms) VALUES (?1, ?2, ?3) \
                 ON CONFLICT (name) DO UPDATE SET sealed = excluded.sealed, updated_ms = excluded.updated_ms",
                params![name, sealed, now.as_millis()],
            )?;
            Ok(())
        })
    }

    /// A secret, unsealed.
    ///
    /// # Errors
    /// [`Error::Sql`]; [`Error::Seal`] for a value altered or moved from another name.
    pub fn secret(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let sealed: Option<Vec<u8>> = self.read(|c| {
            Ok(
                c.query_row("SELECT sealed FROM secrets WHERE name = ?1", [name], |r| {
                    r.get(0)
                })
                .optional()?,
            )
        })?;
        sealed
            .map(|s| self.secrets().open(&secret_context(name), &s))
            .transpose()
    }

    /// Removes a secret.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn delete_secret(&self, name: &str) -> Result<()> {
        let name = name.to_owned();
        self.write(move |t| {
            t.execute("DELETE FROM secrets WHERE name = ?1", [name])?;
            Ok(())
        })
    }

    /// Names of the stored secrets, with when each was set (never their values).
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn secret_names(&self) -> Result<Vec<(String, UtcMs)>> {
        self.read(|c| {
            let mut st = c.prepare_cached("SELECT name, updated_ms FROM secrets ORDER BY name")?;
            Ok(st
                .query_map([], |r| Ok((r.get(0)?, UtcMs::from_millis(r.get(1)?))))?
                .collect::<Result<_, _>>()?)
        })
    }
}
