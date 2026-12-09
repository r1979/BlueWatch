//! Device type from one observation, as 2.1 `classifier.classify_device_detail`.
//!
//! The rules run in 2.1's order and the first that fires decides. Tables come from
//! `tables.rs`, generated from the 2.1 sources; name patterns are hand-written matchers with
//! Python `re` semantics (`pyre`, ADR-029).

use serde::Serialize;

use crate::py::{int_hex, is_space};
use crate::pyre::{
    all_of, before_end, ci_contains, ci_eq, ci_strip_prefix, dots, is_digit, is_hex, is_lower_hex,
    is_upper_hex, is_word, suffixes, take_while,
};
use crate::tables::{
    APPEARANCE_CATEGORIES, DEVICE_CLASS_MAJORS, DJI_CAMERA_MODELS, DJI_DRONE_MODELS,
    DJI_POWER_MODELS, DRONE_NAME_PREFIXES, FASTPAIR_TYPES, HAP_TYPES, METER_MODEL_PREFIXES,
    RADIO_SERVICE_UUIDS, SERVICE_UUID_PATTERNS, SIG_COMPANY_TYPES, SIG_UUID_TYPES, SMART_HOME_IDS,
    SMART_LOCK_IDS, SWIFT_PAIR_TYPES, VEHICLE_OEM_IDS, VEHICLE_OEM_NAMES, VEHICLE_TPMS_IDS,
    VENDOR_COMPANY_IDS, VENDOR_PATTERNS, WIFI_HIGH_TAGS, WIFI_LOW_TAGS, WIFI_TAG_TYPES,
};

/// What kind of device something is. Serializes to 2.1's type string.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceType {
    /// Phone.
    Phone,
    /// Tablet.
    Tablet,
    /// Laptop.
    Laptop,
    /// Desktop computer.
    Computer,
    /// Watch.
    Watch,
    /// Headphones, earbuds, headsets.
    Audio,
    /// Speaker.
    Speaker,
    /// TV or display.
    Tv,
    /// Vehicle or vehicle accessory.
    Vehicle,
    /// Smart-home device.
    Smart,
    /// Wearable.
    Wearable,
    /// Game console or input device.
    Gaming,
    /// Camera.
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
    /// Mesh radio node.
    Mesh,
    /// Possible card skimmer (generic serial module).
    Skimmer,
    /// Drone or its controller.
    Drone,
    /// Attack tool.
    Attack,
    /// Lock.
    Lock,
    /// Utility meter.
    Meter,
    /// Two-way radio.
    Radio,
    /// Medical device.
    Health,
    /// Not known.
    Unknown,
}

/// How specific the evidence for a type is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    /// A decoded field or a combination of independent clues.
    High,
    /// One specific clue.
    Medium,
    /// A broad hint (a word in the name, a company id).
    Low,
}

/// The decision: type, confidence (`None` only for [`DeviceType::Unknown`]) and a few words on
/// what decided it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Classification {
    /// The device type.
    pub device_type: DeviceType,
    /// The confidence grade.
    pub confidence: Option<Confidence>,
    /// What decided it, in 2.1's words (empty for unknown).
    pub reason: &'static str,
}

/// Everything known about one device. Empty strings and slices count as absent, as in 2.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct Observation<'a> {
    /// Vendor name (from the address block or company id).
    pub vendor: Option<&'a str>,
    /// Advertised or announced name.
    pub name: Option<&'a str>,
    /// Service UUIDs, plus the tag strings the Wi-Fi, mDNS and LoRaWAN sources put there.
    pub service_uuids: &'a [&'a str],
    /// Classic Bluetooth class of device.
    pub device_class: Option<i64>,
    /// Manufacturer data by company id, in advertised order.
    pub manufacturer_data: &'a [(u16, &'a [u8])],
    /// GAP Appearance.
    pub appearance: Option<i64>,
    /// Service data by UUID key, in advertised order.
    pub service_data: &'a [(&'a str, &'a [u8])],
    /// Address (MAC, or a macOS `CoreBluetooth` UUID).
    pub mac: Option<&'a str>,
}

const COMPANY_APPLE: u16 = 0x004C;
const COMPANY_MICROSOFT: u16 = 0x0006;
const COMPANY_SAMSUNG: u16 = 0x0075;
const COMPANY_DJI: u16 = 0x08AA;
const COMPANY_ARUBA: u16 = 0x011B;
const COMPANY_FLIPPER: u16 = 0x0E29;
const COMPANY_META_TECH: u16 = 0x058E;
const COMPANY_XUNTONG: u16 = 0x09C8;
const COMPANY_AXON: u16 = 0x034D;
const GLASSES_IDS: [u16; 5] = [0x01AB, 0x10F9, 0x060C, 0x0D53, 0x03C2];
const TESLA_IBEACON: [u8; 16] = [
    0x74, 0x27, 0x8b, 0xda, 0xb6, 0x44, 0x45, 0x20, 0x8f, 0x0c, 0x72, 0x0e, 0xaf, 0x05, 0x99, 0x35,
];
const ARUBA_IBEACON: [u8; 16] = [
    0x41, 0x52, 0x55, 0x4e, 0xf9, 0x9b, 0x4a, 0x3b, 0x86, 0xd0, 0x94, 0x70, 0x70, 0x69, 0x3a, 0x78,
];
const FLOCK_GATT: &str = "e8ccbb38-9532-46a8-9fe5-1814df172e6f";

impl<'a> Observation<'a> {
    fn mfg(&self, id: u16) -> Option<&'a [u8]> {
        self.manufacturer_data
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(_, v)| *v)
    }

    fn has_mfg(&self, id: u16) -> bool {
        self.mfg(id).is_some()
    }

    fn has_any_mfg(&self, ids: &[u16]) -> bool {
        ids.iter().any(|id| self.has_mfg(*id))
    }

    fn name(&self) -> Option<&'a str> {
        self.name.filter(|n| !n.is_empty())
    }

    fn mac(&self) -> Option<&'a str> {
        self.mac.filter(|m| !m.is_empty())
    }

    /// Service UUIDs, then service-data keys (2.1 `all_uuids`).
    fn all_uuids(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.service_uuids
            .iter()
            .copied()
            .chain(self.service_data.iter().map(|(k, _)| *k))
    }
}

/// `str.lower().replace("-", "")`.
fn norm(uuid: &str) -> String {
    uuid.to_lowercase().replace('-', "")
}

