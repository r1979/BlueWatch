//! Open advertisement formats that describe a device's live state: BTHome, Matter,
//! HomeKit, Apple Find My, Google Find Hub, Samsung SmartTag, Amazon Sidewalk, Exposure
//! Notification and Microsoft Nearby Sharing. Maker-specific sensor formats are in
//! the private `sensor` module (also run by [`decode_adv_state`]).
//!
//! Port of Python 2.1 `advdecode.py`; parity is checked against
//! `tests/golden/advdecode.jsonl`. Nothing is decrypted: rotating identifiers, hashes and
//! encrypted bytes are left out on purpose. Layouts follow the published specs (BTHome v2,
//! Matter Core 5.4.2.5, HAP, DULT/Find Hub, MS-CDP).

use crate::bytes::{arr, hex_upper, le_int_f64, le_u16, u8_at};
use crate::sensor;
use bw_model::AdvBlock;

/// Bluetooth SIG company identifiers used here.
pub const COMPANY_ID_APPLE: u16 = 0x004C;
/// Microsoft.
pub const COMPANY_ID_MICROSOFT: u16 = 0x0006;
/// Amazon.
pub const COMPANY_ID_AMAZON: u16 = 0x0171;

/// The parts of one advertisement the decoders read.
#[derive(Clone, Copy, Debug, Default)]
pub struct Advert<'a> {
    /// Manufacturer data by company id, in the order received.
    pub manufacturer_data: &'a [(u16, Vec<u8>)],
    /// Service data by UUID string (16-bit or 128-bit form), in the order received.
    pub service_data: &'a [(String, Vec<u8>)],
    /// Advertised service UUIDs.
    pub service_uuids: &'a [String],
    /// Local name, if any.
    pub name: Option<&'a str>,
}

impl<'a> Advert<'a> {
    /// Manufacturer data for `company`, if present (possibly empty).
    #[must_use]
    pub fn manufacturer(&self, company: u16) -> Option<&'a [u8]> {
        self.manufacturer_data
            .iter()
            .find(|(id, _)| *id == company)
            .map(|(_, v)| v.as_slice())
    }

    /// Service data for a 16-bit UUID, if present (possibly empty).
    #[must_use]
    pub fn service(&self, uuid16: u16) -> Option<&'a [u8]> {
        self.service_data
            .iter()
            .find(|(key, _)| short_uuid(key) == Some(uuid16))
            .map(|(_, v)| v.as_slice())
    }

    /// Whether a 16-bit service UUID is advertised.
    #[must_use]
    pub fn has_service_uuid(&self, uuid16: u16) -> bool {
        self.service_uuids
            .iter()
            .any(|u| short_uuid(u) == Some(uuid16))
    }
}

/// The 16-bit UUID in a `xxxx`, `0000xxxx` or `0000xxxx-0000-1000-8000-00805f9b34fb` string.
#[must_use]
pub fn short_uuid(key: &str) -> Option<u16> {
    let h: String = key
        .chars()
        .filter(|c| *c != '-')
        .collect::<String>()
        .to_lowercase();
    let digits = match h.len() {
        4 => h.as_str(),
        8 if h.starts_with("0000") => h.get(4..8)?,
        32 if h.starts_with("0000") && h.ends_with("00001000800000805f9b34fb") => h.get(4..8)?,
        _ => return None,
    };
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u16::from_str_radix(digits, 16).ok()
}

/// Every block this advertisement carries, in 2.1's order (empty if none).
#[must_use]
pub fn decode_adv_state(adv: &Advert<'_>) -> Vec<AdvBlock> {
    let mut blocks = Vec::new();
    let mut add = |b: Option<AdvBlock>| blocks.extend(b);
    add(adv.service(0xFCD2).and_then(decode_bthome));
    add(adv.service(0xFFF6).and_then(decode_matter));
    if let Some(apple) = adv.manufacturer(COMPANY_ID_APPLE).filter(|p| !p.is_empty()) {
        for (t, value) in apple_tlvs(apple) {
            match t {
                0x06 => add(decode_homekit(value)),
                0x12 => add(decode_findmy(value)),
                0x02 => add(sensor::decode_tilt(value)),
                _ => {}
            }
        }
    }
    add(adv.service(0xFEAA).and_then(decode_find_hub));
    add(adv.service(0xFD5A).and_then(decode_smarttag));
    if let Some(amazon) = adv.manufacturer(COMPANY_ID_AMAZON)
        && (adv.has_service_uuid(0xFE03) || adv.service(0xFE03).is_some())
    {
        add(decode_sidewalk(amazon));
    }
    add(adv.service(0xFD6F).map(decode_exposure));
    if let Some(ms) = adv.manufacturer(COMPANY_ID_MICROSOFT) {
        add(decode_microsoft(ms));
    }
    blocks.extend(sensor::decode_sensors(adv));
    blocks
}

