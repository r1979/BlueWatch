//! Live-state decoders for open advertisement formats: `BTHome` v2, Matter, Apple `HomeKit`
//! and Find My, Google Find Hub, Samsung `SmartTag`, Amazon Sidewalk, Exposure Notification and
//! Microsoft Nearby Sharing, plus the sensor formats in [`crate::sensor`].
//!
//! Port of 2.1 `advdecode.py` (parity: `tests/golden/advdecode.jsonl`). Nothing here is
//! checked or decrypted: rotating identifiers, hashes and encrypted bytes are left out.

use crate::py::{int_le, short_uuid, u16le};
use crate::sensor;
use serde::Serialize;
use std::collections::BTreeMap;

const COMPANY_ID_APPLE: u16 = 0x004C;
const COMPANY_ID_MICROSOFT: u16 = 0x0006;
const COMPANY_ID_AMAZON: u16 = 0x0171;

/// One advertisement, as the BLE stack reports it. Lists are in the order received.
#[derive(Clone, Copy, Debug, Default)]
pub struct Advert<'a> {
    /// Manufacturer-specific data by company identifier.
    pub manufacturer_data: &'a [(u16, &'a [u8])],
    /// Service data by service UUID text (any of the forms 2.1 accepted, see `short_uuid`).
    pub service_data: &'a [(&'a str, &'a [u8])],
    /// Advertised service UUIDs, as text.
    pub service_uuids: &'a [&'a str],
    /// Local name, if any. An empty name counts as none, as in 2.1.
    pub name: Option<&'a str>,
}

impl<'a> Advert<'a> {
    /// The first manufacturer data under `company`.
    pub(crate) fn mfg(&self, company: u16) -> Option<&'a [u8]> {
        self.manufacturer_data
            .iter()
            .find(|(id, _)| *id == company)
            .map(|(_, data)| *data)
    }

    /// The first service data whose key names the 16-bit UUID `uuid16`.
    pub(crate) fn service(&self, uuid16: u16) -> Option<&'a [u8]> {
        self.service_data
            .iter()
            .find(|(key, _)| short_uuid(key) == Some(u32::from(uuid16)))
            .map(|(_, data)| *data)
    }

    fn has_service_uuid(&self, uuid16: u16) -> bool {
        self.service_uuids
            .iter()
            .any(|u| short_uuid(u) == Some(u32::from(uuid16)))
    }

    /// The name, treating an empty one as none.
    pub(crate) fn name(&self) -> Option<&'a str> {
        self.name.filter(|n| !n.is_empty())
    }
}

/// Which decoder produced a [`Block`]; serialized as 2.1's `kind` id.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    /// `BTHome` v2 sensor.
    Bthome,
    /// Matter commissioning or ranging.
    Matter,
    /// Apple `HomeKit` accessory.
    Homekit,
    /// Apple Find My.
    FindMy,
    /// Google Find Hub tag.
    FindHub,
    /// Samsung `SmartTag`.
    Smarttag,
    /// Amazon Sidewalk.
    Sidewalk,
    /// Exposure Notification.
    Exposure,
    /// Microsoft CDP / Nearby Sharing.
    MsCdp,
    /// A maker's own sensor format.
    Sensor,
}

/// Short text for the live row, and whether it deserves attention.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Chip {
    /// The text, e.g. "Door open".
    #[serde(rename = "chip")]
    pub text: String,
    /// True when the chip is worth drawing attention to.
    pub alert: bool,
}

/// What one decoder says about an advertisement; the UI shows it as is. Serializes to 2.1's
/// block dict: optional fields are left out when absent, `alert` appears only with a chip.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Block {
    /// Which decoder.
    pub kind: BlockKind,
    /// Heading on Device Details.
    pub title: String,
    /// `[label, value]` pairs, in order.
    pub rows: Vec<[String; 2]>,
    /// Optional live-row text.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub chip: Option<Chip>,
    /// Whether a tracker says it is away from its owner; `None` when the format does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub separated: Option<bool>,
    /// An id that survives address changes (`SmartTag` privacy id while separated).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag_id: Option<String>,
    /// A name worth using when the device has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Sensor model, for sensor blocks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Find My short form: often a tag near its owner (not certain).
    #[serde(skip_serializing_if = "core::ops::Not::not")]
    pub near_owner_hint: bool,
}

