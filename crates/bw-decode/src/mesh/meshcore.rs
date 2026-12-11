//! MeshCore (`Packet.h`, `Mesh.cpp`, `Utils.cpp`, `payloads.md`).
//!
//! Header byte: route bits 0-1, payload type bits 2-5, version bits 6-7. Routes 0 and 3 carry
//! 4 transport-code bytes; then a path-length byte (hop count bits 0-5, hash size - 1 bits
//! 6-7) and the path. Group text: channel hash byte, a 2-byte HMAC-SHA256 over the
//! ciphertext, AES-128-ECB ciphertext.

use std::collections::HashMap;

use aes::Aes128;
use aes::cipher::{Array, BlockCipherDecrypt, KeyInit};
use bw_model::{MeshMessage, MeshNetwork, MeshNode, MeshPacketKey};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use super::cache::OrderedCache;
use super::{clean, place, utf8_replace};
use crate::bytes::hex_lower as hex;
use crate::py;

/// The secret of the default "Public" channel.
pub const MESHCORE_PUBLIC_KEY: [u8; 16] = [
    0x8b, 0x33, 0x87, 0xe9, 0xc5, 0xcd, 0xea, 0x6a, 0xc9, 0xe5, 0xed, 0xba, 0xa1, 0x15, 0xcd, 0x72,
];
const PAYLOAD_ADVERT: u8 = 0x04;
const PAYLOAD_GRP_TXT: u8 = 0x05;
const MAX_SEEN: usize = 2000;

fn role_label(role: u8) -> &'static str {
    match role {
        1 => "companion",
        2 => "repeater",
        3 => "room server",
        4 => "sensor",
        _ => "",
    }
}

/// Where the path starts and its hop count and hash size, for a version-0 frame.
fn path_layout(raw: &[u8], route: u8) -> Option<(usize, usize, usize)> {
    let pos = if route == 0 || route == 3 { 5 } else { 1 };
    let b = *raw.get(pos)?;
    Some((
        pos,
        usize::from(b & 0x3F),
        usize::from(b >> 6).checked_add(1)?,
    ))
}

/// A MeshCore advert with a valid Ed25519 signature, as a node; `None` for anything else
/// (other packets name a node only by a byte of its key).
#[must_use]
pub fn meshcore_advert(raw: &[u8]) -> Option<MeshNode> {
    let &h = raw.first()?;
    if raw.len() < 3 || h >> 6 != 0 {
        return None;
    }
    let (route, ptype) = (h & 0x03, (h >> 2) & 0x0F);
    if ptype != PAYLOAD_ADVERT {
        return None;
    }
    let (pos, hops, size) = path_layout(raw, route)?;
    let start = pos.checked_add(1)?.checked_add(hops.checked_mul(size)?)?;
    if size > 3 || start >= raw.len() {
        return None;
    }
    let payload = raw.get(start..)?;
    if !(100..=132).contains(&payload.len()) {
        return None;
    }
    let key: &[u8; 32] = payload.get(..32)?.try_into().ok()?;
    let stamp = payload.get(32..36)?;
    let signature: &[u8; 64] = payload.get(36..100)?.try_into().ok()?;
    let app = payload.get(100..)?;
    let mut msg = Vec::with_capacity(payload.len().saturating_sub(64));
    msg.extend_from_slice(key);
    msg.extend_from_slice(stamp);
    msg.extend_from_slice(app);
    VerifyingKey::from_bytes(key)
        .ok()?
        .verify(&msg, &Signature::from_bytes(signature))
        .ok()?;
    let mut out = MeshNode {
        network: MeshNetwork::Meshcore,
        node: hex(key.get(..8)?),
        packet: MeshPacketKey::Meshcore(signature.get(..8)?.try_into().ok()?),
        hops: (route <= 1).then(|| u32::try_from(hops).ok()).flatten(),
        public_key: Some(hex(key)),
        name: None,
        short_name: None,
        role: None,
        lat: None,
        lon: None,
    };
    if let Some(&flags) = app.first() {
        out.role = Some(role_label(flags & 0x0F).to_owned());
        let mut cur: usize = 1;
        if flags & 0x10 != 0 {
            if let Some(ll) = app.get(1..9) {
                let i32_at = |i: usize| -> Option<f64> {
                    Some(f64::from(i32::from_le_bytes(
                        ll.get(i..i.checked_add(4)?)?.try_into().ok()?,
                    )))
                };
                if let Some((lat, lon)) = place(i32_at(0)? / 1e6, i32_at(4)? / 1e6) {
                    out.lat = Some(lat);
                    out.lon = Some(lon);
                }
            }
            cur = cur.saturating_add(8);
        }
        if flags & 0x20 != 0 {
            cur = cur.saturating_add(2);
        }
        if flags & 0x40 != 0 {
            cur = cur.saturating_add(2);
        }
        if flags & 0x80 != 0
            && let Some(rest) = app.get(cur..).filter(|r| !r.is_empty())
        {
            let raw_name = rest.split(|&b| b == 0).next().unwrap_or_default();
            let name = clean(&utf8_replace(raw_name));
            let name = py::take_chars(&name, 32);
            if !name.is_empty() {
                out.name = Some(name.to_owned());
            }
        }
    }
    Some(out)
}