pub(crate) fn rows<const N: usize>(pairs: [(&str, String); N]) -> Vec<[String; 2]> {
    pairs.into_iter().map(|(k, v)| [k.to_owned(), v]).collect()
}

fn row(k: &str, v: impl Into<String>) -> [String; 2] {
    [k.to_owned(), v.into()]
}

// --- BTHome v2 (service data FCD2) ----------------------------------------------------------

/// `(name, size, signed, factor, decimals, unit)`; `decimals` is what 2.1 derives from the
/// factor (`None` for factor 1, printed as an integer).
type Measure = (&'static str, usize, bool, f64, Option<usize>, &'static str);

fn bthome_measure(id: u8) -> Option<Measure> {
    Some(match id {
        0x01 => ("Battery", 1, false, 1.0, None, "%"),
        0x02 => ("Temperature", 2, true, 0.01, Some(2), "°C"),
        0x03 => ("Humidity", 2, false, 0.01, Some(2), "%"),
        0x04 => ("Pressure", 3, false, 0.01, Some(2), "hPa"),
        0x05 => ("Illuminance", 3, false, 0.01, Some(2), "lx"),
        0x06 => ("Mass", 2, false, 0.01, Some(2), "kg"),
        0x07 => ("Mass", 2, false, 0.01, Some(2), "lb"),
        0x08 => ("Dew point", 2, true, 0.01, Some(2), "°C"),
        0x09 => ("Count", 1, false, 1.0, None, ""),
        0x0A => ("Energy", 3, false, 0.001, Some(3), "kWh"),
        0x0B => ("Power", 3, false, 0.01, Some(2), "W"),
        0x0C => ("Voltage", 2, false, 0.001, Some(3), "V"),
        0x0D => ("PM2.5", 2, false, 1.0, None, "µg/m³"),
        0x0E => ("PM10", 2, false, 1.0, None, "µg/m³"),
        0x12 => ("CO2", 2, false, 1.0, None, "ppm"),
        0x13 => ("TVOC", 2, false, 1.0, None, "µg/m³"),
        0x14 => ("Moisture", 2, false, 0.01, Some(2), "%"),
        0x2E => ("Humidity", 1, false, 1.0, None, "%"),
        0x2F => ("Moisture", 1, false, 1.0, None, "%"),
        0x3D => ("Count", 2, false, 1.0, None, ""),
        0x3E => ("Count", 4, false, 1.0, None, ""),
        0x3F => ("Rotation", 2, true, 0.1, Some(1), "°"),
        0x40 => ("Distance", 2, false, 1.0, None, "mm"),
        0x41 => ("Distance", 2, false, 0.1, Some(1), "m"),
        0x42 => ("Duration", 3, false, 0.001, Some(3), "s"),
        0x43 => ("Current", 2, false, 0.001, Some(3), "A"),
        0x44 => ("Speed", 2, false, 0.01, Some(2), "m/s"),
        0x45 => ("Temperature", 2, true, 0.1, Some(1), "°C"),
        0x46 => ("UV index", 1, false, 0.1, Some(1), ""),
        0x47 => ("Volume", 2, false, 0.1, Some(1), "L"),
        0x48 => ("Volume", 2, false, 1.0, None, "mL"),
        0x49 => ("Volume flow rate", 2, false, 0.001, Some(3), "m³/h"),
        0x4A => ("Voltage", 2, false, 0.1, Some(1), "V"),
        0x4B => ("Gas", 3, false, 0.001, Some(3), "m³"),
        0x4C => ("Gas", 4, false, 0.001, Some(3), "m³"),
        0x4D => ("Energy", 4, false, 0.001, Some(3), "kWh"),
        0x4E => ("Volume", 4, false, 0.001, Some(3), "L"),
        0x4F => ("Water", 4, false, 0.001, Some(3), "L"),
        0x51 => ("Acceleration", 2, false, 0.001, Some(3), "m/s²"),
        0x52 => ("Gyroscope", 2, false, 0.001, Some(3), "°/s"),
        0x55 => ("Volume storage", 4, false, 0.001, Some(3), "L"),
        0x56 => ("Conductivity", 2, false, 1.0, None, "µS/cm"),
        0x57 => ("Temperature", 1, true, 1.0, None, "°C"),
        0x58 => ("Temperature", 1, true, 0.35, Some(2), "°C"),
        0x59 => ("Count", 1, true, 1.0, None, ""),
        0x5A => ("Count", 2, true, 1.0, None, ""),
        0x5B => ("Count", 4, true, 1.0, None, ""),
        0x5C => ("Power", 4, true, 0.01, Some(2), "W"),
        0x5D => ("Current", 2, true, 0.001, Some(3), "A"),
        0x5E => ("Direction", 2, false, 0.01, Some(2), "°"),
        0x5F => ("Precipitation", 2, false, 0.1, Some(1), "mm"),
        0x60 => ("Channel", 1, false, 1.0, None, ""),
        0x61 => ("Rotational speed", 2, false, 1.0, None, "rpm"),
        0x62 => ("Speed", 4, true, 0.000_001, Some(6), "m/s"),
        0x63 => ("Acceleration", 4, true, 0.000_001, Some(6), "m/s²"),
        _ => return None,
    })
}