const fn found(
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

/// Classifies one observation (2.1 `classify_device_detail`): the first rule that fires
/// decides, in 2.1's order.
#[must_use]
pub fn classify(obs: &Observation<'_>) -> Classification {
    lan_and_broadcast_rules(obs)
        .or_else(|| early_name_rules(obs))
        .or_else(|| uuid_and_address_rules(obs))
        .or_else(|| radio_rules(obs))
        .or_else(|| obs.name().and_then(late_name_rules))
        .or_else(|| fallback_rules(obs))
        .unwrap_or(Classification {
            device_type: DeviceType::Unknown,
            confidence: None,
            reason: "",
        })
}

/// LAN announcements, Wi-Fi and LoRaWAN tags, and broadcast formats that name the product.
fn lan_and_broadcast_rules(obs: &Observation<'_>) -> Option<Classification> {
    use Confidence::{High, Medium};
    use DeviceType as T;
    if let Some(t) = classify_mdns(obs, false) {
        let grade = if matches!(t, T::Printer | T::Smart | T::Mesh) {
            High
        } else {
            Medium
        };
        return Some(found(t, grade, "the device's own LAN announcement"));
    }
    if obs.service_uuids.contains(&"lorawan-operator") {
        return Some(found(
            T::Network,
            High,
            "LoRaWAN operator by its registered network address",
        ));
    }
    if let Some((t, grade)) = classify_wifi(obs.service_uuids) {
        return Some(found(t, grade, "Wi-Fi signature"));
    }
    if obs.service_uuids.contains(&"ble-sig:malformed") {
        return Some(found(
            T::Attack,
            Medium,
            "keeps sending malformed Bluetooth adverts (fuzzer or crash tool)",
        ));
    }
    if let Some(t) = fastpair_type(obs) {
        return Some(found(t, High, "Google Fast Pair model ID"));
    }
    if let Some(t) = samsung_type(obs) {
        return Some(found(t, High, "Samsung device-type field"));
    }
    if is_drone_remote_id(obs) {
        return Some(found(T::Drone, High, "drone Remote ID broadcast"));
    }
    if is_dult_tracker(obs) {
        return Some(found(T::Tracker, High, "DULT tracker broadcast"));
    }
    is_find_hub(obs).then(|| found(T::Tracker, High, "Google Find Hub tag broadcast"))
}

/// Surveillance clues, manufacturer data, service UUIDs, Appearance and SIG member UUIDs.
fn radio_rules(obs: &Observation<'_>) -> Option<Classification> {
    use Confidence::{High, Medium};
    if let Some((level_high, _)) = surveillance(obs).filter(|(_, show)| *show) {
        let grade = if level_high { High } else { Medium };
        return Some(found(
            DeviceType::Camera,
            grade,
            "surveillance-camera clues",
        ));
    }
    if let Some(t) = classify_by_manufacturer_data(obs) {
        return Some(found(t, mfg_grade(obs, t), "manufacturer data"));
    }
    if let Some((t, pattern)) = uuid_pattern(obs.service_uuids.iter().copied()) {
        return Some(found(t, uuid_grade(pattern), "service UUID"));
    }
    if let Some((t, pattern)) = uuid_pattern(obs.service_data.iter().map(|(k, _)| *k)) {
        return Some(found(t, uuid_grade(pattern), "service-data UUID"));
    }
    if let Some(t) = obs.appearance.and_then(classify_by_appearance) {
        return Some(found(t, Medium, "the device's declared appearance"));
    }
    obs.all_uuids()
        .find_map(|u| sig_lookup(&SIG_UUID_TYPES, sig_short(u)?))
        .map(|t| found(t, Medium, "UUID registered to a Bluetooth SIG member"))
}

/// Weak signals after the names: device class, Apple Nearby/Handoff, company ids, vendor
/// name, LAN services.
fn fallback_rules(obs: &Observation<'_>) -> Option<Classification> {
    use Confidence::{Low, Medium};
    use DeviceType as T;
    if let Some(t) = obs.device_class.and_then(classify_by_device_class) {
        return Some(found(t, Medium, "Classic Bluetooth device class"));
    }
    if obs
        .mfg(COMPANY_APPLE)
        .is_some_and(|p| apple_tlvs(p).iter().any(|(t, _)| matches!(t, 0x10 | 0x0C)))
    {
        return Some(found(
            T::Phone,
            Low,
            "Apple Nearby/Handoff message (most often a phone)",
        ));
    }
    let by_company = VENDOR_COMPANY_IDS
        .iter()
        .find(|(id, _)| obs.has_mfg(*id))
        .map(|(_, t)| *t)
        .or_else(|| {
            obs.manufacturer_data
                .iter()
                .find_map(|(id, _)| sig_lookup(&SIG_COMPANY_TYPES, *id))
        });
    if let Some(t) = by_company {
        return Some(found(t, Low, "company ID only"));
    }
    if let Some(vendor) = obs.vendor.filter(|v| !v.is_empty()) {
        let lower = vendor.to_lowercase();
        // A broad "apple" vendor on a randomized address is not evidence of a phone.
        let random_apple = obs.mac().is_some_and(is_randomized_mac);
        if let Some((_, t)) = VENDOR_PATTERNS
            .iter()
            .filter(|(p, _)| !(*p == "apple" && random_apple))
            .find(|(p, _)| lower.contains(p))
        {
            return Some(found(*t, Low, "vendor name only"));
        }
    }
    classify_mdns(obs, true).map(|t| found(t, Low, "LAN services only"))
}

fn sig_lookup(table: &[(u16, DeviceType)], id: u16) -> Option<DeviceType> {
    table
        .binary_search_by_key(&id, |(k, _)| *k)
        .ok()
        .and_then(|i| table.get(i))
        .map(|(_, t)| *t)
}

// --- LAN, Wi-Fi and broadcast formats -----------------------------------------------------------

/// 2.1 `classify_mdns`. With several `hap-category:` entries 2.1 takes the first in set order,
/// which varies with the hash seed; this port takes the first listed.
fn classify_mdns(obs: &Observation<'_>, weak: bool) -> Option<DeviceType> {
    use DeviceType as T;
    let services: Vec<String> = obs
        .service_uuids
        .iter()
        .filter(|s| s.ends_with("._tcp") || s.starts_with("hap-category:"))
        .map(|s| s.to_lowercase())
        .collect();
    if services.is_empty() {
        return None;
    }
    let has = |s: &str| services.iter().any(|x| x == s);
    let lname = obs.name.unwrap_or_default().to_lowercase();
    let lname_has = |s: &str| lname.contains(s);
    if weak {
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
            return Some(T::Speaker);
        }
        return (has("_smb._tcp") || has("_ssh._tcp")).then_some(T::Computer);
    }
    let hap = services.iter().find_map(|s| {
        let category = s.strip_prefix("hap-category:")?;
        HAP_TYPES
            .iter()
            .find(|(k, _)| *k == category)
            .map(|(_, t)| *t)
    });
    if hap.is_some() {
        return hap;
    }
    if has("_ipp._tcp") {
        Some(T::Printer)
    } else if has("_esphome._tcp") {
        Some(T::Smart)
    } else if has("_meshtastic._tcp") {
        Some(T::Mesh)
    } else if lname_has("appletv") || lname_has("apple tv") {
        Some(T::Tv)
    } else if lname_has("audioaccessory") || lname_has("homepod") {
        Some(T::Speaker)
    } else if lname_has("macbook") {
        Some(T::Laptop)
    } else if lname_has("imac")
        || lname_has("macmini")
        || lname_has("mac mini")
        || has_mac_model(&lname)
    {
        Some(T::Computer)
    } else {
        None
    }
}

