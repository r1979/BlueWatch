//! LoRaWAN operators from overheard data frames; port of 2.1 `lorawan.py`.
//!
//! Every data frame carries its `DevAddr` in the clear, and the front of that address is the
//! operator's `NwkID`, so the LoRa Alliance `NetID` table (`operators.rs`, generated) names the
//! operator without decrypting anything. The payload is never touched; join frames carry no
//! `DevAddr` and are skipped. One detection per operator, not per device.

mod operators;

use std::collections::{BTreeMap, HashMap};

/// The pseudo service-UUID the classifier keys LoRaWAN operators on.
pub const TAG: &str = "lorawan-operator";
/// Device-key prefix for operator detections.
pub const KEY_PREFIX: &str = "lorawan:";

/// MHDR 1 + `DevAddr` 4 + `FCtrl` 1 + `FCnt` 2 + MIC 4.
const MIN_FRAME: usize = 12;

/// One NetID allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Operator {
    /// NetID, six hex digits as the table writes it.
    pub netid: &'static str,
    /// Operator name.
    pub name: &'static str,
    /// `DevAddr` block start.
    pub prefix: u32,
    /// Prefix length in bits (1..=32).
    pub bits: u8,
}

/// `DevAddr` type 0..=7: the number of leading 1 bits (Backend Interfaces 1.0, 13.1);
/// 8 means not a valid address.
#[must_use]
pub fn devaddr_type(addr: u32) -> u8 {
    u8::try_from(addr.leading_ones().min(8)).unwrap_or(8)
}

/// The operator whose block holds `addr`, longest prefix first.
#[must_use]
pub fn operator_for(addr: u32) -> Option<&'static Operator> {
    operators::OPERATORS.iter().find(|op| {
        let shift = 32u32.saturating_sub(u32::from(op.bits));
        addr.checked_shr(shift) == op.prefix.checked_shr(shift)
    })
}

/// The clear-text part of a LoRaWAN data frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// Device address.
    pub devaddr: u32,
    /// Uplink (device to network) rather than downlink.
    pub uplink: bool,
    /// Frame counter (low 16 bits).
    pub fcnt: u16,
}

/// A LoRaWAN R1 data frame's header, or `None` for anything else.
#[must_use]
pub fn parse(raw: &[u8]) -> Option<Frame> {
    if raw.len() < MIN_FRAME {
        return None;
    }
    let mhdr = *raw.first()?;
    let (mtype, major, rfu) = (mhdr >> 5, mhdr & 0x03, (mhdr >> 2) & 0x07);
    if major != 0 || rfu != 0 {
        return None;
    }
    let uplink = match mtype {
        2 | 4 => true,
        3 | 5 => false,
        _ => return None,
    };
    let fopts_len = usize::from(raw.get(5)? & 0x0F);
    if raw.len() < MIN_FRAME.saturating_add(fopts_len) {
        return None;
    }
    let devaddr = u32::from_le_bytes(*raw.get(1..5)?.first_chunk()?);
    if devaddr_type(devaddr) > 7 {
        return None;
    }
    let fcnt = u16::from_le_bytes(*raw.get(6..8)?.first_chunk()?);
    Some(Frame {
        devaddr,
        uplink,
        fcnt,
    })
}

/// Live state attached to an operator detection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperatorState {
    /// NetID.
    pub netid: &'static str,
    /// Operator name.
    pub operator: &'static str,
    /// `DevAddr` type of the frame that triggered the detection.
    pub devaddr_type: u8,
    /// Distinct addresses of this operator heard in the last hour.
    pub devices_last_hour: usize,
    /// `certain` for type 0..=2 addresses, else `registered block (likely owner)`.
    pub certainty: &'static str,
}

/// An operator detection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// Device key: `lorawan:` + lowercase NetID.
    pub key: String,
    /// Display name: operator + ` (LoRaWAN)`.
    pub name: String,
    /// NetID.
    pub netid: &'static str,
    /// RSSI rounded half to even, when given and finite.
    pub rssi: Option<i64>,
    /// Live state.
    pub state: OperatorState,
}