/// `(name, off word, on word)`.
fn bthome_binary(id: u8) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match id {
        0x0F => ("Generic", "Off", "On"),
        0x10 => ("Power", "Off", "On"),
        0x11 => ("Opening", "Closed", "Open"),
        0x15 => ("Battery", "Normal", "Low"),
        0x16 => ("Battery charging", "Not charging", "Charging"),
        0x17 => ("Carbon monoxide", "Not detected", "Detected"),
        0x18 => ("Cold", "Normal", "Cold"),
        0x19 => ("Connectivity", "Disconnected", "Connected"),
        0x1A => ("Door", "Closed", "Open"),
        0x1B => ("Garage door", "Closed", "Open"),
        0x1C => ("Gas", "Clear", "Detected"),
        0x1D => ("Heat", "Normal", "Hot"),
        0x1E => ("Light", "No light", "Light detected"),
        0x1F => ("Lock", "Locked", "Unlocked"),
        0x20 => ("Moisture", "Dry", "Wet"),
        0x21 => ("Motion", "Clear", "Detected"),
        0x22 => ("Moving", "Not moving", "Moving"),
        0x23 => ("Occupancy", "Clear", "Detected"),
        0x24 => ("Plug", "Unplugged", "Plugged in"),
        0x25 => ("Presence", "Away", "Home"),
        0x26 => ("Problem", "OK", "Problem"),
        0x27 => ("Running", "Not running", "Running"),
        0x28 => ("Safety", "Unsafe", "Safe"),
        0x29 => ("Smoke", "Clear", "Detected"),
        0x2A => ("Sound", "Clear", "Detected"),
        0x2B => ("Tamper", "Off", "On"),
        0x2C => ("Vibration", "Clear", "Detected"),
        0x2D => ("Window", "Closed", "Open"),
        _ => return None,
    })
}

/// Skipped objects (packet id, button/dimmer events, device info) and their sizes.
fn bthome_skip(id: u8) -> Option<usize> {
    Some(match id {
        0x00 | 0x3A | 0x64 | 0x65 => 1,
        0x3C | 0xF0 => 2,
        0xF2 => 3,
        0x50 | 0xF1 => 4,
        _ => return None,
    })
}

const BTHOME_OPEN_IDS: [u8; 4] = [0x11, 0x1A, 0x1B, 0x2D];
const BTHOME_ALARM_IDS: [u8; 4] = [0x17, 0x1C, 0x20, 0x29]; // CO, gas, water leak, smoke
const BTHOME_MOTION_IDS: [u8; 2] = [0x21, 0x22];

