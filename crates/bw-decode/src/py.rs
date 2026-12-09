//! Byte readers and the few Python 2.1 text rules the decoders depend on, reproduced exactly
//! so parity holds on odd input: `int(s, 16)`, `str.isspace`, `str.strip()`, `str.split()`,
//! `str.isprintable`, `bytes.fromhex`, `base64.b64decode` and regex `\d`.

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
pub(crate) fn int_hex(s: &str) -> Option<u32> {
    let s = s.trim_matches(char::is_whitespace);
    let s = s.strip_prefix('+').unwrap_or(s);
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
    let mut value: u32 = 0;
    for c in digits.chars().filter(|c| *c != '_') {
        let digit = decimal_value(c).or_else(|| c.to_digit(16))?;
        value = value.checked_mul(16)?.checked_add(digit)?;
    }
    Some(value)
}

/// The 16-bit UUID in a service key, as 2.1 `short_uuid`: `"xxxx"`, `"0000xxxx"` or the
/// full Bluetooth base UUID `"0000xxxx-0000-1000-8000-00805f9b34fb"`, any case, with `-`
/// anywhere ignored.
pub(crate) fn short_uuid(key: &str) -> Option<u32> {
    const BASE_TAIL: &str = "00001000800000805f9b34fb";
    let h: String = key.to_lowercase().chars().filter(|c| *c != '-').collect();
    // 2.1 takes code points 4..8; the "0000" before them and the base tail after are ASCII,
    // so those code points are the bytes between the two.
    let short = match h.chars().count() {
        4 => h.as_str(),
        8 if h.starts_with("0000") => h.get(4..)?,
        32 if h.starts_with("0000") && h.ends_with(BASE_TAIL) => {
            h.get(4..h.len().checked_sub(BASE_TAIL.len())?)?
        }
        _ => return None,
    };
    int_hex(short)
}

