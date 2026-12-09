//! Importer from the Python 2.1 database to the v1 schema (plan §5; removed in v3.3).
//!
//! Reads the 2.1 database read-only, converts its local times to UTC in the time zone 2.1
//! ran in, and writes an encrypted v1 store. A stopped import resumes when run again with
//! the same arguments. Passwords are not imported (plan §5).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use bw_model::UtcMs;
use bw_store::{
    ImportProgress, ImportReport, KeyProvider as _, KeyfileProvider, LocalClock, LocalTime,
    Options, Store,
};
use jiff::civil::DateTime;
use jiff::tz::{AmbiguousOffset, TimeZone};
#[cfg(test)]
use {rusqlite as _, serde_json as _};

/// Command-line arguments.
///
/// Imports a BlueWatch 2.1 database into a new BlueWatch 3 store. Stop 2.1 first; the 2.1
/// database is only read. Run again with the same arguments to resume a stopped import.
#[derive(Debug, clap::Parser)]
#[command(version)]
pub struct Args {
    /// The 2.1 database (`bluewatch.db`).
    #[arg(long)]
    pub source: PathBuf,
    /// The BlueWatch 3 store to create.
    #[arg(long)]
    pub target: PathBuf,
    /// The store's key file (created if missing, mode 0600).
    #[arg(long)]
    pub key_file: PathBuf,
    /// The IANA time zone 2.1 ran in (default: this machine's).
    #[arg(long)]
    pub tz: Option<String>,
}

/// Why the import stopped.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The time zone is unknown.
    #[error("time zone {0:?}: {1}")]
    Zone(String, String),
    /// The source file is missing.
    #[error("source {0} does not exist")]
    NoSource(String),
    /// The store refused.
    #[error(transparent)]
    Store(#[from] bw_store::Error),
    /// Writing to the terminal failed.
    #[error("output: {0}")]
    Io(#[from] std::io::Error),
}

/// 2.1's wall-clock times in a time zone. A time in the repeated hour when the clocks go
/// back has both passes (the importer picks one by row order where it can, else the
/// first); a time in the skipped hour when they go forward reads as if the clocks had not
/// moved yet (jiff's "compatible" rule, as Python's `fold=0`).
#[derive(Debug, Clone)]
pub struct ZoneClock(TimeZone);

impl ZoneClock {
    /// The named IANA zone, or the system's own for `None`.
    ///
    /// # Errors
    /// [`Error::Zone`] for a name the time-zone database does not know.
    pub fn new(name: Option<&str>) -> Result<Self, Error> {
        match name {
            None => Ok(Self(TimeZone::system())),
            Some(n) => TimeZone::get(n)
                .map(Self)
                .map_err(|e| Error::Zone(n.to_owned(), e.to_string())),
        }
    }

    /// The zone's name, if it has one.
    #[must_use]
    pub fn name(&self) -> &str {
        self.0.iana_name().unwrap_or("system")
    }
}

impl LocalClock for ZoneClock {
    fn passes(&self, t: &LocalTime) -> Option<(UtcMs, UtcMs)> {
        let dt = DateTime::new(
            t.year,
            t.month,
            t.day,
            t.hour,
            t.minute,
            t.second,
            t.micros.checked_mul(1000)?,
        )
        .ok()?;
        let amb = self.0.to_ambiguous_timestamp(dt);
        let ms = |ts: jiff::Timestamp| UtcMs::from_millis(ts.as_millisecond());
        if matches!(amb.offset(), AmbiguousOffset::Fold { .. }) {
            Some((ms(amb.earlier().ok()?)?, ms(amb.later().ok()?)?))
        } else {
            let ts = ms(amb.compatible().ok()?)?;
            Some((ts, ts))
        }
    }
}

/// Now, as UTC ms.
#[must_use]
pub fn now() -> UtcMs {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    // A clock past year 9999 reads as the last valid instant (ADR-028).
    UtcMs::from_millis(i64::try_from(ms).unwrap_or(i64::MAX)).unwrap_or(UtcMs::MAX)
}

/// Imports `source` into the store at `target` (created if missing, keyed by `key_file`),
/// writing progress to `log`.
///
/// # Errors
/// [`Error::NoSource`], [`Error::Store`] (see [`Store::import_v21`]), [`Error::Io`].
pub fn run(
    source: &Path,
    target: &Path,
    key_file: &Path,
    clock: &ZoneClock,
    log: &mut dyn Write,
) -> Result<ImportReport, Error> {
    if !source.is_file() {
        return Err(Error::NoSource(source.display().to_string()));
    }
    let key = KeyfileProvider::new(key_file).key()?;
    let store = Store::open(target, &key, Options::default())?;
    writeln!(
        log,
        "importing {} into {} (2.1 local times read in {})",
        source.display(),
        target.display(),
        clock.name()
    )?;
    let mut failed = None;
    let mut progress = |p: &ImportProgress<'_>| {
        let line = writeln!(log, "  {:<22} {:>10} / {}", p.step, p.done, p.total);
        line.map_err(|e| failed = Some(e)).is_ok()
    };
    let report = store.import_v21(source, clock, now(), &mut progress);
    if let Some(e) = failed {
        return Err(e.into());
    }
    Ok(report?)
}

