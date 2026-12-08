//! Resolvable Private Address (RPA) resolution with Identity Resolving Keys (IRKs).
//!
//! Bluetooth Core Specification Vol 3 Part H §2.2.2 (`ah`) and Vol 6 Part B §1.3.2.3
//! (address resolution). Port of Python 2.1 `rpa.py`; parity is checked against
//! `tests/golden/rpa.jsonl`.
//!
//! Differences from 2.1, on purpose (plan §11): input parsing is strict. 2.1 accepted
//! IRK strings with inner whitespace and silently produced a short key, and accepted
//! address octets like `0x1f` or ` 1f`; both are rejected here.

use aes::Aes128;
use aes::cipher::{Array, BlockCipherEncrypt, KeyInit};
use core::fmt;
use core::str::FromStr;

/// A 128-bit Identity Resolving Key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Irk([u8; 16]);

impl Irk {
    /// Wraps raw key bytes (most significant byte first, as displayed by BlueZ).
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    /// The raw key bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

/// Keys are secrets: never printed.
impl fmt::Debug for Irk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Irk(<redacted>)")
    }
}

/// Why an IRK string was rejected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IrkParseError {
    /// Not exactly 32 hex digits after removing separators.
    #[error("IRK must be exactly 16 bytes (32 hex digits), got {0} characters")]
    Length(usize),
    /// A character that is not a hex digit.
    #[error("IRK contains a non-hex character")]
    NotHex,
}

impl FromStr for Irk {
    type Err = IrkParseError;

    /// Accepts plain, `:`/`-`-separated or `0x`-prefixed hex, with surrounding whitespace.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        let s = s
            .strip_prefix("0x")
            .or_else(|| s.strip_prefix("0X"))
            .unwrap_or(s);
        let digits: Vec<u8> = s.bytes().filter(|b| *b != b':' && *b != b'-').collect();
        if digits.len() != 32 {
            return Err(IrkParseError::Length(digits.len()));
        }
        let mut out = [0u8; 16];
        for (byte, pair) in out.iter_mut().zip(digits.chunks_exact(2)) {
            let [hi, lo] = pair else {
                return Err(IrkParseError::Length(digits.len()));
            };
            *byte = (hex_val(*hi)? << 4) | hex_val(*lo)?;
        }
        Ok(Self(out))
    }
}

fn hex_val(c: u8) -> Result<u8, IrkParseError> {
    match c {
        b'0'..=b'9' => Ok(c.wrapping_sub(b'0')),
        b'a'..=b'f' => Ok(c.wrapping_sub(b'a').wrapping_add(10)),
        b'A'..=b'F' => Ok(c.wrapping_sub(b'A').wrapping_add(10)),
        _ => Err(IrkParseError::NotHex),
    }
}

/// A 48-bit Bluetooth device address, most significant octet first (`AA:BB:CC:DD:EE:FF`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct BdAddr([u8; 6]);

impl BdAddr {
    /// Wraps address octets, most significant first.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 6]) -> Self {
        Self(bytes)
    }

    /// Address octets, most significant first.
    #[must_use]
    pub const fn octets(&self) -> [u8; 6] {
        self.0
    }

    /// True for a Resolvable Private Address: the two most significant bits are `01`.
    #[must_use]
    pub const fn is_resolvable_private(&self) -> bool {
        self.0[0] >> 6 == 0b01
    }
}

/// Why an address string was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("address must be six two-digit hex octets separated by ':' or '-'")]
pub struct BdAddrParseError;

impl FromStr for BdAddr {
    type Err = BdAddrParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut out = [0u8; 6];
        let mut parts = s.split([':', '-']);
        for byte in &mut out {
            let part = parts.next().ok_or(BdAddrParseError)?.as_bytes();
            let [hi, lo] = part else {
                return Err(BdAddrParseError);
            };
            let hi = hex_val(*hi).map_err(|_| BdAddrParseError)?;
            let lo = hex_val(*lo).map_err(|_| BdAddrParseError)?;
            *byte = (hi << 4) | lo;
        }
        if parts.next().is_some() {
            return Err(BdAddrParseError);
        }
        Ok(Self(out))
    }
}

impl fmt::Display for BdAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [o0, o1, o2, o3, o4, o5] = self.0;
        write!(f, "{o0:02X}:{o1:02X}:{o2:02X}:{o3:02X}:{o4:02X}:{o5:02X}")
    }
}

/// The random address hash function `ah(k, r)`: AES-128 of `0^104 || r`, last 24 bits.
#[must_use]
pub fn ah(irk: &Irk, prand: [u8; 3]) -> [u8; 3] {
    let [r0, r1, r2] = prand;
    let plaintext: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, r0, r1, r2];
    let cipher = Aes128::new(&Array::from(irk.0));
    let mut block = Array::from(plaintext);
    cipher.encrypt_block(&mut block);
    let out: [u8; 16] = block.into();
    let [.., h13, h14, h15] = out;
    [h13, h14, h15]
}

