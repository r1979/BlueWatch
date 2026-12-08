//! Device classification: port of 2.1 `classifier.classify_device_detail` and the helpers it
//! calls.
//!
//! The order of the checks is the 2.1 order and is load-bearing: the first signal that
//! decides wins. Data tables come from `tables.rs`, generated from the 2.1 sources by
//! `tools/golden/gen_tables.py`.
//!
//! Known deviations (plan §11): Python's `int(s, 16)` also accepts non-ASCII decimal digits
//! (`"٣٠٨٠"`); here only ASCII digits are read. 2.1's mDNS `hap-category:` scan iterates a
//! `set`, so with two conflicting categories its answer depends on the hash seed; here the
//! first one in input order wins.

mod helpers;
mod tables;

pub use helpers::{
    RotationCandidate, behavioral_fingerprint, decode_apple_activity, decode_drone_remote_id,
    decode_samsung_status, get_uuid_names, pick_rotation_match,
};

use std::sync::LazyLock;

use bw_model::{Confidence, DeviceType};
use regex::Regex;

use crate::adv::short_uuid;
use tables as t;

/// Everything the classifier looks at. Empty strings and empty collections count as absent,
/// as they do in 2.1.
#[derive(Debug, Clone, Copy, Default)]
pub struct ClassifyInput<'a> {
    /// Vendor name from the OUI or company-ID registry.
    pub vendor: Option<&'a str>,
    /// Advertised or announced name.
    pub name: Option<&'a str>,
    /// Service UUIDs, plus the pseudo-UUIDs other radios use (`wifi-sig:...`, `_ipp._tcp`,
    /// `hap-category:...`, `ble-sig:malformed`, `lorawan-operator`).
    pub service_uuids: &'a [String],
    /// Classic Bluetooth class of device.
    pub device_class: Option<u32>,
    /// Manufacturer data by company ID, in the order received, keys unique.
    pub manufacturer_data: &'a [(u16, Vec<u8>)],
    /// GAP Appearance.
    pub appearance: Option<u32>,
    /// Service data by UUID string, in the order received, keys unique.
    pub service_data: &'a [(String, Vec<u8>)],
    /// Address (`AA:BB:...`) or macOS CoreBluetooth UUID.
    pub mac: Option<&'a str>,
}

/// The classifier's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Classification {
    /// The type decided.
    pub device_type: DeviceType,
    /// How strong the deciding signal was; `None` exactly when the type is unknown.
    pub confidence: Option<Confidence>,
    /// A few words on what decided it (empty when unknown).
    pub reason: &'static str,
}

/// How strongly surveillance-camera clues point at a camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SurveillanceLevel {
    /// One weak clue.
    Low,
    /// A specific clue.
    Medium,
    /// Corroborated clues.
    High,
}

/// Flock / Axon / Raven / BodyWorn clues found in one observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurveillanceEvidence {
    /// Who probably made it.
    pub vendor: &'static str,
    /// How strong the clues are together.
    pub level: SurveillanceLevel,
    /// One label per clue, sorted by clue key.
    pub evidence: Vec<&'static str>,
    /// Whether the address is in Flock's or Axon's registered OUI block.
    pub registered_oui: bool,
}

// --- Constants (2.1 names) ------------------------------------------------------------------

const COMPANY_ID_APPLE: u16 = 0x004C;
const COMPANY_ID_FLIPPER: u16 = 0x0E29;
const COMPANY_ID_SWAPFIETS: u16 = 0x020F;
const COMPANY_ID_POLAR: u16 = 0x006B;
const COMPANY_ID_HUAWEI: u16 = 0x027D;
const COMPANY_ID_SONY: u16 = 0x012D;
const COMPANY_ID_EPSON: u16 = 0x0040;
const COMPANY_ID_TCL: u16 = 0x0BC6;
const COMPANY_ID_SAMSUNG: u16 = 0x0075;
const COMPANY_ID_XUNTONG: u16 = 0x09C8;
const COMPANY_ID_AXON: u16 = 0x034D;
const COMPANY_ID_META_PLATFORMS: u16 = 0x01AB;
const COMPANY_ID_META_PLATFORMS_TECH: u16 = 0x058E;
const COMPANY_ID_EVEN_REALITIES: u16 = 0x10F9;
const COMPANY_ID_VUZIX: u16 = 0x060C;
const COMPANY_ID_LUXOTTICA: u16 = 0x0D53;
const COMPANY_ID_SNAP: u16 = 0x03C2;
const COMPANY_ID_MICROSOFT: u16 = 0x0006;
const COMPANY_ID_DJI: u16 = 0x08AA;
const COMPANY_ID_ARUBA: u16 = 0x011B;
const COMPANY_ID_SAMSARA: u16 = 0x0B6B;

const FLIPPER_MAC_OUI: &str = "0C:FA:22";
const FLIPPER_MAC_OUI_LEGACY: &str = "80:E1:26";
const FLOCK_MAC_OUI: &str = "B4:1E:52";
const AXON_MAC_OUI: &str = "00:25:DF";
const AXON_BODYCAM_PREFIX: &str = "12:20:13";
const AXON_BWC_TAG: &[u8] = b"BWCDEVICE";
const AXON_BWC_TAG_REVERSED: &[u8] = b"ECIVEDCWB";
const BUSY_BAR_SHORT_UUID: u16 = 0x308A;
const RAVEN_SERVICE_RANGE: std::ops::RangeInclusive<u16> = 0x3100..=0x3500;
const FLOCK_GATT_SERVICE_UUID: &str = "e8ccbb38-9532-46a8-9fe5-1814df172e6f";

const TESLA_IBEACON_UUID: [u8; 16] = [
    0x74, 0x27, 0x8b, 0xda, 0xb6, 0x44, 0x45, 0x20, 0x8f, 0x0c, 0x72, 0x0e, 0xaf, 0x05, 0x99, 0x35,
];
const ARUBA_IBEACON_UUID: [u8; 16] = [
    0x41, 0x52, 0x55, 0x4e, 0xf9, 0x9b, 0x4a, 0x3b, 0x86, 0xd0, 0x94, 0x70, 0x70, 0x69, 0x3a, 0x78,
];

