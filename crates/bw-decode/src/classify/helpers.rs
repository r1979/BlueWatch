//! The other public 2.1 classifier helpers: Remote ID, Apple activity and Samsung status
//! decoders, the advert-shape fingerprint, UUID display names and the rotation handover pick.

use std::collections::BTreeSet;

use bw_model::{AppleActivity, DeviceType, DroneRemoteId, DultState, SamsungStatus};

use super::{COMPANY_ID_APPLE, COMPANY_ID_SAMSUNG, Mfg, REMOTE_ID_APP_CODE, REMOTE_ID_UUID};
use super::{norm_uuid, py_strip, sig_short, tables as t, walk_apple_tlvs};
use crate::bytes::u8_at;
use crate::py::arr;

// --- Remote ID (ASTM F3411) -----------------------------------------------------------------

/// Seconds from the Unix epoch to the F3411 epoch (2019-01-01T00:00:00Z).
const F3411_EPOCH: i64 = 1_546_300_800;

/// Python's `round(x, ndigits)`: the correctly rounded decimal, read back.
fn py_round(x: f64, ndigits: usize) -> f64 {
    format!("{x:.ndigits$}").parse().unwrap_or(x)
}

/// `bytes.split(b"\0", 1)[0].decode("ascii", errors="replace").strip()`.
fn ascii_field(raw: &[u8]) -> String {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    let text: String = raw
        .get(..end)
        .unwrap_or_default()
        .iter()
        .map(|&b| {
            if b.is_ascii() {
                char::from(b)
            } else {
                '\u{FFFD}'
            }
        })
        .collect();
    py_strip(&text).to_owned()
}

fn le_i32(p: &[u8], i: usize) -> Option<i32> {
    arr::<4>(p, i).map(i32::from_le_bytes)
}

fn le_u32(p: &[u8], i: usize) -> Option<u32> {
    arr::<4>(p, i).map(u32::from_le_bytes)
}

fn le_u16(p: &[u8], i: usize) -> Option<u16> {
    arr::<2>(p, i).map(u16::from_le_bytes)
}

/// `raw * 0.5 - 1000`, rounded to 0.1 m.
fn half_metres(raw: u16) -> f64 {
    py_round(f64::from(raw) * 0.5 - 1000.0, 1)
}

fn degrees(raw: i32) -> f64 {
    py_round(f64::from(raw) * 1e-7, 7)
}

fn ua_type_label(t: u8) -> String {
    match t {
        0x0 => "none".into(),
        0x1 => "aeroplane".into(),
        0x2 => "helicopter/multirotor".into(),
        0x3 => "gyroplane".into(),
        0x4 => "hybrid lift".into(),
        0x6 => "glider".into(),
        0xA => "airship".into(),
        0xF => "other".into(),
        _ => format!("unknown (0x{t:x})"),
    }
}

fn status_label(s: u8) -> String {
    match s {
        0x0 => "undeclared".into(),
        0x1 => "ground".into(),
        0x2 => "airborne".into(),
        0x3 => "emergency".into(),
        0x4 => "remote ID system failure".into(),
        _ => format!("unknown (0x{s:x})"),
    }
}

fn auth_type_label(a: u8) -> String {
    match a {
        0 => "none".into(),
        1 => "UAS ID signature".into(),
        2 => "operator ID signature".into(),
        3 => "message set signature".into(),
        4 => "network remote ID".into(),
        5 => "specific method".into(),
        6..=9 => format!("reserved ({a})"),
        _ => format!("private ({a})"),
    }
}