/// The path of a flood packet: the key bytes (hex) of each repeater that passed it on,
/// oldest first; empty when heard straight from the sender. `None` for a direct-routed
/// packet (its path is a plan, not a trail) or anything malformed.
#[must_use]
pub fn meshcore_flood_path(raw: &[u8]) -> Option<Vec<String>> {
    let &h = raw.first()?;
    if raw.len() < 3 || h >> 6 != 0 {
        return None;
    }
    let route = h & 0x03;
    if route > 1 {
        return None;
    }
    let (pos, hops, size) = path_layout(raw, route)?;
    let start = pos.checked_add(1)?;
    if size > 3 || start.checked_add(hops.checked_mul(size)?)? > raw.len() {
        return None;
    }
    raw.get(start..)?
        .chunks(size)
        .take(hops)
        .map(|c| Some(hex(c)))
        .collect()
}

/// The secret of a `#hashtag` channel: the first 16 bytes of SHA-256 of its name.
#[must_use]
pub fn meshcore_hashtag_secret(name: &str) -> [u8; 16] {
    let d = Sha256::digest(name.as_bytes());
    let mut out = [0u8; 16];
    for (o, b) in out.iter_mut().zip(d.iter()) {
        *o = *b;
    }
    out
}

/// MeshCore channel text arrives as `"SenderName: message"`.
#[must_use]
pub fn split_meshcore_text(text: &str) -> (Option<&str>, &str) {
    match text.split_once(": ") {
        Some((name, body)) if !name.is_empty() && name.chars().count() <= 32 => (Some(name), body),
        _ => (None, text),
    }
}

#[derive(Debug, Clone)]
struct Channel {
    name: String,
    secret: [u8; 16],
}

/// Decrypts group text on the Public channel and the configured `#hashtag` channels, and
/// keeps the ciphertexts already reported (repeaters send each message again).
#[derive(Debug, Clone)]
pub struct MeshCoreDecoder {
    channels: HashMap<u8, Vec<Channel>>,
    seen: OrderedCache<Vec<u8>, ()>,
}

impl Default for MeshCoreDecoder {
    fn default() -> Self {
        Self::new::<&str>(&[])
    }
}

impl MeshCoreDecoder {
    /// A decoder for the Public channel and `hashtags` (stripped; `#` added when missing;
    /// empty ones skipped).
    #[must_use]
    pub fn new<S: AsRef<str>>(hashtags: &[S]) -> Self {
        let mut d = Self {
            channels: HashMap::new(),
            seen: OrderedCache::new(MAX_SEEN),
        };
        d.add("Public", MESHCORE_PUBLIC_KEY);
        for tag in hashtags {
            let tag = py::strip(tag.as_ref());
            if tag.is_empty() {
                continue;
            }
            let tag = if tag.starts_with('#') {
                tag.to_owned()
            } else {
                format!("#{tag}")
            };
            let secret = meshcore_hashtag_secret(&tag);
            d.add(&tag, secret);
        }
        d
    }

