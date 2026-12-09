//! Resolvable Private Address (RPA) resolution against Identity Resolving Keys (IRKs).
//!
//! Port of 2.1 `rpa.py` (parity: `tests/golden/rpa.jsonl`). An IRK proves cryptographically
//! that a randomized LE address belongs to a device whose key you hold; addresses of devices
//! without a known IRK cannot be resolved, by design.

use aes::Aes128;
use aes::cipher::{BlockCipherEncrypt, KeyInit};
use bw_model::{BdAddr, hex_byte};
use core::fmt;
use core::fmt::Write as _;
use subtle::ConstantTimeEq;
use zeroize::{ZeroizeOnDrop, Zeroizing};

/// A 128-bit Identity Resolving Key: a secret (AGENTS.md B§7.2, plan §11 S6).
///
/// The bytes are wiped when the key is dropped, `==` compares in constant time, `Debug`
/// prints no key material, and there is no `Clone` or `Display`. [`Irk::to_hex`] is the one
/// explicit way to get the key back out; raw bytes are not exposed until storage needs them.
///
/// Limits: zeroize wipes the bytes this value owns when it is dropped. Copies the compiler makes
/// when an `Irk` is moved, or that land in registers or on the stack during AES, are not
/// guaranteed to be wiped. This narrows exposure in memory; it is not a guarantee.
#[derive(ZeroizeOnDrop)]
pub struct Irk([u8; 16]);

impl ConstantTimeEq for Irk {
    fn ct_eq(&self, other: &Self) -> subtle::Choice {
        self.0.ct_eq(&other.0)
    }
}

/// Constant time, through [`ConstantTimeEq`].
impl PartialEq for Irk {
    fn eq(&self, other: &Self) -> bool {
        self.ct_eq(other).into()
    }
}

impl Eq for Irk {}

impl fmt::Debug for Irk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Irk(..)")
    }
}

/// Why a string is not a valid IRK.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum IrkParseError {
    /// After removing `0x`, `:` and `-`, the string is not 32 characters long. The count is in
    /// Unicode scalar values (`char`s), not bytes, as in 2.1.
    #[error("IRK must be exactly 16 bytes (32 hex chars), got {0} chars")]
    Length(usize),
    /// The string contains a character that is not a hex digit.
    #[error("IRK contains a character that is not a hex digit")]
    NotHex,
}

impl Irk {
    /// Takes 16 key bytes that are already wiped on drop. The source is consumed and wiped
    /// here, so the type, not the caller, guarantees no plain copy is left behind (beyond the
    /// limits stated on [`Irk`]).
    #[must_use]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "taking ownership is what drops, and so wipes, the caller's buffer here"
    )]
    pub fn from_bytes(bytes: Zeroizing<[u8; 16]>) -> Self {
        Self(*bytes)
    }

    /// The key's bytes, for sealing at rest, wiped when the returned buffer is dropped.
    #[must_use]
    pub fn to_bytes(&self) -> Zeroizing<[u8; 16]> {
        Zeroizing::new(self.0)
    }

    /// The key as 32 lower-case hex digits, wiped when the returned string is dropped.
    #[must_use]
    pub fn to_hex(&self) -> Zeroizing<String> {
        // One fixed-width write into a buffer that never reallocates, so no partial copy of
        // the key is freed unwiped and no digit can be skipped.
        let mut out = Zeroizing::new(String::with_capacity(32));
        let written = write!(out, "{:032x}", u128::from_be_bytes(self.0));
        // `fmt::Write` for `String` is infallible (it only grows the string), so there is no
        // error to handle or log; the check documents that in debug builds.
        debug_assert!(written.is_ok(), "writing to a String cannot fail");
        out
    }

    /// Parses an IRK from hex, as 2.1 did: surrounding whitespace is ignored, one `0x`/`0X`
    /// prefix is removed, `:` and `-` anywhere are ignored, and exactly 32 hex digits must
    /// remain. The length is checked before the digits, as in 2.1.
    ///
    /// Unlike 2.1, whitespace inside is rejected: 2.1 passed it to `bytes.fromhex`, which
    /// skipped it and returned fewer than 16 bytes. No golden case uses it.
    ///
    /// # Errors
    /// [`IrkParseError::Length`] unless exactly 32 characters remain after removing the prefix
    /// and separators; otherwise [`IrkParseError::NotHex`] for any character that is not a hex
    /// digit.
    pub fn parse_hex(s: &str) -> Result<Self, IrkParseError> {
        let s = s.trim();
        let s = s
            .strip_prefix("0x")
            .or_else(|| s.strip_prefix("0X"))
            .unwrap_or(s);
        let digits = || s.chars().filter(|c| *c != ':' && *c != '-');
        let len = digits().count();
        if len != 32 {
            return Err(IrkParseError::Length(len));
        }
        // Built in place so the partial key is wiped if a later digit is rejected.
        let mut irk = Self([0; 16]);
        let mut chars = digits();
        for byte in &mut irk.0 {
            let (Some(hi), Some(lo)) = (chars.next(), chars.next()) else {
                return Err(IrkParseError::NotHex);
            };
            *byte = hex_byte(hi, lo).ok_or(IrkParseError::NotHex)?;
        }
        Ok(irk)
    }
}