fn operator_location_label(l: u8) -> String {
    match l {
        0x0 => "takeoff point".into(),
        0x1 => "pilot (live GNSS)".into(),
        0x2 => "fixed point".into(),
        _ => format!("unknown (0x{l:x})"),
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ` for Unix seconds (proleptic Gregorian, UTC).
#[expect(
    clippy::arithmetic_side_effects,
    reason = "callers pass a u32 F3411 stamp plus its epoch; every step stays far from i64 bounds"
)]
fn utc_string(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let z = days.saturating_add(719_468);
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

/// Decode the one F3411 message in a Remote ID advertisement; port of 2.1
/// `decode_drone_remote_id`. `None` without a Remote ID payload of at least three bytes.
#[must_use]
pub fn decode_drone_remote_id(service_data: &[(String, Vec<u8>)]) -> Option<DroneRemoteId> {
    let (_, payload) = service_data
        .iter()
        .find(|(k, v)| norm_uuid(k) == REMOTE_ID_UUID && v.first() == Some(&REMOTE_ID_APP_CODE))?;
    let m = payload.get(2..).filter(|m| !m.is_empty())?;
    let head = *m.first()?;
    let b1 = u8_at(m, 1);
    let mut r = DroneRemoteId {
        message_type: head >> 4,
        ..DroneRemoteId::default()
    };
    match (r.message_type, b1) {
        (0, Some(b1)) if m.len() >= 22 => {
            let uas = ascii_field(m.get(2..22)?);
            r.ua_type = Some(ua_type_label(b1 & 0x0F));
            r.id_type = Some(b1 >> 4);
            if b1 >> 4 == 1 {
                let upper = uas.to_uppercase();
                r.maker = t::DRONE_SERIAL_MAKERS
                    .iter()
                    .find(|(prefix, _)| upper.starts_with(prefix))
                    .map(|(_, maker)| (*maker).to_owned());
            }
            r.uas_id = Some(uas);
        }
        (1, Some(b1)) if m.len() >= 19 => {
            let (lat, lon) = (le_i32(m, 5)?, le_i32(m, 9)?);
            r.status = Some(status_label(b1 >> 4));
            if lat != 0 || lon != 0 {
                r.latitude = Some(degrees(lat));
                r.longitude = Some(degrees(lon));
            }
            r.altitude_m = le_u16(m, 15).filter(|&a| a != 0xFFFF).map(half_metres);
            r.height_m = le_u16(m, 17).filter(|&h| h != 0xFFFF).map(half_metres);
        }
        (2, Some(b1)) => {
            r.auth_type = Some(auth_type_label(b1 >> 4));
            r.auth_page = Some(b1 & 0x0F);
            if r.auth_page == Some(0) && m.len() >= 8 {
                r.auth_last_page = u8_at(m, 2);
                r.auth_length = u8_at(m, 3);
                let stamp = le_u32(m, 4)?;
                if stamp != 0 {
                    r.auth_time = Some(utc_string(i64::from(stamp).saturating_add(F3411_EPOCH)));
                }
            }
        }
        (3, Some(_)) if m.len() >= 25 => r.self_id = Some(ascii_field(m.get(2..25)?)),
        (4, Some(b1)) if m.len() >= 10 => {
            let (lat, lon) = (le_i32(m, 2)?, le_i32(m, 6)?);
            if lat != 0 || lon != 0 {
                r.operator_latitude = Some(degrees(lat));
                r.operator_longitude = Some(degrees(lon));
                r.operator_location = Some(operator_location_label(b1 & 0x03));
            }
            if (b1 >> 2) & 0x07 == 1
                && let Some(c) = u8_at(m, 17)
            {
                r.eu_category = match c >> 4 {
                    1 => Some("Open".into()),
                    2 => Some("Specific".into()),
                    3 => Some("Certified".into()),
                    _ => None,
                };
                let class = c & 0x0F;
                if (1..=7).contains(&class) {
                    r.eu_class = Some(format!("C{}", class.saturating_sub(1)));
                }
            }
            r.operator_altitude_m = le_u16(m, 18)
                .filter(|&a| a != 0 && a != 0xFFFF)
                .map(half_metres);
        }
        (5, Some(_)) if m.len() >= 22 => r.operator_id = Some(ascii_field(m.get(2..22)?)),
        _ => {}
    }
    Some(r)
}

// --- Apple and Samsung live state ------------------------------------------------------------

fn apple_action_label(code: u8) -> String {
    match code {
        0x00 => "unknown".into(),
        0x01 => "activity reporting disabled".into(),
        0x03 => "idle".into(),
        0x05 => "audio playing (screen locked)".into(),
        0x07 => "active (screen on)".into(),
        0x09 => "screen on, video playing".into(),
        0x0A => "watch worn & unlocked".into(),
        0x0B => "recent interaction".into(),
        0x0D => "driving".into(),
        0x0E => "phone/FaceTime call".into(),
        _ => format!("unknown (0x{code:02x})"),
    }
}

/// Apple Nearby Info activity from the first Nearby Info message; port of 2.1
/// `decode_apple_activity`.
#[must_use]
pub fn decode_apple_activity(manufacturer_data: &[(u16, Vec<u8>)]) -> Option<AppleActivity> {
    let payload = Mfg(manufacturer_data).get(COMPANY_ID_APPLE)?;
    let (flags_action, data) =
        walk_apple_tlvs(payload)
            .into_iter()
            .find_map(|(ty, body)| match (ty, body) {
                (super::APPLE_NEARBY_INFO, [a, d, ..]) => Some((*a, *d)),
                _ => None,
            })?;
    let status = flags_action >> 4;
    let code = flags_action & 0x0F;
    Some(AppleActivity {
        action_code: code,
        activity: apple_action_label(code),
        screen_on: match code {
            0x07 | 0x09 => Some(true),
            0x03 | 0x05 => Some(false),
            _ => None,
        },
        primary_icloud_device: status & 0x01 != 0,
        airdrop_receiving: status & 0x04 != 0,
        wifi_on: data & 0x04 != 0,
        airpods_connected: data & 0x01 != 0,
        watch_locked: data & 0x20 != 0,
        auto_unlock_enabled: data & 0x80 != 0,
    })
}

/// Samsung VD-family power state; port of 2.1 `decode_samsung_status`.
#[must_use]
pub fn decode_samsung_status(manufacturer_data: &[(u16, Vec<u8>)]) -> Option<SamsungStatus> {
    let Some([0x42, 0x04, class, power, ..]) = Mfg(manufacturer_data).get(COMPANY_ID_SAMSUNG)
    else {
        return None;
    };
    let power = match power {
        0x01 => "on",
        0x40 => "standby",
        0x80 => "off",
        _ => return None,
    };
    let device_class = match class & 0x0F {
        0x01 => "tv",
        0x03 => "av",
        0x05 => "refrigerator",
        0x06 => "monitor",
        _ => "unknown",
    };
    Some(SamsungStatus {
        device_class: device_class.into(),
        power: power.into(),
    })
}

// --- Identity helpers -------------------------------------------------------------------------

/// A signature of which fields an advertisement carries, independent of address and name, or
/// `None` with fewer than two distinct fields; port of 2.1 `behavioral_fingerprint`.
#[must_use]
pub fn behavioral_fingerprint(
    service_uuids: &[String],
    manufacturer_data: &[(u16, Vec<u8>)],
    service_data: &[(String, Vec<u8>)],
    appearance: Option<u32>,
) -> Option<String> {
    let mut parts = BTreeSet::new();
    parts.extend(
        service_uuids
            .iter()
            .map(|u| format!("uuid:{}", u.to_lowercase())),
    );
    parts.extend(
        manufacturer_data
            .iter()
            .map(|(cid, _)| format!("mfg:{cid:#06x}")),
    );
    parts.extend(
        service_data
            .iter()
            .map(|(sid, _)| format!("svc:{}", sid.to_lowercase())),
    );
    parts.extend(appearance.map(|a| format!("appearance:{a}")));
    (parts.len() >= 2).then(|| parts.into_iter().collect::<Vec<_>>().join("|"))
}

/// Display names for service UUIDs: the app's own list first (one per UUID, repeats
/// kept), then SIG registry names not already listed; port of 2.1 `get_uuid_names`.
#[must_use]
pub fn get_uuid_names(service_uuids: &[String]) -> Vec<&'static str> {
    let mut names: Vec<&'static str> = service_uuids
        .iter()
        .filter_map(|u| {
            let u = norm_uuid(u);
            t::SERVICE_UUID_NAMES
                .iter()
                .find(|(p, _)| u.contains(p))
                .map(|(_, n)| *n)
        })
        .collect();
    for u in service_uuids {
        if let Some(name) = sig_short(u).and_then(|s| super::lookup(t::SIG_UUID_NAMES, s))
            && !names.contains(&name)
        {
            names.push(name);
        }
    }
    names
}

/// A quiet address that a new randomized address may have taken over from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RotationCandidate {
    /// Seconds between its last sighting and the new address's first.
    pub gap_s: Option<f64>,
    /// Its last RSSI, if known.
    pub last_rssi: Option<i64>,
}

/// Largest RSSI change (dB) a handover may show.
const ROTATION_MAX_RSSI_JUMP: i64 = 15;
/// Score points the best candidate must win by.
const ROTATION_AMBIGUITY_MARGIN: f64 = 5.0;

/// Index of the candidate a new address most likely took over from, or `None` when none
/// fits or two fit about equally; port of 2.1 `pick_rotation_match`. Score: one point per
/// dB of RSSI change (10 when unknown) plus one per minute of silence; lower is better.
#[must_use]
pub fn pick_rotation_match(
    candidates: &[RotationCandidate],
    new_rssi: Option<i64>,
) -> Option<usize> {
    let mut scored: Vec<(f64, usize)> = Vec::new();
    for (i, c) in candidates.iter().enumerate() {
        let jump = match (c.last_rssi, new_rssi) {
            (Some(last), Some(new)) => {
                let jump = new.saturating_sub(last).saturating_abs();
                if jump > ROTATION_MAX_RSSI_JUMP {
                    continue;
                }
                jump
            }
            _ => 10,
        };
        let gap = c.gap_s.unwrap_or(0.0);
        // `max(0.0, gap)`: NaN and negatives count as no gap.
        let gap = if gap > 0.0 { gap } else { 0.0 };
        #[expect(clippy::cast_precision_loss, reason = "jump is at most 15")]
        let score = jump as f64 + gap / 60.0;
        scored.push((score, i));
    }
    scored.sort_by(|a, b| a.0.total_cmp(&b.0));
    match scored.as_slice() {
        [] => None,
        [(best, _), (second, _), ..] if second - best < ROTATION_AMBIGUITY_MARGIN => None,
        [(_, i), ..] => Some(*i),
    }
}

// --- Names and live state used by the device store ------------------------------------------

fn apple_payload(manufacturer_data: &[(u16, Vec<u8>)]) -> Option<&[u8]> {
    Mfg(manufacturer_data)
        .get(COMPANY_ID_APPLE)
        .filter(|p| !p.is_empty())
}

/// AirPods/Beats model from an Apple Proximity Pairing message anywhere in the TLV chain.
#[must_use]
pub fn identify_apple_model(
    manufacturer_data: &[(u16, Vec<u8>)],
) -> Option<(&'static str, DeviceType)> {
    let payload = apple_payload(manufacturer_data)?;
    walk_apple_tlvs(payload)
        .into_iter()
        .find_map(|(ty, body)| match (ty, body) {
            (super::APPLE_PROXIMITY_PAIRING, [0x01, hi, lo, ..]) => {
                let code = u16::from_be_bytes([*hi, *lo]);
                t::APPLE_AIRPODS_MODELS
                    .iter()
                    .find(|(c, _, _)| *c == code)
                    .map(|&(_, name, ty)| (name, ty))
            }
            _ => None,
        })
}

/// `"Apple device"` for an Apple advert where no message in the chain is one decoded
/// elsewhere; `None` otherwise.
#[must_use]
pub fn identify_apple_unknown_label(manufacturer_data: &[(u16, Vec<u8>)]) -> Option<&'static str> {
    let messages = walk_apple_tlvs(apple_payload(manufacturer_data)?);
    if messages.is_empty()
        || messages
            .iter()
            .any(|(ty, _)| t::APPLE_KNOWN_MESSAGE_TYPES.contains(ty))
    {
        return None;
    }
    Some("Apple device")
}

/// Name for an iBeacon whose proximity UUID belongs to a known product.
#[must_use]
pub fn identify_ibeacon_label(manufacturer_data: &[(u16, Vec<u8>)]) -> Option<&'static str> {
    walk_apple_tlvs(apple_payload(manufacturer_data)?)
        .into_iter()
        .any(|(ty, body)| {
            ty == super::APPLE_IBEACON && body.get(..16) == Some(&t::ATRIUS_IBEACON_UUID[..])
        })
        .then_some("Atrius cart tag")
}

/// Live DULT state from the first `0000fcb2…` service data.
#[must_use]
pub fn decode_dult_state(service_data: &[(String, Vec<u8>)]) -> Option<DultState> {
    let (_, payload) = service_data
        .iter()
        .find(|(k, _)| norm_uuid(k).starts_with("0000fcb2"))?;
    match payload.as_slice() {
        [network_id, flags, ..] => Some(DultState {
            network_id: *network_id,
            near_owner: flags & 0x01 != 0,
        }),
        _ => None,
    }
}

/// The first company in `manufacturer_data` the Bluetooth SIG registry names.
#[must_use]
pub fn vendor_from_manufacturer_data(manufacturer_data: &[(u16, Vec<u8>)]) -> Option<&'static str> {
    manufacturer_data
        .iter()
        .find_map(|(id, _)| crate::companies::company_name(*id))
}

/// The first non-empty name a decoded advertisement block offers.
#[must_use]
pub fn name_hint(blocks: &[crate::Block]) -> Option<&str> {
    blocks
        .iter()
        .find_map(|b| b.name.as_deref().filter(|n| !n.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::{RotationCandidate, name_hint, pick_rotation_match, py_round, utc_string};

    #[test]
    fn name_hint_takes_the_first_non_empty_name() {
        let block = |name: Option<&str>| crate::Block {
            kind: crate::BlockKind::Sensor,
            title: String::new(),
            rows: Vec::new(),
            chip: None,
            separated: None,
            tag_id: None,
            name: name.map(str::to_owned),
            model: None,
            near_owner_hint: false,
        };
        assert_eq!(name_hint(&[]), None);
        let blocks = [
            block(None),
            block(Some("")),
            block(Some("PC")),
            block(Some("B")),
        ];
        assert_eq!(name_hint(&blocks), Some("PC"));
    }

    #[test]
    fn utc_string_known_instants() {
        assert_eq!(utc_string(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_string(1_546_300_800), "2019-01-01T00:00:00Z");
        assert_eq!(utc_string(1_709_208_000), "2024-02-29T12:00:00Z");
    }

    #[test]
    fn py_round_is_correctly_rounded() {
        assert!((py_round(2.675, 2) - 2.67).abs() < f64::EPSILON);
        assert!((py_round(0.5, 0) - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn rotation_refuses_ties() {
        let c = |g, r| RotationCandidate {
            gap_s: Some(g),
            last_rssi: Some(r),
        };
        assert_eq!(
            pick_rotation_match(&[c(0.0, -60), c(0.0, -61)], Some(-60)),
            None
        );
        assert_eq!(
            pick_rotation_match(&[c(0.0, -60), c(600.0, -70)], Some(-60)),
            Some(0)
        );
        assert_eq!(pick_rotation_match(&[c(0.0, -10)], Some(-60)), None);
    }
}