/// `re.search(r"\bmac\d+,\d+\b", s)`.
fn has_mac_model(s: &str) -> bool {
    let mut prev: Option<char> = None;
    for at in suffixes(s) {
        let boundary = prev.is_none_or(|p| !is_word(p));
        if let Some(rest) = at.strip_prefix("mac").filter(|_| boundary) {
            let (n, rest) = take_while(rest, usize::MAX, is_digit);
            if let Some(rest) = rest.strip_prefix(',').filter(|_| n > 0) {
                let (m, rest) = take_while(rest, usize::MAX, is_digit);
                // Greedy digits: the boundary must follow the last digit of the run.
                if m > 0 && rest.chars().next().is_none_or(|c| !is_word(c)) {
                    return true;
                }
            }
        }
        prev = at.chars().next();
    }
    false
}

/// 2.1 `classify_wifi` and `_wifi_grade`.
fn classify_wifi(uuids: &[&str]) -> Option<(DeviceType, Confidence)> {
    let tags: Vec<&str> = uuids
        .iter()
        .filter_map(|s| s.strip_prefix("wifi-sig:"))
        .collect();
    let tag_type = |tag: &str| {
        WIFI_TAG_TYPES
            .iter()
            .find(|(k, _)| *k == tag)
            .map(|(_, t)| *t)
    };
    let types: Vec<DeviceType> = tags.iter().filter_map(|t| tag_type(t)).collect();
    let want = if types.contains(&DeviceType::Attack) {
        DeviceType::Attack
    } else {
        *types.first()?
    };
    let matching: Vec<&str> = tags
        .iter()
        .copied()
        .filter(|t| tag_type(t) == Some(want))
        .collect();
    let grade = if matching.iter().any(|t| WIFI_HIGH_TAGS.contains(t)) {
        Confidence::High
    } else if !matching.is_empty() && matching.iter().all(|t| WIFI_LOW_TAGS.contains(t)) {
        Confidence::Low
    } else {
        Confidence::Medium
    };
    Some((want, grade))
}

/// 2.1 `identify_fastpair_type`: the first `0000fe2c…` key with a 3-byte value names the model.
fn fastpair_type(obs: &Observation<'_>) -> Option<DeviceType> {
    let id = obs.service_data.iter().find_map(|(k, v)| {
        let model: [u8; 3] = (*v).try_into().ok()?;
        norm(k).starts_with("0000fe2c").then_some(model)
    })?;
    let [a, b, c] = id;
    let id = u32::from_be_bytes([0, a, b, c]);
    FASTPAIR_TYPES
        .binary_search_by_key(&id, |(k, _)| *k)
        .ok()
        .and_then(|i| FASTPAIR_TYPES.get(i))
        .map(|(_, t)| *t)
}

/// 2.1 `identify_samsung_type`.
fn samsung_type(obs: &Observation<'_>) -> Option<DeviceType> {
    use DeviceType as T;
    if let Some([0x42, 0x04, class, ..]) = obs.mfg(COMPANY_SAMSUNG) {
        match class & 0x0F {
            0x01 | 0x06 => return Some(T::Tv),
            0x03 => return Some(T::Speaker),
            0x05 => return Some(T::Smart),
            _ => {}
        }
    }
    obs.service_data
        .iter()
        .any(|(k, _)| norm(k).starts_with("0000fd69"))
        .then_some(T::Phone)
}

/// 2.1 `is_drone_remote_id`: an Open Drone ID payload under the 0xFFFA UUID.
fn is_drone_remote_id(obs: &Observation<'_>) -> bool {
    obs.service_data
        .iter()
        .any(|(k, v)| v.first() == Some(&0x0D) && norm(k) == "0000fffa00001000800000805f9b34fb")
}

/// 2.1 `is_dult_tracker`: the first `0000fcb2…` key decides.
fn is_dult_tracker(obs: &Observation<'_>) -> bool {
    obs.service_data
        .iter()
        .find(|(k, _)| norm(k).starts_with("0000fcb2"))
        .is_some_and(|(_, v)| v.len() >= 2)
}

/// 2.1 `advdecode.is_find_hub(service_bytes(service_data, 0xFEAA))`.
fn is_find_hub(obs: &Observation<'_>) -> bool {
    obs.service_data
        .iter()
        .find(|(k, _)| crate::py::short_uuid(k) == Some(0xFEAA))
        .is_some_and(|(_, d)| {
            matches!(d.first(), Some(0x40 | 0x41)) && matches!(d.len(), 21 | 22 | 33 | 34)
        })
}

// --- Names checked before the radio-level signals -----------------------------------------------

