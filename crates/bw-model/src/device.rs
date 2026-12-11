//! A device as the store keeps it (v1 schema, plan §5).

use serde::{Deserialize, Serialize};

use crate::{Confidence, UtcMs};

/// Advertisements counted as malformed before a device is said to send them.
pub const MALFORMED_MIN_HITS: u64 = 3;
/// ... and the least share of its sightings they must make up.
pub const MALFORMED_MIN_SHARE: f64 = 0.2;
/// The service-UUID tag the ESP32 scanner puts on a malformed advertisement.
pub const MALFORMED_TAG: &str = "ble-sig:malformed";

/// Whether a device keeps sending malformed advertisements (one broken packet never counts).
#[must_use]
pub fn malformed_is_repeated(hits: u64, sightings: u64) -> bool {
    #[expect(clippy::cast_precision_loss, reason = "counts far below 2^52")]
    let share = MALFORMED_MIN_SHARE * sightings.max(1) as f64;
    #[expect(clippy::cast_precision_loss, reason = "counts far below 2^52")]
    let hits_f = hits as f64;
    hits >= MALFORMED_MIN_HITS && hits_f >= share
}

/// The radio (or radios) a device was heard on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Radio {
    /// Bluetooth Low Energy.
    Ble,
    /// Bluetooth Classic (BR/EDR).
    Classic,
    /// Both Bluetooth transports.
    Both,
    /// Wi-Fi.
    Wifi,
    /// The local network (mDNS).
    Lan,
    /// Sub-GHz (`rtl_433`).
    Rf,
    /// LoRa.
    Lora,
}

impl Radio {
    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ble => "ble",
            Self::Classic => "classic",
            Self::Both => "both",
            Self::Wifi => "wifi",
            Self::Lan => "lan",
            Self::Rf => "rf",
            Self::Lora => "lora",
        }
    }

    /// Parses a stored name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "ble" => Self::Ble,
            "classic" => Self::Classic,
            "both" => Self::Both,
            "wifi" => Self::Wifi,
            "lan" => Self::Lan,
            "rf" => Self::Rf,
            "lora" => Self::Lora,
            _ => return None,
        })
    }
}

/// How a device was linked to an identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkMethod {
    /// An Identity Resolving Key resolved the address: a proof.
    Irk,
    /// The same advertised name on a rotated address.
    Name,
    /// The same advertisement shape on a rotated address.
    Fingerprint,
}

impl LinkMethod {
    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Irk => "irk",
            Self::Name => "name",
            Self::Fingerprint => "fingerprint",
        }
    }

    /// Parses a stored name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "irk" => Self::Irk,
            "name" => Self::Name,
            "fingerprint" => Self::Fingerprint,
            _ => return None,
        })
    }
}

/// Kinds of live state an advertisement carries (overwritten on every sighting).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveKind {
    /// Apple Nearby Info.
    AppleActivity,
    /// Samsung VD power state.
    SamsungStatus,
    /// Fast Pair battery levels.
    FastpairBattery,
    /// Remote ID.
    Drone,
    /// Sub-GHz sensor reading.
    Rf,
    /// DULT state.
    Dult,
    /// Decoded advertisement blocks.
    Adv,
}

impl LiveKind {
    /// Every kind, in a stable order.
    pub const ALL: [Self; 7] = [
        Self::AppleActivity,
        Self::SamsungStatus,
        Self::FastpairBattery,
        Self::Drone,
        Self::Rf,
        Self::Dult,
        Self::Adv,
    ];

    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AppleActivity => "apple_activity",
            Self::SamsungStatus => "samsung_status",
            Self::FastpairBattery => "fastpair_battery",
            Self::Drone => "drone",
            Self::Rf => "rf",
            Self::Dult => "dult",
            Self::Adv => "adv",
        }
    }

    /// Parses a stored name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// One piece of live state and when it was heard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveState {
    /// What it is.
    pub kind: LiveKind,
    /// The decoded value, as JSON.
    pub value: serde_json::Value,
    /// When it was last heard.
    pub at: UtcMs,
}

/// Per-device notification override.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotifyMode {
    /// Never notify.
    Off,
    /// Always notify.
    Always,
    /// Notify until the expiry time.
    Temp,
}

impl NotifyMode {
    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Always => "always",
            Self::Temp => "temp",
        }
    }

    /// Parses a stored name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "off" => Self::Off,
            "always" => Self::Always,
            "temp" => Self::Temp,
            _ => return None,
        })
    }
}

