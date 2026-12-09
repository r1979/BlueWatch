//! Byte readers and the few Python 2.1 text rules the decoders depend on, reproduced exactly
//! so parity holds on odd input: `int(s, 16)`, `str.isspace`, `str.split()` and regex `\d`.

/// `N` bytes of `b` starting at `at`, or `None` past the end.
pub(crate) fn arr<const N: usize>(b: &[u8], at: usize) -> Option<[u8; N]> {
    b.get(at..)?.first_chunk::<N>().copied()
}

pub(crate) fn u16le(b: &[u8], at: usize) -> Option<u16> {
    arr(b, at).map(u16::from_le_bytes)
}

pub(crate) fn i16le(b: &[u8], at: usize) -> Option<i16> {
    arr(b, at).map(i16::from_le_bytes)
}

pub(crate) fn u16be(b: &[u8], at: usize) -> Option<u16> {
    arr(b, at).map(u16::from_be_bytes)
}

pub(crate) fn i16be(b: &[u8], at: usize) -> Option<i16> {
    arr(b, at).map(i16::from_be_bytes)
}

/// Little-endian integer of up to 8 bytes, sign-extended when `signed` (Python
/// `int.from_bytes(b, "little", signed=...)`). `None` for more than 8 bytes.
pub(crate) fn int_le(b: &[u8], signed: bool) -> Option<i64> {
    let fill = if signed && b.last().is_some_and(|last| last & 0x80 != 0) {
        0xFF
    } else {
        0
    };
    let mut buf = [fill; 8];
    buf.get_mut(..b.len())?.copy_from_slice(b);
    Some(i64::from_le_bytes(buf))
}

/// Python `str.isspace` for one character: Unicode `White_Space` plus the information
/// separators U+001C..U+001F, which Python also counts as whitespace.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// First code point of each run of ten Unicode decimal digits (category Nd, Unicode 15.0, as
/// Python's `unicodedata`): every Nd character is `start + 0..=9` of one of these runs.
const DECIMAL_RUNS: [u32; 68] = [
    0x30, 0x660, 0x6F0, 0x7C0, 0x966, 0x9E6, 0xA66, 0xAE6, 0xB66, 0xBE6, 0xC66, 0xCE6, 0xD66,
    0xDE6, 0xE50, 0xED0, 0xF20, 0x1040, 0x1090, 0x17E0, 0x1810, 0x1946, 0x19D0, 0x1A80, 0x1A90,
    0x1B50, 0x1BB0, 0x1C40, 0x1C50, 0xA620, 0xA8D0, 0xA900, 0xA9D0, 0xA9F0, 0xAA50, 0xABF0, 0xFF10,
    0x104A0, 0x10D30, 0x11066, 0x110F0, 0x11136, 0x111D0, 0x112F0, 0x11450, 0x114D0, 0x11650,
    0x116C0, 0x11730, 0x118E0, 0x11950, 0x11C50, 0x11D50, 0x11DA0, 0x11F50, 0x16A60, 0x16AC0,
    0x16B50, 0x1D7CE, 0x1D7D8, 0x1D7E2, 0x1D7EC, 0x1D7F6, 0x1E140, 0x1E2F0, 0x1E4F0, 0x1E950,
    0x1FBF0,
];

/// The value of a Unicode decimal digit (category Nd), or `None`.
fn decimal_value(c: char) -> Option<u32> {
    let c = u32::from(c);
    DECIMAL_RUNS
        .iter()
        .find_map(|&start| c.checked_sub(start).filter(|off| *off <= 9))
}

/// Python regex `\d` on a `str` pattern: any Unicode decimal digit, not only ASCII.
pub(crate) fn is_decimal(c: char) -> bool {
    decimal_value(c).is_some()
}

/// Python `int(s, 16)`: surrounding Unicode whitespace, an optional `+`, an optional `0x`
/// prefix, single underscores between digits, ASCII hex letters and any Unicode decimal digit.
/// A `-` sign is refused: callers only need non-negative values that fit 32 bits.
pub(crate) fn int_hex(s: &str) -> Option<u32> {
    let s = s.trim_matches(char::is_whitespace);
    hex_digits(s.strip_prefix('+').unwrap_or(s))?
        .iter()
        .try_fold(0_u32, |value, d| value.checked_mul(16)?.checked_add(*d))
}