fn decode_bthome(data: &[u8]) -> Option<AdvBlock> {
    let info = u8_at(data, 0)?;
    let encrypted = info & 0x01 != 0;
    let trigger = info & 0x04 != 0;
    let version = (info >> 5) & 0x07;
    let mut out = vec![row("Version", version.to_string())];
    if encrypted || version != 2 {
        if encrypted {
            out.push(row("Payload", "encrypted (not opened)"));
        }
        return Some(AdvBlock::new("bthome", "BTHome sensor", out));
    }
    if trigger {
        out.push(row("Sends", "on change only"));
    }
    let mut states: Vec<(u8, u8)> = Vec::new();
    let mut i = 1usize;
    while let Some(obj) = u8_at(data, i) {
        i = i.checked_add(1)?;
        let size = if let Some((name, size, signed, factor, decimals, unit)) = bthome_measure(obj) {
            let Some(raw) = data
                .get(i..i.checked_add(size)?)
                .and_then(|b| le_int_f64(b, signed))
            else {
                break;
            };
            let value = match decimals {
                None => format!("{raw}"),
                Some(d) => format!("{:.*}", d, raw * factor),
            };
            let text = if unit.is_empty() {
                value
            } else {
                format!("{value} {unit}")
            };
            out.push(row(name, text.trim().to_owned()));
            size
        } else if let Some((name, off, on)) = bthome_binary(obj) {
            let Some(raw) = u8_at(data, i) else { break };
            states.retain(|(k, _)| *k != obj);
            states.push((obj, raw));
            out.push(row(
                name,
                match raw {
                    1 => on.to_owned(),
                    0 => off.to_owned(),
                    other => other.to_string(),
                },
            ));
            1
        } else if obj == 0x53 || obj == 0x54 {
            let Some(len) = u8_at(data, i) else { break };
            let size = usize::from(len).checked_add(1)?;
            if i.checked_add(size)? > data.len() {
                break;
            }
            size
        } else if let Some(size) = bthome_skip(obj) {
            if i.checked_add(size)? > data.len() {
                break;
            }
            size
        } else {
            break; // unknown object: sizes after it cannot be trusted
        };
        i = i.checked_add(size)?;
    }
    let on = |k: u8| states.iter().any(|&(id, v)| id == k && v == 1);
    let name_of = |k: u8| bthome_binary(k).map_or("", |(n, _, _)| n);
    let (chip, alert) = if let Some(&k) = BTHOME_ALARM_IDS.iter().find(|&&k| on(k)) {
        let n = name_of(k);
        (
            Some(if n == "Moisture" {
                format!("{n}: wet")
            } else {
                format!("{n} detected")
            }),
            true,
        )
    } else if let Some(&k) = BTHOME_OPEN_IDS.iter().find(|&&k| on(k)) {
        let n = name_of(k);
        (
            Some(if n == "Opening" {
                "Open".to_owned()
            } else {
                format!("{n} open")
            }),
            true,
        )
    } else if BTHOME_MOTION_IDS.iter().any(|&k| on(k)) {
        (Some("Motion".to_owned()), false)
    } else {
        (None, false)
    };
    Some(AdvBlock::new("bthome", "BTHome sensor", out).with_chip(chip, alert))
}

// --- Matter (service data FFF6) -------------------------------------------------------------

fn decode_matter(data: &[u8]) -> Option<AdvBlock> {
    let opcode = u8_at(data, 0)?;
    if opcode == 0x00 && data.len() >= 8 {
        let [_, d1, d2, v0, v1, p0, p1, flags] = arr::<8>(data, 0)?;
        let discriminator = u16::from(d1) | (u16::from(d2 & 0x0F) << 8);
        let vendor = u16::from_le_bytes([v0, v1]);
        let product = u16::from_le_bytes([p0, p1]);
        let mut out = rows([
            ("Mode", "commissionable (in setup)".to_owned()),
            ("Vendor ID", format!("0x{vendor:04X}")),
            ("Product ID", format!("0x{product:04X}")),
            ("Discriminator", discriminator.to_string()),
        ]);
        if flags & 0x01 != 0 {
            out.push(row("Additional data", "yes"));
        }
        if flags & 0x02 != 0 {
            out.push(row("Extended announcement", "yes"));
        }
        return Some(
            AdvBlock::new("matter", "Matter", out)
                .with_chip(Some("Matter setup".to_owned()), false),
        );
    }
    if opcode == 0x02 && data.len() == 21 {
        return Some(AdvBlock::new(
            "matter",
            "Matter",
            rows([("Mode", "proximity ranging".to_owned())]),
        ));
    }
    Some(AdvBlock::new(
        "matter",
        "Matter",
        rows([
            ("Opcode", format!("0x{opcode:02X}")),
            ("Bytes", data.len().to_string()),
        ]),
    ))
}

