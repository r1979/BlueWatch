//! Bluetooth device addresses, the one address type shared by every crate (AGENTS.md B§3.7).

use core::fmt;
use core::str::FromStr;

use serde::{Deserialize, Serialize};

/// A 48-bit Bluetooth device address, most significant octet first (over-the-air order as
/// printed, `AA:BB:CC:DD:EE:FF`).
///
/// Serializes as that canonical text, upper case with colons; deserializing accepts anything
/// [`BdAddr::parse`] accepts.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct BdAddr([u8; 6]);

/// Why a string is not a Bluetooth device address.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
#[error("not a Bluetooth address: expected six 1- or 2-digit hex octets separated by ':' or '-'")]
pub struct BdAddrParseError;

impl BdAddr {
    /// Wraps six octets, most significant first.
    #[must_use]
    pub const fn from_octets(octets: [u8; 6]) -> Self {
        Self(octets)
    }

    /// The six octets, most significant first.
    #[must_use]
    pub const fn octets(self) -> [u8; 6] {
        self.0
    }

    /// Parses six hex octets separated by `:` or `-`, as 2.1 did: separators may be mixed
    /// (2.1 replaced `-` with `:` before splitting) and an octet may be one hex digit (2.1 used
    /// `int(octet, 16)`). Unlike 2.1, `0x`, signs, underscores and spaces inside an octet are
    /// rejected; no golden case uses them.
    ///
    /// # Errors
    /// [`BdAddrParseError`] unless the string is exactly six such octets.
    pub fn parse(s: &str) -> Result<Self, BdAddrParseError> {
        let mut out = [0_u8; 6];
        let mut parts = s.split([':', '-']);
        for octet in &mut out {
            *octet = parse_octet(parts.next().ok_or(BdAddrParseError)?)?;
        }
        if parts.next().is_some() {
            return Err(BdAddrParseError);
        }
        Ok(Self(out))
    }

    /// Whether this is a resolvable private address: the top two bits are `01`
    /// (Core Spec Vol 6, Part B, 1.3.2.2).
    #[must_use]
    pub const fn is_rpa(self) -> bool {
        let [msb, ..] = self.0;
        msb >> 6 == 0b01
    }
}

/// `BdAddr(74:18:8B:03:B7:B1)`. The full address is printed on purpose (decided for
/// readable logs and test failures); log sites that must not keep it are responsible for
/// leaving it out.
impl fmt::Debug for BdAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BdAddr({self})")
    }
}

/// Canonical form: `AA:BB:CC:DD:EE:FF`, upper case.
impl fmt::Display for BdAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [o0, o1, o2, o3, o4, o5] = self.0;
        write!(f, "{o0:02X}:{o1:02X}:{o2:02X}:{o3:02X}:{o4:02X}:{o5:02X}")
    }
}

impl FromStr for BdAddr {
    type Err = BdAddrParseError;

    fn from_str(s: &str) -> Result<Self, BdAddrParseError> {
        Self::parse(s)
    }
}

impl TryFrom<&str> for BdAddr {
    type Error = BdAddrParseError;

    fn try_from(s: &str) -> Result<Self, BdAddrParseError> {
        Self::parse(s)
    }
}

/// Owned form, so serde can deserialize from readers, `Value`s and escaped strings, which
/// cannot lend a borrowed `&str`.
impl TryFrom<String> for BdAddr {
    type Error = BdAddrParseError;

    fn try_from(s: String) -> Result<Self, BdAddrParseError> {
        Self::parse(&s)
    }
}

impl From<BdAddr> for String {
    fn from(a: BdAddr) -> Self {
        a.to_string()
    }
}

fn parse_octet(s: &str) -> Result<u8, BdAddrParseError> {
    let (hi, lo) = match *s.as_bytes() {
        [lo] => (b'0', lo),
        [hi, lo] => (hi, lo),
        _ => return Err(BdAddrParseError),
    };
    let hi = char::from(hi).to_digit(16).ok_or(BdAddrParseError)?;
    let lo = char::from(lo).to_digit(16).ok_or(BdAddrParseError)?;
    hi.checked_mul(16)
        .and_then(|h| h.checked_add(lo))
        .and_then(|v| u8::try_from(v).ok())
        .ok_or(BdAddrParseError)
}

#[cfg(test)]
mod tests {
    use super::{BdAddr, BdAddrParseError};
    use proptest::prelude::*;

    const ADDR: BdAddr = BdAddr::from_octets([0x74, 0x18, 0x8b, 0x03, 0xb7, 0xb1]);

