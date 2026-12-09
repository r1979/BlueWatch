//! Identity Resolving Keys (2.1 `db.add_irk_key`, `get_irk_keys`, `delete_irk_key`).
//!
//! Keys are sealed at rest (ADR-024): only the label and creation time are readable without
//! the store's secret box, and a keyed tag refuses a duplicate without unsealing every row.

use bw_decode::Irk;
use bw_model::UtcMs;
use rusqlite::{ErrorCode, params};

use crate::{Error, Result, Store};

/// Context a sealed IRK is bound to.
pub(crate) const IRK_CONTEXT: &str = "irk";

/// A configured key, without its secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrkEntry {
    /// Row id.
    pub id: i64,
    /// Label (becomes the identity name `IRK: {label}`).
    pub label: String,
    /// When it was added.
    pub created: UtcMs,
}

impl Store {
    /// Stores a key under a label; returns its id.
    ///
    /// # Errors
    /// [`Error::DuplicateIrk`] for a key already stored, [`Error::Sql`], [`Error::Seal`].
    pub fn add_irk_key(&self, label: &str, irk: &Irk, now: UtcMs) -> Result<i64> {
        let secrets = self.secrets();
        let bytes = irk.to_bytes();
        let sealed = secrets.seal(IRK_CONTEXT, &*bytes)?;
        let tag = secrets.tag(&*bytes).to_vec();
        let label = label.to_owned();
        self.write(move |t| {
            match t.execute(
                "INSERT INTO irk_keys (label, irk_sealed, irk_tag, created_ms) VALUES (?1, ?2, ?3, ?4)",
                params![label, sealed, tag, now.as_millis()],
            ) {
                Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == ErrorCode::ConstraintViolation => {
                    return Err(Error::DuplicateIrk);
                }
                r => r?,
            };
            Ok(t.last_insert_rowid())
        })
    }

    /// Configured keys, newest first.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn irk_keys(&self) -> Result<Vec<IrkEntry>> {
        self.read(|c| {
            let mut st =
                c.prepare_cached("SELECT id, label, created_ms FROM irk_keys ORDER BY id DESC")?;
            let rows = st.query_map([], |r| {
                Ok(IrkEntry {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    created: crate::utc(r.get(2)?)?,
                })
            })?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }

    /// Removes a key. Identities it created stay.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn delete_irk_key(&self, id: i64) -> Result<()> {
        self.write(move |t| {
            t.execute("DELETE FROM irk_keys WHERE id = ?1", [id])?;
            Ok(())
        })
    }
}
