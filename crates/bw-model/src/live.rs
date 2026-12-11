//! Live state decoded from a single advertisement (recomputed on every sighting, never
//! stored as a device property). Field names are the 2.1 dict keys.

use serde::{Deserialize, Serialize};

/// What one ASTM F3411 (Open Drone ID) Remote ID advertisement carries. Only the fields of
/// the one message type present are set.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DroneRemoteId {
    /// Message type nibble (0 Basic ID, 1 Location, 2 Auth, 3 Self ID, 4 System, 5 Operator ID).
    pub message_type: u8,
    /// UAS ID (Basic ID).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uas_id: Option<String>,
    /// Aircraft type label (Basic ID).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ua_type: Option<String>,
    /// ID type nibble (Basic ID); 1 is a serial number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id_type: Option<u8>,
    /// Maker, from the serial-number prefix.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maker: Option<String>,
    /// Flight status label (Location).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Latitude in degrees (Location; absent when 0,0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latitude: Option<f64>,
    /// Longitude in degrees (Location; absent when 0,0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub longitude: Option<f64>,
    /// Geodetic altitude in metres (Location).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub altitude_m: Option<f64>,
    /// Height above takeoff or ground in metres (Location).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height_m: Option<f64>,
    /// Authentication type label (Auth).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_type: Option<String>,
    /// Authentication page number (Auth).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_page: Option<u8>,
    /// Last page index (Auth, page 0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_last_page: Option<u8>,
    /// Authentication data length (Auth, page 0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_length: Option<u8>,
    /// Signature time, UTC, `YYYY-MM-DDTHH:MM:SSZ` (Auth, page 0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_time: Option<String>,
    /// Free-text self description (Self ID).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub self_id: Option<String>,
    /// Operator latitude (System; absent when 0,0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operator_latitude: Option<f64>,
    /// Operator longitude (System; absent when 0,0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operator_longitude: Option<f64>,
    /// What the operator position is (System).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operator_location: Option<String>,
    /// EU operation category (System).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eu_category: Option<String>,
    /// EU aircraft class, `C0`..`C6` (System).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eu_class: Option<String>,
    /// Operator altitude in metres (System).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operator_altitude_m: Option<f64>,
    /// Operator registration ID (Operator ID).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operator_id: Option<String>,
}

/// Apple Continuity Nearby Info activity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(clippy::struct_excessive_bools, reason = "one flag per advertised bit")]
pub struct AppleActivity {
    /// Action code nibble.
    pub action_code: u8,
    /// Action code label.
    pub activity: String,
    /// Screen on or off, when the action code says.
    pub screen_on: Option<bool>,
    /// The owner's primary iCloud device.
    pub primary_icloud_device: bool,
    /// AirDrop is receiving.
    pub airdrop_receiving: bool,
    /// Wi-Fi is on.
    pub wifi_on: bool,
    /// AirPods are connected.
    pub airpods_connected: bool,
    /// The paired watch is locked.
    pub watch_locked: bool,
    /// Auto Unlock is enabled.
    pub auto_unlock_enabled: bool,
}

/// Samsung VD-family (TV, AV, fridge, monitor) power state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SamsungStatus {
    /// `tv`, `av`, `refrigerator`, `monitor` or `unknown`.
    pub device_class: String,
    /// `on`, `standby` or `off`.
    pub power: String,
}

/// DULT (Detecting Unwanted Location Trackers) live state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DultState {
    /// Registered finding-network ID (the draft publishes no ID -> name table).
    pub network_id: u8,
    /// The accessory says it is near its owner.
    pub near_owner: bool,
}
