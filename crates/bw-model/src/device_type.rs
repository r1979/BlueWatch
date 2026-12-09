//! Device types and classification confidence.

use serde::{Deserialize, Serialize};

/// What kind of device the classifier decided an observation is.
///
/// The serialized names are the 2.1 database strings (`"audio"`, `"smart"`, ...), so stored
/// rows and the API keep their values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceType {
    /// Phone.
    Phone,
    /// Tablet.
    Tablet,
    /// Laptop.
    Laptop,
    /// Desktop or other computer.
    Computer,
    /// Watch.
    Watch,
    /// Headphones, earbuds and other personal audio.
    #[serde(rename = "audio")]
    Headphones,
    /// Speaker.
    Speaker,
    /// TV or display.
    Tv,
    /// Vehicle, key fob, tyre sensor or telematics unit.
    Vehicle,
    /// Smart-home device or sensor.
    #[serde(rename = "smart")]
    SmartHome,
    /// Wearable other than a watch.
    Wearable,
    /// Console, controller or other input device.
    Gaming,
    /// Camera, including surveillance and body cameras.
    Camera,
    /// Printer.
    Printer,
    /// Network equipment.
    Network,
    /// Item tracker.
    Tracker,
    /// Flipper Zero.
    Flipper,
    /// Smart glasses.
    Glasses,
    /// Beacon.
    Beacon,
    /// Off-grid mesh radio.
    Mesh,
    /// Serial module of the kind found in card skimmers.
    Skimmer,
    /// Drone or drone controller.
    Drone,
    /// Attack or fuzzing tool.
    Attack,
    /// Lock.
    Lock,
    /// Utility meter or energy monitor.
    Meter,
    /// Two-way radio or radio accessory.
    Radio,
    /// Medical or health device.
    Health,
    /// Not identified.
    Unknown,
}

impl DeviceType {
    /// The 2.1 database string for this type.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Phone => "phone",
            Self::Tablet => "tablet",
            Self::Laptop => "laptop",
            Self::Computer => "computer",
            Self::Watch => "watch",
            Self::Headphones => "audio",
            Self::Speaker => "speaker",
            Self::Tv => "tv",
            Self::Vehicle => "vehicle",
            Self::SmartHome => "smart",
            Self::Wearable => "wearable",
            Self::Gaming => "gaming",
            Self::Camera => "camera",
            Self::Printer => "printer",
            Self::Network => "network",
            Self::Tracker => "tracker",
            Self::Flipper => "flipper",
            Self::Glasses => "glasses",
            Self::Beacon => "beacon",
            Self::Mesh => "mesh",
            Self::Skimmer => "skimmer",
            Self::Drone => "drone",
            Self::Attack => "attack",
            Self::Lock => "lock",
            Self::Meter => "meter",
            Self::Radio => "radio",
            Self::Health => "health",
            Self::Unknown => "unknown",
        }
    }
}

/// How strongly the evidence supports a classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    /// A guess from a weak signal (a word in the name, a vendor string).
    Low,
    /// A specific but not conclusive signal.
    Medium,
    /// A purpose-built or unambiguous signal.
    High,
}

impl Confidence {
    /// The 2.1 string for this grade.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    /// Parses a 2.1 grade string.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "low" => Self::Low,
            "medium" => Self::Medium,
            "high" => Self::High,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Confidence, DeviceType};

    #[test]
    fn serde_names_match_as_str() {
        for t in [
            DeviceType::Headphones,
            DeviceType::SmartHome,
            DeviceType::Tv,
            DeviceType::Unknown,
        ] {
            let json = serde_json::to_string(&t).unwrap();
            assert_eq!(json, format!("\"{}\"", t.as_str()));
        }
        assert_eq!(
            serde_json::to_string(&Confidence::High).unwrap(),
            "\"high\""
        );
        assert!(Confidence::Low < Confidence::Medium && Confidence::Medium < Confidence::High);
    }
}
