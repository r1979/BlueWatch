//! Mesh storage (2.1 `db.get_mesh_settings`, `set_mesh_settings`, `add_mesh_message`,
//! `count_mesh_repeat`, `get_mesh_messages`, `get_mesh_counts`, `prune_mesh_messages`, the
//! node book, links, telemetry, positions and the day ring's hits and traffic).
//!
//! Links, telemetry, positions, hits and traffic keep 30 days; each save drops older rows.
//! Rows with the same time come back ordered by their key (plan §11 D14).

use std::collections::{BTreeMap, HashSet};

use bw_model::{
    MeshHit, MeshLink, MeshMessage, MeshNetwork, MeshNodeRecord, MeshPosition, MeshSettings,
    MeshTelemetry, MeshTelemetryReading, MeshTraffic, StoredMeshMessage, UtcMs,
};
use rusqlite::types::Value;
use rusqlite::{Connection, Row, Transaction, params, params_from_iter};

use crate::device_list::like_pattern;
use crate::sightings::{bucket_of, check_bounds};
use crate::{Error, Result, Store};

/// Settings key of the [`MeshSettings`].
pub const MESH_SETTINGS_KEY: &str = "mesh";
/// Days links, telemetry, positions, hits and traffic are kept.
pub const MESH_ACTIVITY_DAYS: i64 = 30;
const DAY_MS: i64 = 86_400_000;

/// Hits, traffic and messages since a time, oldest first (the day ring).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MeshActivity {
    /// Minutes nodes were heard.
    pub hits: Vec<MeshHit>,
    /// Packets and signal per network per minute.
    pub traffic: Vec<MeshTraffic>,
    /// Channel messages.
    pub messages: Vec<StoredMeshMessage>,
}

fn network(s: &str) -> Result<MeshNetwork> {
    MeshNetwork::parse(s).ok_or_else(|| Error::Corrupt(format!("mesh network {s:?}")))
}

fn ms(v: Option<i64>) -> Option<UtcMs> {
    v.map(UtcMs::from_millis)
}

fn count(v: i64) -> u64 {
    v.unsigned_abs()
}

fn signed(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

fn cutoff(now: UtcMs) -> i64 {
    now.as_millis() - MESH_ACTIVITY_DAYS * DAY_MS
}

const MESSAGE_COLUMNS: &str = "id, received_ms, network, channel, channel_idx, sender_id, \
     sender_name, text, rssi, snr, hops, path, repeats";

fn message_from_row(r: &Row<'_>) -> Result<StoredMeshMessage> {
    let net: String = r.get(2)?;
    Ok(StoredMeshMessage {
        id: r.get(0)?,
        received: UtcMs::from_millis(r.get(1)?),
        message: MeshMessage {
            network: network(&net)?,
            channel: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
            channel_idx: r.get::<_, Option<u8>>(4)?.unwrap_or_default(),
            sender_id: r.get(5)?,
            sender_name: r.get(6)?,
            text: r.get(7)?,
            rssi: r.get(8)?,
            snr: r.get(9)?,
            hops: r.get(10)?,
            path: r.get(11)?,
        },
        repeats: count(r.get(12)?),
    })
}

fn messages(c: &Connection, filter: &str, args: &[Value]) -> Result<Vec<StoredMeshMessage>> {
    let mut st = c.prepare(&format!(
        "SELECT {MESSAGE_COLUMNS} FROM mesh_messages {filter}"
    ))?;
    let mut rows = st.query(params_from_iter(args))?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        out.push(message_from_row(r)?);
    }
    Ok(out)
}

const NODE_COLUMNS: &str = "network, node, name, short_name, role, hw, lat, lon, public_key, \
     first_seen_ms, last_seen_ms, packets, rssi, best_rssi, snr, hops, min_hops, battery, \
     voltage, ch_util, air_util, temp, humidity, uptime, telemetry_ms";

fn node_from_row(r: &Row<'_>) -> Result<MeshNodeRecord> {
    let net: String = r.get(0)?;
    Ok(MeshNodeRecord {
        network: network(&net)?,
        node: r.get(1)?,
        name: r.get(2)?,
        short_name: r.get(3)?,
        role: r.get(4)?,
        hw: r.get(5)?,
        lat: r.get(6)?,
        lon: r.get(7)?,
        public_key: r.get(8)?,
        first_seen: ms(r.get(9)?),
        last_seen: ms(r.get(10)?),
        packets: count(r.get(11)?),
        rssi: r.get(12)?,
        best_rssi: r.get(13)?,
        snr: r.get(14)?,
        hops: r.get(15)?,
        min_hops: r.get(16)?,
        telemetry: telemetry_from_row(r, 17)?,
        telemetry_at: ms(r.get(24)?),
    })
}