const APPLE_FINDMY: u8 = 0x12;
const APPLE_PROXIMITY_PAIRING: u8 = 0x07;
const APPLE_NEW_AIRTAG_PRODUCT: u8 = 0x05;
const APPLE_AIRPRINT: u8 = 0x03;
const APPLE_HOMEKIT: u8 = 0x06;
const APPLE_IBEACON: u8 = 0x02;
const APPLE_HEY_SIRI: u8 = 0x08;
const APPLE_HEY_SIRI_HOMEPOD: [u8; 2] = [0x00, 0x07];
const APPLE_IBEACON_MIN_BODY: usize = 21;
const APPLE_NEARBY_INFO: u8 = 0x10;
const APPLE_HANDOFF: u8 = 0x0C;

const REMOTE_ID_UUID: &str = "0000fffa00001000800000805f9b34fb";
const REMOTE_ID_APP_CODE: u8 = 0x0D;

// --- Regexes --------------------------------------------------------------------------------

type Lazy = LazyLock<Option<Regex>>;

macro_rules! regexes {
    ($($name:ident = $src:expr;)*) => {
        $(static $name: Lazy = LazyLock::new(|| Regex::new($src).ok());)*
        #[cfg(test)]
        static ALL_REGEXES: &[&Lazy] = &[$(&$name),*];
    };
}

regexes! {
    MACOS_UUID = t::RE_MACOS_UUID;
    TESLA_KEY = t::RE_TESLA_KEY;
    TESLA_KEY_LOOSE = t::RE_TESLA_KEY_LOOSE;
    ARUBA_NAME = t::RE_ARUBA_NAME;
    QUEST_NAME = t::RE_QUEST_NAME;
    TWO_WAY_RADIO = t::RE_TWO_WAY_RADIO;
    FLOCK_NAME = t::RE_FLOCK_NAME;
    FLOCK_WEAK_NAME = t::RE_FLOCK_WEAK_NAME;
    AXON_NAME = t::RE_AXON_NAME;
    BODYWORN_NAME = t::RE_BODYWORN_NAME;
    FLOCK_SERIAL_NAME = t::RE_FLOCK_SERIAL_NAME;
    MDNS_MAC_MODEL = t::RE_MDNS_MAC_MODEL;
    POLAR_STRAP = t::RE_POLAR_STRAP;
    JDY = t::RE_JDY;
    LIME = t::RE_LIME;
}

static CATALOG_NAME_RULES: LazyLock<Vec<(Regex, DeviceType)>> = LazyLock::new(|| {
    t::CATALOG_NAME_RULES
        .iter()
        .filter_map(|(src, ty)| Regex::new(src).ok().map(|re| (re, *ty)))
        .collect()
});

fn is_match(re: &Lazy, s: &str) -> bool {
    match &**re {
        Some(re) => re.is_match(s),
        None => false,
    }
}

// --- Small helpers --------------------------------------------------------------------------

fn non_empty(s: Option<&str>) -> Option<&str> {
    s.filter(|s| !s.is_empty())
}

fn lookup<K: PartialEq + Copy, V: Copy>(table: &[(K, V)], key: K) -> Option<V> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn lookup_str(table: &[(&str, DeviceType)], key: &str) -> Option<DeviceType> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// `str.lower().replace("-", "")`.
fn norm_uuid(u: &str) -> String {
    u.to_lowercase().replace('-', "")
}

/// Python's `str.isspace` (Unicode `White_Space` plus the four ASCII information separators).
fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `str.strip()`.
fn py_strip(s: &str) -> &str {
    s.trim_matches(py_space)
}

/// Bit 1 of `int(s, 16)`, or `None` where Python would raise. ASCII digits only.
///
/// Python accepts surrounding whitespace, a sign, a `0x` prefix and single underscores
/// between digits. Only the last digit and the sign decide bit 1.
fn py_int16_bit1(s: &str) -> Option<bool> {
    let s = py_strip(s);
    let (negative, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let s = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .map_or(s, |rest| rest.strip_prefix('_').unwrap_or(rest));
    let mut last = None;
    let mut prev_digit = false;
    for c in s.chars() {
        if c == '_' && prev_digit {
            prev_digit = false;
        } else {
            last = Some(c.to_digit(16)? & 3);
            prev_digit = true;
        }
    }
    let low = last.filter(|_| prev_digit)?;
    let low = if negative {
        low.wrapping_neg() & 3
    } else {
        low
    };
    Some(low & 2 != 0)
}

/// 2.1 `_short_uuid`: the 16-bit value of a `xxxx` or full SIG-base UUID string.
fn classifier_short_uuid(u: &str) -> Option<u16> {
    let u = u.to_lowercase();
    let digits = match u.chars().count() {
        4 => u.as_str(),
        36 if u.starts_with("0000") && u.ends_with("-0000-1000-8000-00805f9b34fb") => {
            u.get(4..8)?
        }
        _ => return None,
    };
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u16::from_str_radix(digits, 16).ok()
}

/// 2.1 `sigtypes._short`: like `classifier_short_uuid`, after removing dashes.
fn sig_short(u: &str) -> Option<u16> {
    let s = norm_uuid(u);
    let digits = match s.chars().count() {
        4 => s.as_str(),
        32 if s.starts_with("0000") && s.ends_with("00001000800000805f9b34fb") => s.get(4..8)?,
        _ => return None,
    };
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u16::from_str_radix(digits, 16).ok()
}

/// Apple Continuity TLVs; a zero length or an overrun ends the walk.
fn walk_apple_tlvs(payload: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    while let (Some(&ty), Some(&len)) = (payload.get(offset), payload.get(offset.saturating_add(1)))
    {
        if len == 0 {
            break;
        }
        let start = offset.saturating_add(2);
        let end = start.saturating_add(usize::from(len));
        let Some(body) = payload.get(start..end) else {
            break;
        };
        out.push((ty, body));
        offset = end;
    }
    out
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

struct Mfg<'a>(&'a [(u16, Vec<u8>)]);

impl<'a> Mfg<'a> {
    fn has(&self, id: u16) -> bool {
        self.0.iter().any(|(k, _)| *k == id)
    }
    fn has_any(&self, ids: &[u16]) -> bool {
        self.0.iter().any(|(k, _)| ids.contains(k))
    }
    /// `manufacturer_data.get(id)` when truthy (present and non-empty).
    fn get(&self, id: u16) -> Option<&'a [u8]> {
        self.0
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(_, v)| v.as_slice())
            .filter(|v| !v.is_empty())
    }
}