/// A device row with its live state and identity totals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[expect(clippy::struct_excessive_bools, reason = "independent operator flags")]
pub struct Device {
    /// Row id.
    pub id: i64,
    /// Address (MAC, or a radio-specific key).
    pub address: String,
    /// Radio.
    pub radio: Radio,
    /// Vendor.
    pub vendor: Option<String>,
    /// Name (advertised, decoded or set by hand).
    pub friendly_name: Option<String>,
    /// Type set by hand; wins over `auto_type`.
    pub device_type: Option<String>,
    /// Classifier type.
    pub auto_type: Option<String>,
    /// Classifier confidence.
    pub auto_confidence: Option<Confidence>,
    /// Confidence set by hand.
    pub manual_confidence: Option<Confidence>,
    /// Hidden from lists.
    pub ignored: bool,
    /// A device of interest.
    pub watched: bool,
    /// First heard.
    pub first_seen: Option<UtcMs>,
    /// Last heard.
    pub last_seen: Option<UtcMs>,
    /// Sightings recorded.
    pub total_sightings: u64,
    /// Service UUIDs, first heard first (plus [`MALFORMED_TAG`] for a device that keeps
    /// sending malformed advertisements).
    pub service_uuids: Vec<String>,
    /// Bluetooth Classic device class.
    pub device_class: Option<u32>,
    /// Manufacturer data: company ID and the latest payload, first heard first.
    pub manufacturer_data: Vec<(u16, Vec<u8>)>,
    /// Service data: UUID and the latest payload, first heard first.
    pub service_data: Vec<(String, Vec<u8>)>,
    /// GAP appearance.
    pub appearance: Option<u32>,
    /// Last time this address advertised another name than the stored one.
    pub name_conflict_at: Option<UtcMs>,
    /// That other name.
    pub name_conflict_name: Option<String>,
    /// Malformed advertisements heard.
    pub malformed_hits: u64,
    /// Group (category).
    pub group_id: Option<i64>,
    /// Operator notes.
    pub notes: Option<String>,
    /// The new-device notification was sent.
    pub new_device_notified: bool,
    /// Arrival notification override.
    pub notify_arrive: Option<NotifyMode>,
    /// When a temporary arrival override ends.
    pub notify_arrive_expires: Option<UtcMs>,
    /// Departure notification override.
    pub notify_depart: Option<NotifyMode>,
    /// When a temporary departure override ends.
    pub notify_depart_expires: Option<UtcMs>,
    /// Identity linking rotated addresses.
    pub identity_id: Option<i64>,
    /// How `identity_id` was set (`None`: by hand).
    pub identity_link_method: Option<LinkMethod>,
    /// A locally administered (randomized) address.
    pub randomized: bool,
    /// Live state, by kind.
    pub live: Vec<LiveState>,
    /// Addresses in the identity.
    pub identity_mac_count: Option<u64>,
    /// Sightings across the identity.
    pub identity_total_sightings: Option<u64>,
    /// First heard across the identity.
    pub identity_first_seen: Option<UtcMs>,
}

/// One time an address was heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sighting {
    /// When.
    pub at: UtcMs,
    /// Signal strength, if known.
    pub rssi: Option<i64>,
}

/// Sightings that fell in one time bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SightingBucket {
    /// How many.
    pub count: u64,
    /// Mean RSSI of those with one, rounded half to even.
    pub avg_rssi: Option<i64>,
    /// Weakest RSSI.
    pub min_rssi: Option<i64>,
    /// Strongest RSSI.
    pub max_rssi: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for r in [
            Radio::Ble,
            Radio::Classic,
            Radio::Both,
            Radio::Wifi,
            Radio::Lan,
            Radio::Rf,
            Radio::Lora,
        ] {
            assert_eq!(Radio::parse(r.as_str()), Some(r));
        }
        for m in [LinkMethod::Irk, LinkMethod::Name, LinkMethod::Fingerprint] {
            assert_eq!(LinkMethod::parse(m.as_str()), Some(m));
        }
        for k in LiveKind::ALL {
            assert_eq!(LiveKind::parse(k.as_str()), Some(k));
        }
        for n in [NotifyMode::Off, NotifyMode::Always, NotifyMode::Temp] {
            assert_eq!(NotifyMode::parse(n.as_str()), Some(n));
        }
        assert_eq!(Radio::parse("zigbee"), None);
    }

    #[test]
    fn malformed_threshold() {
        assert!(!malformed_is_repeated(2, 0));
        assert!(malformed_is_repeated(3, 15));
        assert!(!malformed_is_repeated(3, 16));
    }
}
