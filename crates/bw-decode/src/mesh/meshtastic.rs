//! Meshtastic (firmware `RadioInterface.h`, `CryptoEngine.cpp`, `Channels.cpp`).
//!
//! - 16-byte header: to, from, id (`u32` LE each), flags (hop limit bits 0-2, hop start bits
//!   5-7), channel hash, next hop, relay node.
//! - Payload: AES-CTR, nonce = packet id as `u64` LE + from as `u32` LE + 4 zero bytes.
//! - Channel hash = XOR of the channel name bytes XOR the XOR of the key bytes.
//! - Plaintext is a protobuf `Data`: field 1 portnum, field 2 payload.

use std::collections::HashMap;

use aes::{Aes128, Aes256};
use bw_model::{MeshMessage, MeshNetwork, MeshNode, MeshPacketKey};
use ctr::Ctr128BE;
use ctr::cipher::{KeyIvInit, StreamCipher};

use super::cache::OrderedCache;
use super::protobuf::{self, Value};
use super::{clean, place, utf8_replace};
use crate::py;

/// The published default key (psk index 1).
pub const MESHTASTIC_DEFAULT_KEY: [u8; 16] = [
    0xd4, 0xf1, 0xbb, 0x3a, 0x20, 0x29, 0x07, 0x59, 0xf0, 0xbc, 0xff, 0xab, 0xcf, 0x4e, 0x69, 0x01,
];
const BROADCAST: u32 = 0xFFFF_FFFF;
const PORT_TEXT: u128 = 1;
const PORT_POSITION: u128 = 3;
const PORT_NODEINFO: u128 = 4;
const FLAG_VIA_MQTT: u8 = 0x10;
const MAX_NAMES: usize = 5000;
const MAX_SEEN: usize = 2000;

/// Modem preset display names; an unnamed primary channel uses these.
const PRESET_NAMES: [&str; 10] = [
    "LongFast",
    "LongSlow",
    "LongModerate",
    "LongTurbo",
    "MediumSlow",
    "MediumFast",
    "ShortSlow",
    "ShortFast",
    "ShortTurbo",
    "VLongSlow",
];

/// Well-known event channels whose full keys are published (`HackerComms`, DEF CON's).
const PUBLISHED_CHANNELS: [(&str, [u8; 32]); 2] = [
    (
        "HackerComms",
        [
            0xe8, 0x8c, 0xec, 0x6a, 0x85, 0x61, 0xc7, 0x51, 0x13, 0x59, 0xe5, 0xae, 0xbb, 0x47,
            0x54, 0x58, 0xc2, 0xea, 0x22, 0xdb, 0xd8, 0x24, 0xb6, 0xd1, 0xcf, 0x08, 0x13, 0x00,
            0xa0, 0x9f, 0xbe, 0xd6,
        ],
    ),
    (
        "DEFCONnect",
        [
            0x38, 0x4b, 0xbc, 0xc0, 0x1d, 0xc0, 0x22, 0xd1, 0x81, 0xbf, 0x36, 0xb8, 0x61, 0x21,
            0xe1, 0xfb, 0x96, 0xb7, 0x2e, 0x55, 0xbf, 0x74, 0x22, 0x7e, 0x9d, 0x6a, 0xfb, 0x48,
            0xd6, 0x4c, 0xb1, 0xa1,
        ],
    ),
];

fn role_label(role: u128) -> &'static str {
    match role {
        1 => "client (mute)",
        2 => "router",
        3 => "router + client",
        4 => "repeater",
        5 => "tracker",
        6 => "sensor",
        7 => "TAK",
        8 => "client (hidden)",
        9 => "lost and found",
        10 => "TAK tracker",
        11 => "router (late)",
        12 => "client (base)",
        _ => "client",
    }
}

fn xor(data: &[u8]) -> u8 {
    data.iter().fold(0, |h, b| h ^ b)
}

/// `(psk index, key)` for the ten well-known one-byte keys.
#[must_use]
pub fn meshtastic_default_keys() -> [(u8, [u8; 16]); 10] {
    core::array::from_fn(|i| {
        let idx = u8::try_from(i).unwrap_or(0).wrapping_add(1);
        let mut key = MESHTASTIC_DEFAULT_KEY;
        if let Some(last) = key.last_mut() {
            *last = last.wrapping_add(idx).wrapping_sub(1);
        }
        (idx, key)
    })
}

/// Channel hash byte for a channel name and key.
#[must_use]
pub fn meshtastic_channel_hash(name: &str, key: &[u8]) -> u8 {
    xor(name.as_bytes()) ^ xor(key)
}