impl Block {
    pub(crate) fn new(kind: BlockKind, title: impl Into<String>, rows: Vec<[String; 2]>) -> Self {
        Self {
            kind,
            title: title.into(),
            rows,
            chip: None,
            separated: None,
            tag_id: None,
            name: None,
            model: None,
            near_owner_hint: false,
        }
    }

    /// Adds a chip; an empty text means none, as in 2.1.
    pub(crate) fn chip(mut self, text: Option<String>, alert: bool) -> Self {
        self.chip = text
            .filter(|t| !t.is_empty())
            .map(|text| Chip { text, alert });
        self
    }
}

/// A row from a label and anything printable (2.1 `[str(k), str(v)]`).
#[expect(
    clippy::needless_pass_by_value,
    reason = "call sites pass literals, numbers and owned strings alike"
)]
pub(crate) fn row(label: &str, value: impl ToString) -> [String; 2] {
    [label.to_owned(), value.to_string()]
}

/// Every block this advertisement carries, in 2.1's order; empty where 2.1 returned `None`.
#[must_use]
pub fn decode_adv_state(adv: &Advert<'_>) -> Vec<Block> {
    let mut blocks = Vec::new();
    blocks.extend(adv.service(0xFCD2).and_then(decode_bthome));
    blocks.extend(adv.service(0xFFF6).and_then(decode_matter));
    if let Some(apple) = adv.mfg(COMPANY_ID_APPLE).filter(|a| !a.is_empty()) {
        for (t, value) in apple_tlvs(apple) {
            blocks.extend(match t {
                0x06 => decode_homekit(value),
                0x12 => decode_findmy(value),
                0x02 => sensor::decode_tilt(value),
                _ => None,
            });
        }
    }
    blocks.extend(adv.service(0xFEAA).and_then(decode_find_hub));
    blocks.extend(adv.service(0xFD5A).and_then(decode_smarttag));
    if let Some(amazon) = adv.mfg(COMPANY_ID_AMAZON)
        && (adv.has_service_uuid(0xFE03) || adv.service(0xFE03).is_some())
    {
        blocks.extend(decode_sidewalk(amazon));
    }
    blocks.extend(adv.service(0xFD6F).map(decode_exposure));
    blocks.extend(adv.mfg(COMPANY_ID_MICROSOFT).and_then(decode_microsoft));
    blocks.extend(sensor::decode_sensors(adv));
    blocks
}

// --- BTHome v2 (service data FCD2) ------------------------------------------------------

/// How a `BTHome` measurement is scaled and printed.
#[derive(Clone, Copy)]
enum Scale {
    /// Factor 1: printed as the integer.
    One,
    /// Multiply by the factor, print with this many decimals (2.1 derives them from the
    /// factor's `.6f` text with trailing zeros removed).
    By(f64, usize),
}

struct Measure {
    name: &'static str,
    size: usize,
    signed: bool,
    scale: Scale,
    unit: &'static str,
}

const fn m(
    name: &'static str,
    size: usize,
    signed: bool,
    scale: Scale,
    unit: &'static str,
) -> Measure {
    Measure {
        name,
        size,
        signed,
        scale,
        unit,
    }
}

const C2: Scale = Scale::By(0.01, 2);
const C3: Scale = Scale::By(0.001, 3);
const C1: Scale = Scale::By(0.1, 1);

