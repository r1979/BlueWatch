//! 2.1's `settings` rows (string key, string value) to the v1 settings, secrets and the
//! carried-over rest.
//!
//! The typed settings follow 2.1's getters (`get_settings`, `get_mesh_settings`,
//! `get_rtl433_settings`, `get_rtl433_meters`), except that a value 2.1 would crash on (a
//! number that does not parse) takes the default and is reported. Credentials become
//! secrets; login settings are dropped (plan §5: passwords are not imported). Keys the v1
//! settings have no home for yet are kept verbatim under [`LEGACY_SETTINGS_KEY`] for the
//! phases that own them.

use std::collections::BTreeMap;

use bw_model::{Confidence, MeshSettings, MeterRegion, RfSettings, Settings};

/// Settings key holding 2.1 settings no v1 setting covers yet, as a JSON object of strings.
pub const LEGACY_SETTINGS_KEY: &str = "legacy_v21";

/// 2.1 keys whose value becomes a secret of the same name.
const SECRET_KEYS: &[&str] = &[
    "ntfy_token",
    "wigle_api_name",
    "wigle_api_token",
    "site_token_hash",
];

/// 2.1 keys not carried over: the login (plan §5) and 2.1's own bookkeeping.
const DROPPED_KEYS: &[&str] = &[
    "auth_enabled",
    "auth_username",
    "auth_password_hash",
    "classifier_version",
    "hourly_seen_backfill",
    "hourly_seen_backfill_days",
    "rf_hits_backfill",
    "rf_readings_backfill",
];

/// Keys read into the typed settings.
const TYPED_KEYS: &[&str] = &[
    "ntfy_topic",
    "ntfy_enabled",
    "ntfy_server",
    "notify_new_device",
    "type_alert_types",
    "notify_watched_return",
    "notify_watched_leave",
    "notify_watched_approach",
    "watched_absence_minutes",
    "watched_return_minutes",
    "new_device_threshold_minutes",
    "heartbeat_url",
    "heartbeat_interval",
    "prune_days",
    "prune_min_sightings",
    "device_retention_days",
    "web_port",
    "ble_spam_alert_enabled",
    "ble_spam_threshold",
    "ble_spam_window_seconds",
    "tracker_follow_alert_enabled",
    "drone_alert_enabled",
    "min_alert_confidence",
    "watch_names",
    "tracker_follow_min_sightings",
    "tracker_follow_min_minutes",
    "tracker_follow_max_gap_minutes",
    "trusted_ssids",
    "trusted_learn_days",
    "rf_jam_alert_enabled",
    "rf_jam_threshold_db",
    "rf_jam_minutes",
    "mesh_meshtastic",
    "mesh_meshcore",
    "mesh_keep_days",
    "mesh_sniffers",
    "mesh_hashtags",
    "rtl433_enabled",
    "rtl433_frequencies",
    "rtl433_meters",
];

/// The 2.1 `mesh_config` field that is a secret (the TCP transmit key).
const MESH_TX_KEY: &str = "tx_key";
/// Secret name of the mesh transmit key.
pub const MESH_TX_KEY_SECRET: &str = "mesh_tx_key";

/// Everything the 2.1 settings become.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ImportedSettings {
    /// Alert, notification and housekeeping settings.
    pub(crate) settings: Settings,
    /// Mesh settings.
    pub(crate) mesh: MeshSettings,
    /// Sub-GHz settings.
    pub(crate) rf: RfSettings,
    /// Secrets by name.
    pub(crate) secrets: Vec<(String, String)>,
    /// Settings with no v1 home yet, verbatim.
    pub(crate) legacy: BTreeMap<String, String>,
    /// Keys left out on purpose.
    pub(crate) dropped: Vec<String>,
    /// Keys whose value did not parse and took the default.
    pub(crate) invalid: Vec<String>,
}

struct Reader<'a> {
    kv: &'a BTreeMap<String, Option<String>>,
    invalid: Vec<String>,
}