// --- Apple Continuity TLVs: HomeKit (0x06) and Find My (0x12) -------------------------------

fn homekit_category(c: u16) -> Option<&'static str> {
    Some(match c {
        0 => "Bridged accessory",
        1 => "Other",
        2 => "Bridge",
        3 => "Fan",
        4 => "Garage door opener",
        5 => "Lighting",
        6 => "Lock",
        7 => "Outlet",
        8 => "Switch",
        9 => "Thermostat",
        10 => "Sensor",
        11 => "Security system",
        12 => "Door",
        13 => "Window",
        14 => "Window covering",
        15 => "Programmable switch",
        16 => "Range extender",
        17 => "IP camera",
        19 => "Air purifier",
        20 => "Heater",
        21 => "Air conditioner",
        22 => "Humidifier",
        23 => "Dehumidifier",
        28 => "Sprinkler",
        29 => "Faucet",
        30 => "Shower system",
        _ => return None,
    })
}

/// Apple TLVs. HomeKit (0x06) often writes a length longer than the element; then the
/// rest of the payload is its value.
pub(crate) fn apple_tlvs(payload: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while let (Some(t), Some(n)) = (u8_at(payload, i), u8_at(payload, i.saturating_add(1))) {
        let start = i.saturating_add(2);
        let rest = payload.len().saturating_sub(start);
        let n = usize::from(n);
        let take = if t == 0x06 {
            if (1..=rest).contains(&n) { n } else { rest }
        } else {
            n
        };
        if take == 0 || take > rest {
            break;
        }
        let end = start.saturating_add(take);
        let Some(value) = payload.get(start..end) else {
            break;
        };
        out.push((t, value));
        i = end;
    }
    out
}

fn decode_homekit(value: &[u8]) -> Option<AdvBlock> {
    if value.len() < 9 {
        return None;
    }
    let paired = u8_at(value, 0)? & 0x01 == 0;
    let category = le_u16(value, 7)?;
    let cat_name =
        homekit_category(category).map_or_else(|| format!("category {category}"), str::to_owned);
    let mut out = rows([
        ("Category", cat_name.clone()),
        (
            "Paired",
            if paired {
                "yes"
            } else {
                "no (waiting for setup)"
            }
            .to_owned(),
        ),
    ]);
    if let Some(state) = le_u16(value, 9) {
        out.push(row("State number", state.to_string()));
    }
    if let Some(config) = u8_at(value, 11) {
        out.push(row("Config number", config.to_string()));
    }
    let chip = (!paired).then(|| format!("HomeKit {} unpaired", cat_name.to_lowercase()));
    let mut b = AdvBlock::new("homekit", "HomeKit accessory", out).with_chip(chip, false);
    b.name = Some(format!("HomeKit {cat_name}"));
    Some(b)
}

fn decode_findmy(value: &[u8]) -> Option<AdvBlock> {
    let status = u8_at(value, 0)?;
    let maintained = status & 0x04 != 0;
    let mut out = vec![match value.len() {
        25 => row(
            "Advertisement",
            "full public key (asks the Find My network to report where it is)",
        ),
        2 => row(
            "Advertisement",
            "short form, often a tag near its owner (not certain)",
        ),
        n => row("Advertisement", format!("{n} bytes")),
    }];
    if value.len() != 2 {
        out.push(row(
            "Owner",
            if maintained {
                "seen recently"
            } else {
                "not seen in the current key window"
            },
        ));
        if maintained {
            let battery = match (status >> 6) & 0x03 {
                0 => "full",
                1 => "medium",
                2 => "low",
                _ => "critical",
            };
            out.push(row("Battery", battery));
        }
    }
    let mut b = AdvBlock::new("find_my", "Apple Find My", out);
    b.near_owner_hint = value.len() == 2;
    Some(b)
}

