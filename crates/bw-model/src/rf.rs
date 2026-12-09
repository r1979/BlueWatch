//! Sub-GHz (`rtl_433` and band monitor) records and settings.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::UtcMs;

/// 2.1's default hop list.
pub const RF_DEFAULT_FREQUENCIES: &str = "433.92M,868.3M";

/// Utility-meter decoding region for `rtl_433`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MeterRegion {
    /// No meter protocols.
    #[default]
    Off,
    /// European meters.
    Eu,
    /// North American meters.
    Na,
}

impl MeterRegion {
    /// Parses 2.1's stored value; anything else is `None`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "off" => Some(Self::Off),
            "eu" => Some(Self::Eu),
            "na" => Some(Self::Na),
            _ => None,
        }
    }

    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Eu => "eu",
            Self::Na => "na",
        }
    }
}

/// Sub-GHz discovery settings (2.1 `rtl433_enabled`, `rtl433_frequencies`, `rtl433_meters`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RfSettings {
    /// Whether `rtl_433` runs (only does anything with the binary and a dongle present).
    pub enabled: bool,
    /// Comma-separated hop list.
    pub frequencies: String,
    /// Utility-meter region.
    pub meters: MeterRegion,
}

impl Default for RfSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            frequencies: RF_DEFAULT_FREQUENCIES.to_owned(),
            meters: MeterRegion::Off,
        }
    }
}

impl RfSettings {
    /// 2.1's rule: an empty hop list means the default one.
    #[must_use]
    pub fn normalized(&self) -> Self {
        let mut s = self.clone();
        if s.frequencies.is_empty() {
            RF_DEFAULT_FREQUENCIES.clone_into(&mut s.frequencies);
        }
        s
    }
}

/// One raw `rtl_433` decode in the firehose log.
#[derive(Debug, Clone, PartialEq)]
pub struct RfLogEntry {
    /// Row id (newest is highest).
    pub id: i64,
    /// When it was heard.
    pub at: UtcMs,
    /// `rtl_433` model name.
    pub model: Option<String>,
    /// Device key.
    pub device_key: Option<String>,
    /// Signal, dB.
    pub rssi: Option<f64>,
    /// The decoded JSON line.
    pub raw: serde_json::Value,
}

/// One finished band-monitor bucket for one frequency.
#[derive(Debug, Clone, PartialEq)]
pub struct RfBandRow {
    /// Frequency label.
    pub freq: String,
    /// Bucket start.
    pub start: UtcMs,
    /// Mean noise floor.
    pub avg: Option<f64>,
    /// Highest level.
    pub max: Option<f64>,
    /// Samples.
    pub n: u64,
    /// `rtl_433` decodes in the bucket.
    pub decodes: u64,
}

/// A period where a band's noise floor stayed far above normal.
#[derive(Debug, Clone, PartialEq)]
pub struct RfBandEvent {
    /// Frequency label; `a + b` for broadband events.
    pub freq: String,
    /// Start.
    pub started: UtcMs,
    /// End, if over.
    pub ended: Option<UtcMs>,
    /// Normal level.
    pub baseline: Option<f64>,
    /// Highest level.
    pub peak: Option<f64>,
}

impl RfBandEvent {
    /// Peak above baseline, to 0.1 dB.
    #[must_use]
    pub fn delta(&self) -> Option<f64> {
        match (self.peak, self.baseline) {
            (Some(p), Some(b)) => Some(((p - b) * 10.0).round() / 10.0),
            _ => None,
        }
    }

    /// Whether the event spans several bands.
    #[must_use]
    pub fn is_broadband(&self) -> bool {
        self.freq.contains(" + ")
    }
}

/// Sensor values of a climate reading, by name.
pub type RfValues = BTreeMap<String, f64>;

/// One climate reading (newest per sensor per 5-minute bucket).
#[derive(Debug, Clone, PartialEq)]
pub struct RfReading {
    /// Sensor key.
    pub device_key: String,
    /// Bucket start.
    pub at: UtcMs,
    /// Values.
    pub values: RfValues,
    /// Signal, dB.
    pub rssi: Option<f64>,
}

/// Day-ring category of an `rtl_433` device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RfCategory {
    /// Tyre-pressure sensor.
    Car,
    /// Remote, doorbell, alarm sensor.
    Remote,
    /// Weather station.
    Weather,
    /// Anything else.
    Other,
}

impl RfCategory {
    /// Parses the stored name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "car" => Some(Self::Car),
            "remote" => Some(Self::Remote),
            "weather" => Some(Self::Weather),
            "other" => Some(Self::Other),
            _ => None,
        }
    }

    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Car => "car",
            Self::Remote => "remote",
            Self::Weather => "weather",
            Self::Other => "other",
        }
    }

    /// Minutes per hit bucket: weather stations repeat often, so 15; others 1.
    #[must_use]
    pub const fn bucket_minutes(self) -> i64 {
        match self {
            Self::Weather => 15,
            _ => 1,
        }
    }
}

/// One `rtl_433` device heard in a bucket (the RF day ring).
#[derive(Debug, Clone, PartialEq)]
pub struct RfHit {
    /// Device key.
    pub key: String,
    /// Bucket start.
    pub at: UtcMs,
    /// Category.
    pub cat: RfCategory,
    /// Short description.
    pub info: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for m in [MeterRegion::Off, MeterRegion::Eu, MeterRegion::Na] {
            assert_eq!(MeterRegion::parse(m.as_str()), Some(m));
        }
        assert_eq!(MeterRegion::parse("us"), None);
        for c in [
            RfCategory::Car,
            RfCategory::Remote,
            RfCategory::Weather,
            RfCategory::Other,
        ] {
            assert_eq!(RfCategory::parse(c.as_str()), Some(c));
        }
        assert_eq!(RfCategory::parse(""), None);
    }

    #[test]
    fn empty_frequencies_mean_default() {
        let s = RfSettings {
            frequencies: String::new(),
            ..RfSettings::default()
        };
        assert_eq!(s.normalized().frequencies, RF_DEFAULT_FREQUENCIES);
    }

    #[test]
    fn event_delta_and_kind() {
        let e = RfBandEvent {
            freq: "433.92M + 868.3M".into(),
            started: UtcMs::from_millis(0),
            ended: None,
            baseline: Some(-90.0),
            peak: Some(-71.75),
        };
        assert_eq!(e.delta(), Some(18.3));
        assert!(e.is_broadband());
        assert_eq!(RfBandEvent { peak: None, ..e }.delta(), None);
    }
}