// --- Public helpers (2.1 names) -------------------------------------------------------------

/// Whether an address is a macOS CoreBluetooth UUID rather than a MAC.
#[must_use]
pub fn is_macos_uuid(address: &str) -> bool {
    is_match(&MACOS_UUID, address)
}

/// Whether a MAC is locally administered (randomized). `false` for macOS UUIDs and for
/// anything that does not parse.
#[must_use]
pub fn is_randomized_mac(mac: &str) -> bool {
    if is_macos_uuid(mac) {
        return false;
    }
    let first = mac.split(':').next().unwrap_or(mac);
    py_int16_bit1(first).unwrap_or(false)
}

/// Flock / Axon / Raven / BodyWorn surveillance-camera clues, or `None` when there are none
/// (or only a lone Flock-like word).
#[must_use]
#[expect(clippy::too_many_lines, reason = "one clue table, kept in 2.1's order")]
pub fn surveillance_evidence(input: &ClassifyInput<'_>) -> Option<SurveillanceEvidence> {
    use std::collections::BTreeSet;

    let mut clues: BTreeSet<&'static str> = BTreeSet::new();
    let mfg = Mfg(input.manufacturer_data);
    if let Some(mac) = non_empty(input.mac)
        && !is_macos_uuid(mac)
        && !is_randomized_mac(mac)
    {
        let mac_norm = mac.to_uppercase().replace('-', ":");
        if mac_norm.starts_with(FLOCK_MAC_OUI) {
            clues.insert("flock_oui");
        } else if mac_norm.starts_with(AXON_MAC_OUI) {
            clues.insert("axon_oui");
        }
    }
    if let Some(name) = non_empty(input.name) {
        let n = py_strip(name);
        if is_match(&FLOCK_NAME, n) {
            clues.insert("flock_name");
        } else if is_match(&AXON_NAME, n) {
            clues.insert("axon_name");
        } else if is_match(&BODYWORN_NAME, n) {
            clues.insert("bodyworn_name");
        } else if is_match(&FLOCK_WEAK_NAME, n) {
            clues.insert("flock_weak_name");
        } else if is_match(&FLOCK_SERIAL_NAME, n) {
            clues.insert("flock_serial_name");
        }
    }
    if mfg.has(COMPANY_ID_XUNTONG) {
        clues.insert("xuntong");
    }
    if mfg.has(COMPANY_ID_AXON) {
        clues.insert("axon_cid");
    }
    let blobs = input
        .manufacturer_data
        .iter()
        .map(|(_, v)| v)
        .chain(input.service_data.iter().map(|(_, v)| v));
    if blobs
        .into_iter()
        .any(|b| contains(b, AXON_BWC_TAG) || contains(b, AXON_BWC_TAG_REVERSED))
    {
        clues.insert("axon_bwc");
    }
    let mut raven: BTreeSet<u16> = BTreeSet::new();
    let uuids = input
        .service_uuids
        .iter()
        .chain(input.service_data.iter().map(|(k, _)| k));
    for u in uuids {
        if u.to_lowercase() == FLOCK_GATT_SERVICE_UUID {
            clues.insert("flock_gatt");
            continue;
        }
        match classifier_short_uuid(u) {
            Some(short) if RAVEN_SERVICE_RANGE.contains(&short) => {
                raven.insert(short);
            }
            Some(short) if t::AXON_SERVICE_SHORT_UUIDS.contains(&short) => {
                clues.insert("axon_uuid");
            }
            _ => {}
        }
    }
    if !raven.is_empty() {
        clues.insert(if raven.len() >= 2 {
            "raven_uuids"
        } else {
            "raven_uuid"
        });
    }

    if clues.is_empty() || (clues.len() == 1 && clues.contains("flock_weak_name")) {
        return None;
    }
    let has = |c: &str| clues.contains(c);
    let any = |cs: &[&str]| cs.iter().any(|c| clues.contains(c));
    let flock_named = any(&["flock_name", "flock_weak_name", "flock_serial_name"]);
    let axon_count = ["axon_name", "axon_oui", "axon_cid", "axon_uuid"]
        .iter()
        .filter(|c| clues.contains(*c))
        .count();
    let level = if (flock_named
        && any(&[
            "flock_oui",
            "xuntong",
            "raven_uuid",
            "raven_uuids",
            "flock_gatt",
        ]))
        || (has("flock_gatt") && has("flock_oui"))
        || axon_count >= 2
        || has("axon_bwc")
    {
        SurveillanceLevel::High
    } else if has("flock_name")
        || any(&[
            "axon_name",
            "axon_cid",
            "axon_uuid",
            "flock_gatt",
            "bodyworn_name",
        ])
        || has("raven_uuids")
    {
        SurveillanceLevel::Medium
    } else {
        SurveillanceLevel::Low
    };
    let only = |c: &str| clues.len() == 1 && clues.contains(c);
    let vendor = if any(&["axon_oui", "axon_name", "axon_cid", "axon_uuid", "axon_bwc"]) {
        "Axon"
    } else if has("bodyworn_name") {
        "BodyWorn (Utility)"
    } else if any(&["raven_uuid", "raven_uuids"])
        && !any(&["flock_oui", "flock_name", "flock_weak_name"])
    {
        "Flock Raven?"
    } else if only("xuntong") {
        "Xuntong / Flock?"
    } else if only("flock_serial_name") {
        "Flock battery?"
    } else {
        "Flock Safety"
    };
    let evidence = clues.iter().map(|c| surveillance_label(c)).collect();
    Some(SurveillanceEvidence {
        vendor,
        level,
        evidence,
        registered_oui: any(&["flock_oui", "axon_oui"]),
    })
}