fn early_name_rules(obs: &Observation<'_>) -> Option<Classification> {
    use Confidence::{High, Medium};
    use DeviceType as T;
    let name = obs.name()?;
    let lower = name.to_lowercase();
    let body = before_end(name);
    // ^S[0-9a-f]{16}C$
    if body
        .strip_prefix('S')
        .and_then(|r| r.strip_suffix('C'))
        .is_some_and(|hex| all_of(hex, 16, is_lower_hex))
    {
        return Some(found(T::Vehicle, Medium, "Tesla key name format"));
    }
    if name.starts_with("tsTPMS") || name.starts_with("FOBO") {
        return Some(found(T::Vehicle, Medium, "tyre-sensor name"));
    }
    if lower.contains("insta360") {
        return Some(found(T::Camera, Medium, "Insta360 name"));
    }
    // ^S[0-9A-Fa-f]{17}$ with a 0x1122 service
    if body
        .strip_prefix('S')
        .is_some_and(|hex| all_of(hex, 17, is_hex))
        && obs
            .service_uuids
            .iter()
            .any(|u| norm(u).contains("00001122"))
    {
        return Some(found(T::Vehicle, Medium, "Tesla key name and service"));
    }
    if name == "Swapfiets"
        && obs.has_mfg(0x020F)
        && obs
            .service_uuids
            .iter()
            .any(|u| norm(u).contains("00001580"))
    {
        return Some(found(
            T::Vehicle,
            High,
            "Swapfiets name, company ID and service",
        ));
    }
    // ^AP-[0-9a-f]{12}$, IGNORECASE
    if ci_strip_prefix(body, "ap-").is_some_and(|hex| all_of(hex, 12, is_hex)) {
        return Some(found(T::Network, Medium, "Aruba access-point name format"));
    }
    if lower.contains("polar") && obs.has_mfg(0x006B) {
        return Some(found(T::Watch, High, "Polar name and company ID"));
    }
    if let Some(model) = name.strip_prefix("Polar ") {
        // re.match(r"Polar (H\d|OH1|Verity)")
        let sensor = model
            .strip_prefix('H')
            .is_some_and(|r| r.chars().next().is_some_and(is_digit))
            || model.starts_with("OH1")
            || model.starts_with("Verity");
        let t = if sensor { T::Wearable } else { T::Watch };
        return Some(found(t, Medium, "Polar product name"));
    }
    if lower.contains("huawei") && obs.has_mfg(0x027D) {
        return Some(found(T::Phone, Medium, "Huawei name and company ID"));
    }
    if (lower.contains("smarteyeglass") && obs.has_mfg(0x012D))
        || (lower.contains("moverio") && obs.has_mfg(0x0040))
        || (lower.contains("rayneo") && obs.has_mfg(0x0BC6))
    {
        return Some(found(
            T::Glasses,
            High,
            "product name and maker's company ID",
        ));
    }
    if lower.starts_with("meta rb display") {
        return Some(found(T::Glasses, Medium, "Ray-Ban Meta Display name"));
    }
    if is_quest_name(body) {
        return Some(found(T::Gaming, Medium, "Meta Quest name"));
    }
    if is_radio_name(before_end(name.trim_matches(is_space))) {
        return Some(found(T::Radio, Medium, "radio product name"));
    }
    None
}

/// `^(Quest|Quest[ -].*|Meta Quest.*)$`, on the text before `$`.
fn is_quest_name(body: &str) -> bool {
    body == "Quest"
        || body
            .strip_prefix("Quest ")
            .or_else(|| body.strip_prefix("Quest-"))
            .or_else(|| body.strip_prefix("Meta Quest"))
            .is_some_and(dots)
}

/// 2.1 `_TWO_WAY_RADIO_RE`, on the stripped name before `$`.
fn is_radio_name(body: &str) -> bool {
    const EXACT: [&str; 21] = [
        "UV-PRO",
        "UV-50PRO",
        "GA-5WB",
        "VR-N75",
        "VR-N76",
        "VR-N7500",
        "VR-N7600",
        "DB50-B",
        "ICOM BT(ID-52)",
        "ICOM BT-002",
        "KHS-55BT",
        "SSM-BT10",
        "SSM-BT20",
        "BHM-88",
        "PTT-Z",
        "PTT-AZ",
        "PTT-Z01",
        "ICOM BT(IC-705)",
        "ICOM BT(ID-5200)",
        "ICOM BT-003",
        "walkie-talkie",
    ];
    EXACT.contains(&body)
        || body.strip_prefix("KHS-56BT").is_some_and(dots)
        || body.strip_prefix("TD-H9").is_some_and(dots)
        || body
            .strip_prefix("ASB")
            .is_some_and(|r| all_of(r, 6, |c| c.is_ascii_alphanumeric()))
        || body
            .strip_prefix("WM500_")
            .is_some_and(|r| all_of(r, 4, is_upper_hex))
}

// --- UUIDs and addresses ------------------------------------------------------------------------

/// 2.1 `_short_uuid`: the 16-bit value of `"xxxx"` or a full Bluetooth-base UUID.
fn short_uuid(uuid: &str) -> Option<u32> {
    const TAIL: &str = "-0000-1000-8000-00805f9b34fb";
    let u = uuid.to_lowercase();
    match u.chars().count() {
        4 => int_hex(&u),
        // 2.1 slices code points 4..8; "0000" and the tail are ASCII, so those code points are
        // the bytes between them.
        36 if u.starts_with("0000") && u.ends_with(TAIL) => {
            int_hex(u.get(4..u.len().checked_sub(TAIL.len())?)?)
        }
        _ => None,
    }
}

/// 2.1 `sigtypes._short`. 2.1 raises `ValueError` (an uncaught crash) for a SIG-base key whose
/// short part is not hex; here that key has no short form (docs/dev/follow-ups.md).
fn sig_short(uuid: &str) -> Option<u16> {
    const TAIL: &str = "00001000800000805f9b34fb";
    let s = norm(uuid);
    let short = match s.chars().count() {
        4 => int_hex(&s)?,
        32 if s.starts_with("0000") && s.ends_with(TAIL) => {
            int_hex(s.get(4..s.len().checked_sub(TAIL.len())?)?)?
        }
        _ => return None,
    };
    u16::try_from(short).ok()
}

fn uuid_and_address_rules(obs: &Observation<'_>) -> Option<Classification> {
    use Confidence::{High, Medium};
    use DeviceType as T;
    if obs
        .all_uuids()
        .any(|u| RADIO_SERVICE_UUIDS.contains(&norm(u).as_str()))
    {
        return Some(found(T::Radio, High, "radio accessory service"));
    }
    let shorts: Vec<u32> = obs.all_uuids().filter_map(short_uuid).collect();
    if shorts.iter().any(|s| (0x3080..=0x3083).contains(s)) {
        return Some(found(T::Flipper, High, "Flipper Zero service"));
    }
    if shorts.contains(&0x308A) || obs.has_mfg(COMPANY_FLIPPER) {
        return Some(found(
            T::Smart,
            High,
            "Flipper Devices company ID or BUSY Bar service",
        ));
    }
    if let Some(mac) = obs.mac() {
        let mac = mac.to_uppercase().replace('-', ":");
        if mac.starts_with("12:20:13") {
            return Some(found(T::Camera, Medium, "Axon body-camera address prefix"));
        }
        if mac.starts_with("0C:FA:22") || mac.starts_with("80:E1:26") {
            return Some(found(T::Flipper, Medium, "Flipper Devices address block"));
        }
    }
    None
}

/// 2.1 `is_macos_uuid`: `^[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-…-[0-9A-Fa-f]{12}$`.
fn is_macos_uuid(address: &str) -> bool {
    let mut parts = before_end(address).split('-');
    [8, 4, 4, 4, 12]
        .iter()
        .all(|n| parts.next().is_some_and(|p| all_of(p, *n, is_hex)))
        && parts.next().is_none()
}

/// 2.1 `is_randomized_mac`: bit 1 of `int(mac.split(":")[0], 16)`.
fn is_randomized_mac(mac: &str) -> bool {
    !is_macos_uuid(mac)
        && crate::py::int_hex_bit1(mac.split(':').next().unwrap_or_default()) == Some(true)
}

