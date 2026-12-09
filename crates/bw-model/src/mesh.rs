//! What the passive LoRa mesh decoders hear: channel messages and what a packet tells about
//! its sender. Field names are the 2.1 `MeshMessage` attributes and node-dict keys.

use serde::{Deserialize, Serialize};

use crate::UtcMs;

/// The mesh network a frame came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MeshNetwork {
    /// Meshtastic.
    Meshtastic,
    /// MeshCore.
    Meshcore,
    /// LoRa APRS (amateur radio, sent in the clear).
    Aprs,
}

impl MeshNetwork {
    /// The 2.1 network name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Meshtastic => "meshtastic",
            Self::Meshcore => "meshcore",
            Self::Aprs => "aprs",
        }
    }

    /// Parses a 2.1 network name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "meshtastic" => Some(Self::Meshtastic),
            "meshcore" => Some(Self::Meshcore),
            "aprs" => Some(Self::Aprs),
            _ => None,
        }
    }
}

/// A message on a public channel. 2.1's `received_at` is not here: decoders take no clock,
/// the caller stamps the time it heard the frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshMessage {
    /// Network.
    pub network: MeshNetwork,
    /// Channel name (Meshtastic/MeshCore) or APRS destination.
    pub channel: String,
    /// Channel hash byte (0 for APRS).
    pub channel_idx: u8,
    /// Message text, cleaned of control characters, at most 500 characters.
    pub text: String,
    /// Sender ID (`!xxxxxxxx` for Meshtastic, the callsign for APRS).
    pub sender_id: Option<String>,
    /// Sender name, when known.
    pub sender_name: Option<String>,
    /// RSSI in dBm, as the radio reported it.
    pub rssi: Option<f64>,
    /// SNR in dB, as the radio reported it.
    pub snr: Option<f64>,
    /// Hops taken so far, when the packet says.
    pub hops: Option<u32>,
    /// MeshCore: repeater key bytes in order, hex, comma separated.
    pub path: Option<String>,
}

/// Identifies one transmission, so repeats of it can be told apart from new packets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MeshPacketKey {
    /// Meshtastic sender and packet ID.
    Meshtastic {
        /// Sender node number.
        sender: u32,
        /// Packet ID.
        id: u32,
    },
    /// The first 8 bytes of a MeshCore advert signature.
    Meshcore([u8; 8]),
}

/// What one packet tells about its sender.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshNode {
    /// Network.
    pub network: MeshNetwork,
    /// Node ID (`!xxxxxxxx`, or the first 8 key bytes in hex for MeshCore).
    pub node: String,
    /// This transmission.
    pub packet: MeshPacketKey,
    /// Hops taken so far, when the packet says.
    pub hops: Option<u32>,
    /// MeshCore public key, hex.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_key: Option<String>,
    /// Long name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Meshtastic short name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    /// Role label (MeshCore may report an empty label for an unknown role).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Latitude in degrees, 6 decimals.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lat: Option<f64>,
    /// Longitude in degrees, 6 decimals.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lon: Option<f64>,
}

/// A stored channel message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredMeshMessage {
    /// Row id.
    pub id: i64,
    /// When it was heard.
    pub received: UtcMs,
    /// The message.
    pub message: MeshMessage,
    /// Times it was heard again.
    pub repeats: u64,
}

/// What the node book knows about one node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "fields are the 2.1 node-book keys")]
pub struct MeshNodeRecord {
    pub network: MeshNetwork,
    pub node: String,
    pub name: Option<String>,
    pub short_name: Option<String>,
    pub role: Option<String>,
    pub hw: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub public_key: Option<String>,
    pub first_seen: Option<UtcMs>,
    pub last_seen: Option<UtcMs>,
    pub packets: u64,
    pub rssi: Option<f64>,
    pub best_rssi: Option<f64>,
    pub snr: Option<f64>,
    pub hops: Option<u32>,
    pub min_hops: Option<u32>,
    pub telemetry: MeshTelemetry,
    pub telemetry_at: Option<UtcMs>,
}

/// What a node says about its power and air.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[expect(missing_docs, reason = "fields are the Meshtastic telemetry names")]
pub struct MeshTelemetry {
    pub battery: Option<f64>,
    pub voltage: Option<f64>,
    pub ch_util: Option<f64>,
    pub air_util: Option<f64>,
    pub temp: Option<f64>,
    pub humidity: Option<f64>,
    pub uptime: Option<f64>,
}

/// A radio link seen in the mesh (`a < b`; `me` is the own node).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshLink {
    /// Network.
    pub network: MeshNetwork,
    /// One end.
    pub a: String,
    /// The other end.
    pub b: String,
    /// Packets seen over it.
    pub packets: u64,
    /// Last seen.
    pub last_seen: UtcMs,
    /// Last SNR.
    pub snr: Option<f64>,
}