/// `str.strip()`.
pub(crate) fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// `str.isprintable` for one character.
pub(crate) fn is_printable(c: char) -> bool {
    let cp = u32::from(c);
    crate::printable::PRINTABLE
        .binary_search_by(|&(lo, hi)| {
            if hi < cp {
                core::cmp::Ordering::Less
            } else if lo > cp {
                core::cmp::Ordering::Greater
            } else {
                core::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// `s[:n]` on a `str`: the first `n` characters.
pub(crate) fn take_chars(s: &str, n: usize) -> &str {
    s.char_indices()
        .nth(n)
        .map_or(s, |(i, _)| s.get(..i).unwrap_or(s))
}

/// `int(s, 16)`, or `None` where Python raises or the value does not fit an `i128` (callers
/// range-check, and Python's range checks reject such values too). Accepts surrounding
/// whitespace, a sign, a `0x` prefix and single underscores between digits.
pub(crate) fn int16(s: &str) -> Option<i128> {
    let s = strip(s);
    let (negative, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let s = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .map_or(s, |rest| rest.strip_prefix('_').unwrap_or(rest));
    let mut value: i128 = 0;
    let mut prev_digit = false;
    for c in s.chars() {
        if c == '_' && prev_digit {
            prev_digit = false;
            continue;
        }
        let d = i128::from(c.to_digit(16)?);
        value = value.checked_mul(16)?.checked_add(d)?;
        prev_digit = true;
    }
    if !prev_digit {
        return None;
    }
    Some(if negative {
        value.checked_neg()?
    } else {
        value
    })
}

/// Bit 1 of `int(s, 16)` for any length of input, or `None` where Python raises.
pub(crate) fn int16_bit1(s: &str) -> Option<bool> {
    let s = strip(s);
    let (negative, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let s = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .map_or(s, |rest| rest.strip_prefix('_').unwrap_or(rest));
    let mut last = None;
    let mut prev_digit = false;
    for c in s.chars() {
        if c == '_' && prev_digit {
            prev_digit = false;
        } else {
            last = Some(c.to_digit(16)? & 3);
            prev_digit = true;
        }
    }
    // Only the last digit and the sign decide the value mod 4.
    let low = last.filter(|_| prev_digit)?;
    let low = if negative {
        low.wrapping_neg() & 3
    } else {
        low
    };
    Some(low & 2 != 0)
}

/// `bytes.fromhex(s)` for input already known to be hex digits only.
pub(crate) fn fromhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    s.as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let text = std::str::from_utf8(pair).ok()?;
            u8::from_str_radix(text, 16).ok()
        })
        .collect()
}

/// `base64.b64decode(s)` without `validate`: characters outside the alphabet are skipped,
/// a completed `=` padding only excuses a partial final quad if no data follows it, and
/// decoding otherwise continues across padding (`CPython` 3.14 `binascii.a2b_base64`).
pub(crate) fn b64decode(s: &str) -> Option<Vec<u8>> {
    if !s.is_ascii() {
        return None;
    }
    let mut out = Vec::new();
    let mut quad_pos = 0u8;
    let mut left = 0u8;
    let mut pads = 0u8;
    let mut padded = false;
    for b in s.bytes() {
        if b == b'=' {
            if quad_pos >= 2 {
                pads = pads.saturating_add(1);
                if quad_pos.saturating_add(pads) >= 4 {
                    padded = true;
                }
            }
            continue;
        }
        let Some(v) = b64_value(b) else {
            continue;
        };
        pads = 0;
        padded = false;
        match quad_pos {
            0 => {
                left = v;
                quad_pos = 1;
            }
            1 => {
                out.push(left << 2 | v >> 4);
                left = v & 0x0F;
                quad_pos = 2;
            }
            2 => {
                out.push(left << 4 | v >> 2);
                left = v & 0x03;
                quad_pos = 3;
            }
            _ => {
                out.push(left << 6 | v);
                left = 0;
                quad_pos = 0;
            }
        }
    }
    match quad_pos {
        0 => Some(out),
        1 => None,
        _ if padded => Some(out),
        _ => None,
    }
}

fn b64_value(b: u8) -> Option<u8> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    ALPHABET
        .iter()
        .position(|&a| a == b)
        .and_then(|i| u8::try_from(i).ok())
}

#[cfg(test)]
mod tests {
    use super::{int_hex, int_le, is_decimal, is_space, short_uuid};

    #[test]
    fn short_uuid_slices_code_points_not_bytes() {
        // 2.1 slices the string, so non-ASCII digits in the short part still count (0x1234).
        let key = "0000\u{661}\u{662}\u{663}\u{664}-0000-1000-8000-00805f9b34fb";
        assert_eq!(short_uuid(key), Some(0x1234));
        assert_eq!(short_uuid("0000\u{661}\u{662}\u{663}\u{664}"), Some(0x1234));
    }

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

#[cfg(test)]
mod text_tests {
    use super::{b64decode, int16, int16_bit1};

    #[test]
    fn int16_quirks() {
        assert_eq!(int16(" 0x_1F "), Some(31));
        assert_eq!(int16("-a"), Some(-10));
        assert_eq!(int16("1_0"), Some(16));
        assert_eq!(int16("1__0"), None);
        assert_eq!(int16("_1"), None);
        assert_eq!(int16(""), None);
        assert_eq!(int16(&"f".repeat(40)), None);
        assert_eq!(int16_bit1("-2"), Some(true));
        assert_eq!(int16_bit1(&"f".repeat(40)), Some(true));
    }

    #[test]
    fn b64_matches_cpython_314() {
        let ok = |s: &str, want: &[u8]| assert_eq!(b64decode(s).as_deref(), Some(want), "{s:?}");
        ok("QUJD", b"ABC");
        ok("QU==", b"A");
        ok("QU=JD", b"ABC");
        ok("QU==QU", b"AD\x14");
        ok("QUI=A", b"AB\x00");
        ok("QU=A=", b"A@");
        ok("QU==!!", b"A");
        ok("====", b"");
        for bad in [
            "QUJ",
            "Q===",
            "QU==Q",
            "QUI=QUI=",
            "QUJDRA==x",
            "\u{e9}QUJD",
        ] {
            assert_eq!(b64decode(bad), None, "{bad:?}");
        }
    }
}
