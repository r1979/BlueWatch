//! Device lists (2.1 `db.get_devices_page`, `get_devices_export`, `search_devices`, and the
//! fixed lists: all, watched, by group, identity members, notify overrides, priority).
//!
//! Queries are put together from fixed SQL fragments only; every value is bound.

use bw_decode::classify::{ClassifyInput, classify_device_detail};
use bw_model::{Device, UtcMs};
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, params_from_iter};

use crate::devices::get_device;
use crate::{Error, Result, Store};

/// Largest page [`Store::devices_page`] returns.
pub const MAX_PAGE_SIZE: u32 = 500;

/// Type filter of the device list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TypeFilter {
    /// Every type.
    #[default]
    All,
    /// Devices of interest.
    Watched,
    /// Phones.
    Phone,
    /// Laptops and computers.
    Laptop,
    /// Headphones and speakers.
    Audio,
    /// Smart-home devices.
    Smart,
    /// Not classified.
    Unknown,
}

impl TypeFilter {
    fn types(self) -> &'static [&'static str] {
        match self {
            Self::All | Self::Watched => &[],
            Self::Phone => &["phone"],
            Self::Laptop => &["laptop", "computer"],
            Self::Audio => &["audio", "speaker"],
            Self::Smart => &["smart"],
            Self::Unknown => &["unknown"],
        }
    }
}

/// Column the device list is sorted by (ties: address, ascending).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortColumn {
    /// Type (by hand, else automatic).
    Class,
    /// Address.
    Address,
    /// Vendor.
    Vendor,
    /// Name.
    Identifier,
    /// Sightings recorded.
    Sightings,
    /// Last heard.
    #[default]
    LastSeen,
    /// First heard.
    FirstSeen,
    /// RSSI of the latest sighting; devices without one last in either direction.
    Rssi,
    /// Group name.
    Group,
}

impl SortColumn {
    const fn expr(self) -> &'static str {
        match self {
            Self::Class => "coalesce(d.device_type, d.auto_type, 'unknown')",
            Self::Address => "d.address",
            Self::Vendor => "coalesce(d.vendor, '')",
            Self::Identifier => "coalesce(d.friendly_name, '')",
            Self::Sightings => "d.total_sightings",
            Self::LastSeen => "coalesce(d.last_seen_ms, -1)",
            Self::FirstSeen => "coalesce(d.first_seen_ms, -1)",
            Self::Rssi => {
                "(SELECT s.rssi FROM sightings s WHERE s.device_id = d.id ORDER BY s.at_ms DESC, s.id DESC LIMIT 1)"
            }
            Self::Group => "coalesce(g.name, '')",
        }
    }
}

/// What the device list shows. The default is 2.1's: the triage queue (ungrouped devices),
/// ignored ones included, randomized addresses left out, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "independent list toggles")]
pub struct DeviceQuery {
    /// Include hidden devices.
    pub include_ignored: bool,
    /// Type filter.
    pub filter: TypeFilter,
    /// Text searched in address, vendor and name (case-insensitive for ASCII).
    pub search: Option<String>,
    /// Sort column.
    pub sort: SortColumn,
    /// Sort descending.
    pub descending: bool,
    /// Leave out randomized addresses.
    pub exclude_randomized: bool,
    /// Only these groups (a category and its subcategories).
    pub group_ids: Vec<i64>,
    /// Every group, not only the ungrouped triage queue.
    pub show_all: bool,
    /// Hide classified devices (wins over the group selection).
    pub hide_classified: bool,
    /// Hide grouped devices (wins over the group selection).
    pub hide_grouped: bool,
    /// Only devices heard this recently (ms); implies every group.
    pub active_within_ms: Option<i64>,
    /// Only devices first heard this recently (ms).
    pub first_seen_within_ms: Option<i64>,
    /// Hide unknown devices with neither name nor vendor (never watched or grouped ones).
    pub hide_nameless: bool,
    /// Hide Apple devices (never watched or grouped ones).
    pub hide_apple: bool,
}

impl Default for DeviceQuery {
    fn default() -> Self {
        Self {
            include_ignored: true,
            filter: TypeFilter::All,
            search: None,
            sort: SortColumn::LastSeen,
            descending: true,
            exclude_randomized: true,
            group_ids: Vec::new(),
            show_all: false,
            hide_classified: false,
            hide_grouped: false,
            active_within_ms: None,
            first_seen_within_ms: None,
            hide_nameless: false,
            hide_apple: false,
        }
    }
}