fn surveillance_label(clue: &str) -> &'static str {
    match clue {
        "flock_oui" => "Flock OUI",
        "axon_oui" => "Axon OUI",
        "flock_name" => "Flock name",
        "flock_weak_name" => "Flock-like name",
        "flock_serial_name" => "10-digit serial name",
        "flock_gatt" => "Flock GATT service",
        "axon_name" => "Axon name",
        "xuntong" => "mfg 0x09C8",
        "axon_cid" => "Axon/TASER mfg 0x034D",
        "axon_uuid" => "Axon service UUID",
        "raven_uuid" => "Raven UUID",
        "raven_uuids" => "2+ Raven UUIDs",
        "axon_bwc" => "Axon body-cam tag (BWCDEVICE)",
        _ => "BodyWorn name",
    }
}

// --- Signal classifiers ---------------------------------------------------------------------

fn classify_mdns(name: Option<&str>, service_uuids: &[String], weak: bool) -> Option<DeviceType> {
    let services: Vec<String> = service_uuids
        .iter()
        .filter(|s| s.ends_with("._tcp") || s.starts_with("hap-category:"))
        .map(|s| s.to_lowercase())
        .collect();
    if services.is_empty() {
        return None;
    }
    let has = |x: &str| services.iter().any(|s| s == x);
    let lname = name.unwrap_or("").to_lowercase();
    if !weak {
        for s in &services {
            if let Some(cat) = s.strip_prefix("hap-category:")
                && let Some(mapped) = lookup_str(t::MDNS_HAP_TYPES, cat)
            {
                return Some(mapped);
            }
        }
        if has("_ipp._tcp") {
            return Some(DeviceType::Printer);
        }
        if has("_esphome._tcp") {
            return Some(DeviceType::SmartHome);
        }
        if has("_meshtastic._tcp") {
            return Some(DeviceType::Mesh);
        }
        if lname.contains("appletv") || lname.contains("apple tv") {
            return Some(DeviceType::Tv);
        }
        if lname.contains("audioaccessory") || lname.contains("homepod") {
            return Some(DeviceType::Speaker);
        }
        if lname.contains("macbook") {
            return Some(DeviceType::Laptop);
        }
        if lname.contains("imac")
            || lname.contains("macmini")
            || lname.contains("mac mini")
            || is_match(&MDNS_MAC_MODEL, &lname)
        {
            return Some(DeviceType::Computer);
        }
        return None;
    }
    if [
        "_airplay._tcp",
        "_raop._tcp",
        "_spotify-connect._tcp",
        "_googlecast._tcp",
        "_yandexio._tcp",
    ]
    .iter()
    .any(|s| has(s))
    {
        return Some(DeviceType::Speaker);
    }
    if has("_smb._tcp") || has("_ssh._tcp") {
        return Some(DeviceType::Computer);
    }
    None
}

fn wifi_tags(service_uuids: &[String]) -> impl Iterator<Item = &str> {
    service_uuids
        .iter()
        .filter_map(|s| s.strip_prefix("wifi-sig:"))
}

fn classify_wifi(service_uuids: &[String]) -> Option<DeviceType> {
    let types: Vec<DeviceType> = wifi_tags(service_uuids)
        .filter_map(|tag| lookup_str(t::WIFI_TAG_TYPES, tag))
        .collect();
    if types.contains(&DeviceType::Attack) {
        return Some(DeviceType::Attack);
    }
    types.first().copied()
}

fn wifi_grade(service_uuids: &[String], want: DeviceType) -> Confidence {
    let tags: Vec<&str> = wifi_tags(service_uuids)
        .filter(|tag| lookup_str(t::WIFI_TAG_TYPES, tag) == Some(want))
        .collect();
    if tags.iter().any(|tag| t::WIFI_HIGH_TAGS.contains(tag)) {
        return Confidence::High;
    }
    if !tags.is_empty() && tags.iter().all(|tag| t::WIFI_LOW_TAGS.contains(tag)) {
        return Confidence::Low;
    }
    Confidence::Medium
}

fn identify_fastpair_type(service_data: &[(String, Vec<u8>)]) -> Option<DeviceType> {
    let (_, id) = service_data
        .iter()
        .find(|(k, v)| norm_uuid(k).starts_with("0000fe2c") && v.len() == 3)?;
    let &[a, b, c] = id.as_slice() else {
        return None;
    };
    let id = u32::from_be_bytes([0, a, b, c]);
    t::FASTPAIR_MODELS
        .binary_search_by_key(&id, |(k, _)| *k)
        .ok()
        .and_then(|i| t::FASTPAIR_MODELS.get(i))
        .map(|(_, ty)| *ty)
}

fn identify_samsung_type(mfg: &Mfg<'_>, service_data: &[(String, Vec<u8>)]) -> Option<DeviceType> {
    if let Some([0x42, 0x04, class, ..]) = mfg.get(COMPANY_ID_SAMSUNG) {
        let ty = match class & 0x0F {
            0x01 | 0x06 => Some(DeviceType::Tv),
            0x03 => Some(DeviceType::Speaker),
            0x05 => Some(DeviceType::SmartHome),
            _ => None,
        };
        if ty.is_some() {
            return ty;
        }
    }
    service_data
        .iter()
        .any(|(k, _)| norm_uuid(k).starts_with("0000fd69"))
        .then_some(DeviceType::Phone)
}

fn is_drone_remote_id(service_data: &[(String, Vec<u8>)]) -> bool {
    service_data
        .iter()
        .any(|(k, v)| norm_uuid(k) == REMOTE_ID_UUID && v.first() == Some(&REMOTE_ID_APP_CODE))
}

