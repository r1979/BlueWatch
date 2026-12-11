//! One-time import of a Python 2.1 database (plan §5; removed in v3.3).
//!
//! The source is opened read-only and streamed table by table in key order, a batch at a
//! time. Each batch is written in one transaction together with the import's progress, so
//! a stopped import resumes exactly where it was; the source must not change in between.
//! 2.1's local wall-clock times become UTC through a caller-supplied [`LocalClock`]; its
//! `CURRENT_TIMESTAMP` columns are already UTC. Hourly presence is completed from the
//! imported sightings. Passwords are not imported (plan §5).

mod settings;
mod tables;
mod time;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::UNIX_EPOCH;

use bw_model::UtcMs;
use bw_model::settings::{DEFAULT_GROUP_COLOR, DEFAULT_GROUP_ICON};
use rusqlite::types::Value;
use rusqlite::{Connection, OpenFlags, OptionalExtension as _, Transaction, params_from_iter};
use serde::{Deserialize, Serialize};

pub use self::settings::{LEGACY_SETTINGS_KEY, MESH_TX_KEY_SECRET};
use self::tables::{Conv, Converted, Stmt, TABLES, Table, int, text};
pub use self::time::{LocalClock, LocalTime};
use crate::config::secret_context;
use crate::mesh::MESH_SETTINGS_KEY;
use crate::rf::RF_SETTINGS_KEY;
use crate::{Error, Result, SETTINGS_KEY, Store};

/// Settings key holding the import's progress and, once done, its report.
pub const IMPORT_STATE_KEY: &str = "import_v21";
/// Source rows per transaction.
const BATCH: u32 = 2000;
const HOUR_MS: i64 = 3_600_000;

/// Where an import is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportProgress<'a> {
    /// The step (a 2.1 table name, `settings`, `device_groups` or `hourly_from_sightings`).
    pub step: &'a str,
    /// Rows done in this step.
    pub done: u64,
    /// Rows in this step.
    pub total: u64,
}

/// What happened to one step's rows.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StepReport {
    /// Step name.
    pub step: String,
    /// Rows read.
    pub read: u64,
    /// Rows stored.
    pub written: u64,
    /// Rows left out, by reason.
    pub skipped: BTreeMap<String, u64>,
}

/// The import's outcome.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ImportReport {
    /// Per step, in order.
    pub steps: Vec<StepReport>,
    /// Names of the secrets made from 2.1 settings.
    pub secrets: Vec<String>,
    /// 2.1 settings kept verbatim under [`LEGACY_SETTINGS_KEY`].
    pub legacy: Vec<String>,
    /// 2.1 settings left out on purpose (the login, 2.1 bookkeeping).
    pub dropped: Vec<String>,
    /// 2.1 settings whose value did not parse and took the default.
    pub invalid: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct State {
    done: bool,
    fingerprint: String,
    step: usize,
    key: Option<Vec<serde_json::Value>>,
    report: ImportReport,
}

enum Step {
    Settings,
    Groups,
    Table(&'static Table),
    HourlyFromSightings,
}

fn steps() -> Vec<Step> {
    let mut s = vec![Step::Settings, Step::Groups];
    s.extend(TABLES.iter().map(Step::Table));
    s.push(Step::HourlyFromSightings);
    s
}

fn stopped() -> Error {
    source_error("stopped; run it again to resume")
}

fn source_error(msg: impl Into<String>) -> Error {
    Error::Import(msg.into())
}

/// Opens the 2.1 database read-only; nothing is ever written to it.
fn open_source(path: &Path) -> Result<Connection> {
    let c = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    c.pragma_update(None, "query_only", true)?;
    for step in steps() {
        let (table, columns): (&str, Vec<&str>) = match step {
            Step::Table(t) => (t.name, t.columns.to_vec()),
            Step::Groups => (
                "device_groups",
                vec!["id", "name", "color", "icon", "parent_id"],
            ),
            Step::Settings => ("settings", vec!["key", "value"]),
            Step::HourlyFromSightings => continue,
        };
        let mut st = c.prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))?;
        let have: Vec<String> = st
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        if let Some(missing) = columns.iter().find(|col| !have.iter().any(|h| h == *col)) {
            return Err(source_error(format!(
                "source has no {table}.{missing}: not a Python 2.1 database, or one 2.1 has not \
                 upgraded yet (start BlueWatch 2.1 once, stop it, then import)"
            )));
        }
    }
    Ok(c)
}