/// 2.1 `surveillance_evidence`, reduced to what `classify_device_detail` uses: whether the
/// grade is high, and whether it is reported at all (grade above low, or a registered OUI).
fn surveillance(obs: &Observation<'_>) -> Option<(bool, bool)> {
    let mut c = Clues::default();
    if let Some(mac) = obs
        .mac()
        .filter(|m| !is_macos_uuid(m) && !is_randomized_mac(m))
    {
        let mac = mac.to_uppercase().replace('-', ":");
        c.flock_oui = mac.starts_with("B4:1E:52");
        c.axon_oui = !c.flock_oui && mac.starts_with("00:25:DF");
    }
    if let Some(name) = obs.name() {
        let n = name.trim_matches(is_space);
        if is_flock_name(n) {
            c.flock_name = true;
        } else if ci_strip_prefix(n, "axon ").is_some_and(|r| {
            ["body", "flex", "fleet", "dock"]
                .iter()
                .any(|w| ci_strip_prefix(r, w).is_some())
        }) || ci_strip_prefix(n, "axon-x").is_some()
        {
            c.axon_name = true;
        } else if ci_contains(n, "bodyworn") {
            c.bodyworn_name = true;
        } else if is_flock_weak_name(n) {
            c.flock_weak_name = true;
        } else if all_of(before_end(n), 10, is_digit) {
            c.flock_serial_name = true;
        }
    }
    c.xuntong = obs.has_mfg(COMPANY_XUNTONG);
    c.axon_cid = obs.has_mfg(COMPANY_AXON);
    c.axon_bwc = obs
        .manufacturer_data
        .iter()
        .map(|(_, v)| *v)
        .chain(obs.service_data.iter().map(|(_, v)| *v))
        .any(|b| b.windows(9).any(|w| w == b"BWCDEVICE" || w == b"ECIVEDCWB"));
    let mut raven: Vec<u32> = Vec::new();
    for u in obs.all_uuids() {
        if u.to_lowercase() == FLOCK_GATT {
            c.flock_gatt = true;
            continue;
        }
        match short_uuid(u) {
            Some(s @ 0x3100..=0x3500) if !raven.contains(&s) => raven.push(s),
            Some(0xFC81 | 0xFE6B | 0xFE6C) => c.axon_uuid = true,
            _ => {}
        }
    }
    c.raven_uuid = raven.len() == 1;
    c.raven_uuids = raven.len() >= 2;
    c.grade()
}

/// The clue names of 2.1 `surveillance_evidence`.
#[derive(Default)]
#[expect(clippy::struct_excessive_bools, reason = "one flag per 2.1 clue name")]
struct Clues {
    flock_oui: bool,
    axon_oui: bool,
    flock_name: bool,
    axon_name: bool,
    bodyworn_name: bool,
    flock_weak_name: bool,
    flock_serial_name: bool,
    flock_gatt: bool,
    xuntong: bool,
    axon_cid: bool,
    axon_uuid: bool,
    axon_bwc: bool,
    raven_uuid: bool,
    raven_uuids: bool,
}

impl Clues {
    /// `(level is high, reported)`, or `None` when 2.1 returns no evidence.
    fn grade(&self) -> Option<(bool, bool)> {
        let all = [
            self.flock_oui,
            self.axon_oui,
            self.flock_name,
            self.axon_name,
            self.bodyworn_name,
            self.flock_weak_name,
            self.flock_serial_name,
            self.flock_gatt,
            self.xuntong,
            self.axon_cid,
            self.axon_uuid,
            self.axon_bwc,
            self.raven_uuid,
            self.raven_uuids,
        ];
        let count = all.iter().filter(|b| **b).count();
        if count == 0 || (count == 1 && self.flock_weak_name) {
            return None;
        }
        let flock_named = self.flock_name || self.flock_weak_name || self.flock_serial_name;
        let flock_radio = self.flock_oui
            || self.xuntong
            || self.raven_uuid
            || self.raven_uuids
            || self.flock_gatt;
        let axon = [self.axon_name, self.axon_oui, self.axon_cid, self.axon_uuid];
        let high = (flock_named && flock_radio)
            || (self.flock_gatt && self.flock_oui)
            || axon.iter().filter(|b| **b).count() >= 2
            || self.axon_bwc;
        let medium = self.flock_name
            || self.axon_name
            || self.axon_cid
            || self.axon_uuid
            || self.flock_gatt
            || self.bodyworn_name
            || self.raven_uuids;
        let registered = self.flock_oui || self.axon_oui;
        Some((high, high || medium || registered))
    }
}

/// 2.1 `_FLOCK_NAME_RE` (match, IGNORECASE) on the stripped name:
/// `^(flock|flck|flockcam|pigvision|penguin|fs ext battery|(flock|flck)[-_ ].+|penguin-\d{1,12}|fs-[0-9a-f]{4,8})$`.
fn is_flock_name(n: &str) -> bool {
    let body = before_end(n);
    [
        "flock",
        "flck",
        "flockcam",
        "pigvision",
        "penguin",
        "fs ext battery",
    ]
    .iter()
    .any(|w| ci_eq(body, w))
        || ["flock", "flck"].iter().any(|w| {
            ci_strip_prefix(body, w)
                .and_then(|r| r.strip_prefix(['-', '_', ' ']))
                .is_some_and(|r| !r.is_empty() && dots(r))
        })
        || ci_strip_prefix(body, "penguin-").is_some_and(|r| {
            let (k, rest) = take_while(r, 12, is_digit);
            k >= 1 && rest.is_empty()
        })
        || ci_strip_prefix(body, "fs-").is_some_and(|r| {
            let (k, rest) = take_while(r, 8, is_hex);
            k >= 4 && rest.is_empty()
        })
}

/// 2.1 `_FLOCK_WEAK_NAME_RE` (search, IGNORECASE): `flock|\b(condor|falcon|sparrow)\b`.
fn is_flock_weak_name(n: &str) -> bool {
    if ci_contains(n, "flock") {
        return true;
    }
    let mut prev: Option<char> = None;
    for at in suffixes(n) {
        if prev.is_none_or(|p| !is_word(p)) {
            let whole_word = ["condor", "falcon", "sparrow"].iter().any(|w| {
                ci_strip_prefix(at, w).is_some_and(|r| r.chars().next().is_none_or(|c| !is_word(c)))
            });
            if whole_word {
                return true;
            }
        }
        prev = at.chars().next();
    }
    false
}

// --- Manufacturer data --------------------------------------------------------------------------