fn is_dult_tracker(service_data: &[(String, Vec<u8>)]) -> bool {
    service_data
        .iter()
        .find(|(k, _)| norm_uuid(k).starts_with("0000fcb2"))
        .is_some_and(|(_, v)| v.len() >= 2)
}

fn is_find_hub(service_data: &[(String, Vec<u8>)]) -> bool {
    service_data
        .iter()
        .find(|(k, _)| short_uuid(k) == Some(0xFEAA))
        .is_some_and(|(_, d)| {
            matches!(d.first(), Some(0x40 | 0x41)) && matches!(d.len(), 21 | 22 | 33 | 34)
        })
}

fn classify_dji(payload: &[u8]) -> Option<DeviceType> {
    let model = u16::from_le_bytes([*payload.first()?, *payload.get(1)?]);
    if t::DJI_DRONE_MODEL_IDS.contains(&model) {
        Some(DeviceType::Drone)
    } else if t::DJI_CAMERA_MODEL_IDS.contains(&model) {
        Some(DeviceType::Camera)
    } else if t::DJI_POWER_MODEL_IDS.contains(&model) {
        Some(DeviceType::SmartHome)
    } else {
        None
    }
}

fn classify_by_manufacturer_data(mfg: &Mfg<'_>) -> Option<DeviceType> {
    if mfg.0.is_empty() {
        return None;
    }
    if mfg.has(COMPANY_ID_FLIPPER) {
        return Some(DeviceType::SmartHome);
    }
    if mfg.has_any(&[
        COMPANY_ID_META_PLATFORMS,
        COMPANY_ID_EVEN_REALITIES,
        COMPANY_ID_VUZIX,
        COMPANY_ID_LUXOTTICA,
        COMPANY_ID_SNAP,
    ]) {
        return Some(DeviceType::Glasses);
    }
    if mfg.has(COMPANY_ID_META_PLATFORMS_TECH) {
        let payload = mfg.get(COMPANY_ID_META_PLATFORMS_TECH).unwrap_or(&[]);
        return Some(if contains(payload, b"META_RB_GLASS") {
            DeviceType::Glasses
        } else {
            DeviceType::Gaming
        });
    }
    if mfg.has_any(t::SMART_LOCK_COMPANY_IDS) {
        return Some(DeviceType::Lock);
    }
    if let Some(ty) = mfg.get(COMPANY_ID_DJI).and_then(classify_dji) {
        return Some(ty);
    }
    if let Some([1, kind, ..]) = mfg.get(COMPANY_ID_MICROSOFT)
        && let Some(ty) = lookup(t::MS_SWIFT_PAIR_TYPES, u16::from(kind & 0x1F))
    {
        return Some(ty);
    }
    if let Some(apple) = mfg.get(COMPANY_ID_APPLE) {
        for (ty, body) in walk_apple_tlvs(apple) {
            match ty {
                APPLE_FINDMY => return Some(DeviceType::Tracker),
                APPLE_PROXIMITY_PAIRING if body.first() == Some(&APPLE_NEW_AIRTAG_PRODUCT) => {
                    return Some(DeviceType::Tracker);
                }
                APPLE_AIRPRINT => return Some(DeviceType::Printer),
                APPLE_HOMEKIT => return Some(DeviceType::SmartHome),
                APPLE_HEY_SIRI
                    if body.len() == 7 && body.get(4..6) == Some(&APPLE_HEY_SIRI_HOMEPOD[..]) =>
                {
                    return Some(DeviceType::Speaker);
                }
                APPLE_IBEACON if body.len() >= APPLE_IBEACON_MIN_BODY => {
                    let uuid = body.get(..16);
                    return Some(if uuid == Some(&TESLA_IBEACON_UUID[..]) {
                        DeviceType::Vehicle
                    } else if uuid == Some(&ARUBA_IBEACON_UUID[..]) {
                        DeviceType::Network
                    } else {
                        DeviceType::Beacon
                    });
                }
                _ => {}
            }
        }
    }
    if mfg.get(COMPANY_ID_ARUBA).and_then(<[u8]>::first) == Some(&0x08) {
        return Some(DeviceType::Network);
    }
    if mfg.has_any(t::VEHICLE_OEM_COMPANY_IDS)
        || mfg.has_any(t::VEHICLE_TPMS_COMPANY_IDS)
        || mfg.has(COMPANY_ID_SAMSARA)
    {
        return Some(DeviceType::Vehicle);
    }
    if mfg.has_any(t::SMART_HOME_COMPANY_IDS) {
        return Some(DeviceType::SmartHome);
    }
    None
}

fn mfg_grade(mfg: &Mfg<'_>, ty: DeviceType) -> Confidence {
    if mfg.has(COMPANY_ID_FLIPPER) {
        return Confidence::High;
    }
    if mfg.has(COMPANY_ID_APPLE) {
        return if ty == DeviceType::Beacon {
            Confidence::Medium
        } else {
            Confidence::High
        };
    }
    if (mfg.has(COMPANY_ID_META_PLATFORMS_TECH) && ty == DeviceType::Glasses)
        || mfg.has_any(&[COMPANY_ID_DJI, COMPANY_ID_MICROSOFT, COMPANY_ID_ARUBA])
    {
        return Confidence::High;
    }
    Confidence::Medium
}

/// The first `SERVICE_UUID_PATTERNS` entry found in the first UUID that has one.
fn uuid_match<'a, I: IntoIterator<Item = &'a String>>(
    uuids: I,
) -> Option<(&'static str, DeviceType)> {
    uuids.into_iter().find_map(|u| {
        let u = norm_uuid(u);
        t::SERVICE_UUID_PATTERNS
            .iter()
            .find(|(p, _)| u.contains(p))
            .copied()
    })
}

fn uuid_grade(pattern: &str) -> Confidence {
    if pattern.starts_with("6e40") {
        Confidence::Low
    } else if pattern.starts_with("000018") || pattern.starts_with("00002a") {
        Confidence::Medium
    } else {
        Confidence::High
    }
}