/// Bit 1 of Python `int(s, 16)` (as `& 0x02` sees it, two's complement for negatives, any
/// size), or `None` where Python raises.
pub(crate) fn int_hex_bit1(s: &str) -> Option<bool> {
    let s = s.trim_matches(char::is_whitespace);
    let (negative, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    // 16 is a multiple of 4, so the low two bits are those of the last digit; a negative
    // value's are those of its two's complement.
    let low = hex_digits(s)?.last().copied()? & 3;
    let low = if negative { low.wrapping_neg() } else { low };
    Some(low & 2 != 0)
}

/// The digit values of the unsigned part of Python `int(s, 16)`, or `None` where Python raises.
fn hex_digits(s: &str) -> Option<Vec<u32>> {
    // After a `0x` prefix one leading underscore is allowed, as in Python literals.
    let digits = match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(rest) => rest.strip_prefix('_').unwrap_or(rest),
        None => s,
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
    {
        return None;
    }
    digits
        .chars()
        .filter(|c| *c != '_')
        .map(|c| decimal_value(c).or_else(|| c.to_digit(16)))
        .collect()
}

/// The 16-bit UUID in a service key, as 2.1 `short_uuid`: `"xxxx"`, `"0000xxxx"` or the
/// full Bluetooth base UUID `"0000xxxx-0000-1000-8000-00805f9b34fb"`, any case, with `-`
/// anywhere ignored.
pub(crate) fn short_uuid(key: &str) -> Option<u32> {
    const BASE_TAIL: &str = "00001000800000805f9b34fb";
    let h: String = key.to_lowercase().chars().filter(|c| *c != '-').collect();
    let len = h.chars().count();
    // 2.1 takes code points 4..8; the "0000" before them and the base tail after are ASCII,
    // so those code points are the bytes between the two.
    let short = if len == 4 {
        h.as_str()
    } else if len == 8 && h.starts_with("0000") {
        h.get(4..)?
    } else if len == 32 && h.starts_with("0000") && h.ends_with(BASE_TAIL) {
        h.get(4..h.len().checked_sub(BASE_TAIL.len())?)?
    } else {
        return None;
    };
    int_hex(short)
}

#[cfg(test)]
mod tests {
    use super::{int_hex, int_hex_bit1, int_le, is_decimal, is_space, short_uuid};

    #[test]
    fn int_hex_follows_python() {
        for (s, want) in [
            ("fcd2", Some(0xfcd2)),
            (" fcd", Some(0xfcd)),
            ("+fcd", Some(0xfcd)),
            ("f_cd", Some(0xfcd)),
            ("0xfc", Some(0xfc)),
            ("0x_f", Some(0xf)),
            ("\u{3000}fc\u{85}", Some(0xfc)),
            ("\u{1c}fc", None),
            ("\u{ff11}\u{663}", Some(0x13)),
            ("f__c", None),
            ("_fcd", None),
            ("fcd_", None),
            ("0x", None),
            ("", None),
            ("zz", None),
            ("-1", None),
        ] {
            assert_eq!(int_hex(s), want, "{s:?}");
        }
    }

    #[test]
    fn int_hex_bit1_follows_python() {
        // Python `int(s, 16) & 2` on the same strings.
        for (s, want) in [
            ("-3", Some(false)),
            ("7", Some(true)),
            (" 6 ", Some(true)),
            ("0x2", Some(true)),
            ("1_2", Some(true)),
            ("\u{661}\u{662}", Some(true)),
            ("fffffffffffffffffff6", Some(true)),
            ("-0x6", Some(true)),
            ("-6", Some(true)),
            ("5A", Some(true)),
            ("58", Some(false)),
            ("zz", None),
            ("", None),
            ("-", None),
            ("+-3", None),
        ] {
            assert_eq!(int_hex_bit1(s), want, "{s:?}");
        }
    }

    #[test]
    fn short_uuid_slices_code_points_not_bytes() {
        // 2.1 slices the string, so non-ASCII digits in the short part still count (0x1234).
        assert_eq!(
            short_uuid("0000\u{661}\u{662}\u{663}\u{664}-0000-1000-8000-00805f9b34fb"),
            Some(0x1234)
        );
        assert_eq!(short_uuid("0000\u{661}\u{662}\u{663}\u{664}"), Some(0x1234));
    }

    #[test]
    fn short_uuid_forms() {
        for (key, want) in [
            ("fcd2", Some(0xfcd2)),
            ("0000FCD2", Some(0xfcd2)),
            ("0000fcd2-0000-1000-8000-00805f9b34fb", Some(0xfcd2)),
            ("0000fcd2-0000-1000-8000-00805f9b34fc", None),
            ("1234fcd2", None),
            ("fc-d2", Some(0xfcd2)),
            ("fcd", None),
        ] {
            assert_eq!(short_uuid(key), want, "{key:?}");
        }
    }

    #[test]
    fn int_le_sign_extends() {
        assert_eq!(int_le(&[0xff, 0xff], true), Some(-1));
        assert_eq!(int_le(&[0xff, 0xff], false), Some(0xffff));
        assert_eq!(int_le(&[], true), Some(0));
        assert_eq!(int_le(&[0; 9], false), None);
    }

    #[test]
    fn python_character_classes() {
        assert!(is_decimal('7') && is_decimal('\u{663}') && is_decimal('\u{1fbf9}'));
        assert!(!is_decimal('a') && !is_decimal('\u{b2}') && !is_decimal('\u{1fbfa}'));
        assert!(is_space('\u{1c}') && is_space('\u{3000}') && !is_space('x'));
    }
}
