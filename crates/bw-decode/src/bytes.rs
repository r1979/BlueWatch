//! Bounds-checked reads from untrusted byte slices. Every read returns `None` when the
//! slice is too short, so decoders use `?` instead of indexing.

/// Byte at `i`.
pub(crate) fn u8_at(p: &[u8], i: usize) -> Option<u8> {
    p.get(i).copied()
}

/// `N` bytes starting at `i`.
pub(crate) fn arr<const N: usize>(p: &[u8], i: usize) -> Option<[u8; N]> {
    p.get(i..i.checked_add(N)?)?.try_into().ok()
}

pub(crate) fn le_u16(p: &[u8], i: usize) -> Option<u16> {
    arr(p, i).map(u16::from_le_bytes)
}

pub(crate) fn le_i16(p: &[u8], i: usize) -> Option<i16> {
    arr(p, i).map(i16::from_le_bytes)
}

pub(crate) fn be_u16(p: &[u8], i: usize) -> Option<u16> {
    arr(p, i).map(u16::from_be_bytes)
}

pub(crate) fn be_i16(p: &[u8], i: usize) -> Option<i16> {
    arr(p, i).map(i16::from_be_bytes)
}

/// Little-endian integer of 1 to 4 bytes, sign-extended when `signed`, as `f64`
/// (exact: every 32-bit value fits in an `f64` mantissa).
pub(crate) fn le_int_f64(p: &[u8], signed: bool) -> Option<f64> {
    let mut buf = [0u8; 4];
    buf.get_mut(..p.len())?.copy_from_slice(p);
    let raw = u32::from_le_bytes(buf);
    let unused = 32u32.checked_sub(u32::try_from(p.len()).ok()?.checked_mul(8)?)?;
    if p.is_empty() {
        return None;
    }
    if signed {
        // Shift the sign bit to bit 31, then arithmetic-shift back.
        let v = i32::from_ne_bytes(raw.checked_shl(unused)?.to_ne_bytes());
        Some(f64::from(v.checked_shr(unused)?))
    } else {
        Some(f64::from(raw))
    }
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
        let p = [1u8, 2, 3];
        assert_eq!(u8_at(&p, 3), None);
        assert_eq!(le_u16(&p, 1), Some(0x0302));
        assert_eq!(be_u16(&p, 1), Some(0x0203));
        assert_eq!(le_u16(&p, 2), None);
        assert_eq!(arr::<2>(&p, usize::MAX), None);
    }

    #[test]
    fn le_int_sign_extends() {
        assert_eq!(le_int_f64(&[0xFF, 0xFF], true), Some(-1.0));
        assert_eq!(le_int_f64(&[0xFF, 0xFF], false), Some(65535.0));
        assert_eq!(le_int_f64(&[0x00, 0x00, 0x80], true), Some(-8_388_608.0));
        assert_eq!(le_int_f64(&[0xFF; 4], true), Some(-1.0));
        assert_eq!(le_int_f64(&[0xFF; 4], false), Some(4_294_967_295.0));
        assert_eq!(le_int_f64(&[], true), None);
        assert_eq!(le_int_f64(&[0; 5], true), None);
    }

    #[test]
    fn hex_is_upper() {
        assert_eq!(hex_upper(&[0xab, 0x01]), "AB01");
    }
}
