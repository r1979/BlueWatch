//! What the passive LoRa mesh decoders hear: channel messages and what a packet tells about
//! its sender. Field names are the 2.1 `MeshMessage` attributes and node-dict keys.

use serde::{Deserialize, Serialize};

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_names() {
        for n in [
            MeshNetwork::Meshtastic,
            MeshNetwork::Meshcore,
            MeshNetwork::Aprs,
        ] {
            assert_eq!(
                serde_json::to_value(n).ok(),
                Some(serde_json::Value::from(n.as_str()))
            );
        }
    }
}