fn classify_by_appearance(appearance: Option<u32>) -> Option<DeviceType> {
    let category = u16::try_from(appearance?.checked_shr(6)?).ok()?;
    lookup(t::APPEARANCE_CATEGORIES, category)
}

fn classify_by_device_class(device_class: Option<u32>) -> Option<DeviceType> {
    let major = u16::try_from(device_class?.checked_shr(8)? & 0x1F).ok()?;
    lookup(t::DEVICE_CLASS_MAJORS, major)
}

fn sig_uuid_type<'a, I: IntoIterator<Item = &'a String>>(uuids: I) -> Option<DeviceType> {
    uuids
        .into_iter()
        .find_map(|u| sig_short(u).and_then(|s| lookup(t::SIG_UUID_TYPES, s)))
}

fn sig_company_type(mfg: &Mfg<'_>) -> Option<DeviceType> {
    mfg.0
        .iter()
        .find_map(|(k, _)| lookup(t::SIG_COMPANY_TYPES, *k))
}

fn classify_by_vendor_company_id(mfg: &Mfg<'_>) -> Option<DeviceType> {
    t::VENDOR_COMPANY_IDS
        .iter()
        .find(|(id, _)| mfg.has(*id))
        .map(|(_, ty)| *ty)
}

fn is_meter_model(name: &str) -> bool {
    let lower = name.to_lowercase();
    t::METER_MODEL_PREFIXES.iter().any(|p| lower.starts_with(p))
}

// --- The classifier -------------------------------------------------------------------------

const fn hit(
    device_type: DeviceType,
    confidence: Confidence,
    reason: &'static str,
) -> Classification {
    Classification {
        device_type,
        confidence: Some(confidence),
        reason,
    }
}

/// Classify a device; port of 2.1 `classify_device_detail`.
///
/// Priority: Fast Pair model ID > manufacturer data > service UUIDs > GAP Appearance >
/// name patterns > device class > company-ID vendor guess > vendor patterns.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "2.1's priority chain; splitting it would hide the order"
)]
pub fn classify_device_detail(input: &ClassifyInput<'_>) -> Classification {
    use Confidence::{High, Low, Medium};
    use DeviceType as T;

    let name = non_empty(input.name);
    let vendor = non_empty(input.vendor);
    let mac = non_empty(input.mac);
    let uuids = input.service_uuids;
    let svc = input.service_data;
    let mfg = Mfg(input.manufacturer_data);

    if let Some(ty) = classify_mdns(name, uuids, false) {
        let grade = if matches!(ty, T::Printer | T::SmartHome | T::Mesh) {
            High
        } else {
            Medium
        };
        return hit(ty, grade, "the device's own LAN announcement");
    }
    if uuids.iter().any(|u| u == "lorawan-operator") {
        return hit(
            T::Network,
            High,
            "LoRaWAN operator by its registered network address",
        );
    }
    if let Some(ty) = classify_wifi(uuids) {
        return hit(ty, wifi_grade(uuids, ty), "Wi-Fi signature");
    }
    if uuids.iter().any(|u| u == "ble-sig:malformed") {
        return hit(
            T::Attack,
            Medium,
            "keeps sending malformed Bluetooth adverts (fuzzer or crash tool)",
        );
    }
    if let Some(ty) = identify_fastpair_type(svc) {
        return hit(ty, High, "Google Fast Pair model ID");
    }
    if let Some(ty) = identify_samsung_type(&mfg, svc) {
        return hit(ty, High, "Samsung device-type field");
    }
    if is_drone_remote_id(svc) {
        return hit(T::Drone, High, "drone Remote ID broadcast");
    }
    if is_dult_tracker(svc) {
        return hit(T::Tracker, High, "DULT tracker broadcast");
    }
    if is_find_hub(svc) {
        return hit(T::Tracker, High, "Google Find Hub tag broadcast");
    }
    if let Some(name) = name {
        let lower = name.to_lowercase();
        if is_match(&TESLA_KEY, name) {
            return hit(T::Vehicle, Medium, "Tesla key name format");
        }
        if t::VEHICLE_TPMS_NAME_PREFIXES
            .iter()
            .any(|p| name.starts_with(p))
        {
            return hit(T::Vehicle, Medium, "tyre-sensor name");
        }
        if lower.contains("insta360") {
            return hit(T::Camera, Medium, "Insta360 name");
        }
        if is_match(&TESLA_KEY_LOOSE, name)
            && uuids.iter().any(|u| norm_uuid(u).contains("00001122"))
        {
            return hit(T::Vehicle, Medium, "Tesla key name and service");
        }
        if name == "Swapfiets"
            && mfg.has(COMPANY_ID_SWAPFIETS)
            && uuids.iter().any(|u| norm_uuid(u).contains("00001580"))
        {
            return hit(T::Vehicle, High, "Swapfiets name, company ID and service");
        }
        if is_match(&ARUBA_NAME, name) {
            return hit(T::Network, Medium, "Aruba access-point name format");
        }
        if lower.contains("polar") && mfg.has(COMPANY_ID_POLAR) {
            return hit(T::Watch, High, "Polar name and company ID");
        }
        if name.starts_with("Polar ") {
            let ty = if is_match(&POLAR_STRAP, name) {
                T::Wearable
            } else {
                T::Watch
            };
            return hit(ty, Medium, "Polar product name");
        }
        if lower.contains("huawei") && mfg.has(COMPANY_ID_HUAWEI) {
            return hit(T::Phone, Medium, "Huawei name and company ID");
        }
        if (lower.contains("smarteyeglass") && mfg.has(COMPANY_ID_SONY))
            || (lower.contains("moverio") && mfg.has(COMPANY_ID_EPSON))
            || (lower.contains("rayneo") && mfg.has(COMPANY_ID_TCL))
        {
            return hit(T::Glasses, High, "product name and maker's company ID");
        }
        if lower.starts_with("meta rb display") {
            return hit(T::Glasses, Medium, "Ray-Ban Meta Display name");
        }
        if is_match(&QUEST_NAME, name) {
            return hit(T::Gaming, Medium, "Meta Quest name");
        }
        if is_match(&TWO_WAY_RADIO, py_strip(name)) {
            return hit(T::Radio, Medium, "radio product name");
        }
    }

    let all_uuids = || uuids.iter().chain(svc.iter().map(|(k, _)| k));
    if all_uuids().any(|u| t::TWO_WAY_RADIO_SERVICE_UUIDS.contains(&norm_uuid(u).as_str())) {
        return hit(T::Radio, High, "radio accessory service");
    }
    let shorts: Vec<u16> = all_uuids()
        .filter_map(|u| classifier_short_uuid(u))
        .collect();
    if shorts
        .iter()
        .any(|s| t::FLIPPER_ZERO_SHORT_UUIDS.contains(s))
    {
        return hit(T::Flipper, High, "Flipper Zero service");
    }
    if shorts.contains(&BUSY_BAR_SHORT_UUID) || mfg.has(COMPANY_ID_FLIPPER) {
        return hit(
            T::SmartHome,
            High,
            "Flipper Devices company ID or BUSY Bar service",
        );
    }
    if let Some(mac) = mac {
        let mac_norm = mac.to_uppercase().replace('-', ":");
        if mac_norm.starts_with(AXON_BODYCAM_PREFIX) {
            return hit(T::Camera, Medium, "Axon body-camera address prefix");
        }
        if mac_norm.starts_with(FLIPPER_MAC_OUI) || mac_norm.starts_with(FLIPPER_MAC_OUI_LEGACY) {
            return hit(T::Flipper, Medium, "Flipper Devices address block");
        }
    }
    if let Some(ev) = surveillance_evidence(input)
        && (ev.level != SurveillanceLevel::Low || ev.registered_oui)
    {
        let grade = if ev.level == SurveillanceLevel::High {
            High
        } else {
            Medium
        };
        return hit(T::Camera, grade, "surveillance-camera clues");
    }
    if let Some(ty) = classify_by_manufacturer_data(&mfg) {
        return hit(ty, mfg_grade(&mfg, ty), "manufacturer data");
    }
    if let Some((pattern, ty)) = uuid_match(uuids) {
        return hit(ty, uuid_grade(pattern), "service UUID");
    }
    if let Some((pattern, ty)) = uuid_match(svc.iter().map(|(k, _)| k)) {
        return hit(ty, uuid_grade(pattern), "service-data UUID");
    }
    if let Some(ty) = classify_by_appearance(input.appearance) {
        return hit(ty, Medium, "the device's declared appearance");
    }
    if let Some(ty) = sig_uuid_type(all_uuids()) {
        return hit(ty, Medium, "UUID registered to a Bluetooth SIG member");
    }
    if let Some(name) = name
        && let Some(found) = classify_by_name(name)
    {
        return found;
    }
    if let Some(ty) = classify_by_device_class(input.device_class) {
        return hit(ty, Medium, "Classic Bluetooth device class");
    }
    if let Some(apple) = mfg.get(COMPANY_ID_APPLE)
        && walk_apple_tlvs(apple)
            .iter()
            .any(|(ty, _)| matches!(*ty, APPLE_NEARBY_INFO | APPLE_HANDOFF))
    {
        return hit(
            T::Phone,
            Low,
            "Apple Nearby/Handoff message (most often a phone)",
        );
    }
    if let Some(ty) = classify_by_vendor_company_id(&mfg).or_else(|| sig_company_type(&mfg)) {
        return hit(ty, Low, "company ID only");
    }
    if let Some(vendor) = vendor {
        let lower = vendor.to_lowercase();
        let randomized = mac.is_some_and(is_randomized_mac);
        for (pattern, ty) in t::VENDOR_PATTERNS {
            if lower.contains(pattern) {
                // "apple" -> phone is only a guess from a real Apple OUI, never from the
                // company-ID fallback a randomized address gets.
                if *pattern == "apple" && *ty == T::Phone && randomized {
                    continue;
                }
                return hit(*ty, Low, "vendor name only");
            }
        }
    }
    if let Some(ty) = classify_mdns(name, uuids, true) {
        return hit(ty, Low, "LAN services only");
    }
    Classification {
        device_type: T::Unknown,
        confidence: None,
        reason: "",
    }
}

