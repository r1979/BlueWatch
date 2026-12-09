//! 2.1 `parse_protobuf`: a minimal protobuf reader. Varints are read up to 2.1's limit (a
//! shift of 63, so up to 70 bits), which `u128` holds.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Value<'a> {
    /// Varint, fixed64 or fixed32.
    Int(u128),
    /// Length-delimited.
    Bytes(&'a [u8]),
}

impl Value<'_> {
    /// Python truthiness.
    pub(super) fn truthy(self) -> bool {
        match self {
            Value::Int(v) => v != 0,
            Value::Bytes(b) => !b.is_empty(),
        }
    }
}

/// Fields in wire order; [`Message::first`] is 2.1's `fields.get(n, [default])[0]`.
#[derive(Debug, Clone, Default)]
pub(super) struct Message<'a> {
    fields: Vec<(u128, Value<'a>)>,
}

impl<'a> Message<'a> {
    pub(super) fn first(&self, num: u128) -> Option<Value<'a>> {
        self.fields.iter().find(|(n, _)| *n == num).map(|&(_, v)| v)
    }

    /// The bytes of field `num`, empty when absent. A varint there is empty too (plan §11 D4).
    pub(super) fn bytes_or_empty(&self, num: u128) -> &'a [u8] {
        match self.first(num) {
            Some(Value::Bytes(b)) => b,
            _ => &[],
        }
    }
}

fn varint(buf: &[u8], mut pos: usize) -> Option<(u128, usize)> {
    let mut value: u128 = 0;
    let mut shift: u32 = 0;
    loop {
        if shift > 63 {
            return None;
        }
        let b = *buf.get(pos)?;
        pos = pos.checked_add(1)?;
        value |= u128::from(b & 0x7F) << shift;
        if b & 0x80 == 0 {
            return Some((value, pos));
        }
        shift = shift.checked_add(7)?;
    }
}

fn take(buf: &[u8], pos: usize, n: usize) -> Option<(&[u8], usize)> {
    let end = pos.checked_add(n)?;
    Some((buf.get(pos..end)?, end))
}

/// `None` where 2.1 raises `ValueError`.
pub(super) fn parse(buf: &[u8]) -> Option<Message<'_>> {
    let mut fields = Vec::new();
    let mut pos = 0;
    while pos < buf.len() {
        let (key, p) = varint(buf, pos)?;
        pos = p;
        let (num, wire) = (key >> 3, key & 7);
        if num == 0 {
            return None;
        }
        let val = match wire {
            0 => {
                let (v, p) = varint(buf, pos)?;
                pos = p;
                Value::Int(v)
            }
            1 => {
                let (b, p) = take(buf, pos, 8)?;
                pos = p;
                Value::Int(u128::from(u64::from_le_bytes(b.try_into().ok()?)))
            }
            2 => {
                let (n, p) = varint(buf, pos)?;
                let (b, p) = take(buf, p, usize::try_from(n).ok()?)?;
                pos = p;
                Value::Bytes(b)
            }
            5 => {
                let (b, p) = take(buf, pos, 4)?;
                pos = p;
                Value::Int(u128::from(u32::from_le_bytes(b.try_into().ok()?)))
            }
            _ => return None,
        };
        fields.push((num, val));
    }
    Some(Message { fields })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_all_wire_types() {
        let buf = [
            0x08, 0x96, 0x01, 0x12, 0x02, b'h', b'i', 0x19, 1, 0, 0, 0, 0, 0, 0, 0, 0x25, 2, 0, 0,
            0,
        ];
        let m = parse(&buf);
        let m = m.as_ref();
        assert_eq!(m.and_then(|m| m.first(1)), Some(Value::Int(150)));
        assert_eq!(m.map(|m| m.bytes_or_empty(2)), Some(&b"hi"[..]));
        assert_eq!(m.and_then(|m| m.first(3)), Some(Value::Int(1)));
        assert_eq!(m.and_then(|m| m.first(4)), Some(Value::Int(2)));
        assert_eq!(m.map(|m| m.bytes_or_empty(1)), Some(&b""[..]));
    }

    #[test]
    fn rejects_junk() {
        assert!(parse(&[0x00]).is_none());
        assert!(parse(&[0x0B]).is_none());
        assert!(parse(&[0x12, 0x05, 1]).is_none());
        assert!(parse(&[0x08; 1]).is_none());
        assert!(
            parse(&[
                0x08, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01
            ])
            .is_none()
        );
        let max = [
            0x08, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F,
        ];
        assert_eq!(
            parse(&max).and_then(|m| m.first(1)),
            Some(Value::Int((1 << 70) - 1))
        );
        assert!(Value::Bytes(b"x").truthy() && !Value::Int(0).truthy());
    }
}