fn telemetry_from_row(r: &Row<'_>, at: usize) -> rusqlite::Result<MeshTelemetry> {
    Ok(MeshTelemetry {
        battery: r.get(at)?,
        voltage: r.get(at + 1)?,
        ch_util: r.get(at + 2)?,
        air_util: r.get(at + 3)?,
        temp: r.get(at + 4)?,
        humidity: r.get(at + 5)?,
        uptime: r.get(at + 6)?,
    })
}

fn insert_node(t: &Transaction<'_>, n: &MeshNodeRecord) -> Result<()> {
    let tm = &n.telemetry;
    t.prepare_cached(&format!(
        "INSERT OR REPLACE INTO mesh_nodes ({NODE_COLUMNS}) VALUES \
         (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
    ))?
    .execute(params![
        n.network.as_str(),
        n.node,
        n.name,
        n.short_name,
        n.role,
        n.hw,
        n.lat,
        n.lon,
        n.public_key,
        n.first_seen.map(UtcMs::as_millis),
        n.last_seen.map(UtcMs::as_millis),
        signed(n.packets),
        n.rssi,
        n.best_rssi,
        n.snr,
        n.hops,
        n.min_hops,
        tm.battery,
        tm.voltage,
        tm.ch_util,
        tm.air_util,
        tm.temp,
        tm.humidity,
        tm.uptime,
        n.telemetry_at.map(UtcMs::as_millis),
    ])?;
    Ok(())
}

fn add_traffic(t: &Transaction<'_>, x: &MeshTraffic) -> Result<()> {
    t.prepare_cached(
        "INSERT INTO mesh_signal (network, at_ms, packets, rssi_sum, rssi_n, rssi_min, rssi_max, snr_sum, snr_n) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) ON CONFLICT (network, at_ms) DO UPDATE SET \
         packets = packets + excluded.packets, rssi_sum = rssi_sum + excluded.rssi_sum, \
         rssi_n = rssi_n + excluded.rssi_n, \
         rssi_min = MIN(COALESCE(rssi_min, excluded.rssi_min), COALESCE(excluded.rssi_min, rssi_min)), \
         rssi_max = MAX(COALESCE(rssi_max, excluded.rssi_max), COALESCE(excluded.rssi_max, rssi_max)), \
         snr_sum = snr_sum + excluded.snr_sum, snr_n = snr_n + excluded.snr_n",
    )?
    .execute(params![
        x.network.as_str(),
        x.at.as_millis(),
        signed(x.packets),
        x.rssi_sum,
        signed(x.rssi_n),
        x.rssi_min,
        x.rssi_max,
        x.snr_sum,
        signed(x.snr_n),
    ])?;
    Ok(())
}

fn traffic_since(c: &Connection, since: UtcMs) -> Result<Vec<MeshTraffic>> {
    let mut st = c.prepare_cached(
        "SELECT network, at_ms, packets, rssi_sum, rssi_n, rssi_min, rssi_max, snr_sum, snr_n \
         FROM mesh_signal WHERE at_ms >= ?1 ORDER BY at_ms, network",
    )?;
    let mut rows = st.query([since.as_millis()])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let net: String = r.get(0)?;
        out.push(MeshTraffic {
            network: network(&net)?,
            at: UtcMs::from_millis(r.get(1)?),
            packets: count(r.get(2)?),
            rssi_sum: r.get(3)?,
            rssi_n: count(r.get(4)?),
            rssi_min: r.get(5)?,
            rssi_max: r.get(6)?,
            snr_sum: r.get(7)?,
            snr_n: count(r.get(8)?),
        });
    }
    Ok(out)
}

fn hits_since(c: &Connection, since: UtcMs, until: Option<UtcMs>) -> Result<Vec<MeshHit>> {
    let mut st = c.prepare_cached(
        "SELECT network, node, at_ms FROM mesh_hits WHERE at_ms >= ?1 AND (?2 IS NULL OR at_ms < ?2) \
         ORDER BY at_ms, network, node",
    )?;
    let mut rows = st.query(params![since.as_millis(), until.map(UtcMs::as_millis)])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let net: String = r.get(0)?;
        out.push(MeshHit {
            network: network(&net)?,
            node: r.get(1)?,
            at: UtcMs::from_millis(r.get(2)?),
        });
    }
    Ok(out)
}

impl Store {
    /// Mesh log targets and retention (2.1's defaults if never set).
    ///
    /// # Errors
    /// As [`Store::setting`].
    pub fn mesh_settings(&self) -> Result<MeshSettings> {
        Ok(self.setting(MESH_SETTINGS_KEY)?.unwrap_or_default())
    }