/// True if `addr` is an RPA generated from `irk`. Non-RPA addresses never resolve.
#[must_use]
pub fn resolve(irk: &Irk, addr: BdAddr) -> bool {
    let [p0, p1, p2, h0, h1, h2] = addr.0;
    addr.is_resolvable_private() && ah(irk, [p0, p1, p2]) == [h0, h1, h2]
}

/// The label of the first key that resolves `addr`, if any.
#[must_use]
pub fn resolve_against<L>(addr: BdAddr, keys: &[(L, Irk)]) -> Option<&L> {
    keys.iter()
        .find(|(_, irk)| resolve(irk, addr))
        .map(|(label, _)| label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const SPEC_IRK: [u8; 16] = [
        0xec, 0x02, 0x34, 0xa3, 0x57, 0xc8, 0xad, 0x05, 0x34, 0x10, 0x10, 0xa6, 0x0a, 0x39, 0x7d,
        0x9b,
    ];

    #[test]
    fn core_spec_sample_vector() {
        // Core Spec Vol 3 Part H, D.7.
        assert_eq!(ah(&Irk(SPEC_IRK), [0x70, 0x81, 0x94]), [0x0d, 0xfb, 0xaa]);
        let addr: BdAddr = "70:81:94:0D:FB:AA".parse().unwrap();
        assert!(resolve(&Irk(SPEC_IRK), addr));
    }

    #[test]
    fn irk_parsing_forms() {
        let plain = "ec0234a357c8ad05341010a60a397d9b";
        let want = Irk(SPEC_IRK);
        assert_eq!(plain.parse::<Irk>(), Ok(want));
        assert_eq!(format!("  0x{plain} ").parse::<Irk>(), Ok(want));
        assert_eq!(plain.to_uppercase().parse::<Irk>(), Ok(want));
        let colons = SPEC_IRK.map(|b| format!("{b:02x}")).join(":");
        assert_eq!(colons.parse::<Irk>(), Ok(want));
        assert_eq!("ab".parse::<Irk>(), Err(IrkParseError::Length(2)));
        assert_eq!("zz".repeat(16).parse::<Irk>(), Err(IrkParseError::NotHex));
        // 2.1 accepted inner whitespace and produced a short key; rejected here.
        assert!("ec02 34a357c8ad05341010a60a397d9".parse::<Irk>().is_err());
    }

    #[test]
    fn irk_debug_is_redacted() {
        assert_eq!(format!("{:?}", Irk(SPEC_IRK)), "Irk(<redacted>)");
    }

    #[test]
    fn address_parsing_is_strict() {
        assert!("AA:BB:CC:DD:EE".parse::<BdAddr>().is_err());
        assert!("AA:BB:CC:DD:EE:FF:00".parse::<BdAddr>().is_err());
        assert!("0x1:BB:CC:DD:EE:FF".parse::<BdAddr>().is_err());
        assert!("A:BB:CC:DD:EE:FF".parse::<BdAddr>().is_err());
        assert_eq!(
            "aa-bb-cc-dd-ee-ff".parse::<BdAddr>().map(|a| a.to_string()),
            Ok("AA:BB:CC:DD:EE:FF".to_owned())
        );
    }

    #[test]
    fn resolve_against_returns_first_match() {
        let other = Irk([7; 16]);
        let keys = [("other", other), ("spec", Irk(SPEC_IRK))];
        let addr: BdAddr = "70:81:94:0D:FB:AA".parse().unwrap();
        assert_eq!(resolve_against(addr, &keys), Some(&"spec"));
        let public: BdAddr = "00:81:94:0D:FB:AA".parse().unwrap();
        assert_eq!(resolve_against(public, &keys), None);
    }

    proptest! {
        #[test]
        fn generated_rpa_always_resolves(key: [u8; 16], prand_tail: [u8; 2], top in 0u8..64) {
            let irk = Irk(key);
            let prand = [0x40 | top, prand_tail[0], prand_tail[1]];
            let [h0, h1, h2] = ah(&irk, prand);
            let addr = BdAddr([prand[0], prand[1], prand[2], h0, h1, h2]);
            prop_assert!(resolve(&irk, addr));
        }

        #[test]
        fn display_parse_round_trip(octets: [u8; 6]) {
            let addr = BdAddr(octets);
            prop_assert_eq!(addr.to_string().parse::<BdAddr>(), Ok(addr));
        }

        #[test]
        fn parsers_never_panic(s in ".{0,64}") {
            let _irk = s.parse::<Irk>();
            let _addr = s.parse::<BdAddr>();
        }
    }
}