/// Turns frames into at most one hit per operator per minute. An operator heard only on
/// downlinks must be heard twice within the hour (the sniffer has no payload CRC to vouch
/// for a single downlink). Time is passed in, in seconds.
#[derive(Debug, Default)]
pub struct OperatorWatch {
    last_emit: HashMap<&'static str, f64>,
    devices: HashMap<&'static str, BTreeMap<u32, f64>>,
    downlinks: HashMap<&'static str, Vec<f64>>,
}

impl OperatorWatch {
    /// Minimum seconds between two hits for one operator.
    pub const EMIT_SECONDS: f64 = 60.0;
    /// Memory for addresses and downlinks, in seconds.
    pub const WINDOW: f64 = 3600.0;

    /// A new, empty watch.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed one received frame at time `now`.
    pub fn feed(&mut self, raw: &[u8], rssi: Option<f64>, now: f64) -> Option<Hit> {
        let frame = parse(raw)?;
        let op = operator_for(frame.devaddr)?;
        if !frame.uplink {
            let seen = self.downlinks.entry(op.netid).or_default();
            seen.retain(|t| now - t < Self::WINDOW);
            seen.push(now);
            if seen.len() < 2 && !self.devices.contains_key(op.netid) {
                return None;
            }
        }
        let devices = self.devices.entry(op.netid).or_default();
        devices.insert(frame.devaddr, now);
        devices.retain(|_, t| now - *t <= Self::WINDOW);
        let last = self.last_emit.get(op.netid).copied().unwrap_or(0.0);
        if now - last < Self::EMIT_SECONDS {
            return None;
        }
        self.last_emit.insert(op.netid, now);
        let kind = devaddr_type(frame.devaddr);
        Some(Hit {
            key: format!("{KEY_PREFIX}{}", op.netid.to_lowercase()),
            name: format!("{} (LoRaWAN)", op.name),
            netid: op.netid,
            rssi: rssi.and_then(round_rssi),
            state: OperatorState {
                netid: op.netid,
                operator: op.name,
                devaddr_type: kind,
                devices_last_hour: devices.len(),
                certainty: if kind <= 2 {
                    "certain"
                } else {
                    "registered block (likely owner)"
                },
            },
        })
    }
}

/// `int(round(x))`; `None` where Python raises (NaN, infinities) or the value leaves `i64`
/// (plan §11 D3).
fn round_rssi(x: f64) -> Option<i64> {
    let r = x.round_ties_even();
    #[expect(clippy::cast_possible_truncation, reason = "range checked just above")]
    (r.is_finite() && r.abs() < 9.2e18).then_some(r as i64)
}

#[cfg(test)]
mod tests {
    use super::{OperatorWatch, devaddr_type, operators, parse, round_rssi};

    #[test]
    fn devaddr_types() {
        assert_eq!(devaddr_type(0x0000_0000), 0);
        assert_eq!(devaddr_type(0xC000_0000), 2);
        assert_eq!(devaddr_type(0xFE00_0000), 7);
        assert_eq!(devaddr_type(0xFF00_0000), 8);
    }

    #[test]
    fn table_is_longest_prefix_first() {
        assert!(
            operators::OPERATORS
                .windows(2)
                .all(|w| w.first().map(|o| o.bits) >= w.last().map(|o| o.bits))
        );
    }

    #[test]
    fn rssi_rounds_half_to_even() {
        assert_eq!(round_rssi(-70.5), Some(-70));
        assert_eq!(round_rssi(-71.5), Some(-72));
        assert_eq!(round_rssi(f64::NAN), None);
    }

    #[test]
    fn short_or_join_frames_are_skipped() {
        assert_eq!(parse(&[0x40; 11]), None);
        assert_eq!(parse(&[0x00; 23]), None); // join request
        let mut watch = OperatorWatch::new();
        assert_eq!(watch.feed(&[0x20; 5], None, 1000.0), None);
    }
}