/// Size and modification time of the database and its write-ahead log.
fn fingerprint(path: &Path) -> Result<String> {
    let mut out = Vec::new();
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    for p in [path.to_path_buf(), wal.into()] {
        let (len, modified) = match std::fs::metadata(&p) {
            Ok(m) => (
                m.len(),
                m.modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos()),
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (0, 0),
            Err(e) => return Err(source_error(format!("{}: {e}", p.display()))),
        };
        out.push(format!("{len}:{modified}"));
    }
    Ok(out.join(";"))
}

fn key_json(v: &Value) -> serde_json::Value {
    match v {
        Value::Integer(i) => (*i).into(),
        Value::Real(f) => (*f).into(),
        Value::Text(s) => s.clone().into(),
        Value::Null | Value::Blob(_) => serde_json::Value::Null,
    }
}

fn key_value(v: &serde_json::Value) -> Value {
    match v {
        serde_json::Value::Number(n) => n.as_i64().map_or_else(
            || n.as_f64().map_or(Value::Null, Value::Real),
            Value::Integer,
        ),
        serde_json::Value::String(s) => Value::Text(s.clone()),
        _ => Value::Null,
    }
}

fn save_state(t: &Transaction<'_>, state: &State) -> Result<()> {
    let json = serde_json::to_string(state).map_err(|_| Error::Corrupt("import state".into()))?;
    t.execute(
        "INSERT INTO settings (key, value_json) VALUES (?1, ?2) \
         ON CONFLICT (key) DO UPDATE SET value_json = excluded.value_json",
        rusqlite::params![IMPORT_STATE_KEY, json],
    )?;
    Ok(())
}

fn report_mut<'a>(state: &'a mut State, name: &str) -> &'a mut StepReport {
    if state.report.steps.last().is_none_or(|s| s.step != name) {
        state.report.steps.push(StepReport {
            step: name.to_owned(),
            ..StepReport::default()
        });
    }
    let last = state.report.steps.len() - 1;
    &mut state.report.steps[last]
}

fn skip(r: &mut StepReport, why: &str) {
    *r.skipped.entry(why.to_owned()).or_default() += 1;
}

