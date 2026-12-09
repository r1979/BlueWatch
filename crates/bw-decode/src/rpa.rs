//! Resolvable Private Address (RPA) resolution against Identity Resolving Keys (IRKs).
//!
//! Port of 2.1 `rpa.py` (parity: `tests/golden/rpa.jsonl`). An IRK proves cryptographically
//! that a randomized LE address belongs to a device whose key you hold; addresses of devices
//! without a known IRK cannot be resolved, by design.

use aes::Aes128;
use aes::cipher::{BlockCipherEncrypt, KeyInit};
use core::fmt;

/// A 128-bit Identity Resolving Key.
///
/// `Debug` does not print the key: IRKs are secrets (plan §11 S6).
#[derive(Clone, PartialEq, Eq)]
pub struct Irk([u8; 16]);

impl fmt::Debug for Irk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Irk(..)")
    }
}

/// Why a string is not a valid IRK.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum IrkParseError {
    /// After removing `0x`, `:` and `-`, the string is not 32 characters long.
    #[error("IRK must be exactly 16 bytes (32 hex chars), got {0} chars")]
    Length(usize),
    /// The string contains a character that is not a hex digit.
    #[error("IRK contains a character that is not a hex digit")]
    NotHex,
}

impl Irk {
    /// Wraps 16 key bytes.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    /// The key bytes, for storage under the at-rest key provider (ADR-024).
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Parses an IRK from hex: plain, colon- or dash-separated, optionally `0x`-prefixed,
    /// with surrounding whitespace ignored.
    ///
    /// # Errors
    /// [`IrkParseError::Length`] unless exactly 32 hex characters remain after removing the
    /// prefix and separators; [`IrkParseError::NotHex`] for any other character.
    pub fn parse_hex(s: &str) -> Result<Self, IrkParseError> {
        let s = s.trim();
        let s = s
            .strip_prefix("0x")
            .or_else(|| s.strip_prefix("0X"))
            .unwrap_or(s);
        let digits: Vec<char> = s.chars().filter(|c| *c != ':' && *c != '-').collect();
        let [first, rest @ ..] = digits.as_slice() else {
            return Err(IrkParseError::Length(0));
        };
        if digits.len() != 32 {
            return Err(IrkParseError::Length(digits.len()));
        }
        let mut out = [0_u8; 16];
        let mut nibbles = core::iter::once(first).chain(rest);
        for byte in &mut out {
            let (Some(hi), Some(lo)) = (nibbles.next(), nibbles.next()) else {
                return Err(IrkParseError::Length(digits.len()));
            };
            *byte = hex_byte(*hi, *lo).ok_or(IrkParseError::NotHex)?;
        }
        Ok(Self(out))
    }
}

/// A 48-bit Bluetooth device address in over-the-air order, most significant octet first.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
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

    /// Parses `AA:BB:CC:DD:EE:FF` (or with `-`). Each octet is one or two hex digits.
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

    /// Whether this is a resolvable private address: the top two bits are `01`.
    #[must_use]
    pub const fn is_rpa(self) -> bool {
        let [msb, ..] = self.0;
        msb >> 6 == 0b01
    }
}

/// The Bluetooth Core Specification `ah` function (Vol 3, Part H, 2.2.2): the last three
/// octets of AES-128(IRK, 13 zero octets || prand).
#[must_use]
pub fn ah(irk: &Irk, prand: [u8; 3]) -> [u8; 3] {
    let [p0, p1, p2] = prand;
    let mut block = [0_u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, p0, p1, p2].into();
    Aes128::new(&irk.0.into()).encrypt_block(&mut block);
    let [.., h0, h1, h2]: [u8; 16] = block.into();
    [h0, h1, h2]
}

/// Whether `addr` is a resolvable private address generated from `irk`: its prand (top three
/// octets) hashes under `ah` to its hash (bottom three octets). Non-RPAs never resolve.
#[must_use]
pub fn resolves(irk: &Irk, addr: BdAddr) -> bool {
    let [p0, p1, p2, h0, h1, h2] = addr.0;
    addr.is_rpa() && ah(irk, [p0, p1, p2]) == [h0, h1, h2]
}

fn parse_octet(s: &str) -> Result<u8, BdAddrParseError> {
    match *s.as_bytes() {
        [lo] => hex_byte('0', char::from(lo)),
        [hi, lo] => hex_byte(char::from(hi), char::from(lo)),
        _ => None,
    }
    .ok_or(BdAddrParseError)
}

fn hex_byte(hi: char, lo: char) -> Option<u8> {
    let hi = u8::try_from(hi.to_digit(16)?).ok()?;
    let lo = u8::try_from(lo.to_digit(16)?).ok()?;
    hi.checked_mul(16)?.checked_add(lo)
}

#[cfg(test)]
mod tests {
    use super::{BdAddr, BdAddrParseError, Irk, IrkParseError, ah, resolves};
    use core::fmt::Write;
    use proptest::prelude::*;

    fn to_hex(bytes: &[u8], sep: &str) -> String {
        bytes.iter().fold(String::new(), |mut out, b| {
            if !out.is_empty() {
                out.push_str(sep);
            }
            write!(out, "{b:02X}").unwrap();
            out
        })
    }