// --- Google Find Hub (FEAA frames 0x40/0x41) ------------------------------------------------

fn decode_find_hub(data: &[u8]) -> Option<AdvBlock> {
    let frame = u8_at(data, 0)?;
    if !matches!(frame, 0x40 | 0x41) || !matches!(data.len(), 21 | 22 | 33 | 34) {
        return None;
    }
    let separated = frame == 0x41;
    let eid_len = if matches!(data.len(), 21 | 22) {
        20
    } else {
        32
    };
    let mode = if separated {
        "separated from its owner (address can hold for about a day)"
    } else {
        "normal mode (does not say it is with its owner)"
    };
    let out = rows([
        ("Mode", mode.to_owned()),
        (
            "Ephemeral ID",
            format!("{eid_len} bytes, rotating (not shown)"),
        ),
    ]);
    let mut b = AdvBlock::new("find_hub", "Google Find Hub tag", out)
        .with_chip(separated.then(|| "Separated".to_owned()), separated);
    b.separated = Some(separated);
    Some(b)
}

// --- Samsung SmartTag (FD5A) ----------------------------------------------------------------

fn decode_smarttag(data: &[u8]) -> Option<AdvBlock> {
    let first = u8_at(data, 0)?;
    if data.len() < 13 || first & 0xF8 != 0x10 {
        return None;
    }
    let state_n = first & 0x07;
    let separated = matches!(state_n, 1..=3);
    let with_owner = matches!(state_n, 4..=6);
    let state = match state_n {
        1 | 2 => Some("separated from owner"),
        3 => Some("separated from owner, away more than 24 h"),
        4..=6 => Some("with owner"),
        _ => None,
    };
    let flags = u8_at(data, 12)?;
    let battery = match flags & 0x03 {
        0 => "very low",
        1 => "low",
        2 => "medium",
        _ => "full",
    };
    let mut out: Vec<[String; 2]> = state.map(|s| row("State", s)).into_iter().collect();
    out.push(row("Battery", battery));
    out.push(row("UWB", if flags & 0x04 != 0 { "yes" } else { "no" }));
    let privacy_id = hex_upper(data.get(4..12)?);
    let mut b = AdvBlock::new("smarttag", "Samsung SmartTag", out)
        .with_chip(separated.then(|| "Separated".to_owned()), separated);
    b.separated = if separated {
        Some(true)
    } else if with_owner {
        Some(false)
    } else {
        None
    };
    b.tag_id = separated.then(|| format!("smarttag:{privacy_id}"));
    Some(b)
}

// --- Amazon Sidewalk (company 0x0171 + service FE03) ----------------------------------------

fn decode_sidewalk(payload: &[u8]) -> Option<AdvBlock> {
    let [app_id, state] = arr::<2>(payload, 0)?;
    let mode = (state >> 1) & 0x03;
    let beacon = match (app_id, mode) {
        (0x04, 1) => "registration".to_owned(),
        (0x03, 0) => "time sync".to_owned(),
        (0x06, 2) => "connection request".to_owned(),
        (0x21, 0) => "presence".to_owned(),
        _ => format!("application 0x{app_id:02X}"),
    };
    let mode_name = match mode {
        0 => "normal",
        1 => "registration",
        2 => "connection request",
        _ => "reserved",
    };
    let battery = match (state >> 3) & 0x03 {
        0 => "critical",
        1 => "low",
        2 => "normal",
        _ => "reserved",
    };
    let mut out = rows([
        ("Beacon", beacon),
        ("Mode", mode_name.to_owned()),
        ("Battery", battery.to_owned()),
    ]);
    if state & 0x01 == 0 {
        out.push(row("Protocol", "not BLE (LoRa/FSK link announced)"));
    }
    Some(AdvBlock::new("sidewalk", "Amazon Sidewalk", out).with_chip(
        (mode == 1).then(|| "Sidewalk registration".to_owned()),
        false,
    ))
}

// --- Exposure Notification (FD6F) -----------------------------------------------------------