/// 2.1 `_walk_apple_tlvs`: stops at a zero length or a length that overruns.
fn apple_tlvs(payload: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    let mut rest = payload;
    while let [t, len, tail @ ..] = rest {
        if *len == 0 {
            break;
        }
        let Some((body, next)) = tail.split_at_checked(usize::from(*len)) else {
            break;
        };
        out.push((*t, body));
        rest = next;
    }
    out
}

/// 2.1 `classify_by_manufacturer_data`.
fn classify_by_manufacturer_data(obs: &Observation<'_>) -> Option<DeviceType> {
    use DeviceType as T;
    if obs.manufacturer_data.is_empty() {
        return None;
    }
    if obs.has_mfg(COMPANY_FLIPPER) {
        return Some(T::Smart);
    }
    if obs.has_any_mfg(&GLASSES_IDS) {
        return Some(T::Glasses);
    }
    if let Some(payload) = obs.mfg(COMPANY_META_TECH) {
        let ray_ban = payload.windows(13).any(|w| w == b"META_RB_GLASS");
        return Some(if ray_ban { T::Glasses } else { T::Gaming });
    }
    if obs.has_any_mfg(&SMART_LOCK_IDS) {
        return Some(T::Lock);
    }
    if let Some([lo, hi, ..]) = obs.mfg(COMPANY_DJI) {
        let model = u16::from_le_bytes([*lo, *hi]);
        if DJI_DRONE_MODELS.contains(&model) {
            return Some(T::Drone);
        }
        if DJI_CAMERA_MODELS.contains(&model) {
            return Some(T::Camera);
        }
        if DJI_POWER_MODELS.contains(&model) {
            return Some(T::Smart);
        }
    }
    if let Some([1, kind, ..]) = obs.mfg(COMPANY_MICROSOFT) {
        let nibble = kind & 0x1F;
        if let Some((_, t)) = SWIFT_PAIR_TYPES.iter().find(|(k, _)| *k == nibble) {
            return Some(*t);
        }
    }
    if let Some(apple) = obs.mfg(COMPANY_APPLE) {
        for (kind, body) in apple_tlvs(apple) {
            match (kind, body) {
                (0x12, _) | (0x07, [0x05, ..]) => return Some(T::Tracker),
                (0x03, _) => return Some(T::Printer),
                (0x06, _) => return Some(T::Smart),
                (0x08, [_, _, _, _, 0x00, 0x07, _]) => return Some(T::Speaker),
                (0x02, b) if b.len() >= 21 => {
                    return Some(match b.get(..16) {
                        Some(u) if u == TESLA_IBEACON => T::Vehicle,
                        Some(u) if u == ARUBA_IBEACON => T::Network,
                        _ => T::Beacon,
                    });
                }
                _ => {}
            }
        }
    }
    if obs
        .mfg(COMPANY_ARUBA)
        .is_some_and(|p| p.first() == Some(&0x08))
    {
        return Some(T::Network);
    }
    if obs.has_any_mfg(&VEHICLE_OEM_IDS)
        || obs.has_any_mfg(&VEHICLE_TPMS_IDS)
        || obs.has_mfg(0x0B6B)
    {
        return Some(T::Vehicle);
    }
    obs.has_any_mfg(&SMART_HOME_IDS).then_some(T::Smart)
}

/// 2.1 `_mfg_grade`: decoded payloads are exact, a company id alone is a product range.
fn mfg_grade(obs: &Observation<'_>, t: DeviceType) -> Confidence {
    use Confidence::{High, Medium};
    if obs.has_mfg(COMPANY_FLIPPER) {
        High
    } else if obs.has_mfg(COMPANY_APPLE) {
        if t == DeviceType::Beacon {
            Medium
        } else {
            High
        }
    } else if (obs.has_mfg(COMPANY_META_TECH) && t == DeviceType::Glasses)
        || obs.has_any_mfg(&[COMPANY_DJI, COMPANY_MICROSOFT, COMPANY_ARUBA])
    {
        High
    } else {
        Medium
    }
}

/// 2.1 `classify_by_uuids` and `_uuid_match`: the first UUID that contains a known pattern.
fn uuid_pattern<'a>(uuids: impl Iterator<Item = &'a str>) -> Option<(DeviceType, &'static str)> {
    uuids.map(norm).find_map(|u| {
        SERVICE_UUID_PATTERNS
            .iter()
            .find(|(p, _)| u.contains(p))
            .map(|(p, t)| (*t, *p))
    })
}

/// 2.1 `_uuid_grade`.
fn uuid_grade(pattern: &str) -> Confidence {
    if pattern.starts_with("6e40") {
        Confidence::Low
    } else if pattern.starts_with("000018") || pattern.starts_with("00002a") {
        Confidence::Medium
    } else {
        Confidence::High
    }
}

/// 2.1 `classify_by_appearance`: the category is the top ten bits.
fn classify_by_appearance(appearance: i64) -> Option<DeviceType> {
    let category = appearance.checked_shr(6)?;
    APPEARANCE_CATEGORIES
        .iter()
        .find(|(k, _)| *k == category)
        .map(|(_, t)| *t)
}

/// 2.1 `classify_by_device_class`: the major class.
fn classify_by_device_class(device_class: i64) -> Option<DeviceType> {
    let major = device_class.checked_shr(8)? & 0x1F;
    DEVICE_CLASS_MAJORS
        .iter()
        .find(|(k, _)| *k == major)
        .map(|(_, t)| *t)
}

// --- Names checked after the radio-level signals ------------------------------------------------

fn late_name_rules(name: &str) -> Option<Classification> {
    product_name_rules(name)
        .or_else(|| catalog_name_type(name).map(|t| found(t, Confidence::Medium, "product name")))
        .or_else(|| word_rules(name))
}