fn measure(id: u8) -> Option<Measure> {
    use Scale::One;
    Some(match id {
        0x01 => m("Battery", 1, false, One, "%"),
        0x02 => m("Temperature", 2, true, C2, "°C"),
        0x03 => m("Humidity", 2, false, C2, "%"),
        0x04 => m("Pressure", 3, false, C2, "hPa"),
        0x05 => m("Illuminance", 3, false, C2, "lx"),
        0x06 => m("Mass", 2, false, C2, "kg"),
        0x07 => m("Mass", 2, false, C2, "lb"),
        0x08 => m("Dew point", 2, true, C2, "°C"),
        0x09 => m("Count", 1, false, One, ""),
        0x0A => m("Energy", 3, false, C3, "kWh"),
        0x0B => m("Power", 3, false, C2, "W"),
        0x0C => m("Voltage", 2, false, C3, "V"),
        0x0D => m("PM2.5", 2, false, One, "µg/m³"),
        0x0E => m("PM10", 2, false, One, "µg/m³"),
        0x12 => m("CO2", 2, false, One, "ppm"),
        0x13 => m("TVOC", 2, false, One, "µg/m³"),
        0x14 => m("Moisture", 2, false, C2, "%"),
        0x2E => m("Humidity", 1, false, One, "%"),
        0x2F => m("Moisture", 1, false, One, "%"),
        0x3D => m("Count", 2, false, One, ""),
        0x3E => m("Count", 4, false, One, ""),
        0x3F => m("Rotation", 2, true, C1, "°"),
        0x40 => m("Distance", 2, false, One, "mm"),
        0x41 => m("Distance", 2, false, C1, "m"),
        0x42 => m("Duration", 3, false, C3, "s"),
        0x43 => m("Current", 2, false, C3, "A"),
        0x44 => m("Speed", 2, false, C2, "m/s"),
        0x45 => m("Temperature", 2, true, C1, "°C"),
        0x46 => m("UV index", 1, false, C1, ""),
        0x47 => m("Volume", 2, false, C1, "L"),
        0x48 => m("Volume", 2, false, One, "mL"),
        0x49 => m("Volume flow rate", 2, false, C3, "m³/h"),
        0x4A => m("Voltage", 2, false, C1, "V"),
        0x4B => m("Gas", 3, false, C3, "m³"),
        0x4C => m("Gas", 4, false, C3, "m³"),
        0x4D => m("Energy", 4, false, C3, "kWh"),
        0x4E => m("Volume", 4, false, C3, "L"),
        0x4F => m("Water", 4, false, C3, "L"),
        0x51 => m("Acceleration", 2, false, C3, "m/s²"),
        0x52 => m("Gyroscope", 2, false, C3, "°/s"),
        0x55 => m("Volume storage", 4, false, C3, "L"),
        0x56 => m("Conductivity", 2, false, One, "µS/cm"),
        0x57 => m("Temperature", 1, true, One, "°C"),
        0x58 => m("Temperature", 1, true, Scale::By(0.35, 2), "°C"),
        0x59 => m("Count", 1, true, One, ""),
        0x5A => m("Count", 2, true, One, ""),
        0x5B => m("Count", 4, true, One, ""),
        0x5C => m("Power", 4, true, C2, "W"),
        0x5D => m("Current", 2, true, C3, "A"),
        0x5E => m("Direction", 2, false, C2, "°"),
        0x5F => m("Precipitation", 2, false, C1, "mm"),
        0x60 => m("Channel", 1, false, One, ""),
        0x61 => m("Rotational speed", 2, false, One, "rpm"),
        0x62 => m("Speed", 4, true, Scale::By(0.000_001, 6), "m/s"),
        0x63 => m("Acceleration", 4, true, Scale::By(0.000_001, 6), "m/s²"),
        _ => return None,
    })
}

/// `(name, off word, on word)` for binary objects.
fn binary(id: u8) -> Option<(&'static str, &'static str, &'static str)> {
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

/// Size of objects that are skipped (packet id, button/dimmer events, device info).
fn skipped_size(id: u8) -> Option<usize> {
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

fn format_measure(raw: i64, m: &Measure) -> String {
    let number = match m.scale {
        Scale::One => raw.to_string(),
        Scale::By(factor, decimals) => {
            #[expect(
                clippy::cast_precision_loss,
                reason = "raw has at most 32 bits, which f64 holds exactly (2.1 int * float)"
            )]
            let value = raw as f64 * factor;
            format!("{value:.decimals$}")
        }
    };
    if m.unit.is_empty() {
        number
    } else {
        format!("{number} {}", m.unit)
    }
}

