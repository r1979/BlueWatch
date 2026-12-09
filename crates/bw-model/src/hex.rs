//! Hex digit parsing shared by every text parser of bytes (addresses, keys).

/// The byte written as two hex digits, `hi` then `lo` (either case). `None` unless both are
/// ASCII hex digits; signs, prefixes and other characters are rejected.
#[must_use]
pub fn hex_byte(hi: char, lo: char) -> Option<u8> {
    if !(hi.is_ascii_hexdigit() && lo.is_ascii_hexdigit()) {
        return None;
    }
    let pair = [u8::try_from(hi).ok()?, u8::try_from(lo).ok()?];
    // Both are hex digits, so this is two-digit radix-16 text and always fits in a u8.
    u8::from_str_radix(core::str::from_utf8(&pair).ok()?, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::hex_byte;
    use proptest::prelude::*;

    #[test]
    fn rejects_non_hex_and_signs() {
        for (hi, lo) in [
            ('+', 'a'),
            ('-', '1'),
            ('g', '0'),
            ('0', ' '),
            ('\u{e9}', '0'),
        ] {
            assert_eq!(hex_byte(hi, lo), None, "{hi:?}{lo:?}");
        }
    }

    proptest! {
        #[test]
        fn every_byte_round_trips(b: u8, upper: bool) {
            let text = if upper { format!("{b:02X}") } else { format!("{b:02x}") };
            let mut chars = text.chars();
            let (Some(hi), Some(lo)) = (chars.next(), chars.next()) else {
                return Err(TestCaseError::fail("two digits"));
            };
            prop_assert_eq!(hex_byte(hi, lo), Some(b));
        }
    }
}