    #[test]
    fn parses_colon_dash_mixed_and_single_digits() {
        for s in ["74:18:8B:03:B7:B1", "74-18-8b-3-b7-b1", "74:18-8B:03-b7:B1"] {
            assert_eq!(BdAddr::parse(s), Ok(ADDR), "{s}");
        }
    }

    #[test]
    fn rejects_malformed() {
        for s in [
            "",
            ":::::",
            "74:18:8B:93:B7",
            "74:18:8B:93:B7:B1:00",
            "74:18:8B:93:B7:G1",
            "74:18:8B:93:B7:1B1",
            "74:18:8B:93:B7:",
            "0x74:18:8B:93:B7:B1",
            " 74:18:8B:93:B7:B1",
        ] {
            assert_eq!(BdAddr::parse(s), Err(BdAddrParseError), "{s:?}");
        }
    }

    #[test]
    fn displays_canonically() {
        assert_eq!(ADDR.to_string(), "74:18:8B:03:B7:B1");
        assert_eq!(format!("{ADDR:?}"), "BdAddr(74:18:8B:03:B7:B1)");
    }

    #[test]
    fn serializes_as_canonical_text() {
        assert_eq!(
            serde_json::to_string(&ADDR).unwrap(),
            "\"74:18:8B:03:B7:B1\""
        );
        assert_eq!(
            serde_json::from_str::<BdAddr>("\"74-18-8b-3-b7-b1\"").unwrap(),
            ADDR
        );
        assert!(serde_json::from_str::<BdAddr>("\"74:18\"").is_err());
        assert!(serde_json::from_str::<BdAddr>("7418").is_err());
    }

    #[test]
    fn deserializes_without_borrowing() {
        // Regression: `try_from = "&str"` rejected all of these ("expected a borrowed string").
        let reader = serde_json::from_reader::<_, BdAddr>(&b"\"74:18:8B:03:B7:B1\""[..]);
        assert_eq!(reader.unwrap(), ADDR);
        let value = serde_json::json!("74:18:8B:03:B7:B1");
        assert_eq!(serde_json::from_value::<BdAddr>(value).unwrap(), ADDR);
        let escaped = serde_json::from_str::<BdAddr>("\"74:18:8B:03:B7:B\\u0031\"");
        assert_eq!(escaped.unwrap(), ADDR);
    }

    #[test]
    fn rpa_bits() {
        assert!(BdAddr::from_octets([0b0100_0000, 0, 0, 0, 0, 0]).is_rpa());
        for msb in [0b0000_0000, 0b1000_0000, 0b1100_0000] {
            assert!(!BdAddr::from_octets([msb, 0, 0, 0, 0, 0]).is_rpa());
        }
    }

    /// Text that is a valid address: 1–2 hex digits per octet, any mix of separators and case.
    fn address_text() -> impl Strategy<Value = (String, [u8; 6])> {
        (
            any::<[u8; 6]>(),
            prop::collection::vec((any::<bool>(), any::<bool>(), any::<bool>()), 6),
        )
            .prop_map(|(octets, styles)| {
                let mut text = String::new();
                for (i, (octet, (dash, upper, short))) in octets.iter().zip(styles).enumerate() {
                    if i > 0 {
                        text.push(if dash { '-' } else { ':' });
                    }
                    let digits = match (short && *octet < 16, upper) {
                        (true, true) => format!("{octet:X}"),
                        (true, false) => format!("{octet:x}"),
                        (false, true) => format!("{octet:02X}"),
                        (false, false) => format!("{octet:02x}"),
                    };
                    text.push_str(&digits);
                }
                (text, octets)
            })
    }

    proptest! {
        #[test]
        fn valid_text_parses_to_its_octets((text, octets) in address_text()) {
            prop_assert_eq!(BdAddr::parse(&text), Ok(BdAddr::from_octets(octets)));
        }

        #[test]
        fn display_round_trips(octets: [u8; 6]) {
            let a = BdAddr::from_octets(octets);
            prop_assert_eq!(BdAddr::parse(&a.to_string()), Ok(a));
        }

        #[test]
        fn arbitrary_text_parses_only_to_round_tripping_values(s in "[0-9a-fA-F:\\-xg \u{e9}\u{6f22}\u{1f600}]{0,24}") {
            if let Ok(a) = BdAddr::parse(&s) {
                prop_assert_eq!(BdAddr::parse(&a.to_string()), Ok(a));
            }
        }
    }
}