fn decode_exposure(data: &[u8]) -> AdvBlock {
    let out = if data.len() == 20 {
        rows([
            (
                "Identifier",
                "rolling proximity identifier (rotates, not shown)".to_owned(),
            ),
            ("Metadata", "encrypted (not shown)".to_owned()),
        ])
    } else {
        rows([("Payload", format!("{} bytes", data.len()))])
    };
    AdvBlock::new("exposure", "Exposure Notification (contact tracing)", out)
}

// --- Microsoft CDP / Nearby Sharing (company 0x0006) ----------------------------------------

fn ms_device_type(t: u8) -> Option<&'static str> {
    Some(match t {
        1 => "Xbox",
        6 => "iPhone",
        7 => "iPad",
        8 => "Android device",
        9 => "Windows desktop",
        11 => "Windows phone",
        12 => "Linux device",
        13 => "Windows IoT",
        14 => "Surface Hub",
        15 => "Windows laptop",
        16 => "Windows tablet",
        _ => return None,
    })
}

fn decode_microsoft(payload: &[u8]) -> Option<AdvBlock> {
    let [scenario, device] = arr::<2>(payload, 0)?;
    if scenario != 0x01 {
        return None;
    }
    let t = device & 0x1F;
    let kind = ms_device_type(t).map_or_else(|| format!("type {t}"), str::to_owned);
    let mut out = vec![row("Device", kind)];
    let mut name = None;
    if let Some(flags) = u8_at(payload, 2) {
        let sharing = flags & 0x1F;
        if sharing <= 1 {
            out.push(row(
                "Nearby sharing",
                if sharing == 1 {
                    "everyone nearby"
                } else {
                    "my devices only"
                },
            ));
        }
        // "Everyone nearby" puts the computer name from byte 10 on.
        if sharing == 1 && (11..=25).contains(&payload.len()) {
            let raw = payload.get(10..)?;
            if raw.iter().all(|b| (0x20..=0x7E).contains(b)) {
                let text = String::from_utf8_lossy(raw).trim().to_owned();
                if !text.is_empty() {
                    out.push(row("Computer name", text.clone()));
                    name = Some(text);
                }
            }
        }
    }
    let mut b = AdvBlock::new("ms_cdp", "Microsoft Nearby Sharing", out);
    b.name = name;
    Some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_uuid_forms() {
        assert_eq!(short_uuid("fcd2"), Some(0xFCD2));
        assert_eq!(short_uuid("0000FCD2"), Some(0xFCD2));
        assert_eq!(
            short_uuid("0000fcd2-0000-1000-8000-00805f9b34fb"),
            Some(0xFCD2)
        );
        assert_eq!(short_uuid("1234fcd2-0000-1000-8000-00805f9b34fb"), None);
        assert_eq!(short_uuid("0000fcd2-0000-1000-8000-00805f9b34fc"), None);
        assert_eq!(short_uuid("zzzz"), None);
        assert_eq!(short_uuid("+123"), None);
    }

    #[test]
    fn bthome_door_open_chip() {
        let data = [0x40, 0x01, 0x5A, 0x1A, 0x01, 0x02, 0xCA, 0x08];
        let b = decode_bthome(&data).unwrap();
        assert_eq!(
            b.chip.as_ref().map(|c| (c.text.as_str(), c.alert)),
            Some(("Door open", true))
        );
        assert_eq!(
            b.rows.get(1).unwrap(),
            &["Battery".to_owned(), "90 %".to_owned()]
        );
        assert_eq!(
            b.rows.get(3).unwrap(),
            &["Temperature".to_owned(), "22.50 °C".to_owned()]
        );
    }

    #[test]
    fn apple_tlvs_homekit_takes_rest() {
        let tlvs = apple_tlvs(&[0x06, 0x31, 1, 2, 3, 0x12, 0x02]);
        assert_eq!(tlvs, vec![(0x06, &[1u8, 2, 3, 0x12, 0x02][..])]);
        assert!(apple_tlvs(&[0x12, 0x05, 1]).is_empty());
    }

    #[test]
    fn exposure_empty_payload_still_decodes() {
        let sd = [("fd6f".to_owned(), Vec::new())];
        let blocks = decode_adv_state(&Advert {
            service_data: &sd,
            ..Advert::default()
        });
        assert_eq!(blocks.len(), 1);
    }
}