fn decode_bthome(data: &[u8]) -> Option<Block> {
    let (&info, mut rest) = data.split_first()?;
    let encrypted = info & 0x01 != 0;
    let version = (info >> 5) & 0x07;
    let mut rows = vec![row("Version", version)];
    if encrypted || version != 2 {
        if encrypted {
            rows.push(row("Payload", "encrypted (not opened)"));
        }
        return Some(Block::new(BlockKind::Bthome, "BTHome sensor", rows));
    }
    if info & 0x04 != 0 {
        rows.push(row("Sends", "on change only"));
    }
    let mut states: BTreeMap<u8, u8> = BTreeMap::new();
    while let Some((&obj, after)) = rest.split_first() {
        rest = after;
        let size = if let Some(meas) = measure(obj) {
            let Some(bytes) = rest.get(..meas.size) else {
                break;
            };
            let raw = int_le(bytes, meas.signed)?;
            rows.push(row(meas.name, format_measure(raw, &meas)));
            meas.size
        } else if let Some((name, off, on)) = binary(obj) {
            let Some(&raw) = rest.first() else { break };
            states.insert(obj, raw);
            rows.push(match raw {
                1 => row(name, on),
                0 => row(name, off),
                _ => row(name, raw),
            });
            1
        } else if obj == 0x53 || obj == 0x54 {
            let Some(&len) = rest.first() else { break };
            usize::from(len).checked_add(1)?
        } else if let Some(size) = skipped_size(obj) {
            size
        } else {
            break; // unknown object: sizes after it cannot be trusted
        };
        let Some((_, after)) = rest.split_at_checked(size) else {
            break;
        };
        rest = after;
    }
    let on = |id: &u8| states.get(id) == Some(&1);
    let chip = if let Some(id) = BTHOME_ALARM_IDS.iter().find(|id| on(id)) {
        let name = binary(*id).map_or("", |(n, _, _)| n);
        let text = if name == "Moisture" {
            "Moisture: wet".to_owned()
        } else {
            format!("{name} detected")
        };
        Some((text, true))
    } else if let Some(id) = BTHOME_OPEN_IDS.iter().find(|id| on(id)) {
        let name = binary(*id).map_or("", |(n, _, _)| n);
        Some((
            if name == "Opening" {
                "Open".to_owned()
            } else {
                format!("{name} open")
            },
            true,
        ))
    } else if BTHOME_MOTION_IDS.iter().any(on) {
        Some(("Motion".to_owned(), false))
    } else {
        None
    };
    let (text, alert) = chip.map_or((None, false), |(t, a)| (Some(t), a));
    Some(Block::new(BlockKind::Bthome, "BTHome sensor", rows).chip(text, alert))
}

// --- Matter (service data FFF6) ---------------------------------------------------------

fn decode_matter(data: &[u8]) -> Option<Block> {
    let &opcode = data.first()?;
    let rows = match (opcode, data) {
        (0x00, [_, d1, d2, v0, v1, p0, p1, flags, ..]) => {
            let discriminator = u16::from_le_bytes([*d1, d2 & 0x0F]);
            let vendor = u16::from_le_bytes([*v0, *v1]);
            let product = u16::from_le_bytes([*p0, *p1]);
            let mut rows = vec![
                row("Mode", "commissionable (in setup)"),
                row("Vendor ID", format!("0x{vendor:04X}")),
                row("Product ID", format!("0x{product:04X}")),
                row("Discriminator", discriminator),
            ];
            if flags & 0x01 != 0 {
                rows.push(row("Additional data", "yes"));
            }
            if flags & 0x02 != 0 {
                rows.push(row("Extended announcement", "yes"));
            }
            return Some(
                Block::new(BlockKind::Matter, "Matter", rows)
                    .chip(Some("Matter setup".into()), false),
            );
        }
        (0x02, _) if data.len() == 21 => vec![row("Mode", "proximity ranging")],
        _ => vec![
            row("Opcode", format!("0x{opcode:02X}")),
            row("Bytes", data.len()),
        ],
    };
    Some(Block::new(BlockKind::Matter, "Matter", rows))
}

// --- Apple Continuity TLVs: HomeKit (0x06), Find My (0x12) ---------------------------------