/// A device in a list page, with the RSSI of its latest sighting that had one.
#[derive(Debug, Clone, PartialEq)]
pub struct ListedDevice {
    /// The device.
    pub device: Device,
    /// Latest known RSSI (never for LAN hosts).
    pub last_rssi: Option<i64>,
}

/// A device found by [`Store::search_devices`], with its sightings in the searched range.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    /// The device.
    pub device: Device,
    /// Sightings in the range (all of them without a range).
    pub range_sightings: u64,
    /// First of those.
    pub range_first: Option<UtcMs>,
    /// Last of those.
    pub range_last: Option<UtcMs>,
}

/// `%text%` for LIKE with the wildcards in `text` taken literally (plan §11 D10).
pub(crate) fn like_pattern(text: &str) -> String {
    let mut p = String::with_capacity(text.len() + 2);
    p.push('%');
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            p.push('\\');
        }
        p.push(c);
    }
    p.push('%');
    p
}

fn where_clause(q: &DeviceQuery, now: UtcMs) -> (String, Vec<Sql>) {
    let mut cond: Vec<String> = Vec::new();
    let mut args: Vec<Sql> = Vec::new();
    let effective_type = "coalesce(d.device_type, d.auto_type, 'unknown')";
    if !q.include_ignored {
        cond.push("d.ignored = 0".into());
    }
    if q.exclude_randomized {
        cond.push("d.randomized = 0".into());
    }
    if q.filter == TypeFilter::Watched {
        cond.push("d.watched = 1".into());
    } else if !q.filter.types().is_empty() {
        let marks = vec!["?"; q.filter.types().len()].join(", ");
        cond.push(format!("{effective_type} IN ({marks})"));
        args.extend(q.filter.types().iter().map(|t| Sql::Text((*t).to_owned())));
    }
    let search = q.search.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let active = q.active_within_ms.filter(|&ms| ms != 0);
    if q.hide_classified || q.hide_grouped {
        let mut sub = Vec::new();
        if q.hide_classified {
            sub.push(format!("{effective_type} = 'unknown'"));
        }
        if q.hide_grouped {
            sub.push("d.group_id IS NULL".to_owned());
        }
        cond.push(sub.join(" AND "));
    } else if !q.group_ids.is_empty() {
        cond.push(format!(
            "d.group_id IN ({})",
            vec!["?"; q.group_ids.len()].join(", ")
        ));
        args.extend(q.group_ids.iter().map(|&g| Sql::Integer(g)));
    } else if !q.show_all && search.is_none() && active.is_none() {
        cond.push("d.group_id IS NULL".into());
    }
    if let Some(ms) = active {
        cond.push("d.last_seen_ms >= ?".into());
        args.push(Sql::Integer(now.as_millis().saturating_sub(ms)));
    }
    if let Some(ms) = q.first_seen_within_ms {
        cond.push("d.first_seen_ms >= ?".into());
        args.push(Sql::Integer(now.as_millis().saturating_sub(ms)));
    }
    // One row per identity: its most recently heard address.
    cond.push(
        "(d.identity_id IS NULL OR d.id IN (SELECT id FROM (SELECT id, row_number() OVER (\
         PARTITION BY identity_id ORDER BY last_seen_ms DESC, address DESC) AS rn \
         FROM devices WHERE identity_id IS NOT NULL) WHERE rn = 1))"
            .into(),
    );
    if q.hide_apple {
        cond.push(
            "NOT ((coalesce(d.vendor, '') LIKE 'Apple%' OR coalesce(d.friendly_name, '') LIKE 'Apple%' \
             OR EXISTS (SELECT 1 FROM json_each(d.manufacturer_json) m WHERE m.value ->> 0 = 76)) \
             AND d.watched = 0 AND d.group_id IS NULL)"
                .into(),
        );
    }
    if q.hide_nameless {
        cond.push(format!(
            "NOT ({effective_type} = 'unknown' AND trim(coalesce(d.friendly_name, '')) = '' \
             AND trim(coalesce(d.vendor, '')) = '' AND d.watched = 0 AND d.group_id IS NULL)"
        ));
    }
    if let Some(s) = search {
        cond.push(
            "(d.address LIKE ? ESCAPE '\\' OR coalesce(d.vendor, '') LIKE ? ESCAPE '\\' \
             OR coalesce(d.friendly_name, '') LIKE ? ESCAPE '\\')"
                .into(),
        );
        let p = like_pattern(s);
        args.extend([Sql::Text(p.clone()), Sql::Text(p.clone()), Sql::Text(p)]);
    }
    (format!(" WHERE {}", cond.join(" AND ")), args)
}

