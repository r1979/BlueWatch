//! Byte helpers for the classifier, Fast Pair and mesh decoders: a bounds-checked read
//! (`None` past the end, so decoders use `?` instead of indexing) and hex text. Multi-byte
//! readers live in `py`.

/// Byte at `i`.
pub(crate) fn u8_at(p: &[u8], i: usize) -> Option<u8> {
    p.get(i).copied()
}

/// Uppercase hex.
pub(crate) fn hex_upper(p: &[u8]) -> String {
    use core::fmt::Write as _;
    let mut s = String::with_capacity(p.len().saturating_mul(2));
    for b in p {
        // Writing to a String cannot fail.
        let _ok = write!(s, "{b:02X}").is_ok();
    }
    s
}

/// Lowercase hex (`bytes.hex()`).
pub(crate) fn hex_lower(p: &[u8]) -> String {
    use core::fmt::Write as _;
    let mut s = String::with_capacity(p.len().saturating_mul(2));
    for b in p {
        // Writing to a String cannot fail.
        let _ok = write!(s, "{b:02x}").is_ok();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_are_bounds_checked() {
        assert_eq!(u8_at(&[1u8, 2, 3], 2), Some(3));
        assert_eq!(u8_at(&[1u8, 2, 3], 3), None);
    }

    #[test]
    fn hex_cases() {
        assert_eq!(hex_upper(&[0xab, 0x01]), "AB01");
        assert_eq!(hex_lower(&[0xab, 0x01]), "ab01");
    }
}
