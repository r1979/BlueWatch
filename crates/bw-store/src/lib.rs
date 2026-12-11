//! SQLite storage (SQLCipher build) via rusqlite and refinery: one writer thread plus a read pool.
//!
//! See `RUST_PORT_PLAN.md` §3 and §5 for this crate's role. Every database is encrypted with
//! the at-rest key (ADR-004, ADR-024); secrets inside it are sealed once more
//! ([`SecretBox`]). Writes run one at a time on a dedicated thread, each in an immediate
//! transaction; reads use a pool of read-only connections (WAL).
#![warn(missing_docs)]

mod alerts;
mod config;
mod device_edit;
mod device_list;
mod devices;
mod import;
mod irk;
mod key;
mod mesh;
mod rf;
mod secret;
mod sightings;
mod stats;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, SyncSender};
use std::thread::JoinHandle;
use std::time::Duration;

use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior};

pub use alerts::{AlertRule, CROWD_BUCKET_MINUTES};
pub use config::SETTINGS_KEY;
pub use device_edit::{NotifyEvent, NotifyOverride};
pub use device_list::{
    DeviceQuery, ListedDevice, MAX_PAGE_SIZE, SearchHit, SortColumn, TypeFilter,
};
pub use devices::Observation;
pub use import::{
    IMPORT_STATE_KEY, ImportProgress, ImportReport, LEGACY_SETTINGS_KEY, LocalClock, LocalTime,
    MESH_TX_KEY_SECRET, StepReport,
};
pub use irk::IrkEntry;
pub use key::{DbKey, KEY_LEN, KeyProvider, KeyfileProvider};
pub use mesh::{MESH_ACTIVITY_DAYS, MESH_SETTINGS_KEY, MeshActivity};
pub use rf::{
    RF_BAND_KEEP_DAYS, RF_HIT_KEEP_DAYS, RF_LOG_MAX_ROWS, RF_READING_BUCKET_MINUTES,
    RF_READING_KEEP_DAYS, RF_SETTINGS_KEY,
};
pub use secret::SecretBox;
pub use stats::{DashboardStats, FilterCounts, GlobalStats, LiveStats, MostSeen};

/// A stored millisecond count as an instant. A value outside [`bw_model::UtcMs`]'s range
/// (ADR-028) can only come from a corrupt row, so it fails the read like any other bad column.
pub(crate) fn utc(ms: i64) -> rusqlite::Result<bw_model::UtcMs> {
    bw_model::UtcMs::try_from(ms).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Integer, Box::new(e))
    })
}

/// [`utc`] for a nullable column.
pub(crate) fn utc_opt(ms: Option<i64>) -> rusqlite::Result<Option<bw_model::UtcMs>> {
    ms.map(utc).transpose()
}

mod embedded {
    refinery::embed_migrations!("migrations");
}