/// AES-CTR over the whole 128-bit counter block. `None` only for a key that is neither 16
/// nor 32 bytes, which the channel table never holds.
fn aes_ctr(key: &[u8], packet_id: u32, sender: u32, data: &[u8]) -> Option<Vec<u8>> {
    let mut nonce = [0u8; 16];
    nonce
        .get_mut(..8)?
        .copy_from_slice(&u64::from(packet_id).to_le_bytes());
    nonce.get_mut(8..12)?.copy_from_slice(&sender.to_le_bytes());
    let mut out = data.to_vec();
    match key.len() {
        16 => Ctr128BE::<Aes128>::new_from_slices(key, &nonce)
            .ok()?
            .apply_keystream(&mut out),
        32 => Ctr128BE::<Aes256>::new_from_slices(key, &nonce)
            .ok()?
            .apply_keystream(&mut out),
        _ => return None,
    }
    Some(out)
}

#[derive(Debug, Clone, Copy)]
struct Header {
    to: u32,
    sender: u32,
    packet_id: u32,
    flags: u8,
    chash: u8,
}

fn header(raw: &[u8]) -> Option<Header> {
    if raw.len() <= 16 {
        return None;
    }
    let u32_at = |i: usize| -> Option<u32> {
        Some(u32::from_le_bytes(
            raw.get(i..i.checked_add(4)?)?.try_into().ok()?,
        ))
    };
    Some(Header {
        to: u32_at(0)?,
        sender: u32_at(4)?,
        packet_id: u32_at(8)?,
        flags: *raw.get(12)?,
        chash: *raw.get(13)?,
    })
}

#[derive(Debug, Clone)]
struct Channel {
    name: String,
    key: Vec<u8>,
}

/// Keeps the sender names learned from public `NodeInfo` packets, and the packets already
/// reported (every repeater sends a message again).
#[derive(Debug, Clone)]
pub struct MeshtasticDecoder {
    channels: HashMap<u8, Vec<Channel>>,
    names: OrderedCache<u32, String>,
    seen: OrderedCache<(u32, u32), ()>,
}

impl Default for MeshtasticDecoder {
    fn default() -> Self {
        Self::new::<&str>(&[])
    }
}

impl MeshtasticDecoder {
    /// A decoder that tries the preset channel names, `extra_channel_names` (empty ones
    /// skipped) with the ten default keys, and the published event channels.
    #[must_use]
    pub fn new<S: AsRef<str>>(extra_channel_names: &[S]) -> Self {
        let mut channels: HashMap<u8, Vec<Channel>> = HashMap::new();
        let mut add = |name: &str, key: &[u8]| {
            channels
                .entry(meshtastic_channel_hash(name, key))
                .or_default()
                .push(Channel {
                    name: name.to_owned(),
                    key: key.to_vec(),
                });
        };
        let extra = extra_channel_names
            .iter()
            .map(AsRef::as_ref)
            .filter(|n| !n.is_empty());
        for name in PRESET_NAMES.into_iter().chain(extra) {
            for (_, key) in meshtastic_default_keys() {
                add(name, &key);
            }
        }
        for (name, key) in PUBLISHED_CHANNELS {
            add(name, &key);
        }
        Self {
            channels,
            names: OrderedCache::new(MAX_NAMES),
            seen: OrderedCache::new(MAX_SEEN),
        }
    }

    fn candidates(&self, chash: u8) -> &[Channel] {
        self.channels.get(&chash).map_or(&[], Vec::as_slice)
    }

    /// A text message on a known public channel, or `None`. `NodeInfo` packets update the
    /// sender names and give `None`.
    pub fn decode(
        &mut self,
        raw: &[u8],
        rssi: Option<f64>,
        snr: Option<f64>,
    ) -> Option<MeshMessage> {
        let h = header(raw)?;
        let body = raw.get(16..)?;
        for ch in self.channels.get(&h.chash)? {
            let Some(plain) = aes_ctr(&ch.key, h.packet_id, h.sender, body) else {
                continue;
            };
            let Some(data) = protobuf::parse(&plain) else {
                continue;
            };
            let Some(Value::Int(port)) = data.first(1) else {
                continue;
            };
            let payload = match data.first(2) {
                None => &[][..],
                Some(Value::Bytes(b)) => b,
                Some(Value::Int(_)) => continue,
            };
            if port == PORT_NODEINFO {
                let user = protobuf::parse(payload)?;
                let long_name = clean(&utf8_replace(user.bytes_or_empty(2)));
                let short_name = clean(&utf8_replace(user.bytes_or_empty(3)));
                let name = if long_name.is_empty() {
                    short_name
                } else {
                    long_name
                };
                if !name.is_empty() {
                    self.names.insert(h.sender, name);
                }
                return None;
            }
            if port != PORT_TEXT || h.to != BROADCAST {
                return None;
            }
            let mut text = clean(&utf8_replace(payload));
            if text.is_empty() {
                return None;
            }
            if data.first(8).is_some_and(Value::truthy) {
                text.push_str(" (reaction)");
            }
            if self.seen.contains(&(h.sender, h.packet_id)) {
                return None;
            }
            self.seen.insert((h.sender, h.packet_id), ());
            let (hop_limit, hop_start) = (h.flags & 0x07, h.flags >> 5);
            return Some(MeshMessage {
                network: MeshNetwork::Meshtastic,
                channel: ch.name.clone(),
                channel_idx: h.chash,
                text,
                sender_id: Some(format!("!{:08x}", h.sender)),
                sender_name: self.names.get(&h.sender).cloned(),
                rssi,
                snr,
                hops: hop_start.checked_sub(hop_limit).map(u32::from),
                path: None,
            });
        }
        None
    }