/// Apple TLVs. `HomeKit` (0x06) often writes a length longer than the element; then the rest
/// of the payload is its value.
fn apple_tlvs(payload: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    let mut rest = payload;
    while let [t, n, tail @ ..] = rest {
        let n = usize::from(*n);
        let take = if *t == 0x06 {
            if (1..=tail.len()).contains(&n) {
                n
            } else {
                tail.len()
            }
        } else {
            n
        };
        if take == 0 || take > tail.len() {
            break;
        }
        let Some((value, after)) = tail.split_at_checked(take) else {
            break;
        };
        out.push((*t, value));
        rest = after;
    }
    out
}

fn homekit_category(category: u16) -> Option<&'static str> {
    Some(match category {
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

fn decode_homekit(value: &[u8]) -> Option<Block> {
    if value.len() < 9 {
        return None;
    }
    let paired = value.first()? & 0x01 == 0;
    let category = u16le(value, 7)?;
    let cat_name =
        homekit_category(category).map_or_else(|| format!("category {category}"), str::to_owned);
    let mut rows = vec![
        row("Category", &cat_name),
        row(
            "Paired",
            if paired {
                "yes"
            } else {
                "no (waiting for setup)"
            },
        ),
    ];
    if let Some(state) = u16le(value, 9) {
        rows.push(row("State number", state));
    }
    if let Some(config) = value.get(11) {
        rows.push(row("Config number", config));
    }
    let chip = (!paired).then(|| format!("HomeKit {} unpaired", cat_name.to_lowercase()));
    let mut block = Block::new(BlockKind::Homekit, "HomeKit accessory", rows).chip(chip, false);
    block.name = Some(format!("HomeKit {cat_name}"));
    Some(block)
}

fn decode_findmy(value: &[u8]) -> Option<Block> {
    let &status = value.first()?;
    let maintained = status & 0x04 != 0;
    let mut rows = vec![match value.len() {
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
        rows.push(row(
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
            rows.push(row("Battery", battery));
        }
    }
    let mut block = Block::new(BlockKind::FindMy, "Apple Find My", rows);
    block.near_owner_hint = value.len() == 2;
    Some(block)
}

// --- Google Find Hub (FEAA frames 0x40/0x41) ---------------------------------------------

fn decode_find_hub(data: &[u8]) -> Option<Block> {
    let &frame = data.first()?;
    if !matches!(frame, 0x40 | 0x41) || !matches!(data.len(), 21 | 22 | 33 | 34) {
        return None;
    }
    let separated = frame == 0x41;
    let eid_len = if matches!(data.len(), 21 | 22) {
        20
    } else {
        32
    };
    let rows = vec![
        row(
            "Mode",
            if separated {
                "separated from its owner (address can hold for about a day)"
            } else {
                "normal mode (does not say it is with its owner)"
            },
        ),
        row(
            "Ephemeral ID",
            format!("{eid_len} bytes, rotating (not shown)"),
        ),
    ];
    let mut block = Block::new(BlockKind::FindHub, "Google Find Hub tag", rows)
        .chip(separated.then(|| "Separated".to_owned()), separated);
    block.separated = Some(separated);
    Some(block)
}

// --- Samsung SmartTag (FD5A) --------------------------------------------------------------

fn decode_smarttag(data: &[u8]) -> Option<Block> {
    let (&first, &flags) = (data.first()?, data.get(12)?);
    if first & 0xF8 != 0x10 {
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
    let mut rows = Vec::new();
    if let Some(state) = state {
        rows.push(row("State", state));
    }
    let battery = match flags & 0x03 {
        0 => "very low",
        1 => "low",
        2 => "medium",
        _ => "full",
    };
    rows.push(row("Battery", battery));
    rows.push(row("UWB", if flags & 0x04 != 0 { "yes" } else { "no" }));
    let mut block = Block::new(BlockKind::Smarttag, "Samsung SmartTag", rows)
        .chip(separated.then(|| "Separated".to_owned()), separated);
    block.separated = if separated {
        Some(true)
    } else {
        with_owner.then_some(false)
    };
    if separated {
        // Eight bytes printed as 16 upper-case hex digits, as 2.1 `bytes.hex().upper()`.
        let privacy_id = format!("{:016X}", u64::from_be_bytes(crate::py::arr(data, 4)?));
        block.tag_id = Some(format!("smarttag:{privacy_id}"));
    }
    Some(block)
}

// --- Amazon Sidewalk (company 0x0171 + service FE03) ---------------------------------------

fn decode_sidewalk(payload: &[u8]) -> Option<Block> {
    let [app_id, state, ..] = *payload else {
        return None;
    };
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
    let mut rows = vec![
        row("Beacon", beacon),
        row("Mode", mode_name),
        row("Battery", battery),
    ];
    if state & 0x01 == 0 {
        rows.push(row("Protocol", "not BLE (LoRa/FSK link announced)"));
    }
    Some(
        Block::new(BlockKind::Sidewalk, "Amazon Sidewalk", rows).chip(
            (mode == 1).then(|| "Sidewalk registration".to_owned()),
            false,
        ),
    )
}

// --- Exposure Notification (FD6F) ---------------------------------------------------------

fn decode_exposure(data: &[u8]) -> Block {
    let rows = if data.len() == 20 {
        vec![
            row(
                "Identifier",
                "rolling proximity identifier (rotates, not shown)",
            ),
            row("Metadata", "encrypted (not shown)"),
        ]
    } else {
        vec![row("Payload", format!("{} bytes", data.len()))]
    };
    Block::new(
        BlockKind::Exposure,
        "Exposure Notification (contact tracing)",
        rows,
    )
}

// --- Microsoft CDP / Nearby Sharing (company 0x0006) --------------------------------------

fn decode_microsoft(payload: &[u8]) -> Option<Block> {
    let [0x01, device, ..] = *payload else {
        return None;
    };
    let kind = match device & 0x1F {
        1 => "Xbox".to_owned(),
        6 => "iPhone".to_owned(),
        7 => "iPad".to_owned(),
        8 => "Android device".to_owned(),
        9 => "Windows desktop".to_owned(),
        11 => "Windows phone".to_owned(),
        12 => "Linux device".to_owned(),
        13 => "Windows IoT".to_owned(),
        14 => "Surface Hub".to_owned(),
        15 => "Windows laptop".to_owned(),
        16 => "Windows tablet".to_owned(),
        n => format!("type {n}"),
    };
    let mut rows = vec![row("Device", kind)];
    let mut name = None;
    if let Some(sharing) = payload.get(2).map(|s| s & 0x1F) {
        if sharing <= 1 {
            rows.push(row(
                "Nearby sharing",
                if sharing == 1 {
                    "everyone nearby"
                } else {
                    "my devices only"
                },
            ));
        }
        // "Everyone nearby" puts the computer name from byte 10 on.
        if sharing == 1
            && (11..=25).contains(&payload.len())
            && let Some(raw) = payload.get(10..)
            && raw.iter().all(|b| (0x20..=0x7E).contains(b))
        {
            name = core::str::from_utf8(raw)
                .ok()
                .map(|s| s.trim_matches(' ').to_owned())
                .filter(|s| !s.is_empty());
            if let Some(n) = &name {
                rows.push(row("Computer name", n));
            }
        }
    }
    let mut block = Block::new(BlockKind::MsCdp, "Microsoft Nearby Sharing", rows);
    block.name = name;
    Some(block)
}

#[cfg(test)]
mod tests {
    use super::{Advert, decode_adv_state};
    use proptest::prelude::*;
    use serde_json::{Value, json};

    fn decode(mfg: &[(u16, &[u8])], svc: &[(&str, &[u8])], name: Option<&str>) -> Value {
        let blocks = decode_adv_state(&Advert {
            manufacturer_data: mfg,
            service_data: svc,
            service_uuids: &[],
            name,
        });
        if blocks.is_empty() {
            Value::Null
        } else {
            serde_json::to_value(blocks).unwrap()
        }
    }

    // Expected values below were produced by 2.1 `advdecode.decode_adv_state` on the same input.

    #[test]
    fn thermopro_name_takes_any_unicode_decimal_digit() {
        let mfg: &[(u16, &[u8])] = &[(0x01C2, &[0x00, 55])];
        assert_eq!(
            decode(mfg, &[], Some("TP35\u{663}")),
            json!([{"kind": "sensor", "title": "ThermoPro thermometer",
                    "rows": [["Temperature", "0.1 °C"], ["Humidity", "55 %"]],
                    "chip": "0.1 °C · 55 %", "alert": false, "model": "ThermoPro TP35\u{663}"}])
        );
        // Superscript two is numeric but not a decimal digit.
        assert_eq!(decode(mfg, &[], Some("TP35\u{b2}")), Value::Null);
    }

    #[test]
    fn sanity_bounds_are_inclusive() {
        let at_limits: &[u8] = &[0x10, 0x27, 0, 0, 0, 0, 0];
        assert_eq!(
            decode(&[(10000, at_limits)], &[], Some("sps")),
            json!([{"kind": "sensor", "title": "Inkbird thermometer",
                    "rows": [["Temperature", "100.0 °C"], ["Humidity", "100 %"], ["Battery", "0 %"]],
                    "chip": "100.0 °C · 100 %", "alert": false, "model": "Inkbird IBS-TH1"}])
        );
        let over: &[u8] = &[0x11, 0x27, 0, 0, 0, 0, 0];
        assert_eq!(decode(&[(0xE890, over)], &[], Some("sps")), Value::Null);
    }

    #[test]
    fn empty_switchbot_service_data_falls_back() {
        let svc: &[(&str, &[u8])] = &[
            ("0000fd3d-0000-1000-8000-00805f9b34fb", &[]),
            ("00000d00-0000-1000-8000-00805f9b34fb", &[0x64, 0, 77]),
        ];
        assert_eq!(
            decode(&[], svc, None),
            json!([{"kind": "sensor", "title": "SwitchBot contact sensor",
                    "rows": [["Battery", "77 %"]], "model": "SwitchBot Contact Sensor"}])
        );
    }

    #[test]
    fn negative_zero_prints_its_sign() {
        let govee: &[u8] = &[0, 0x80, 0, 0, 50, 0];
        assert_eq!(
            decode(&[(0xEC88, govee)], &[], None),
            json!([{"kind": "sensor", "title": "Govee thermometer",
                    "rows": [["Temperature", "-0.0 °C"], ["Humidity", "0 %"], ["Battery", "50 %"]],
                    "chip": "-0.0 °C · 0 %", "alert": false, "model": "Govee H507x/H51xx"}])
        );
    }

    fn keys() -> impl Strategy<Value = String> {
        prop_oneof![
            prop::sample::select(vec![
                0xFCD2_u16, 0xFFF6, 0xFEAA, 0xFD5A, 0xFE03, 0xFD6F, 0x181A, 0xFE95, 0xFDCD, 0xFD3D,
                0x0D00,
            ])
            .prop_map(|u| format!("0000{u:04x}-0000-1000-8000-00805f9b34fb")),
            "\\PC{0,40}",
        ]
    }

    proptest! {
        #[test]
        fn arbitrary_adverts_decode_without_panicking(
            mfg in prop::collection::vec((prop_oneof![
                prop::sample::select(vec![0x004C_u16, 0x0006, 0x0171, 0x0499, 0x0702, 0x0969,
                                          0x00DC, 0xEC88, 0x8801, 0x0001, 0x01C2]),
                any::<u16>(),
            ], prop::collection::vec(any::<u8>(), 0..32)), 0..4),
            svc in prop::collection::vec((keys(), prop::collection::vec(any::<u8>(), 0..32)), 0..4),
            name in prop::option::of(prop_oneof![
                Just("sps".to_owned()), Just("TP357".to_owned()), Just("Aranet4".to_owned()),
                Just("GVH5100".to_owned()), "\\PC{0,12}",
            ]),
        ) {
            let mfg: Vec<(u16, &[u8])> = mfg.iter().map(|(k, v)| (*k, v.as_slice())).collect();
            let svc: Vec<(&str, &[u8])> = svc.iter().map(|(k, v)| (k.as_str(), v.as_slice())).collect();
            for block in decode_adv_state(&Advert {
                manufacturer_data: &mfg,
                service_data: &svc,
                service_uuids: &["fe03"],
                name: name.as_deref(),
            }) {
                prop_assert!(!block.title.is_empty());
                prop_assert!(serde_json::to_value(&block).is_ok());
            }
        }
    }
}