    /// Stores the mesh settings, held to 2.1's limits ([`MeshSettings::normalized`]).
    ///
    /// # Errors
    /// As [`Store::set_setting`].
    pub fn set_mesh_settings(&self, settings: &MeshSettings) -> Result<MeshSettings> {
        let s = settings.normalized();
        self.set_setting(MESH_SETTINGS_KEY, &s)?;
        Ok(s)
    }

    /// Stores a channel message heard at `at`. Returns its id.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn add_mesh_message(&self, msg: &MeshMessage, at: UtcMs) -> Result<i64> {
        let m = msg.clone();
        self.write(move |t| {
            t.execute(
                "INSERT INTO mesh_messages (received_ms, network, channel, channel_idx, sender_id, \
                 sender_name, text, rssi, snr, hops, path) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    at.as_millis(),
                    m.network.as_str(),
                    m.channel,
                    m.channel_idx,
                    m.sender_id,
                    m.sender_name,
                    m.text,
                    m.rssi,
                    m.snr,
                    m.hops,
                    m.path
                ],
            )?;
            Ok(t.last_insert_rowid())
        })
    }

    /// The same message heard once more.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn count_mesh_repeat(&self, id: i64) -> Result<()> {
        self.write(move |t| {
            t.execute(
                "UPDATE mesh_messages SET repeats = repeats + 1 WHERE id = ?1",
                [id],
            )?;
            Ok(())
        })
    }

    /// Messages, newest first: of one network, whose text or sender name holds `query`
    /// (case ignored for ASCII), older than `before_id`; at most `limit` (1 to 1000).
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn mesh_messages(
        &self,
        network: Option<MeshNetwork>,
        query: Option<&str>,
        before_id: Option<i64>,
        limit: u32,
    ) -> Result<Vec<StoredMeshMessage>> {
        let (mut filter, mut args) = (Vec::new(), Vec::new());
        if let Some(n) = network {
            filter.push("network = ?");
            args.push(Value::Text(n.as_str().to_owned()));
        }
        if let Some(q) = query.filter(|q| !q.is_empty()) {
            filter.push("(text LIKE ? ESCAPE '\\' OR sender_name LIKE ? ESCAPE '\\')");
            let like = like_pattern(q);
            args.extend([Value::Text(like.clone()), Value::Text(like)]);
        }
        if let Some(id) = before_id.filter(|id| *id != 0) {
            filter.push("id < ?");
            args.push(Value::Integer(id));
        }
        let filter = if filter.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", filter.join(" AND "))
        };
        args.push(Value::Integer(limit.clamp(1, 1000).into()));
        self.read(|c| messages(c, &format!("{filter} ORDER BY id DESC LIMIT ?"), &args))
    }

    /// Messages and distinct senders per network since `since`.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn mesh_counts(&self, since: UtcMs) -> Result<Vec<(MeshNetwork, u64, u64)>> {
        self.read(|c| {
            let mut st = c.prepare_cached(
                "SELECT network, COUNT(*), COUNT(DISTINCT COALESCE(sender_id, sender_name)) \
                 FROM mesh_messages WHERE received_ms >= ?1 GROUP BY network ORDER BY network",
            )?;
            let mut rows = st.query([since.as_millis()])?;
            let mut out = Vec::new();
            while let Some(r) = rows.next()? {
                let net: String = r.get(0)?;
                out.push((network(&net)?, count(r.get(1)?), count(r.get(2)?)));
            }
            Ok(out)
        })
    }

    /// Deletes messages heard before `before`. Returns how many.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn prune_mesh_messages(&self, before: UtcMs) -> Result<u64> {
        self.write(move |t| {
            Ok(t.execute(
                "DELETE FROM mesh_messages WHERE received_ms < ?1",
                [before.as_millis()],
            )? as u64)
        })
    }

    /// Stores node-book rows (replacing them).
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn save_mesh_nodes(&self, nodes: &[MeshNodeRecord]) -> Result<()> {
        let nodes = nodes.to_vec();
        self.write(move |t| nodes.iter().try_for_each(|n| insert_node(t, n)))
    }

    /// Node-book rows, latest heard first.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn mesh_nodes(&self, limit: u32) -> Result<Vec<MeshNodeRecord>> {
        self.read(|c| {
            let mut st = c.prepare_cached(&format!(
                "SELECT {NODE_COLUMNS} FROM mesh_nodes ORDER BY last_seen_ms DESC, network, node LIMIT ?1"
            ))?;
            let mut rows = st.query([limit])?;
            let mut out = Vec::new();
            while let Some(r) = rows.next()? {
                out.push(node_from_row(r)?);
            }
            Ok(out)
        })
    }

    /// Deletes nodes last heard before `before`. Returns how many.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn prune_mesh_nodes(&self, before: UtcMs) -> Result<u64> {
        self.write(move |t| {
            Ok(t.execute(
                "DELETE FROM mesh_nodes WHERE last_seen_ms < ?1",
                [before.as_millis()],
            )? as u64)
        })
    }

    /// Stores links (replacing them) and drops those older than 30 days.
    ///
    /// # Errors
    /// [`Error::Invalid`] for a link whose ends are not in order; [`Error::Sql`].
    pub fn save_mesh_links(&self, links: &[MeshLink], now: UtcMs) -> Result<()> {
        if links.iter().any(|l| l.a >= l.b) {
            return Err(Error::Invalid("a mesh link's ends must be in order"));
        }
        let links = links.to_vec();
        self.write(move |t| {
            for l in &links {
                t.prepare_cached(
                    "INSERT OR REPLACE INTO mesh_links (network, a, b, packets, last_seen_ms, snr) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )?
                .execute(params![
                    l.network.as_str(),
                    l.a,
                    l.b,
                    signed(l.packets),
                    l.last_seen.as_millis(),
                    l.snr
                ])?;
            }
            t.execute(
                "DELETE FROM mesh_links WHERE last_seen_ms < ?1",
                [cutoff(now)],
            )?;
            Ok(())
        })
    }

    /// Links, latest first (at most 20000).
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn mesh_links(&self) -> Result<Vec<MeshLink>> {
        self.read(|c| {
            let mut st = c.prepare_cached(
                "SELECT network, a, b, packets, last_seen_ms, snr FROM mesh_links \
                 ORDER BY last_seen_ms DESC, network, a, b LIMIT 20000",
            )?;
            let mut rows = st.query([])?;
            let mut out = Vec::new();
            while let Some(r) = rows.next()? {
                let net: String = r.get(0)?;
                out.push(MeshLink {
                    network: network(&net)?,
                    a: r.get(1)?,
                    b: r.get(2)?,
                    packets: count(r.get(3)?),
                    last_seen: UtcMs::from_millis(r.get(4)?),
                    snr: r.get(5)?,
                });
            }
            Ok(out)
        })
    }

    /// Stores telemetry reports and drops those older than 30 days.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn save_mesh_telemetry(&self, readings: &[MeshTelemetryReading], now: UtcMs) -> Result<()> {
        let readings = readings.to_vec();
        self.write(move |t| {
            for x in &readings {
                let m = &x.telemetry;
                t.prepare_cached(
                    "INSERT OR REPLACE INTO mesh_telemetry (network, node, at_ms, battery, voltage, ch_util, \
                     air_util, temp, humidity, uptime) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                )?
                .execute(params![
                    x.network.as_str(),
                    x.node,
                    x.at.as_millis(),
                    m.battery,
                    m.voltage,
                    m.ch_util,
                    m.air_util,
                    m.temp,
                    m.humidity,
                    m.uptime
                ])?;
            }
            t.execute("DELETE FROM mesh_telemetry WHERE at_ms < ?1", [cutoff(now)])?;
            Ok(())
        })
    }

    /// Telemetry reports since `since`, oldest first.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn mesh_telemetry(&self, since: UtcMs) -> Result<Vec<MeshTelemetryReading>> {
        self.read(|c| {
            let mut st = c.prepare_cached(
                "SELECT network, node, at_ms, battery, voltage, ch_util, air_util, temp, humidity, uptime \
                 FROM mesh_telemetry WHERE at_ms >= ?1 ORDER BY at_ms, network, node",
            )?;
            let mut rows = st.query([since.as_millis()])?;
            let mut out = Vec::new();
            while let Some(r) = rows.next()? {
                let net: String = r.get(0)?;
                out.push(MeshTelemetryReading {
                    network: network(&net)?,
                    node: r.get(1)?,
                    at: UtcMs::from_millis(r.get(2)?),
                    telemetry: telemetry_from_row(r, 3)?,
                });
            }
            Ok(out)
        })
    }

    /// Stores positions and drops those older than 30 days.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn save_mesh_positions(&self, positions: &[MeshPosition], now: UtcMs) -> Result<()> {
        let positions = positions.to_vec();
        self.write(move |t| {
            for p in &positions {
                t.prepare_cached(
                    "INSERT OR REPLACE INTO mesh_positions (network, node, at_ms, lat, lon) VALUES (?1, ?2, ?3, ?4, ?5)",
                )?
                .execute(params![p.network.as_str(), p.node, p.at.as_millis(), p.lat, p.lon])?;
            }
            t.execute("DELETE FROM mesh_positions WHERE at_ms < ?1", [cutoff(now)])?;
            Ok(())
        })
    }

    /// Positions since `since`, oldest first (at most 50000).
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn mesh_positions(&self, since: UtcMs) -> Result<Vec<MeshPosition>> {
        self.read(|c| {
            let mut st = c.prepare_cached(
                "SELECT network, node, at_ms, lat, lon FROM mesh_positions WHERE at_ms >= ?1 \
                 ORDER BY at_ms, network, node LIMIT 50000",
            )?;
            let mut rows = st.query([since.as_millis()])?;
            let mut out = Vec::new();
            while let Some(r) = rows.next()? {
                let net: String = r.get(0)?;
                out.push(MeshPosition {
                    network: network(&net)?,
                    node: r.get(1)?,
                    at: UtcMs::from_millis(r.get(2)?),
                    lat: r.get(3)?,
                    lon: r.get(4)?,
                });
            }
            Ok(out)
        })
    }

    /// Adds hits and traffic (traffic for a stored minute is summed in) and drops rows older
    /// than 30 days.
    ///
    /// # Errors
    /// [`Error::Sql`].
    pub fn save_mesh_activity(
        &self,
        hits: &[MeshHit],
        traffic: &[MeshTraffic],
        now: UtcMs,
    ) -> Result<()> {
        if hits.is_empty() && traffic.is_empty() {
            return Ok(());
        }
        let (hits, traffic) = (hits.to_vec(), traffic.to_vec());
        self.write(move |t| {
            for h in &hits {
                t.prepare_cached(
                    "INSERT OR IGNORE INTO mesh_hits (network, node, at_ms) VALUES (?1, ?2, ?3)",
                )?
                .execute(params![h.network.as_str(), h.node, h.at.as_millis()])?;
            }
            traffic.iter().try_for_each(|x| add_traffic(t, x))?;
            t.execute("DELETE FROM mesh_hits WHERE at_ms < ?1", [cutoff(now)])?;
            t.execute("DELETE FROM mesh_signal WHERE at_ms < ?1", [cutoff(now)])?;
            Ok(())
        })
    }

    /// Every minute a node was heard since `since`.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn mesh_hit_times(&self, since: UtcMs) -> Result<Vec<MeshHit>> {
        self.read(|c| hits_since(c, since, None))
    }

    /// Per network, the nodes heard in each `[bounds[i], bounds[i + 1])`; with `node`, the
    /// minutes that node was heard instead.
    ///
    /// # Errors
    /// [`Error::Invalid`] for bounds not strictly increasing; [`Error::Sql`], [`Error::Corrupt`].
    pub fn mesh_hour_buckets(
        &self,
        bounds: &[UtcMs],
        node: Option<(MeshNetwork, &str)>,
    ) -> Result<Vec<(MeshNetwork, Vec<u64>)>> {
        check_bounds(bounds)?;
        let (Some(first), Some(last)) = (bounds.first(), bounds.last()) else {
            return Ok(Vec::new());
        };
        let hits = self.read(|c| hits_since(c, *first, Some(*last)))?;
        let width = bounds.len() - 1;
        let mut out: BTreeMap<&str, (MeshNetwork, Vec<u64>)> = BTreeMap::new();
        let mut seen = HashSet::new();
        for h in &hits {
            if node.is_some_and(|(n, id)| n != h.network || id != h.node) {
                continue;
            }
            let Some(i) = bucket_of(bounds, h.at) else {
                continue;
            };
            if node.is_none() && !seen.insert((h.network, h.node.as_str(), i)) {
                continue;
            }
            let row = out
                .entry(h.network.as_str())
                .or_insert_with(|| (h.network, vec![0; width]));
            if let Some(slot) = row.1.get_mut(i) {
                *slot += 1;
            }
        }
        Ok(out.into_values().collect())
    }

    /// Hits, traffic and messages since `since`, oldest first.
    ///
    /// # Errors
    /// [`Error::Sql`], [`Error::Corrupt`].
    pub fn mesh_activity(&self, since: UtcMs) -> Result<MeshActivity> {
        self.read(|c| {
            Ok(MeshActivity {
                hits: hits_since(c, since, None)?,
                traffic: traffic_since(c, since)?,
                messages: messages(
                    c,
                    "WHERE received_ms >= ? ORDER BY received_ms, id",
                    &[Value::Integer(since.as_millis())],
                )?,
            })
        })
    }
}