/// Time a connection waits for a lock before giving up.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// Storage errors.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// SQLite reported an error.
    #[error("database: {0}")]
    Sql(#[from] rusqlite::Error),
    /// The read pool could not hand out a connection.
    #[error("read pool: {0}")]
    Pool(#[from] r2d2::Error),
    /// A schema migration failed.
    #[error("migration: {0}")]
    Migration(Box<refinery::Error>),
    /// The key does not open this file, or it is not a database.
    #[error("wrong key, or not a BlueWatch database")]
    WrongKey,
    /// The SQLite library has no SQLCipher codec: the database would be written in the clear.
    #[error("SQLite was built without SQLCipher")]
    NoCipher,
    /// The file system refused write-ahead logging.
    #[error("journal mode is {0:?}, not WAL")]
    NotWal(String),
    /// The writer thread could not be started.
    #[error("cannot start the database writer: {0}")]
    Thread(#[source] std::io::Error),
    /// The writer thread is gone.
    #[error("the database writer has stopped")]
    WriterGone,
    /// The key file could not be read or written.
    #[error("key file: {0}")]
    KeyFile(#[source] std::io::Error),
    /// Group or others can access the key file.
    #[error("key file {0} must be readable by its owner only (mode 0600)")]
    KeyFileInsecure(PathBuf),
    /// The key file does not hold exactly one key.
    #[error("key file {0} must hold exactly {KEY_LEN} bytes")]
    KeyFileLength(PathBuf),
    /// The operating system's random source failed.
    #[error("random source: {0}")]
    Random(getrandom::Error),
    /// That Identity Resolving Key is already stored.
    #[error("identity resolving key already stored")]
    DuplicateIrk,
    /// An argument out of range.
    #[error("invalid argument: {0}")]
    Invalid(&'static str),
    /// A stored value does not have the shape the schema promises.
    #[error("corrupt stored value: {0}")]
    Corrupt(String),
    /// A 2.1 import cannot start or go on.
    #[error("import: {0}")]
    Import(String),
    /// A sealed secret was altered, or belongs to another key or row.
    #[error("a sealed secret could not be opened")]
    Seal,
}

impl From<refinery::Error> for Error {
    fn from(e: refinery::Error) -> Self {
        Self::Migration(Box::new(e))
    }
}

/// Result with [`Error`].
pub type Result<T, E = Error> = core::result::Result<T, E>;

type Job = Box<dyn FnOnce(&mut Connection) + Send>;

/// Opening options.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Read-only connections kept in the pool.
    pub readers: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self { readers: 4 }
    }
}

/// An open, migrated, encrypted database.
pub struct Store {
    path: PathBuf,
    jobs: Option<SyncSender<Job>>,
    writer: Option<JoinHandle<()>>,
    readers: r2d2::Pool<SqliteConnectionManager>,
    secrets: SecretBox,
}

impl core::fmt::Debug for Store {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Store")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

/// Sets the key on a fresh connection.
fn apply_key(conn: &Connection, key: &DbKey) -> rusqlite::Result<()> {
    use core::fmt::Write as _;
    let mut hex = zeroize::Zeroizing::new(String::with_capacity(KEY_LEN * 2 + 3));
    hex.push_str("x'");
    for b in key.bytes() {
        let _ok = write!(hex, "{b:02X}").is_ok();
    }
    hex.push('\'');
    conn.pragma_update(None, "key", hex.as_str())
}

/// Checks this SQLite has SQLCipher, applies the key and checks it opens the file.
fn unlock(conn: &Connection, key: &DbKey) -> Result<()> {
    let cipher: Option<String> = conn
        .query_row("PRAGMA cipher_version", [], |r| r.get(0))
        .ok();
    if cipher.is_none_or(|v| v.is_empty()) {
        return Err(Error::NoCipher);
    }
    apply_key(conn, key)?;
    match conn.query_row("SELECT count(*) FROM sqlite_schema", [], |r| {
        r.get::<_, i64>(0)
    }) {
        Ok(_) => Ok(()),
        Err(rusqlite::Error::SqliteFailure(e, _))
            if e.code == rusqlite::ErrorCode::NotADatabase =>
        {
            Err(Error::WrongKey)
        }
        Err(e) => Err(e.into()),
    }
}

fn configure_writer(conn: &mut Connection) -> Result<()> {
    conn.busy_timeout(BUSY_TIMEOUT)?;
    let mode: String = conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        return Err(Error::NotWal(mode));
    }
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA synchronous = NORMAL;
         PRAGMA temp_store = MEMORY;",
    )?;
    Ok(())
}

impl Store {
    /// Opens (creating if needed) the database at `path` with `key`, and brings its schema
    /// up to date.
    ///
    /// # Errors
    /// [`Error::WrongKey`] for a key that does not open the file, [`Error::NoCipher`] for a
    /// SQLite without SQLCipher, [`Error::NotWal`], [`Error::Migration`], [`Error::Sql`].
    pub fn open(path: impl AsRef<Path>, key: &DbKey, opts: Options) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let mut conn = Connection::open(&path)?;
        unlock(&conn, key)?;
        configure_writer(&mut conn)?;
        embedded::migrations::runner().run(&mut conn)?;

        let reader_key = Arc::new(key.clone());
        let manager = SqliteConnectionManager::file(&path)
            .with_flags(OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
            .with_init(move |c| {
                // The writer connection checked the codec and the key already.
                apply_key(c, &reader_key)?;
                c.busy_timeout(BUSY_TIMEOUT)?;
                c.execute_batch("PRAGMA query_only = ON; PRAGMA temp_store = MEMORY;")
            });
        let readers = r2d2::Pool::builder()
            .max_size(opts.readers.max(1))
            .build(manager)?;

        let (jobs, rx) = mpsc::sync_channel::<Job>(64);
        let writer = std::thread::Builder::new()
            .name("bw-store-writer".into())
            .spawn(move || {
                for job in rx {
                    job(&mut conn);
                }
            })
            .map_err(Error::Thread)?;

        Ok(Self {
            path,
            jobs: Some(jobs),
            writer: Some(writer),
            readers,
            secrets: SecretBox::new(key),
        })
    }

    /// The database file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Seals and opens this database's secrets.
    #[must_use]
    pub const fn secrets(&self) -> &SecretBox {
        &self.secrets
    }

    /// Runs `f` in an immediate transaction on the writer thread, committing when it returns
    /// `Ok`. Writes run one at a time, in call order.
    ///
    /// # Errors
    /// What `f` returns, [`Error::Sql`] from begin/commit, [`Error::WriterGone`].
    pub fn write<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Transaction<'_>) -> Result<T> + Send + 'static,
    {
        let (tx, rx) = mpsc::sync_channel(1);
        let job: Job = Box::new(move |conn| {
            let run = || -> Result<T> {
                let t = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
                let v = f(&t)?;
                t.commit()?;
                Ok(v)
            };
            // The caller may have stopped waiting; nothing else to do then.
            let _sent = tx.send(run()).is_ok();
        });
        self.jobs
            .as_ref()
            .ok_or(Error::WriterGone)?
            .send(job)
            .map_err(|_| Error::WriterGone)?;
        rx.recv().map_err(|_| Error::WriterGone)?
    }

    /// Runs `f` on a read-only pooled connection.
    ///
    /// # Errors
    /// What `f` returns, [`Error::Pool`].
    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let conn = self.readers.get()?;
        f(&conn)
    }

    /// Applied migration versions, oldest first.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn schema_versions(&self) -> Result<Vec<i64>> {
        self.read(|c| {
            let mut st =
                c.prepare("SELECT version FROM refinery_schema_history ORDER BY version")?;
            let v = st
                .query_map([], |r| r.get(0))?
                .collect::<Result<Vec<i64>, _>>()?;
            Ok(v)
        })
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        drop(self.jobs.take());
        if let Some(w) = self.writer.take() {
            // A panicked writer has nothing left to flush.
            let _joined = w.join().is_ok();
        }
    }
}
