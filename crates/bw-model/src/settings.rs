//! Operator settings and device groups.

use serde::{Deserialize, Serialize};

use crate::Confidence;

/// A device group: a category, or a subcategory of one (one level of nesting).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceGroup {
    /// Row id.
    pub id: i64,
    /// Name (unique).
    pub name: String,
    /// Display colour (`#rrggbb`).
    pub color: String,
    /// Display icon.
    pub icon: String,
    /// The category this is a subcategory of.
    pub parent_id: Option<i64>,
}

/// Default group colour.
pub const DEFAULT_GROUP_COLOR: &str = "#3b82f6";
/// Default group icon.
pub const DEFAULT_GROUP_ICON: &str = "📁";

/// Alert, notification and housekeeping settings, with 2.1's defaults. Credentials (the
/// ntfy token, the `WiGLE` token, the login) are secrets, kept apart (plan §11 S6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent operator switches"
)]
pub struct Settings {
    /// ntfy topic.
    pub ntfy_topic: Option<String>,
    /// Send ntfy notifications.
    pub ntfy_enabled: bool,
    /// ntfy server (`None`: the built-in default).
    pub ntfy_server: Option<String>,
    /// Notify about new devices.
    pub notify_new_device: bool,
    /// Device types that alert whenever heard.
    pub type_alert_types: Vec<String>,
    /// Notify when a watched device returns.
    pub notify_watched_return: bool,
    /// Notify when a watched device leaves.
    pub notify_watched_leave: bool,
    /// Notify when a watched device's signal climbs fast.
    pub notify_watched_approach: bool,
    /// Minutes unheard before a watched device has left.
    pub watched_absence_minutes: u32,
    /// Minutes of absence before a return notifies.
    pub watched_return_minutes: u32,
    /// Minutes a new device must stay before it notifies (0: at once).
    pub new_device_threshold_minutes: u32,
    /// Heartbeat URL (`None`: off).
    pub heartbeat_url: Option<String>,
    /// Heartbeat interval, seconds.
    pub heartbeat_interval: u32,
    /// Prune devices unheard this many days (0: off).
    pub prune_days: u32,
    /// ... with fewer sightings than this (0: by age only).
    pub prune_min_sightings: u32,
    /// Forget unmarked devices unheard this many days (0: never).
    pub device_retention_days: u32,
    /// Web port (`None`: the command-line default).
    pub web_port: Option<u16>,
    /// Alert on a flood of pairing-popup advertisements.
    pub ble_spam_alert_enabled: bool,
    /// Advertisements in the window that make a flood.
    pub ble_spam_threshold: u32,
    /// Flood window, seconds.
    pub ble_spam_window_seconds: u32,
    /// Alert on a tracker that follows.
    pub tracker_follow_alert_enabled: bool,
    /// Alert on drones.
    pub drone_alert_enabled: bool,
    /// Least classifier confidence a type alert needs.
    pub min_alert_confidence: Confidence,
    /// Names to watch for (prefix, or a `*`/`?` pattern; case ignored), one per entry.
    pub watch_names: Vec<String>,
    /// Sightings before a tracker counts as following.
    pub tracker_follow_min_sightings: u32,
    /// Minutes a tracker must stay before it counts as following.
    pub tracker_follow_min_minutes: u32,
    /// A longer gap (minutes) starts the span over.
    pub tracker_follow_max_gap_minutes: u32,
    /// Trusted Wi-Fi network names, one per entry.
    pub trusted_ssids: Vec<String>,
    /// Days trusted access points are learned for.
    pub trusted_learn_days: u32,
    /// Alert when a band's noise floor stays high.
    pub rf_jam_alert_enabled: bool,
    /// dB over normal that counts as high.
    pub rf_jam_threshold_db: u32,
    /// Minutes it must stay high.
    pub rf_jam_minutes: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ntfy_topic: None,
            ntfy_enabled: false,
            ntfy_server: None,
            notify_new_device: false,
            type_alert_types: vec!["flipper".to_owned(), "attack".to_owned()],
            notify_watched_return: true,
            notify_watched_leave: true,
            notify_watched_approach: false,
            watched_absence_minutes: 30,
            watched_return_minutes: 5,
            new_device_threshold_minutes: 0,
            heartbeat_url: None,
            heartbeat_interval: 300,
            prune_days: 0,
            prune_min_sightings: 0,
            device_retention_days: 0,
            web_port: None,
            ble_spam_alert_enabled: true,
            ble_spam_threshold: 40,
            ble_spam_window_seconds: 15,
            tracker_follow_alert_enabled: true,
            drone_alert_enabled: true,
            min_alert_confidence: Confidence::Low,
            watch_names: Vec::new(),
            tracker_follow_min_sightings: 30,
            tracker_follow_min_minutes: 20,
            tracker_follow_max_gap_minutes: 20,
            trusted_ssids: Vec::new(),
            trusted_learn_days: 3,
            rf_jam_alert_enabled: true,
            rf_jam_threshold_db: 10,
            rf_jam_minutes: 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_take_defaults_and_unknown_ones_are_refused() -> Result<(), serde_json::Error>
    {
        let s: Settings = serde_json::from_str(r#"{"prune_days": 7}"#)?;
        assert_eq!(
            s,
            Settings {
                prune_days: 7,
                ..Settings::default()
            }
        );
        assert!(serde_json::from_str::<Settings>(r#"{"ntfy_token": "x"}"#).is_err());
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s)?)?;
        assert_eq!(back, s);
        Ok(())
    }
}
