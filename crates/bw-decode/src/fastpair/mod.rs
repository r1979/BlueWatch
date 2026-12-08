//! Google Fast Pair: the Model ID registry, the Battery Notification decoder, and the pure
//! parts of the Key-based Pairing anti-spoof check (port of 2.1 `fastpair_models.py` and the
//! non-I/O half of `fastpair.py`).
//!
//! The GATT exchange itself belongs to `bw-radio-ble` and only runs where the plan allows
//! active probing (§8.2, §11 C7); this module never touches a radio. The ECDH step lives
//! there too: it needs a fresh ephemeral key, and this crate has no randomness.

mod models;

use aes::Aes128;
use aes::cipher::{Array, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use sha2::{Digest, Sha256};

use crate::py;

/// One entry of the bundled Fast Pair Model ID registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FastPairModel {
    /// Product name.
    pub name: &'static str,
    /// Manufacturer, when the registry gives one.
    pub manufacturer: Option<&'static str>,
    /// Google's device category: an enum name (`"HEADPHONES"`) or a raw ordinal (`"11"`).
    pub device_type_raw: Option<&'static str>,
}

fn is_fastpair_key(key: &str) -> bool {
    key.to_lowercase().replace('-', "").starts_with("0000fe2c")
}

/// The 3-byte discoverable Model ID under the Fast Pair service UUID, as lowercase hex.
#[must_use]
pub fn model_id_from_service_data(service_data: &[(String, Vec<u8>)]) -> Option<String> {
    service_data
        .iter()
        .find(|(k, v)| is_fastpair_key(k) && v.len() == 3)
        .map(|(_, v)| crate::bytes::hex_upper(v).to_lowercase())
}

/// Look up a Model ID given as hex (any case), the way 2.1 keys its registry
/// (`format(id, "06x")`).
#[must_use]
pub fn lookup_fastpair_model(model_id_hex: &str) -> Option<&'static FastPairModel> {
    let hex = model_id_hex.to_lowercase();
    let canonical = hex.len() >= 6
        && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && (hex.len() == 6 || !hex.starts_with('0'));
    if !canonical {
        return None;
    }
    let id = u32::from_str_radix(&hex, 16).ok()?;
    let i = models::MODELS.binary_search_by_key(&id, |(k, _)| *k).ok()?;
    models::MODELS.get(i).map(|(_, m)| m)
}

/// The registry entry for the Model ID an advertisement carries, if known.
#[must_use]
pub fn identify_fastpair_device(
    service_data: &[(String, Vec<u8>)],
) -> Option<&'static FastPairModel> {
    lookup_fastpair_model(&model_id_from_service_data(service_data)?)
}

/// One component's battery state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatteryComponent {
    /// `left`, `right`, `case`, or `component_N` past the third.
    pub label: String,
    /// Charging bit.
    pub charging: bool,
    /// Percentage, or `None` when the component reports 127 (absent or unknown).
    pub pct: Option<u8>,
}

/// The Battery Notification extension of a Fast Pair Account Advertising payload; port of
/// 2.1 `decode_fastpair_battery`. `None` without one.
#[must_use]
pub fn decode_fastpair_battery(
    service_data: &[(String, Vec<u8>)],
) -> Option<Vec<BatteryComponent>> {
    let (_, p) = service_data.iter().find(|(k, _)| is_fastpair_key(k))?;
    if p.len() <= 3 {
        return None;
    }
    let nibble = |i: usize| p.get(i).map(|b| usize::from(b >> 4));
    let salt_header = nibble(1)?.checked_add(2)?;
    let battery_header = salt_header
        .checked_add(1)?
        .checked_add(nibble(salt_header)?)?;
    let count = nibble(battery_header)?;
    if count == 0 || battery_header.checked_add(count)? >= p.len() {
        return None;
    }
    let octets = p.get(battery_header.checked_add(1)?..=battery_header.checked_add(count)?)?;
    Some(
        octets
            .iter()
            .enumerate()
            .map(|(i, &octet)| BatteryComponent {
                label: match i {
                    0 => "left".into(),
                    1 => "right".into(),
                    2 => "case".into(),
                    _ => format!("component_{i}"),
                },
                charging: octet & 0x80 != 0,
                pct: Some(octet & 0x7F).filter(|&pct| pct != 127),
            })
            .collect(),
    )
}

/// A 64-byte Anti-Spoofing Public Key from an operator key-store entry, written as hex or
/// base64 (2.1's rules: all-hex means hex, anything else is lenient base64).
#[must_use]
pub fn parse_anti_spoofing_key(entry: &str) -> Option<[u8; 64]> {
    if entry.is_empty() {
        return None;
    }
    let bytes = if entry.chars().all(|c| c.is_ascii_hexdigit()) {
        py::fromhex(entry)?
    } else {
        py::b64decode(entry)?
    };
    bytes.try_into().ok()
}

