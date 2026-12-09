//! Passive decoders for raw LoRa mesh frames from a receive-only sniffer (2.1
//! `lorasniff.py`): Meshtastic and MeshCore public-channel text, what a packet tells about its
//! sender, and LoRa APRS.
//!
//! Only keys that are public by design are tried, so only public-channel broadcasts can ever
//! be read; direct messages and private channels stay ciphertext and are dropped. Every
//! function here takes untrusted radio bytes and never panics.

mod aprs;
mod cache;
mod meshcore;
mod meshtastic;
mod protobuf;

pub use aprs::decode_lora_aprs;
pub use meshcore::{
    MESHCORE_PUBLIC_KEY, MeshCoreDecoder, meshcore_advert, meshcore_flood_path,
    meshcore_hashtag_secret, split_meshcore_text,
};
pub use meshtastic::{
    MESHTASTIC_DEFAULT_KEY, MeshtasticDecoder, meshtastic_channel_hash, meshtastic_default_keys,
};

use crate::py;

/// Longest message text kept, in characters (2.1 `meshlog.MAX_TEXT`).
pub const MAX_TEXT: usize = 500;

/// 2.1 `meshlog._clean`: printable characters and newlines only, stripped, at most
/// [`MAX_TEXT`] characters.
#[must_use]
pub fn clean(text: &str) -> String {
    let kept: String = text
        .chars()
        .filter(|&c| py::is_printable(c) || c == '\n')
        .collect();
    py::take_chars(py::strip(&kept), MAX_TEXT).to_owned()
}

/// `bytes.decode("utf-8", "replace")`.
fn utf8_replace(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// A real position rounded to 6 decimals, or `None` (out of range, or the 0,0 of "no fix").
fn place(lat: f64, lon: f64) -> Option<(f64, f64)> {
    if !((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon))
        || (lat.abs() < 1e-6 && lon.abs() < 1e-6)
    {
        return None;
    }
    Some((round6(lat)?, round6(lon)?))
}

/// Python `round(x, 6)` (exact decimal, ties to even).
fn round6(x: f64) -> Option<f64> {
    format!("{x:.6}").parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_drops_controls_and_limits() {
        assert_eq!(clean("  a\u{0}b\nc\u{200b}\t "), "ab\nc");
        assert_eq!(clean(&"x".repeat(600)).len(), MAX_TEXT);
        assert_eq!(clean("\u{a0}é\u{2028}"), "é");
    }

    #[test]
    fn place_rules() {
        assert_eq!(place(0.0, 0.0), None);
        assert_eq!(place(91.0, 0.0), None);
        assert_eq!(place(1.234_567_5, -2.0), Some((1.234_568, -2.0)));
    }
}