    fn irk(hex: &str) -> Irk {
        Irk::parse_hex(hex).unwrap()
    }

    #[test]
    fn ah_matches_core_spec_vector() {
        // Core Spec Vol 3, Part H, D.7.
        assert_eq!(
            ah(&irk("ec0234a357c8ad05341010a60a397d9b"), [0x70, 0x81, 0x94]),
            [0x0d, 0xfb, 0xaa]
        );
    }

    #[test]
    fn irk_accepts_prefix_separators_and_whitespace() {
        let want = Irk::from_bytes([0xab; 16]);
        assert_eq!(irk("0xabababababababababababababababab"), want);
        assert_eq!(irk("0XABABABABABABABABABABABABABABABAB"), want);
        assert_eq!(
            irk(" AB:AB:AB:AB:AB:AB:AB:AB-AB-AB-AB-AB-AB-AB-AB-AB\n"),
            want
        );
    }

    #[test]
    fn irk_rejects_wrong_length_and_non_hex() {
        assert_eq!(Irk::parse_hex(""), Err(IrkParseError::Length(0)));
        assert_eq!(
            Irk::parse_hex("ab".repeat(15).as_str()),
            Err(IrkParseError::Length(30))
        );
        assert_eq!(Irk::parse_hex(&"zz".repeat(16)), Err(IrkParseError::NotHex));
        // Spaces inside are not separators: 2.1 silently returned fewer than 16 bytes here.
        assert!(Irk::parse_hex("ab ab ab ab ab ab ab ab ab ab ab").is_err());
    }

    #[test]
    fn irk_debug_hides_the_key() {
        assert_eq!(format!("{:?}", Irk::from_bytes([7; 16])), "Irk(..)");
    }

    #[test]
    fn addr_parses_colon_dash_and_single_digits() {
        let want = BdAddr::from_octets([0x74, 0x18, 0x8b, 0x03, 0xb7, 0xb1]);
        assert_eq!(BdAddr::parse("74:18:8B:03:B7:B1"), Ok(want));
        assert_eq!(BdAddr::parse("74-18-8b-3-b7-b1"), Ok(want));
    }

    #[test]
    fn addr_rejects_malformed() {
        for s in [
            "",
            "74:18:8B:93:B7",
            "74:18:8B:93:B7:B1:00",
            "74:18:8B:93:B7:G1",
            "74:18:8B:93:B7:1B1",
            "74:18:8B:93:B7:",
        ] {
            assert_eq!(BdAddr::parse(s), Err(BdAddrParseError), "{s}");
        }
    }

    #[test]
    fn only_rpas_resolve() {
        let k = irk("c80ed1ce914e18df787db6f4972cb293");
        let good = BdAddr::parse("74:18:8B:93:B7:B1").unwrap();
        assert!(good.is_rpa());
        assert!(resolves(&k, good));
        // Same hash with the top bits changed to a non-RPA type.
        assert!(!resolves(&k, BdAddr::parse("10:18:8B:93:B7:B1").unwrap()));
    }

    proptest! {
        #[test]
        fn generated_rpas_resolve(key: [u8; 16], prand in any::<[u8; 3]>()) {
            let k = Irk::from_bytes(key);
            let [p0, p1, p2] = prand;
            let p0 = (p0 & 0x3f) | 0x40;
            let [h0, h1, h2] = ah(&k, [p0, p1, p2]);
            prop_assert!(resolves(&k, BdAddr::from_octets([p0, p1, p2, h0, h1, h2])));
        }

        #[test]
        fn matching_hash_without_rpa_bits_does_not_resolve(
            key: [u8; 16],
            prand in any::<[u8; 3]>(),
            top in prop::sample::select(vec![0b00_u8, 0b10, 0b11]),
        ) {
            // The hash matches, so only the address-type check can reject it.
            let k = Irk::from_bytes(key);
            let [p0, p1, p2] = prand;
            let p0 = (p0 & 0x3f) | (top << 6);
            let [h0, h1, h2] = ah(&k, [p0, p1, p2]);
            let addr = BdAddr::from_octets([p0, p1, p2, h0, h1, h2]);
            prop_assert!(!addr.is_rpa());
            prop_assert!(!resolves(&k, addr));
        }

        #[test]
        fn parsed_values_round_trip(s in ".{0,64}") {
            if let Ok(k) = Irk::parse_hex(&s) {
                prop_assert_eq!(Irk::parse_hex(&to_hex(k.as_bytes(), "")), Ok(k));
            }
            if let Ok(a) = BdAddr::parse(&s) {
                prop_assert_eq!(BdAddr::parse(&to_hex(&a.0, ":")), Ok(a));
            }
        }

        #[test]
        fn well_formed_text_round_trips(key: [u8; 16], octets: [u8; 6]) {
            prop_assert_eq!(Irk::parse_hex(&to_hex(&key, "")), Ok(Irk::from_bytes(key)));
            prop_assert_eq!(BdAddr::parse(&to_hex(&octets, "-")), Ok(BdAddr::from_octets(octets)));
        }
    }
}