/// AES-128 key for the handshake: the first 16 bytes of SHA-256 of the ECDH shared secret.
#[must_use]
pub fn derive_aes_key(shared_secret: &[u8]) -> [u8; 16] {
    let digest = Sha256::digest(shared_secret);
    let mut key = [0u8; 16];
    key.copy_from_slice(digest.get(..16).unwrap_or(&[0; 16]));
    key
}

/// The 16-byte verify-only Key-based Pairing request: type 0x00, flags 0x00 (no bonding),
/// the provider address, 6 bytes of padding and a 2-byte salt. `None` when the address is
/// not six colon-separated byte values (where 2.1 raises).
#[must_use]
pub fn build_request(provider_mac: &str, padding: [u8; 6], salt: [u8; 2]) -> Option<[u8; 16]> {
    let addr: Vec<u8> = provider_mac
        .split(':')
        .map(|part| py::int16(part).and_then(|v| u8::try_from(v).ok()))
        .collect::<Option<_>>()?;
    let addr: [u8; 6] = addr.try_into().ok()?;
    let mut out = [0u8; 16];
    let fields = [0x00, 0x00]
        .iter()
        .chain(&addr)
        .chain(&padding)
        .chain(&salt);
    for (slot, b) in out.iter_mut().zip(fields) {
        *slot = *b;
    }
    Some(out)
}

/// One AES-128-ECB block, as the spec mandates for this single-block exchange.
#[must_use]
pub fn encrypt_block(key: &[u8; 16], block: &[u8; 16]) -> [u8; 16] {
    let mut b = Array::from(*block);
    Aes128::new(&Array::from(*key)).encrypt_block(&mut b);
    b.into()
}

/// Inverse of [`encrypt_block`].
#[must_use]
pub fn decrypt_block(key: &[u8; 16], block: &[u8; 16]) -> [u8; 16] {
    let mut b = Array::from(*block);
    Aes128::new(&Array::from(*key)).decrypt_block(&mut b);
    b.into()
}

/// What the provider's reply says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KbpResponse {
    /// Fewer than 16 bytes: cannot be an encrypted reply.
    TooShort(usize),
    /// Decrypts to something other than a Key-based Pairing Response: not the genuine device.
    NotVerified,
    /// A genuine reply, echoing the provider's address (`AA:BB:..`, upper case).
    Verified {
        /// The address the provider reports for itself.
        provider_address: String,
    },
}

/// Check the provider's notification against the handshake key.
#[must_use]
pub fn parse_response(aes_key: &[u8; 16], response: &[u8]) -> KbpResponse {
    let Some(block) = response.first_chunk::<16>() else {
        return KbpResponse::TooShort(response.len());
    };
    let plain = decrypt_block(aes_key, block);
    match plain.split_first() {
        Some((0x01, rest)) => KbpResponse::Verified {
            provider_address: rest
                .iter()
                .take(6)
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join(":"),
        },
        _ => KbpResponse::NotVerified,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        KbpResponse, build_request, decrypt_block, encrypt_block, lookup_fastpair_model, models,
        parse_anti_spoofing_key, parse_response,
    };

    #[test]
    fn registry_sorted_and_lookup_is_canonical() {
        assert!(models::MODELS.is_sorted_by(|a, b| a.0 < b.0));
        let (id, model) = models::MODELS.first().unwrap();
        let hex = format!("{id:06x}");
        assert_eq!(lookup_fastpair_model(&hex), Some(model));
        assert_eq!(lookup_fastpair_model(&hex.to_uppercase()), Some(model));
        assert_eq!(lookup_fastpair_model(&format!("0{hex}")), None);
        assert_eq!(lookup_fastpair_model(""), None);
    }

    #[test]
    fn request_layout_and_round_trip() {
        let req = build_request("AA:BB:CC:DD:EE:FF", [1; 6], [2, 3]).unwrap();
        assert_eq!(req[..8], [0, 0, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF]);
        assert_eq!(req[14..], [2, 3]);
        assert_eq!(build_request("AA:BB", [0; 6], [0; 2]), None);
        assert_eq!(build_request("AA:BB:CC:DD:EE:100", [0; 6], [0; 2]), None);
        let key = [7u8; 16];
        let mut reply = [0u8; 16];
        reply[0] = 1;
        reply[1..7].copy_from_slice(&[0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF]);
        let wire = encrypt_block(&key, &reply);
        assert_eq!(decrypt_block(&key, &wire), reply);
        assert_eq!(
            parse_response(&key, &wire),
            KbpResponse::Verified {
                provider_address: "AA:BB:CC:DD:EE:FF".into()
            }
        );
        assert_eq!(parse_response(&key, &wire[..5]), KbpResponse::TooShort(5));
    }

    #[test]
    fn key_entries_hex_or_base64() {
        assert!(parse_anti_spoofing_key(&"ab".repeat(64)).is_some());
        assert!(parse_anti_spoofing_key(&"ab".repeat(63)).is_none());
        assert!(parse_anti_spoofing_key("").is_none());
    }
}