impl Reader<'_> {
    /// The stored value, `None` for a missing key or a NULL value.
    fn get(&self, key: &str) -> Option<&str> {
        self.kv.get(key).and_then(Option::as_deref)
    }

    /// `"1"` is true; a missing key is `default`.
    fn flag(&self, key: &str, default: bool) -> bool {
        self.get(key).map_or(default, |v| v == "1")
    }

    /// Python's `int()`: surrounding white space allowed, a sign allowed.
    fn int(&mut self, key: &str, default: i64) -> i64 {
        match self.get(key) {
            None => default,
            Some(v) => {
                let t = v.trim();
                let t = t.strip_prefix('+').unwrap_or(t);
                match t.replace('_', "").parse::<i64>() {
                    Ok(n) if !t.starts_with('_') && !t.ends_with('_') && !t.contains("__") => n,
                    _ => {
                        self.invalid.push(key.to_owned());
                        default
                    }
                }
            }
        }
    }

    /// A count: negative values become 0 (2.1 would keep them, but none means anything).
    fn count(&mut self, key: &str, default: u32) -> u32 {
        let n = self.int(key, i64::from(default));
        u32::try_from(n.max(0)).unwrap_or(u32::MAX)
    }

    /// Text where empty means unset.
    fn text(&self, key: &str) -> Option<String> {
        self.get(key).filter(|v| !v.is_empty()).map(str::to_owned)
    }

    /// One entry per non-blank line, trimmed.
    fn lines(&self, key: &str) -> Vec<String> {
        self.get(key)
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

fn typed(r: &mut Reader<'_>) -> Settings {
    let d = Settings::default();
    let web_port = if r.get("web_port").is_some_and(|v| !v.is_empty()) {
        let n = r.int("web_port", -1);
        let p = u16::try_from(n).ok().filter(|p| *p > 0);
        if p.is_none() && !r.invalid.iter().any(|k| k == "web_port") {
            r.invalid.push("web_port".to_owned());
        }
        p
    } else {
        None
    };
    let min_alert_confidence = match r.get("min_alert_confidence").filter(|v| !v.is_empty()) {
        None => Confidence::Low,
        Some(v) => Confidence::parse(v).unwrap_or_else(|| {
            r.invalid.push("min_alert_confidence".to_owned());
            Confidence::Low
        }),
    };
    Settings {
        ntfy_topic: r.text("ntfy_topic"),
        ntfy_enabled: r.flag("ntfy_enabled", false),
        ntfy_server: r.text("ntfy_server"),
        notify_new_device: r.flag("notify_new_device", false),
        type_alert_types: match r.kv.get("type_alert_types") {
            None => d.type_alert_types,
            Some(v) => v
                .as_deref()
                .unwrap_or_default()
                .split(',')
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .collect(),
        },
        notify_watched_return: r.flag("notify_watched_return", true),
        notify_watched_leave: r.flag("notify_watched_leave", true),
        notify_watched_approach: r.flag("notify_watched_approach", false),
        watched_absence_minutes: r.count("watched_absence_minutes", d.watched_absence_minutes),
        watched_return_minutes: r.count("watched_return_minutes", d.watched_return_minutes),
        new_device_threshold_minutes: r.count(
            "new_device_threshold_minutes",
            d.new_device_threshold_minutes,
        ),
        heartbeat_url: r.text("heartbeat_url"),
        heartbeat_interval: r.count("heartbeat_interval", d.heartbeat_interval),
        prune_days: r.count("prune_days", d.prune_days),
        prune_min_sightings: r.count("prune_min_sightings", d.prune_min_sightings),
        device_retention_days: r.count("device_retention_days", d.device_retention_days),
        web_port,
        ble_spam_alert_enabled: r.flag("ble_spam_alert_enabled", true),
        ble_spam_threshold: r.count("ble_spam_threshold", d.ble_spam_threshold),
        ble_spam_window_seconds: r.count("ble_spam_window_seconds", d.ble_spam_window_seconds),
        tracker_follow_alert_enabled: r.flag("tracker_follow_alert_enabled", true),
        drone_alert_enabled: r.flag("drone_alert_enabled", true),
        min_alert_confidence,
        watch_names: r.lines("watch_names"),
        tracker_follow_min_sightings: r.count(
            "tracker_follow_min_sightings",
            d.tracker_follow_min_sightings,
        ),
        tracker_follow_min_minutes: r
            .count("tracker_follow_min_minutes", d.tracker_follow_min_minutes),
        tracker_follow_max_gap_minutes: r.count(
            "tracker_follow_max_gap_minutes",
            d.tracker_follow_max_gap_minutes,
        ),
        trusted_ssids: r.lines("trusted_ssids"),
        trusted_learn_days: r.count("trusted_learn_days", d.trusted_learn_days),
        rf_jam_alert_enabled: r.flag("rf_jam_alert_enabled", true),
        rf_jam_threshold_db: r.count("rf_jam_threshold_db", d.rf_jam_threshold_db),
        rf_jam_minutes: r.count("rf_jam_minutes", d.rf_jam_minutes),
    }
}

fn mesh(r: &mut Reader<'_>) -> MeshSettings {
    let d = MeshSettings::default();
    // 2.1 catches a bad number here and falls back silently; it is still reported.
    let keep = r.int("mesh_keep_days", i64::from(d.keep_days));
    MeshSettings {
        meshtastic: r.get("mesh_meshtastic").unwrap_or_default().to_owned(),
        meshcore: r.get("mesh_meshcore").unwrap_or_default().to_owned(),
        keep_days: u32::try_from(keep.max(0)).unwrap_or(u32::MAX),
        sniffers: r
            .get("mesh_sniffers")
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(str::to_owned)
            .collect(),
        hashtags: r
            .get("mesh_hashtags")
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_owned)
            .collect(),
    }
    .normalized()
}