/// Common words in names, checked in this order (2.1 "Common name patterns").
const NAME_WORDS: &[(&[&str], DeviceType)] = &[
    (
        &["iphone", "android", "pixel", "galaxy s", "galaxy z"],
        DeviceType::Phone,
    ),
    (&["ipad", "tab", "tablet"], DeviceType::Tablet),
    (
        &["macbook", "thinkpad", "xps", "laptop"],
        DeviceType::Laptop,
    ),
    (
        &["imac", "mac mini", "mac pro", "desktop"],
        DeviceType::Computer,
    ),
    (&["watch", "band", "mi band"], DeviceType::Watch),
    (
        &["airpod", "buds", "earbuds", "headphone"],
        DeviceType::Headphones,
    ),
    (&["homepod", "echo", "speaker"], DeviceType::Speaker),
    (&["tv", "roku", "firestick", "chromecast"], DeviceType::Tv),
    (
        &["car", "vehicle", "model 3", "model y", "model s", "tpms"],
        DeviceType::Vehicle,
    ),
];

/// `rtl_433` weather-station, remote and doorbell model names.
const RTL433_SMART_HOME_WORDS: &[&str] = &[
    "lacrosse",
    "la crosse",
    "bresser",
    "auriol",
    "fineoffset",
    "fine offset",
    "oregon-th",
    "oregon scientific",
    "nexus-th",
    "wh1080",
    "wh31",
    "wh51",
    "wh65",
    "wh80",
    "wh90",
    "wh45",
    "ws80",
    "ws90",
    "somfy",
    "nice-flor",
    "dickert",
    "proflame",
    "instat",
    "watts-vision",
    "honeywell-activlink",
    "elro-db",
    "chuango",
    "cavius",
    "hcs200",
    "hcs300",
    "keeloq",
    "secplus",
];