impl Store {
    /// Imports the Python 2.1 database at `source` into this (empty) store, resuming an
    /// import that was stopped. `progress` is called after every batch; returning `false`
    /// stops the import there (the batch is kept).
    ///
    /// # Errors
    /// [`Error::Import`] for a source that is not an upgraded 2.1 database, a target that is
    /// not empty, a finished import, a source changed since the import started, or a stop;
    /// [`Error::Sql`], [`Error::Seal`].
    pub fn import_v21(
        &self,
        source: &Path,
        clock: &dyn LocalClock,
        now: UtcMs,
        progress: &mut dyn FnMut(&ImportProgress<'_>) -> bool,
    ) -> Result<ImportReport> {
        let src = open_source(source)?;
        let mut state = self.start_state(fingerprint(source)?)?;
        let steps = steps();
        let conv = Conv {
            clock,
            secrets: self.secrets(),
            now,
        };
        while let Some(step) = steps.get(state.step) {
            match step {
                Step::Settings => self.import_settings(&src, &mut state, now)?,
                Step::Groups => self.import_groups(&src, &mut state)?,
                Step::Table(t) => self.import_table(&src, t, &conv, &mut state, progress)?,
                Step::HourlyFromSightings => self.hourly_from_sightings(&mut state, progress)?,
            }
        }
        state.done = true;
        let st = state.clone();
        self.write(move |t| save_state(t, &st))?;
        Ok(state.report)
    }

    /// The import's report, once it has finished.
    ///
    /// # Errors
    /// [`Error::Sql`]; [`Error::Corrupt`] for a state that does not parse.
    pub fn import_report(&self) -> Result<Option<ImportReport>> {
        Ok(self
            .setting::<State>(IMPORT_STATE_KEY)?
            .filter(|s| s.done)
            .map(|s| s.report))
    }

    fn start_state(&self, fingerprint: String) -> Result<State> {
        match self.setting::<State>(IMPORT_STATE_KEY)? {
            Some(s) if s.done => Err(source_error("this store already holds a 2.1 import")),
            Some(s) if s.fingerprint != fingerprint => Err(source_error(
                "the source changed since the import started; start over with an empty store",
            )),
            Some(s) => Ok(s),
            None => {
                let used: i64 = self.read(|c| {
                    Ok(c.query_row(
                        "SELECT (SELECT count(*) FROM devices) + (SELECT count(*) FROM settings) \
                         + (SELECT count(*) FROM device_groups) + (SELECT count(*) FROM secrets)",
                        [],
                        |r| r.get(0),
                    )?)
                })?;
                if used > 0 {
                    return Err(source_error("the target store is not empty"));
                }
                Ok(State {
                    done: false,
                    fingerprint,
                    step: 0,
                    key: None,
                    report: ImportReport::default(),
                })
            }
        }
    }

    fn import_settings(&self, src: &Connection, state: &mut State, now: UtcMs) -> Result<()> {
        let mut st = src.prepare("SELECT key, value FROM settings ORDER BY key")?;
        let kv: BTreeMap<String, Option<String>> = st
            .query_map([], |r| {
                let v: Value = r.get::<_, Value>(1)?;
                Ok((r.get::<_, String>(0)?, text(&v)))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let s = settings::convert(&kv);
        let mut sealed = Vec::new();
        for (name, value) in &s.secrets {
            let blob = self
                .secrets()
                .seal(&secret_context(name), value.as_bytes())?;
            sealed.push((name.clone(), blob));
        }
        let rows: Vec<(&str, String)> = vec![
            (SETTINGS_KEY, to_json(&s.settings)?),
            (MESH_SETTINGS_KEY, to_json(&s.mesh)?),
            (RF_SETTINGS_KEY, to_json(&s.rf)?),
        ]
        .into_iter()
        .chain(
            (!s.legacy.is_empty())
                .then(|| to_json(&s.legacy).map(|j| (LEGACY_SETTINGS_KEY, j)))
                .transpose()?,
        )
        .collect();
        let rows: Vec<(String, String)> =
            rows.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
        let r = report_mut(state, "settings");
        r.read = u64::try_from(kv.len()).unwrap_or(u64::MAX);
        r.written = r.read;
        state.report.secrets = s.secrets.iter().map(|(k, _)| k.clone()).collect();
        state.report.legacy = s.legacy.keys().cloned().collect();
        state.report.dropped.clone_from(&s.dropped);
        state.report.invalid.clone_from(&s.invalid);
        state.step += 1;
        let st = state.clone();
        self.write(move |t| {
            for (k, v) in &rows {
                t.execute(
                    "INSERT INTO settings (key, value_json) VALUES (?1, ?2)",
                    rusqlite::params![k, v],
                )?;
            }
            for (name, blob) in &sealed {
                t.execute(
                    "INSERT INTO secrets (name, sealed, updated_ms) VALUES (?1, ?2, ?3)",
                    rusqlite::params![name, blob, now.as_millis()],
                )?;
            }
            save_state(t, &st)
        })
    }

    /// Groups, with 2.1's nesting held to one level (plan §11 D12): a group whose parent is
    /// missing, itself, or a subcategory becomes a category.
    fn import_groups(&self, src: &Connection, state: &mut State) -> Result<()> {
        type Group = (i64, String, Option<String>, Option<String>, Option<i64>);
        let mut st =
            src.prepare("SELECT id, name, color, icon, parent_id FROM device_groups ORDER BY id")?;
        let groups: Vec<Group> = st
            .query_map([], |r| {
                let parent: Value = r.get::<_, Value>(4)?;
                let id: Value = r.get::<_, Value>(0)?;
                Ok((
                    int(&id).unwrap_or_default(),
                    text(&r.get::<_, Value>(1)?).unwrap_or_default(),
                    text(&r.get::<_, Value>(2)?),
                    text(&r.get::<_, Value>(3)?),
                    int(&parent),
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let parent_of: BTreeMap<i64, Option<i64>> = groups.iter().map(|g| (g.0, g.4)).collect();
        let r = report_mut(state, "device_groups");
        r.read = u64::try_from(groups.len()).unwrap_or(u64::MAX);
        let mut rows = Vec::new();
        for (id, name, color, icon, parent) in groups {
            let parent = parent.filter(|p| *p != id && parent_of.get(p) == Some(&None));
            if parent.is_none() && parent_of.get(&id).copied().flatten().is_some() {
                skip(r, "nesting flattened (kept as a category)");
            }
            rows.push((id, name, color, icon, parent));
        }
        r.written = r.read;
        state.step += 1;
        let st = state.clone();
        self.write(move |t| {
            for (id, name, color, icon, _) in &rows {
                t.execute(
                    "INSERT INTO device_groups (id, name, color, icon) VALUES (?1, ?2, ?3, ?4)",
                    rusqlite::params![
                        id,
                        name,
                        color.as_deref().unwrap_or(DEFAULT_GROUP_COLOR),
                        icon.as_deref().unwrap_or(DEFAULT_GROUP_ICON)
                    ],
                )?;
            }
            for (id, _, _, _, parent) in &rows {
                if parent.is_some() {
                    t.execute(
                        "UPDATE device_groups SET parent_id = ?1 WHERE id = ?2",
                        rusqlite::params![parent, id],
                    )?;
                }
            }
            save_state(t, &st)
        })
    }

    fn import_table(
        &self,
        src: &Connection,
        table: &Table,
        conv: &Conv<'_>,
        state: &mut State,
        progress: &mut dyn FnMut(&ImportProgress<'_>) -> bool,
    ) -> Result<()> {
        let key_cols = table.columns[..table.key].join(", ");
        let marks = vec!["?"; table.key].join(", ");
        let cols = table.columns.join(", ");
        let (name, n) = (table.name, table.columns.len());
        let first = format!("SELECT {cols} FROM {name} ORDER BY {key_cols} LIMIT ?");
        let next = format!(
            "SELECT {cols} FROM {name} WHERE ({key_cols}) > ({marks}) ORDER BY {key_cols} LIMIT ?"
        );
        let total: u64 = src
            .query_row(&format!("SELECT count(*) FROM {name}"), [], |r| {
                r.get::<_, i64>(0)
            })?
            .unsigned_abs();
        report_mut(state, name);
        loop {
            let mut params: Vec<Value> = state.key.iter().flatten().map(key_value).collect();
            params.push(Value::Integer(i64::from(BATCH)));
            let sql = if state.key.is_some() { &next } else { &first };
            let mut st = src.prepare_cached(sql)?;
            let rows: Vec<Vec<Value>> = st
                .query_map(params_from_iter(params), |r| {
                    (0..n).map(|i| r.get::<_, Value>(i)).collect()
                })?
                .collect::<rusqlite::Result<_>>()?;
            let Some(last) = rows.last() else { break };
            state.key = Some(last[..table.key].iter().map(key_json).collect());
            let mut batch: Vec<Vec<Stmt>> = Vec::with_capacity(rows.len());
            let r = report_mut(state, name);
            r.read += u64::try_from(rows.len()).unwrap_or(u64::MAX);
            for row in &rows {
                match (table.convert)(conv, row) {
                    Converted::Write(stmts) => batch.push(stmts),
                    Converted::Skip(why) => skip(r, why),
                }
            }
            let done = r.read;
            let st = state.clone();
            *state = self.write(move |t| write_batch(t, &batch, st))?;
            if !progress(&ImportProgress {
                step: name,
                done,
                total,
            }) {
                return Err(stopped());
            }
        }
        state.step += 1;
        state.key = None;
        let st = state.clone();
        self.write(move |t| save_state(t, &st))
    }

    /// Adds the hour of every imported sighting to the hourly presence (2.1's hours were
    /// local ones, which do not always fall on UTC hours).
    fn hourly_from_sightings(
        &self,
        state: &mut State,
        progress: &mut dyn FnMut(&ImportProgress<'_>) -> bool,
    ) -> Result<()> {
        let name = "hourly_from_sightings";
        let total: u64 = self
            .read(|c| {
                Ok(c.query_row("SELECT count(*) FROM sightings", [], |r| r.get::<_, i64>(0))?)
            })?
            .unsigned_abs();
        report_mut(state, name);
        loop {
            let from = state
                .key
                .as_ref()
                .and_then(|k| k.first())
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(i64::MIN);
            let mut st = state.clone();
            let next = self.write(move |t| {
                let to: Option<i64> = t
                    .query_row(
                        "SELECT max(id), count(*) FROM (SELECT id FROM sightings WHERE id > ?1 \
                         ORDER BY id LIMIT ?2)",
                        rusqlite::params![from, BATCH * 10],
                        |r| r.get(0),
                    )
                    .optional()?
                    .flatten();
                let Some(to) = to else { return Ok(None) };
                let added = t.execute(
                    "INSERT OR IGNORE INTO hourly_seen (hour_ms, device_id) \
                     SELECT at_ms - (at_ms % ?3 + ?3) % ?3, device_id FROM sightings \
                     WHERE id > ?1 AND id <= ?2",
                    rusqlite::params![from, to, HOUR_MS],
                )?;
                let r = report_mut(&mut st, name);
                r.written += u64::try_from(added).unwrap_or(u64::MAX);
                r.read = t
                    .query_row("SELECT count(*) FROM sightings WHERE id <= ?1", [to], |r| {
                        r.get::<_, i64>(0)
                    })?
                    .unsigned_abs();
                st.key = Some(vec![to.into()]);
                save_state(t, &st)?;
                Ok(Some(st))
            })?;
            let Some(next) = next else { break };
            *state = next;
            let done = state.report.steps.last().map_or(0, |s| s.read);
            if !progress(&ImportProgress {
                step: name,
                done,
                total,
            }) {
                return Err(stopped());
            }
        }
        state.step += 1;
        state.key = None;
        let st = state.clone();
        self.write(move |t| save_state(t, &st))
    }
}

fn to_json<T: Serialize>(v: &T) -> Result<String> {
    serde_json::to_string(v).map_err(|_| Error::Corrupt("imported settings".into()))
}

fn write_batch(t: &Transaction<'_>, batch: &[Vec<Stmt>], mut state: State) -> Result<State> {
    let name = state
        .report
        .steps
        .last()
        .map(|s| s.step.clone())
        .unwrap_or_default();
    let r = report_mut(&mut state, &name);
    for stmts in batch {
        let mut first = true;
        for s in stmts {
            let changed = t
                .prepare_cached(s.sql)?
                .execute(params_from_iter(s.params.iter()))?;
            if first {
                match (changed, s.miss) {
                    (0, Some(why)) => {
                        skip(r, why);
                        break;
                    }
                    _ => r.written += 1,
                }
                first = false;
            }
        }
    }
    save_state(t, &state)?;
    Ok(state)
}