/// Serial modules, mesh firmware, cameras, drones and other product names.
fn product_name_rules(name: &str) -> Option<Classification> {
    use Confidence::{Low, Medium};
    use DeviceType as T;
    let lower = name.to_lowercase();
    let has = |w: &str| lower.contains(w);
    let starts = |ws: &[&str]| ws.iter().any(|w| name.starts_with(w));
    let body = before_end(name);

    if ["HC-03", "HC-05", "HC-06"].contains(&name)
        || ["HM-10", "HMSoft", "CC41-A", "AT-09", "BT05", "MLT-BT05"].contains(&name)
        || ["JDY-08", "JDY-10", "JDY-16", "JDY-31"].contains(&body)
    {
        return Some(found(T::Skimmer, Low, "generic serial-module name"));
    }
    if name.starts_with("MeshCore-") || has("meshtastic") {
        return Some(found(T::Mesh, Medium, "mesh firmware name"));
    }
    if name.starts_with("UVC G") && name.contains("Instant") {
        return Some(found(T::Camera, Medium, "UniFi camera setup name"));
    }
    if starts(&["Skydio", "Autel", "Hover", "HOVERAir", "ANAFI", "Bebop"])
        || DRONE_NAME_PREFIXES.iter().any(|p| lower.starts_with(p))
        || has("skycontroller")
    {
        return Some(found(T::Drone, Medium, "drone or controller name"));
    }
    if lower.starts_with("power2000") {
        return Some(found(T::Smart, Medium, "DJI Power name"));
    }
    if name == "P mesh" {
        return Some(found(T::Smart, Medium, "Plejd mesh name"));
    }
    if body
        .strip_prefix("lime-")
        .is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_digit()))
    {
        return Some(found(T::Vehicle, Medium, "Lime scooter name"));
    }
    if starts(&["Chipolo", "Pebblebee"]) || lower == "moto tag" {
        return Some(found(T::Tracker, Medium, "tracker product name"));
    }
    if starts(&["LOCKLY", "Lockly", "Kwikset"]) {
        return Some(found(T::Lock, Medium, "lock product name"));
    }
    if name.starts_with("Helium") {
        return Some(found(T::Mesh, Medium, "Helium hotspot name"));
    }
    if starts(&["Fieldy", "Plaud Note", "Plaud NotePin"]) {
        return Some(found(T::Wearable, Medium, "recorder product name"));
    }
    None
}

/// A word anywhere in the name, and `rtl_433` model names.
fn word_rules(name: &str) -> Option<Classification> {
    use Confidence::{High, Low};
    use DeviceType as T;
    let lower = name.to_lowercase();
    let has = |w: &str| lower.contains(w);
    let any = |ws: &[&str]| ws.iter().any(|w| lower.contains(w));
    let word_rules: [(&[&str], DeviceType); 8] = [
        (
            &["iphone", "android", "pixel", "galaxy s", "galaxy z"],
            T::Phone,
        ),
        (&["ipad", "tab", "tablet"], T::Tablet),
        (&["macbook", "thinkpad", "xps", "laptop"], T::Laptop),
        (&["imac", "mac mini", "mac pro", "desktop"], T::Computer),
        (&["watch", "band", "mi band"], T::Watch),
        (&["airpod", "buds", "earbuds", "headphone"], T::Audio),
        (&["homepod", "echo", "speaker"], T::Speaker),
        (&["tv", "roku", "firestick", "chromecast"], T::Tv),
    ];
    if let Some((_, t)) = word_rules.iter().find(|(ws, _)| any(ws)) {
        return Some(found(*t, Low, "a word in the name"));
    }
    if any(&["car", "vehicle", "model 3", "model y", "model s", "tpms"]) || any(&VEHICLE_OEM_NAMES)
    {
        return Some(found(T::Vehicle, Low, "a word in the name"));
    }
    let rtl433 = "rtl_433 protocol decode";
    if any(&[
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
    ]) || any(&[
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
    ]) {
        return Some(found(T::Smart, High, rtl433));
    }
    if has("mbus") || has("m-bus") || METER_MODEL_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return Some(found(T::Meter, High, rtl433));
    }
    None
}

/// 2.1 `_CATALOG_NAME_RULES`: the first rule whose pattern `re.search`es the name.
#[expect(
    clippy::too_many_lines,
    reason = "one entry per 2.1 catalog rule, in 2.1's order"
)]
fn catalog_name_type(name: &str) -> Option<DeviceType> {
    use DeviceType as T;
    let body = before_end(name);
    let starts = |ws: &[&str]| ws.iter().any(|w| name.starts_with(w));
    let contains = |ws: &[&str]| ws.iter().any(|w| name.contains(w));
    let exact = |ws: &[&str]| ws.contains(&body);
    let rules: [(bool, DeviceType); 29] = [
        (is_sensor_name(body), T::Smart),
        (exact(&["Feniex 4200"]), T::Vehicle),
        (starts(&["70mai", "BlackVue"]), T::Vehicle),
        (exact(&["OBDII", "OBD BLE", "OBD2"]), T::Vehicle),
        (starts(&["Galaxy Buds", "Buds FE", "soundcore"]), T::Audio),
        (starts(&["Galaxy Watch"]), T::Watch),
        (starts(&["WHOOP", "Hume"]), T::Wearable),
        (starts(&["[AV]"]), T::Speaker),
        (
            starts(&["[TV]"])
                || contains(&["QLED", "The Frame", "Crystal UHD", "CU7000", "CU8000"]),
            T::Tv,
        ),
        (
            body.strip_prefix("ET-")
                .and_then(|r| r.strip_suffix(" Series"))
                .is_some_and(dots),
            T::Printer,
        ),
        (starts(&["U6-", "UXG"]), T::Network),
        (
            exact(&["MJ_HT_V1", "LYWSD03MMC", "LYWSD02", "MHO-C401"]),
            T::Smart,
        ),
        (
            starts(&[
                "LAP-",
                "Core300",
                "MELK-",
                "NEEWER",
                "Platco",
                "SleepTracker",
            ]),
            T::Smart,
        ),
        (body == "Cardo" || starts(&["FREECOM", "TOZO"]), T::Audio),
        (
            starts(&[
                "ELK-BLEDO",
                "GLI1050",
                "GR-AC_",
                "LG S77S",
                "[LG_MicrowaveOven]",
                "[LG_Oven]",
                "[LG_Refrigerator]",
                "[LG_Wall-Mount A/C]",
                "[LG_Washer]",
                "[LG_Window A/C]",
            ]),
            T::Smart,
        ),
        (starts(&["LG_Speaker"]), T::Speaker),
        (
            starts(&["GM_PEPS"])
                || body
                    .strip_prefix("Mazda")
                    .and_then(|r| r.strip_suffix("_SPL"))
                    .is_some_and(dots)
                || body == "ClearSky Smart Fleet"
                || name
                    .strip_prefix("ROVE")
                    .is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphabetic())),
            T::Vehicle,
        ),
        (starts(&["Mentra_Live", "XyBLE_", "Even G2_"]), T::Glasses),
        (
            [
                "solos",
                "airgo",
                "xreal",
                "nreal",
                "inmo",
                "rokid",
                "echo frames",
                "monocle",
            ]
            .iter()
            .any(|w| ci_strip_prefix(name, w).is_some()),
            T::Glasses,
        ),
        (
            body.strip_prefix("RNode ")
                .is_some_and(|r| all_of(r, 4, is_hex)),
            T::Mesh,
        ),
        (
            starts(&[
                "Burris_BTH",
                "Nighthunter ",
                "Nighthunter-",
                "STEINER Thermal Handheld",
                "Steiner LRF",
                "LRF X",
                "LRF1535",
            ]),
            T::Camera,
        ),
        (
            starts(&[
                "WirelessONE-",
                "DEI-",
                "LCIRemote",
                "ArrowQ",
                "Kia ",
                "AABL",
                "SmartSolar ",
                "SmartShunt ",
                "Cerbo GX ",
            ]) || body
                .strip_prefix("DL-")
                .is_some_and(|r| r.chars().count() == 10 && dots(r)),
            T::Vehicle,
        ),
        (starts(&["BlueParrott", "No Connect TB "]), T::Audio),
        (
            starts(&["OontZ", "ST-NIMBUS"]) || contains(&["AMBEO Soundbar"]),
            T::Speaker,
        ),
        (
            starts(&[
                "DREO",
                "ALPHA HWR",
                "LEDnetWF",
                "LHB-",
                "PrepWizard",
                "Pura-",
                "PCar-",
                "Rinnai ",
                "TM5040 ",
            ]),
            T::Smart,
        ),
        (
            starts(&["Kuna", "VIVINT-HUB-", "DBC350_", "HALIBUT2-"]),
            T::Camera,
        ),
        (body == "iTAG", T::Tracker),
        (starts(&["ResMed "]), T::Health),
        (body == "PORKCHOP" || starts(&["M5PORKCHOP"]), T::Attack),
    ];
    rules.iter().find(|(hit, _)| *hit).map(|(_, t)| *t)
}