/// The Bluetooth Core Specification `ah` function (Vol 3, Part H, 2.2.2): the last three
/// octets of AES-128(IRK, 13 zero octets || prand).
///
/// The cipher's key schedule is wiped on drop (`aes` feature `zeroize`).
#[must_use]
pub fn ah(irk: &Irk, prand: [u8; 3]) -> [u8; 3] {
    let [p0, p1, p2] = prand;
    let mut block = [0_u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, p0, p1, p2].into();
    Aes128::new((&irk.0).into()).encrypt_block(&mut block);
    let [.., h0, h1, h2]: [u8; 16] = block.into();
    [h0, h1, h2]
}

/// Whether `addr` is a resolvable private address generated from `irk`: its prand (top three
/// octets) hashes under `ah` to its hash (bottom three octets). Non-RPAs never resolve.
#[must_use]
pub fn resolves(irk: &Irk, addr: BdAddr) -> bool {
    let [p0, p1, p2, h0, h1, h2] = addr.octets();
    // Plain `==` is fine: both sides derive from the public address, and `ah` output reveals
    // nothing about the key beyond what the address already shows on air.
    addr.is_rpa() && ah(irk, [p0, p1, p2]) == [h0, h1, h2]
}

#[cfg(test)]
mod tests {
    use super::{BdAddr, Irk, IrkParseError, ah, resolves};
    use core::fmt::Write;
    use proptest::prelude::*;
    use zeroize::Zeroizing;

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
        let want = Irk::from_bytes(Zeroizing::new([0xab; 16]));
        assert_eq!(irk("0xabababababababababababababababab"), want);
        assert_eq!(irk("0XABABABABABABABABABABABABABABABAB"), want);
        assert_eq!(
            irk(" AB:AB:AB:AB:AB:AB:AB:AB-AB-AB-AB-AB-AB-AB-AB-AB\n"),
            want
        );
    }

    #[test]
    fn irk_errors_are_exact() {
        for (input, want) in [
            ("", IrkParseError::Length(0)),
            ("0x", IrkParseError::Length(0)),
            ("::::", IrkParseError::Length(0)),
            ("-:-:", IrkParseError::Length(0)),
            ("zz", IrkParseError::Length(2)),
            (
                "abababababababababababababababab00",
                IrkParseError::Length(34),
            ),
            ("zzababababababababababababababab", IrkParseError::NotHex),
            (
                "ababababababababababababababab\u{e9}b",
                IrkParseError::NotHex,
            ),
            // Only one prefix is removed; the second "0x" is two non-hex characters.
            ("0x0xababababababababababababababab", IrkParseError::NotHex),
            // Spaces inside are not separators: 2.1 silently returned fewer than 16 bytes here.
            (
                "ababababababab ababababababababab",
                IrkParseError::Length(33),
            ),
        ] {
            assert_eq!(Irk::parse_hex(input), Err(want), "{input:?}");
        }
    }

    #[test]
    fn irk_hides_and_reveals_only_on_request() {
        let k = Irk::from_bytes(Zeroizing::new([0x0f; 16]));
        assert_eq!(format!("{k:?}"), "Irk(..)");
        assert_eq!(k.to_hex().as_str(), "0f".repeat(16));
    }

    #[test]
    fn irk_equality_compares_every_byte() {
        let mut other = [7_u8; 16];
        assert_eq!(
            Irk::from_bytes(Zeroizing::new([7; 16])),
            Irk::from_bytes(Zeroizing::new(other))
        );
        if let Some(last) = other.last_mut() {
            *last = 8;
        }
        assert_ne!(
            Irk::from_bytes(Zeroizing::new([7; 16])),
            Irk::from_bytes(Zeroizing::new(other))
        );
    }

    #[test]
    fn only_rpas_resolve() {
        let k = irk("c80ed1ce914e18df787db6f4972cb293");
        let good = BdAddr::parse("74:18:8B:93:B7:B1").unwrap();
        assert!(good.is_rpa());
        assert!(resolves(&k, good));
        assert!(!resolves(&k, BdAddr::parse("10:18:8B:93:B7:B1").unwrap()));
    }

    /// An IRK written as 2.1 accepted it: optional `0x`, any mix of `:`/`-` and case, padding.
    fn irk_text() -> impl Strategy<Value = (String, [u8; 16])> {
        (
            any::<[u8; 16]>(),
            any::<bool>(),
            prop::collection::vec(prop::sample::select(vec!["", "", ":", "-"]), 16),
            any::<bool>(),
            "[ \t\n]{0,2}",
        )
            .prop_map(|(key, prefix, seps, upper, pad)| {
                let mut text = format!("{pad}{}", if prefix { "0x" } else { "" });
                for (byte, sep) in key.iter().zip(seps) {
                    if upper {
                        write!(text, "{byte:02X}").unwrap();
                    } else {
                        write!(text, "{byte:02x}").unwrap();
                    }
                    text.push_str(sep);
                }
                text.push_str(&pad);
                (text, key)
            })
    }

    proptest! {
        #[test]
        fn generated_rpas_resolve(key: [u8; 16], prand in any::<[u8; 3]>()) {
            let k = Irk::from_bytes(Zeroizing::new(key));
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
            let k = Irk::from_bytes(Zeroizing::new(key));
            let [p0, p1, p2] = prand;
            let p0 = (p0 & 0x3f) | (top << 6);
            let [h0, h1, h2] = ah(&k, [p0, p1, p2]);
            let addr = BdAddr::from_octets([p0, p1, p2, h0, h1, h2]);
            prop_assert!(!addr.is_rpa());
            prop_assert!(!resolves(&k, addr));
        }

        #[test]
        fn valid_irk_text_parses_to_its_key((text, key) in irk_text()) {
            prop_assert_eq!(Irk::parse_hex(&text), Ok(Irk::from_bytes(Zeroizing::new(key))));
        }

        #[test]
        fn to_hex_round_trips(key: [u8; 16]) {
            let k = Irk::from_bytes(Zeroizing::new(key));
            prop_assert_eq!(k.to_hex().len(), 32);
            prop_assert_eq!(Irk::parse_hex(&k.to_hex()), Ok(k));
        }

        #[test]
        fn arbitrary_text_parses_only_to_round_tripping_keys(s in "[0-9a-fA-F:\\-xg \u{e9}\u{6f22}\u{1f600}]{0,40}") {
            if let Ok(k) = Irk::parse_hex(&s) {
                prop_assert_eq!(Irk::parse_hex(&k.to_hex()), Ok(k));
            }
        }
    }
}