/// The name-pattern stage of `classify_device_detail`.
fn classify_by_name(name: &str) -> Option<Classification> {
    use Confidence::{High, Low, Medium};
    use DeviceType as T;

    let lower = name.to_lowercase();
    let any_in = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    if matches!(name, "HC-03" | "HC-05" | "HC-06")
        || matches!(
            name,
            "HM-10" | "HMSoft" | "CC41-A" | "AT-09" | "BT05" | "MLT-BT05"
        )
        || is_match(&JDY, name)
    {
        return Some(hit(T::Skimmer, Low, "generic serial-module name"));
    }
    if name.starts_with("MeshCore-") || lower.contains("meshtastic") {
        return Some(hit(T::Mesh, Medium, "mesh firmware name"));
    }
    if name.starts_with("UVC G") && name.contains("Instant") {
        return Some(hit(T::Camera, Medium, "UniFi camera setup name"));
    }
    if ["Skydio", "Autel", "Hover", "HOVERAir", "ANAFI", "Bebop"]
        .iter()
        .any(|p| name.starts_with(p))
        || t::DRONE_NAME_PREFIXES.iter().any(|p| lower.starts_with(p))
        || lower.contains("skycontroller")
    {
        return Some(hit(T::Drone, Medium, "drone or controller name"));
    }
    if lower.starts_with("power2000") {
        return Some(hit(T::SmartHome, Medium, "DJI Power name"));
    }
    if name == "P mesh" {
        return Some(hit(T::SmartHome, Medium, "Plejd mesh name"));
    }
    if is_match(&LIME, name) {
        return Some(hit(T::Vehicle, Medium, "Lime scooter name"));
    }
    if name.starts_with("Chipolo") || name.starts_with("Pebblebee") || lower == "moto tag" {
        return Some(hit(T::Tracker, Medium, "tracker product name"));
    }
    if ["LOCKLY", "Lockly", "Kwikset"]
        .iter()
        .any(|p| name.starts_with(p))
    {
        return Some(hit(T::Lock, Medium, "lock product name"));
    }
    if name.starts_with("Helium") {
        return Some(hit(T::Mesh, Medium, "Helium hotspot name"));
    }
    if ["Fieldy", "Plaud Note", "Plaud NotePin"]
        .iter()
        .any(|p| name.starts_with(p))
    {
        return Some(hit(T::Wearable, Medium, "recorder product name"));
    }
    if let Some((_, ty)) = CATALOG_NAME_RULES.iter().find(|(re, _)| re.is_match(name)) {
        return Some(hit(*ty, Medium, "product name"));
    }
    for (words, ty) in NAME_WORDS {
        if any_in(words) || (*ty == T::Vehicle && any_in(t::VEHICLE_OEM_NAME_PATTERNS)) {
            return Some(hit(*ty, Low, "a word in the name"));
        }
    }
    if any_in(RTL433_SMART_HOME_WORDS) {
        return Some(hit(T::SmartHome, High, "rtl_433 protocol decode"));
    }
    if lower.contains("mbus") || lower.contains("m-bus") || is_meter_model(name) {
        return Some(hit(T::Meter, High, "rtl_433 protocol decode"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{
        ALL_REGEXES, CATALOG_NAME_RULES, ClassifyInput, classify_device_detail, is_randomized_mac,
        py_int16_bit1, t, walk_apple_tlvs,
    };
    use bw_model::{Confidence, DeviceType};

    #[test]
    fn every_regex_compiles() {
        assert!(ALL_REGEXES.iter().all(|re| re.is_some()));
        assert_eq!(CATALOG_NAME_RULES.len(), t::CATALOG_NAME_RULES.len());
    }

    #[test]
    fn fastpair_table_is_sorted_for_binary_search() {
        assert!(t::FASTPAIR_MODELS.is_sorted_by(|a, b| a.0 < b.0));
    }

    #[test]
    fn python_int_parsing_quirks() {
        assert_eq!(py_int16_bit1("5A"), Some(true));
        assert_eq!(py_int16_bit1(" 0x5a "), Some(true));
        assert_eq!(py_int16_bit1("0x_5_8"), Some(false));
        assert_eq!(py_int16_bit1("-2"), Some(true));
        assert_eq!(py_int16_bit1("-1"), Some(true));
        assert_eq!(py_int16_bit1("-4"), Some(false));
        assert_eq!(py_int16_bit1("5__A"), None);
        assert_eq!(py_int16_bit1("5A_"), None);
        assert_eq!(py_int16_bit1("_5A"), None);
        assert_eq!(py_int16_bit1("0x"), None);
        assert_eq!(py_int16_bit1(""), None);
        assert!(!is_randomized_mac("460649E9-2306-1FF2-1272-A8D9B9D9143D"));
        assert!(is_randomized_mac("5A:11:22:33:44:55"));
    }

    #[test]
    fn apple_walk_stops_on_zero_length_and_overrun() {
        assert_eq!(
            walk_apple_tlvs(&[0x10, 1, 7, 0x0C, 0, 1]),
            vec![(0x10, &[7u8][..])]
        );
        assert_eq!(walk_apple_tlvs(&[0x10, 5, 7]), Vec::<(u8, &[u8])>::new());
    }

    #[test]
    fn python_dollar_allows_one_trailing_newline() {
        let input = ClassifyInput {
            name: Some("iTAG\n"),
            ..ClassifyInput::default()
        };
        let got = classify_device_detail(&input);
        assert_eq!(
            (got.device_type, got.confidence),
            (DeviceType::Tracker, Some(Confidence::Medium))
        );
        let input = ClassifyInput {
            name: Some("iTAG\n\n"),
            ..ClassifyInput::default()
        };
        assert_eq!(
            classify_device_detail(&input).device_type,
            DeviceType::Unknown
        );
    }

    #[test]
    fn empty_input_is_unknown() {
        let got = classify_device_detail(&ClassifyInput::default());
        assert_eq!(got.device_type, DeviceType::Unknown);
        assert_eq!(got.confidence, None);
        assert_eq!(got.reason, "");
    }
}
