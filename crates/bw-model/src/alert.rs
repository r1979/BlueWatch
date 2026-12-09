//! Sticky dashboard alerts and crowd counts.

use serde::{Deserialize, Serialize};

use crate::UtcMs;

/// Why a device alerted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlertReason {
    /// Of an alert type (drone, Flipper, camera ...).
    Type,
    /// On the watchlist.
    Watched,
}

impl AlertReason {
    /// The stored string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Type => "type",
            Self::Watched => "watched",
        }
    }

    /// Parses a stored string.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "type" => Some(Self::Type),
            "watched" => Some(Self::Watched),
            _ => None,
        }
    }
}

/// A dashboard alert: stays until dismissed; the device returning after a gap opens a new one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeAlert {
    /// Row id.
    pub id: i64,
    /// Device address (the alert outlives a forgotten device).
    pub address: String,
    /// The device's type when the alert opened.
    pub alerted_type: Option<String>,
    /// The device's type now (manual, automatic, else the one alerted on).
    pub current_type: Option<String>,
    /// Why it alerted.
    pub reason: AlertReason,
    /// When the device was first seen for this alert.
    pub first: UtcMs,
    /// When it was last seen for this alert.
    pub last: UtcMs,
    /// When it was dismissed.
    pub dismissed: Option<UtcMs>,
    /// The device's name, if it is still stored.
    pub friendly_name: Option<String>,
    /// The device's vendor, if it is still stored.
    pub vendor: Option<String>,
    /// The device is on the watchlist (`None`: no longer stored).
    pub watched: Option<bool>,
}

/// One crowd-estimate bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CrowdCounts {
    /// Estimated people.
    pub people: u64,
    /// Distinct devices.
    pub devices: u64,
    /// Distinct addresses.
    pub addresses: u64,
}

/// One sighting fed to the crowd estimate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrowdRow {
    /// Device address.
    pub address: String,
    /// When.
    pub at: UtcMs,
    /// Signal strength.
    pub rssi: Option<i64>,
    /// Device type (manual, automatic, else `unknown`).
    pub device_type: String,
}