fn rf(r: &Reader<'_>) -> RfSettings {
    RfSettings {
        enabled: r.get("rtl433_enabled").unwrap_or("1") == "1",
        frequencies: r.get("rtl433_frequencies").unwrap_or_default().to_owned(),
        meters: r
            .get("rtl433_meters")
            .and_then(MeterRegion::parse)
            .unwrap_or_default(),
    }
    .normalized()
}

/// Splits 2.1's `settings` rows.
#[must_use]
pub(crate) fn convert(kv: &BTreeMap<String, Option<String>>) -> ImportedSettings {
    let mut r = Reader {
        kv,
        invalid: Vec::new(),
    };
    let settings = typed(&mut r);
    let mesh = mesh(&mut r);
    let rf = rf(&r);
    let mut out = ImportedSettings {
        settings,
        mesh,
        rf,
        invalid: std::mem::take(&mut r.invalid),
        ..ImportedSettings::default()
    };
    for (k, v) in kv {
        let key = k.as_str();
        if TYPED_KEYS.contains(&key) {
            continue;
        }
        if DROPPED_KEYS.contains(&key) {
            out.dropped.push(k.clone());
        } else if SECRET_KEYS.contains(&key) {
            if let Some(v) = v.as_deref().filter(|v| !v.is_empty()) {
                out.secrets.push((k.clone(), v.to_owned()));
            }
        } else if key == "mesh_config" {
            out.legacy
                .insert(k.clone(), mesh_config(v.as_deref(), &mut out.secrets));
        } else if let Some(v) = v {
            out.legacy.insert(k.clone(), v.clone());
        }
    }
    out
}

/// 2.1's `mesh_config` JSON without its transmit key, which becomes a secret.
fn mesh_config(v: Option<&str>, secrets: &mut Vec<(String, String)>) -> String {
    let raw = v.unwrap_or_default();
    let Ok(serde_json::Value::Object(mut cfg)) = serde_json::from_str(raw) else {
        return raw.to_owned();
    };
    if let Some(serde_json::Value::String(key)) = cfg.remove(MESH_TX_KEY)
        && !key.is_empty()
    {
        secrets.push((MESH_TX_KEY_SECRET.to_owned(), key));
    }
    serde_json::Value::Object(cfg).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kv(pairs: &[(&str, Option<&str>)]) -> BTreeMap<String, Option<String>> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.map(str::to_owned)))
            .collect()
    }

    #[test]
    fn empty_source_gives_defaults() {
        let s = convert(&BTreeMap::new());
        assert_eq!(s.settings, Settings::default());
        assert_eq!(s.mesh, MeshSettings::default());
        assert_eq!(s.rf, RfSettings::default());
        assert!(s.secrets.is_empty() && s.legacy.is_empty() && s.invalid.is_empty());
    }

    #[test]
    fn splits_secrets_legacy_and_dropped() {
        let s = convert(&kv(&[
            ("ntfy_token", Some("tk")),
            ("wigle_api_token", Some("")),
            ("auth_password_hash", Some("x")),
            ("sites", Some("[]")),
            ("nothing", None),
            ("mesh_config", Some(r#"{"region":"EU","tx_key":"abc"}"#)),
            ("prune_days", Some(" +7 ")),
            ("watched_absence_minutes", Some("-3")),
            ("heartbeat_interval", Some("1.5")),
            ("web_port", Some("70000")),
            ("min_alert_confidence", Some("huge")),
            ("watch_names", Some(" veh \n\n x*\n")),
        ]));
        assert_eq!(
            s.secrets,
            vec![
                ("mesh_tx_key".to_owned(), "abc".to_owned()),
                ("ntfy_token".to_owned(), "tk".to_owned())
            ]
        );
        assert_eq!(s.legacy.get("sites").map(String::as_str), Some("[]"));
        assert_eq!(
            s.legacy.get("mesh_config").map(String::as_str),
            Some(r#"{"region":"EU"}"#)
        );
        assert!(!s.legacy.contains_key("nothing"));
        assert_eq!(s.dropped, vec!["auth_password_hash".to_owned()]);
        assert_eq!(s.settings.prune_days, 7);
        assert_eq!(s.settings.watched_absence_minutes, 0);
        assert_eq!(s.settings.heartbeat_interval, 300);
        assert_eq!(s.settings.web_port, None);
        assert_eq!(s.settings.watch_names, vec!["veh", "x*"]);
        assert_eq!(
            s.invalid,
            vec!["web_port", "min_alert_confidence", "heartbeat_interval"]
        );
    }

    #[test]
    fn unparsable_mesh_config_is_kept_verbatim() {
        let s = convert(&kv(&[("mesh_config", Some("{oops"))]));
        assert_eq!(
            s.legacy.get("mesh_config").map(String::as_str),
            Some("{oops")
        );
    }
}
