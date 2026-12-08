//! Python built-in parsing semantics the 2.1 decoders rely on, reproduced exactly for ASCII
//! input (plan §11 D2: non-ASCII decimal digits are not accepted).

/// Python's `str.isspace` (Unicode `White_Space` plus the four ASCII information separators).
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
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