/// A telemetry report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshTelemetryReading {
    /// Network.
    pub network: MeshNetwork,
    /// Node.
    pub node: String,
    /// When.
    pub at: UtcMs,
    /// What it said.
    pub telemetry: MeshTelemetry,
}

/// Where a node said it was.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshPosition {
    /// Network.
    pub network: MeshNetwork,
    /// Node.
    pub node: String,
    /// When.
    pub at: UtcMs,
    /// Latitude, degrees.
    pub lat: f64,
    /// Longitude, degrees.
    pub lon: f64,
}

/// A minute a node was heard.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MeshHit {
    /// Network.
    pub network: MeshNetwork,
    /// Node.
    pub node: String,
    /// The minute.
    pub at: UtcMs,
}

/// Packets and signal of one network in one minute.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "running sums, as 2.1 keeps them")]
pub struct MeshTraffic {
    pub network: MeshNetwork,
    pub at: UtcMs,
    pub packets: u64,
    pub rssi_sum: f64,
    pub rssi_n: u64,
    pub rssi_min: Option<f64>,
    pub rssi_max: Option<f64>,
    pub snr_sum: f64,
    pub snr_n: u64,
}

/// Mesh log targets and retention (2.1 `get_mesh_settings`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MeshSettings {
    /// Meshtastic radio target (empty: off).
    pub meshtastic: String,
    /// MeshCore radio target (empty: off).
    pub meshcore: String,
    /// Days of messages kept (0: forever).
    pub keep_days: u32,
    /// LoRa sniffer targets.
    pub sniffers: Vec<String>,
    /// MeshCore `#hashtag` channels to decrypt besides Public.
    pub hashtags: Vec<String>,
}

/// 2.1's default message retention.
pub const MESH_KEEP_DAYS_DEFAULT: u32 = 90;

impl Default for MeshSettings {
    fn default() -> Self {
        Self {
            meshtastic: String::new(),
            meshcore: String::new(),
            keep_days: MESH_KEEP_DAYS_DEFAULT,
            sniffers: Vec::new(),
            hashtags: Vec::new(),
        }
    }
}

fn clip(s: &str, n: usize) -> String {
    s.trim().chars().take(n).collect()
}

impl MeshSettings {
    /// 2.1's limits: targets 200 characters, 4 sniffers, 20 distinct hashtags of 40
    /// characters with a leading `#`, retention at most 3650 days.
    #[must_use]
    pub fn normalized(&self) -> Self {
        let mut hashtags: Vec<String> = Vec::new();
        for t in &self.hashtags {
            let t = t.trim();
            if t.is_empty() {
                continue;
            }
            let t = clip(
                &if t.starts_with('#') {
                    t.to_owned()
                } else {
                    format!("#{t}")
                },
                40,
            );
            if !hashtags.contains(&t) {
                hashtags.push(t);
            }
        }
        hashtags.truncate(20);
        Self {
            meshtastic: clip(&self.meshtastic, 200),
            meshcore: clip(&self.meshcore, 200),
            keep_days: self.keep_days.min(3650),
            sniffers: self
                .sniffers
                .iter()
                .map(|s| clip(s, 200))
                .filter(|s| !s.is_empty())
                .take(4)
                .collect(),
            hashtags,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_normalize_to_2_1_limits() {
        let s = MeshSettings {
            meshtastic: format!(" {} ", "x".repeat(300)),
            meshcore: " tcp:host ".into(),
            keep_days: 9999,
            sniffers: vec![
                " a ".into(),
                String::new(),
                "b".into(),
                "c".into(),
                "d".into(),
                "e".into(),
            ],
            hashtags: vec!["one".into(), "#one".into(), " ".into(), "two".into()],
        }
        .normalized();
        assert_eq!(s.meshtastic.len(), 200);
        assert_eq!(s.meshcore, "tcp:host");
        assert_eq!(s.keep_days, 3650);
        assert_eq!(s.sniffers, ["a", "b", "c", "d"]);
        assert_eq!(s.hashtags, ["#one", "#two"]);
    }

    #[test]
    fn network_names() {
        for n in [
            MeshNetwork::Meshtastic,
            MeshNetwork::Meshcore,
            MeshNetwork::Aprs,
        ] {
            assert_eq!(MeshNetwork::parse(n.as_str()), Some(n));
            assert_eq!(
                serde_json::to_value(n).ok(),
                Some(serde_json::Value::from(n.as_str()))
            );
        }
    }
}