/// First catalog rule:
/// `^(sps|tps|TP3[5-9]\d.*|GVH5\d{3}.*|Govee_H5\d{3}.*|Aranet4.*|ATC_[0-9A-F]{6}|Ruuvi [0-9A-F]{4})$`.
fn is_sensor_name(body: &str) -> bool {
    let digits_then_any = |rest: Option<&str>, n: usize| {
        rest.is_some_and(|r| {
            let (k, tail) = take_while(r, n, is_digit);
            k == n && dots(tail)
        })
    };
    let tp = body
        .strip_prefix("TP3")
        .and_then(|r| r.strip_prefix(['5', '6', '7', '8', '9']));
    ["sps", "tps"].contains(&body)
        || digits_then_any(tp, 1)
        || digits_then_any(body.strip_prefix("GVH5"), 3)
        || digits_then_any(body.strip_prefix("Govee_H5"), 3)
        || body.strip_prefix("Aranet4").is_some_and(dots)
        || body
            .strip_prefix("ATC_")
            .is_some_and(|r| all_of(r, 6, is_upper_hex))
        || body
            .strip_prefix("Ruuvi ")
            .is_some_and(|r| all_of(r, 4, is_upper_hex))
}

#[cfg(test)]
mod tests {
    use super::{Confidence, DeviceType, Observation, classify, has_mac_model, is_flock_weak_name};
    use proptest::prelude::*;

    // Expected values are 2.1 `classify_device_detail` results on the same input.

    #[test]
    fn python_regex_edges() {
        assert!(has_mac_model("mac14,2"));
        assert!(has_mac_model("a mac14,2 b"));
        assert!(!has_mac_model("xmac14,2"));
        assert!(!has_mac_model("mac14,2x"));
        assert!(!has_mac_model("mac14,2\u{e9}"));
        assert!(has_mac_model("mac\u{661}\u{664},\u{662}"));
        assert!(is_flock_weak_name("the \u{17F}parrow"));
        assert!(!is_flock_weak_name("Falconer"));
        assert!(!is_flock_weak_name("condor\u{661}"));
        assert!(is_flock_weak_name("condor\u{301}x"));
    }

    #[test]
    fn unknown_has_no_confidence() {
        let c = classify(&Observation::default());
        assert_eq!(c.device_type, DeviceType::Unknown);
        assert_eq!(c.confidence, None);
        assert_eq!(c.reason, "");
        let c = classify(&Observation {
            name: Some("Quest\n"),
            ..Observation::default()
        });
        assert_eq!(
            (c.device_type, c.confidence),
            (DeviceType::Gaming, Some(Confidence::Medium))
        );
    }

    fn text() -> impl Strategy<Value = String> {
        prop_oneof![
            prop::sample::select(vec![
                "Flock",
                "condor",
                "Mac14,2",
                "Quest 3",
                "Polar H10",
                "UV-PRO",
                "sps",
                "iTAG",
                "_airplay._tcp",
                "_ipp._tcp",
                "hap-category:lock",
                "wifi-sig:pwnagotchi",
                "wifi-sig:car-ssid",
                "lorawan-operator",
                "ble-sig:malformed",
                "3081",
                "3100",
                "0000fe2c-0000-1000-8000-00805f9b34fb",
                "0000fcb2",
                "0000fffa00001000800000805f9b34fb",
                "e8ccbb38-9532-46a8-9fe5-1814df172e6f",
                "B4:1E:52:00:00:01",
                "5A:11:22:33:44:55",
                "Apple Inc.",
            ])
            .prop_map(str::to_owned),
            "\\PC{0,24}",
        ]
    }

    proptest! {
        #[test]
        fn arbitrary_observations_classify_consistently(
            vendor in prop::option::of(text()),
            name in prop::option::of(text()),
            mac in prop::option::of(text()),
            uuids in prop::collection::vec(text(), 0..4),
            mfg in prop::collection::vec((prop_oneof![
                prop::sample::select(vec![0x004C_u16, 0x0006, 0x0075, 0x08AA, 0x011B, 0x0E29,
                                          0x058E, 0x09C8, 0x034D, 0x020F, 0x006B]),
                any::<u16>(),
            ], prop::collection::vec(any::<u8>(), 0..28)), 0..4),
            svc in prop::collection::vec((text(), prop::collection::vec(any::<u8>(), 0..36)), 0..4),
            device_class in prop::option::of(any::<i64>()),
            appearance in prop::option::of(any::<i64>()),
        ) {
            let uuids: Vec<&str> = uuids.iter().map(String::as_str).collect();
            let mfg: Vec<(u16, &[u8])> = mfg.iter().map(|(k, v)| (*k, v.as_slice())).collect();
            let svc: Vec<(&str, &[u8])> = svc.iter().map(|(k, v)| (k.as_str(), v.as_slice())).collect();
            let c = classify(&Observation {
                vendor: vendor.as_deref(),
                name: name.as_deref(),
                service_uuids: &uuids,
                device_class,
                manufacturer_data: &mfg,
                appearance,
                service_data: &svc,
                mac: mac.as_deref(),
            });
            // 2.1 returns ("unknown", None, "") only when no rule fires, and every rule names itself.
            let unknown = c.device_type == DeviceType::Unknown;
            prop_assert_eq!(c.confidence.is_none(), unknown);
            prop_assert_eq!(c.reason.is_empty(), unknown);
        }
    }
}