/// The report as text.
///
/// # Errors
/// [`Error::Io`].
pub fn print_report(r: &ImportReport, out: &mut dyn Write) -> Result<(), Error> {
    writeln!(
        out,
        "{:<22} {:>10} {:>10}  skipped",
        "step", "read", "written"
    )?;
    for s in &r.steps {
        writeln!(out, "{:<22} {:>10} {:>10}", s.step, s.read, s.written)?;
        for (why, n) in &s.skipped {
            writeln!(out, "{:<22} {:>21}  {n} {why}", "", "")?;
        }
    }
    for (label, list) in [
        ("secrets", &r.secrets),
        ("kept for later phases", &r.legacy),
        ("left out", &r.dropped),
        ("unparsable, defaults used", &r.invalid),
    ] {
        if !list.is_empty() {
            writeln!(out, "settings {label}: {}", list.join(", "))?;
        }
    }
    writeln!(
        out,
        "users and passwords are not imported; set up the login in BlueWatch 3."
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lt(s: &str) -> LocalTime {
        LocalTime::parse(s).unwrap_or(LocalTime {
            year: 0,
            month: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            micros: 0,
        })
    }

    #[test]
    fn rome_fold_and_gap() -> Result<(), Error> {
        let c = ZoneClock::new(Some("Europe/Rome"))?;
        let ms = |s: &str| c.to_utc(&lt(s)).map(UtcMs::as_millis);
        // 02:30 on 25 Oct 2026 happens twice; the first pass (CEST, +2) wins.
        assert_eq!(ms("2026-10-25T02:30:00"), Some(1_792_888_200_000));
        assert_eq!(ms("2026-10-25T03:30:00"), Some(1_792_895_400_000));
        let both = c
            .passes(&lt("2026-10-25T02:30:00"))
            .map(|(a, b)| (a.as_millis(), b.as_millis()));
        assert_eq!(both, Some((1_792_888_200_000, 1_792_891_800_000)));
        let once = c
            .passes(&lt("2026-10-25T03:30:00"))
            .map(|(a, b)| (a.as_millis(), b.as_millis()));
        assert_eq!(once, Some((1_792_895_400_000, 1_792_895_400_000)));
        // 02:30 on 29 Mar 2026 never happens; read with the offset before the change (+1).
        assert_eq!(ms("2026-03-29T02:30:00"), Some(1_774_747_800_000));
        assert_eq!(ms("0000-00-00T00:00:00"), None);
        Ok(())
    }

    #[test]
    fn unknown_zone_is_refused() {
        assert!(matches!(
            ZoneClock::new(Some("Mars/Olympus")),
            Err(Error::Zone(..))
        ));
        assert!(ZoneClock::new(None).is_ok());
    }

    #[test]
    fn missing_source_is_refused() -> Result<(), Error> {
        let dir = tempfile::tempdir()?;
        let r = run(
            &dir.path().join("none.db"),
            &dir.path().join("v3.db"),
            &dir.path().join("key"),
            &ZoneClock::new(Some("UTC"))?,
            &mut Vec::new(),
        );
        assert!(matches!(r, Err(Error::NoSource(_))));
        Ok(())
    }

    #[test]
    fn report_text() -> Result<(), Error> {
        let mut r = ImportReport::default();
        r.steps.push(bw_store::StepReport {
            step: "sightings".into(),
            read: 3,
            written: 2,
            skipped: [("device no longer stored".to_owned(), 1)].into(),
        });
        r.secrets.push("ntfy_token".into());
        let mut out = Vec::new();
        print_report(&r, &mut out)?;
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("1 device no longer stored"));
        assert!(text.contains("settings secrets: ntfy_token"));
        Ok(())
    }
}