fn order_clause(q: &DeviceQuery) -> String {
    let e = q.sort.expr();
    let dir = if q.descending { "DESC" } else { "ASC" };
    if q.sort == SortColumn::Rssi {
        format!(" ORDER BY ({e}) IS NULL ASC, {e} {dir}, d.address ASC")
    } else {
        format!(" ORDER BY {e} {dir}, d.address ASC")
    }
}

const BASE: &str = " FROM devices d LEFT JOIN device_groups g ON g.id = d.group_id";

fn load(c: &Connection, addresses: Vec<String>) -> Result<Vec<Device>> {
    addresses
        .into_iter()
        .map(|a| get_device(c, &a)?.ok_or_else(|| Error::Corrupt("devices: row vanished".into())))
        .collect()
}

fn addresses(c: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<Vec<String>> {
    let mut st = c.prepare(sql)?;
    let rows = st.query_map(args, |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn last_known_rssi(c: &Connection, d: &Device) -> Result<Option<i64>> {
    if d.radio == bw_model::Radio::Lan {
        return Ok(None);
    }
    let mut st = c.prepare_cached(
        "SELECT rssi FROM sightings WHERE device_id = ?1 AND rssi IS NOT NULL ORDER BY at_ms DESC, id DESC LIMIT 1",
    )?;
    let mut rows = st.query([d.id])?;
    Ok(rows.next()?.map(|r| r.get(0)).transpose()?)
}

fn simple_list(store: &Store, sql: &'static str, args: Vec<Sql>) -> Result<Vec<Device>> {
    store.read(move |c| {
        let a = addresses(c, sql, params_from_iter(args))?;
        load(c, a)
    })
}

impl Store {
    /// One page (1-based; size clamped to 1..=[`MAX_PAGE_SIZE`]) of the device list, and
    /// how many devices the query matches in all.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn devices_page(
        &self,
        q: &DeviceQuery,
        page: u32,
        page_size: u32,
        now: UtcMs,
    ) -> Result<(Vec<ListedDevice>, u64)> {
        let size = page_size.clamp(1, MAX_PAGE_SIZE);
        let offset = i64::from(page.max(1) - 1) * i64::from(size);
        let (w, mut args) = where_clause(q, now);
        let count_sql = format!("SELECT count(*){BASE}{w}");
        let page_sql = format!(
            "SELECT d.address{BASE}{w}{} LIMIT ? OFFSET ?",
            order_clause(q)
        );
        self.read(move |c| {
            let total: i64 =
                c.query_row(&count_sql, params_from_iter(args.iter()), |r| r.get(0))?;
            args.extend([Sql::Integer(i64::from(size)), Sql::Integer(offset)]);
            let devices = load(c, addresses(c, &page_sql, params_from_iter(args))?)?;
            let listed = devices
                .into_iter()
                .map(|device| {
                    Ok(ListedDevice {
                        last_rssi: last_known_rssi(c, &device)?,
                        device,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            Ok((listed, u64::try_from(total).unwrap_or(0)))
        })
    }

    /// Every device the query matches, every group included (export is deliberate).
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn devices_export(&self, q: &DeviceQuery, now: UtcMs) -> Result<Vec<Device>> {
        let q = DeviceQuery {
            show_all: true,
            ..q.clone()
        };
        let (w, args) = where_clause(&q, now);
        let sql = format!("SELECT d.address{BASE}{w}{}", order_clause(&q));
        self.read(move |c| load(c, addresses(c, &sql, params_from_iter(args))?))
    }

    /// Every device, newest first.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn all_devices(&self, include_ignored: bool) -> Result<Vec<Device>> {
        simple_list(
            self,
            "SELECT address FROM devices WHERE ignored = 0 OR ?1 ORDER BY last_seen_ms DESC, id",
            vec![Sql::Integer(i64::from(include_ignored))],
        )
    }

    /// Devices of interest, newest first.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn watched_devices(&self) -> Result<Vec<Device>> {
        simple_list(
            self,
            "SELECT address FROM devices WHERE watched = 1 ORDER BY last_seen_ms DESC, id",
            Vec::new(),
        )
    }

    /// Devices in a group, newest first.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn devices_by_group(&self, group: i64) -> Result<Vec<Device>> {
        simple_list(
            self,
            "SELECT address FROM devices WHERE group_id = ?1 ORDER BY last_seen_ms DESC, id",
            vec![Sql::Integer(group)],
        )
    }

    /// Every address of an identity, newest first.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn identity_members(&self, identity: i64) -> Result<Vec<Device>> {
        simple_list(
            self,
            "SELECT address FROM devices WHERE identity_id = ?1 ORDER BY last_seen_ms DESC, id",
            vec![Sql::Integer(identity)],
        )
    }

    /// Devices with a notification override.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn devices_with_notify_override(&self) -> Result<Vec<Device>> {
        simple_list(
            self,
            "SELECT address FROM devices WHERE notify_arrive IS NOT NULL OR notify_depart IS NOT NULL ORDER BY id",
            Vec::new(),
        )
    }

    /// Devices whose address, name or vendor contains `text` (any, when `None`), with
    /// their sightings in `[from, to]` when a bound is given: only devices heard in that
    /// range, most sightings first. Without a range: every match, newest first.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn search_devices(
        &self,
        text: Option<&str>,
        from: Option<UtcMs>,
        to: Option<UtcMs>,
    ) -> Result<Vec<SearchHit>> {
        let pattern = text.filter(|t| !t.is_empty()).map(like_pattern);
        self.read(move |c| {
            type Row = (String, i64, Option<i64>, Option<i64>);
            let rows: Vec<Row> = if from.is_some() || to.is_some() {
                let mut st = c.prepare_cached(
                    "SELECT d.address, count(s.id), min(s.at_ms), max(s.at_ms) \
                     FROM devices d JOIN sightings s ON s.device_id = d.id \
                     WHERE (?1 IS NULL OR d.address LIKE ?1 ESCAPE '\\') \
                     AND (?2 IS NULL OR s.at_ms >= ?2) AND (?3 IS NULL OR s.at_ms <= ?3) \
                     GROUP BY d.id ORDER BY count(s.id) DESC, d.address",
                )?;
                st.query_map(
                    rusqlite::params![pattern, from.map(UtcMs::as_millis), to.map(UtcMs::as_millis)],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )?
                .collect::<Result<_, _>>()?
            } else {
                let mut st = c.prepare_cached(
                    "SELECT address, total_sightings, first_seen_ms, last_seen_ms FROM devices \
                     WHERE ?1 IS NULL OR address LIKE ?1 ESCAPE '\\' OR friendly_name LIKE ?1 ESCAPE '\\' \
                     OR vendor LIKE ?1 ESCAPE '\\' ORDER BY last_seen_ms DESC, id",
                )?;
                st.query_map([&pattern], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                    .collect::<Result<_, _>>()?
            };
            rows.into_iter()
                .map(|(a, n, first, last)| {
                    Ok(SearchHit {
                        device: get_device(c, &a)?.ok_or_else(|| Error::Corrupt("devices: row vanished".into()))?,
                        range_sightings: u64::try_from(n).unwrap_or(0),
                        range_first: first.map(UtcMs::from_millis),
                        range_last: last.map(UtcMs::from_millis),
                    })
                })
                .collect()
        })
    }

    /// Devices to surface whatever the list filters: watched ones, and unhidden ones of an
    /// alerted type, heard since `since`; newest first, at most `limit`.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn priority_devices(
        &self,
        alert_types: &[&str],
        since: UtcMs,
        limit: usize,
    ) -> Result<Vec<Device>> {
        let types: Vec<String> = alert_types.iter().map(|&t| t.to_owned()).collect();
        self.read(move |c| {
            let mut out = load(
                c,
                addresses(
                    c,
                    "SELECT address FROM devices WHERE watched = 1 AND last_seen_ms >= ?1 ORDER BY last_seen_ms DESC, id",
                    [since.as_millis()],
                )?,
            )?;
            if !types.is_empty() {
                let candidates = load(
                    c,
                    addresses(
                        c,
                        "SELECT address FROM devices WHERE ignored = 0 AND watched = 0 AND last_seen_ms >= ?1 \
                         ORDER BY last_seen_ms DESC, id LIMIT 200",
                        [since.as_millis()],
                    )?,
                )?;
                for d in candidates {
                    let ty = d.device_type.clone().or_else(|| d.auto_type.clone()).unwrap_or_else(|| {
                        classify_device_detail(&ClassifyInput {
                            vendor: d.vendor.as_deref(),
                            name: d.friendly_name.as_deref(),
                            service_uuids: &d.service_uuids,
                            device_class: d.device_class,
                            manufacturer_data: &d.manufacturer_data,
                            appearance: d.appearance,
                            service_data: &d.service_data,
                            mac: Some(&d.address),
                        })
                        .device_type
                        .as_str()
                        .to_owned()
                    });
                    if types.contains(&ty) {
                        out.push(d);
                    }
                }
            }
            out.sort_by_key(|d| core::cmp::Reverse(d.last_seen));
            out.truncate(limit);
            Ok(out)
        })
    }
}