    /// What this packet tells about its sender, or `None` (no sender, or relayed from MQTT).
    #[must_use]
    pub fn node(&self, raw: &[u8]) -> Option<MeshNode> {
        let h = header(raw)?;
        if h.sender == 0 || h.sender == BROADCAST || h.flags & FLAG_VIA_MQTT != 0 {
            return None;
        }
        let (hop_limit, hop_start) = (h.flags & 0x07, h.flags >> 5);
        let id = format!("!{:08x}", h.sender);
        let mut out = MeshNode {
            network: MeshNetwork::Meshtastic,
            node: id.clone(),
            packet: MeshPacketKey::Meshtastic {
                sender: h.sender,
                id: h.packet_id,
            },
            hops: if hop_start == 0 {
                None
            } else {
                hop_start.checked_sub(hop_limit).map(u32::from)
            },
            public_key: None,
            name: None,
            short_name: None,
            role: None,
            lat: None,
            lon: None,
        };
        let body = raw.get(16..)?;
        for ch in self.candidates(h.chash) {
            let Some(plain) = aes_ctr(&ch.key, h.packet_id, h.sender, body) else {
                continue;
            };
            let Some(data) = protobuf::parse(&plain) else {
                continue;
            };
            let Some(Value::Int(port @ 1..=511)) = data.first(1) else {
                continue;
            };
            let payload = match data.first(2) {
                None => &[][..],
                Some(Value::Bytes(b)) => b,
                Some(Value::Int(_)) => continue,
            };
            if port == PORT_NODEINFO {
                let Some(user) = protobuf::parse(payload) else {
                    continue;
                };
                match user.first(1) {
                    None => {}
                    Some(Value::Bytes(uid)) if uid == id.as_bytes() => {}
                    Some(_) => break,
                }
                let name = clean(&utf8_replace(user.bytes_or_empty(2)));
                let short = clean(&utf8_replace(user.bytes_or_empty(3)));
                let name = py::take_chars(&name, 40);
                let short = py::take_chars(&short, 8);
                out.name = (!name.is_empty()).then(|| name.to_owned());
                out.short_name = (!short.is_empty()).then(|| short.to_owned());
                let role = match user.first(7) {
                    Some(Value::Int(r)) => r,
                    _ => 0,
                };
                out.role = Some(role_label(role).to_owned());
            } else if port == PORT_POSITION {
                let Some(pos) = protobuf::parse(payload) else {
                    continue;
                };
                if let (Some(Value::Int(lat)), Some(Value::Int(lon))) = (pos.first(1), pos.first(2))
                {
                    // `struct.pack("<I", v)` raises for a value over 32 bits: next key.
                    let (Ok(lat), Ok(lon)) = (u32::try_from(lat), u32::try_from(lon)) else {
                        continue;
                    };
                    let deg = |v: u32| f64::from(i32::from_le_bytes(v.to_le_bytes())) / 1e7;
                    if let Some((lat, lon)) = place(deg(lat), deg(lon)) {
                        out.lat = Some(lat);
                        out.lon = Some(lon);
                    }
                }
            }
            break;
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_keys_and_hash() {
        let keys = meshtastic_default_keys();
        assert_eq!(keys.first().map(|k| k.1), Some(MESHTASTIC_DEFAULT_KEY));
        assert_eq!(
            keys.last().map(|k| (k.0, k.1.last().copied())),
            Some((10, Some(0x0a)))
        );
        assert_eq!(
            meshtastic_channel_hash("LongFast", &MESHTASTIC_DEFAULT_KEY),
            8
        );
    }

    #[test]
    fn short_or_unknown_frames() {
        let mut d = MeshtasticDecoder::default();
        assert!(d.decode(&[0; 16], None, None).is_none());
        assert!(d.node(&[0; 16]).is_none());
        assert!(aes_ctr(&[0; 5], 0, 0, &[]).is_none());
        assert_eq!(role_label(99), "client");
    }

    #[test]
    fn names_are_bounded() {
        let mut d = MeshtasticDecoder::default();
        for i in 0..=u32::try_from(MAX_NAMES).unwrap_or(0) {
            d.names.insert(i, String::new());
        }
        assert!(d.names.get(&0).is_none());
        assert!(d.names.get(&1).is_some());
    }
}