    fn add(&mut self, name: &str, secret: [u8; 16]) {
        let idx = Sha256::digest(secret).first().copied().unwrap_or_default();
        self.channels.entry(idx).or_default().push(Channel {
            name: name.to_owned(),
            secret,
        });
    }

    /// A group text message on a known channel, or `None`.
    pub fn decode(
        &mut self,
        raw: &[u8],
        rssi: Option<f64>,
        snr: Option<f64>,
    ) -> Option<MeshMessage> {
        let &h = raw.first()?;
        if raw.len() < 3 {
            return None;
        }
        let (route, ptype) = (h & 0x03, (h >> 2) & 0x0F);
        if h >> 6 != 0 || ptype != PAYLOAD_GRP_TXT {
            return None;
        }
        let (pos, hops, size) = path_layout(raw, route)?;
        if size == 4 {
            return None;
        }
        let start = pos.checked_add(1)?.checked_add(size.checked_mul(hops)?)?;
        let payload = raw.get(start..).unwrap_or_default();
        if payload.len() < 19 || payload.len().checked_sub(3)? % 16 != 0 {
            return None;
        }
        let (&chash, rest) = payload.split_first()?;
        let (mac, ct) = rest.split_at_checked(2)?;
        let channels = self.channels.get(&chash)?;
        for ch in channels {
            let mut key = [0u8; 32];
            key.get_mut(..16)?.copy_from_slice(&ch.secret);
            let Ok(mut m) = Hmac::<Sha256>::new_from_slice(&key) else {
                continue;
            };
            m.update(ct);
            if m.verify_truncated_left(mac).is_err() {
                continue;
            }
            let cipher = Aes128::new(&Array::from(ch.secret));
            let mut plain = Vec::with_capacity(ct.len());
            for block in ct.chunks_exact(16) {
                let mut b = Array::try_from(block).ok()?;
                cipher.decrypt_block(&mut b);
                plain.extend_from_slice(&b);
            }
            if plain.get(4).is_none_or(|&t| t >> 2 != 0) {
                return None;
            }
            if self.seen.contains(&ct.to_vec()) {
                return None;
            }
            self.seen.insert(ct.to_vec(), ());
            let text_bytes = plain
                .get(5..)?
                .split(|&b| b == 0)
                .next()
                .unwrap_or_default();
            let text = utf8_replace(text_bytes);
            let (sender, body) = split_meshcore_text(&text);
            let body = clean(body);
            if body.is_empty() {
                return None;
            }
            let sender = clean(sender.unwrap_or_default());
            return Some(MeshMessage {
                network: MeshNetwork::Meshcore,
                channel: ch.name.clone(),
                channel_idx: chash,
                text: body,
                sender_id: None,
                sender_name: (!sender.is_empty()).then_some(sender),
                rssi,
                snr,
                hops: (route <= 1).then(|| u32::try_from(hops).ok()).flatten(),
                path: None,
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_text() {
        assert_eq!(split_meshcore_text("bob: hi: x"), (Some("bob"), "hi: x"));
        assert_eq!(split_meshcore_text(": hi"), (None, ": hi"));
        assert_eq!(
            split_meshcore_text(&format!("{}: hi", "n".repeat(33))).0,
            None
        );
    }

    #[test]
    fn hashtag_channels() {
        let d = MeshCoreDecoder::new(&[" test ", "", "#x"]);
        let names: Vec<_> = d
            .channels
            .values()
            .flatten()
            .map(|c| c.name.as_str())
            .collect();
        assert!(names.contains(&"#test") && names.contains(&"#x") && names.contains(&"Public"));
        assert_eq!(names.len(), 3);
    }

    #[test]
    fn junk() {
        let mut d = MeshCoreDecoder::default();
        assert!(d.decode(&[0x14], None, None).is_none());
        assert!(meshcore_advert(&[0x10, 0, 0]).is_none());
        assert_eq!(meshcore_flood_path(&[0x01, 0x00, 0x00]), Some(vec![]));
        assert_eq!(role_label(9), "");
    }
}
