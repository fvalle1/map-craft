//! Bounds-checked little-endian reads. Every accessor returns `None` past the end.

pub(crate) fn u8_at(b: &[u8], o: usize) -> Option<u8> {
    b.get(o).copied()
}

pub(crate) fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    let s = b.get(o..o.checked_add(2)?)?;
    Some(u16::from_le_bytes(s.try_into().ok()?))
}

pub(crate) fn i16_at(b: &[u8], o: usize) -> Option<i16> {
    u16_at(b, o).map(|v| v as i16)
}

pub(crate) fn u24_at(b: &[u8], o: usize) -> Option<u32> {
    let s: [u8; 3] = b.get(o..o.checked_add(3)?)?.try_into().ok()?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], 0]))
}

pub(crate) fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    let s = b.get(o..o.checked_add(4)?)?;
    Some(u32::from_le_bytes(s.try_into().ok()?))
}

/// A 24-bit map unit taken as signed: west of 0° and south of the equator are negative.
pub(crate) fn signed24(v: u32) -> i32 {
    let v = (v & 0x00FF_FFFF) as i32;
    if v >= 0x80_0000 { v - 0x100_0000 } else { v }
}

/// Map units (2^24 per full turn) to degrees.
pub(crate) fn units_to_deg(v: i64) -> f64 {
    v as f64 * 360.0 / 16_777_216.0
}
