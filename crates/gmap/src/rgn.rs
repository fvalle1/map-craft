// Part of MapCraft, a GPL-3.0-or-later trip planner.
//
// Ported from QMapShack:
//   src/qmapshack/map/garmin/CGarminPolygon.cpp, CGarminPoint.cpp
//     Copyright (C) 2006-2007 Oliver Eichler <oliver.eichler@gmx.de>
//     Garmin and MapSource are registered trademarks or trademarks of Garmin Ltd. or one of
//     its subsidiaries.
//     This source is based on John Mechalas documentation "Garmin IMG File Format" found at
//     sourceforge. The missing bits and error were rectified by the source code of Konstantin
//     Galichsky (kg@geopainting.com), http://www.geopainting.com
//   src/qmapshack/map/garmin/CGarminImg.cpp (rgnSections, loadSubDiv), Garmin.h
//   (garminExtraDataSize)
//     Copyright (C) 2014 Oliver Eichler <oliver.eichler@gmx.de> (CGarminImg.cpp),
//     Copyright (C) 2008 Oliver Eichler <oliver.eichler@gmx.de> (Garmin.h)
//   All: This program is free software: you can redistribute it and/or modify it under the
//   terms of the GNU General Public License as published by the Free Software Foundation,
//   either version 3 of the License, or (at your option) any later version. See
//   <http://www.gnu.org/licenses/>.
// Ported to Rust for MapCraft: decoding works on a bounds-checked slice and stops at the
// first object that runs past its section; arithmetic is done in i64 so hostile shifts and
// deltas cannot overflow; coordinates stay in 24-bit map units.

//! RGN: the points, lines and areas of a subdivision.

use crate::bytes::{i16_at, u8_at, u16_at, u24_at};
use crate::tre::Subdiv;

/// A decoded object in map units (2^24 per turn); longitudes may pass ±180° (unwrapped).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RawObject {
    pub kind: Kind,
    /// Classic types: polygon/line type byte, or (type << 8 | subtype) for points.
    /// Extended types: 0x10000 + (type << 8) + subtype.
    pub typ: u32,
    pub label: Label,
    pub coords: Vec<(i32, i32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Point,
    Line,
    Polygon,
}

/// Where an object's label is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Label {
    None,
    /// Offset into LBL1 (before the address shift).
    Lbl(u32),
    /// Offset into LBL6 (POI records).
    Poi(u32),
    /// Offset into NET1 (road records).
    Net(u32),
}

/// Stops decoding a section after this many vertices, so one damaged subdivision can't
/// exhaust memory. (A bitstream of n bytes holds at most 8n/4 vertices anyway.)
const MAX_VERTICES_PER_OBJECT: usize = 1 << 18;

/// Which object kinds a subdivision holds, in order, and where each starts within `data`
/// (the subdivision's classic RGN bytes).
fn sections(s: &Subdiv, data: &[u8]) -> [Option<(usize, usize)>; 4] {
    let flags = [s.has_points, s.has_idx_points, s.has_lines, s.has_polygons];
    let count = flags.iter().filter(|&&f| f).count();
    let mut starts = [None; 4];
    if count == 0 {
        return [None; 4];
    }
    // The first section follows one 2-byte offset for each further section.
    let mut pointer = 0usize;
    let mut first = true;
    for (i, &has) in flags.iter().enumerate() {
        if !has {
            continue;
        }
        let start = if first {
            first = false;
            (count - 1) * 2
        } else {
            let v = u16_at(data, pointer).map(usize::from);
            pointer += 2;
            match v {
                Some(v) => v,
                None => return [None; 4],
            }
        };
        if let Some(slot) = starts.get_mut(i) {
            *slot = Some(start);
        }
    }
    let mut out = [None; 4];
    for i in 0..4 {
        let Some(Some(start)) = starts.get(i).copied() else {
            continue;
        };
        let end = starts
            .iter()
            .skip(i + 1)
            .flatten()
            .next()
            .copied()
            .unwrap_or(data.len());
        if start <= end
            && end <= data.len()
            && let Some(slot) = out.get_mut(i)
        {
            *slot = Some((start, end));
        }
    }
    out
}

/// Which kinds to decode.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Want {
    pub points: bool,
    pub lines: bool,
    pub polygons: bool,
}

/// Decodes the classic objects of a subdivision from its RGN bytes.
pub(crate) fn decode_classic(s: &Subdiv, data: &[u8], want: Want, out: &mut Vec<RawObject>) {
    let [points, idx, lines, polygons] = sections(s, data);
    let centre = (s.center_lon, s.center_lat);
    for (range, on) in [(points, want.points), (idx, want.points)] {
        if let (Some((a, b)), true) = (range, on) {
            let mut sec = data.get(a..b).unwrap_or_default();
            while let Some((obj, used)) = decode_point(sec, centre, s.shift) {
                out.push(obj);
                sec = sec.get(used..).unwrap_or_default();
            }
        }
    }
    for (range, on, kind) in [
        (lines, want.lines, Kind::Line),
        (polygons, want.polygons, Kind::Polygon),
    ] {
        if let (Some((a, b)), true) = (range, on) {
            let mut sec = data.get(a..b).unwrap_or_default();
            while let Some((obj, used)) = decode_poly(sec, centre, s.shift, kind) {
                if obj.coords.len() > 1 {
                    out.push(obj);
                }
                sec = sec.get(used..).unwrap_or_default();
            }
        }
    }
}

/// Decodes one extended area (polygons2, lines2 or points2) of a subdivision.
pub(crate) fn decode_extended(s: &Subdiv, data: &[u8], kind: Kind, out: &mut Vec<RawObject>) {
    let centre = (s.center_lon, s.center_lat);
    let mut sec = data;
    loop {
        let next = match kind {
            Kind::Point => decode_point2(sec, centre, s.shift),
            _ => decode_poly2(sec, centre, s.shift, kind),
        };
        let Some((obj, used)) = next else { break };
        if obj.typ != 0 && (kind == Kind::Point || obj.coords.len() > 1) {
            out.push(obj);
        }
        sec = sec.get(used..).unwrap_or_default();
    }
}

fn at(centre: (i32, i32), shift: u32, d_lon: i64, d_lat: i64) -> (i64, i64) {
    (
        i64::from(centre.0) + (d_lon << shift),
        i64::from(centre.1) + (d_lat << shift),
    )
}

fn clamp_unit(v: i64) -> i32 {
    v.clamp(-(1 << 25), 1 << 25) as i32
}

/// A classic point: 8 bytes, 9 with a subtype.
fn decode_point(b: &[u8], centre: (i32, i32), shift: u32) -> Option<(RawObject, usize)> {
    let typ = u32::from(u8_at(b, 0)?) << 8;
    let lbl = u24_at(b, 1)?;
    let d_lon = i64::from(i16_at(b, 4)?);
    let d_lat = i64::from(i16_at(b, 6)?);
    let has_sub = lbl & 0x80_0000 != 0;
    let (typ, used) = if has_sub {
        (typ | u32::from(u8_at(b, 8)?), 9)
    } else {
        (typ, 8)
    };
    let off = lbl & 0x3F_FFFF;
    let label = match (off, lbl & 0x40_0000 != 0) {
        (0, _) => Label::None,
        (o, true) => Label::Poi(o),
        (o, false) => Label::Lbl(o),
    };
    let (x, y) = at(centre, shift, d_lon, d_lat);
    Some((
        RawObject {
            kind: Kind::Point,
            typ,
            label,
            coords: vec![(clamp_unit(x), clamp_unit(y))],
        },
        used,
    ))
}

/// An extended point: type, subtype, deltas, then an optional label and extra data.
fn decode_point2(b: &[u8], centre: (i32, i32), shift: u32) -> Option<(RawObject, usize)> {
    let t = u32::from(u8_at(b, 0)?);
    let sub = u8_at(b, 1)?;
    let d_lon = i64::from(i16_at(b, 2)?);
    let d_lat = i64::from(i16_at(b, 4)?);
    let mut used = 6;
    let mut label = Label::None;
    if sub & 0x20 != 0 {
        let lbl = u24_at(b, 6)?;
        let off = lbl & 0x3F_FFFF;
        label = match (off, lbl & 0x40_0000 != 0) {
            (0, _) => Label::None,
            (o, true) => Label::Poi(o),
            (o, false) => Label::Lbl(o),
        };
        used += 3;
    }
    if sub & 0x80 != 0 {
        used += extra_size(b.get(used..)?)?;
    }
    let (x, y) = at(centre, shift, d_lon, d_lat);
    Some((
        RawObject {
            kind: Kind::Point,
            typ: 0x10000 + (t << 8) + u32::from(sub & 0x1F),
            label,
            coords: vec![(clamp_unit(x), clamp_unit(y))],
        },
        used,
    ))
}

/// The size of an extended object's extra data, from its first byte; `None` for forms we
/// don't know or data running past the end.
fn extra_size(b: &[u8]) -> Option<usize> {
    let first = u8_at(b, 0)?;
    let size = match first {
        0x00..=0x7F => 1,
        0x80..=0x9F => 2,
        0xA0..=0xBF => 3,
        0xE0..=0xFF => {
            let second = u8_at(b, 1)?;
            if second & 1 == 0 {
                return None;
            }
            usize::from(second >> 1) + 2
        }
        _ => return None,
    };
    (size <= b.len()).then_some(size)
}

/// A classic line or polygon.
fn decode_poly(b: &[u8], centre: (i32, i32), shift: u32, kind: Kind) -> Option<(RawObject, usize)> {
    let t = u8_at(b, 0)?;
    let two_byte_len = t & 0x80 != 0;
    let typ = u32::from(if kind == Kind::Line {
        t & 0x3F
    } else {
        t & 0x7F
    });
    let lbl = u24_at(b, 1)?;
    let extra_bit = lbl & 0x40_0000 != 0;
    let d_lon = i64::from(i16_at(b, 4)?);
    let d_lat = i64::from(i16_at(b, 6)?);
    let (bs_len, mut p, total) = if two_byte_len {
        let n = usize::from(u16_at(b, 8)?);
        (n, 10, 11 + n)
    } else {
        let n = usize::from(u8_at(b, 8)?);
        (n, 9, 10 + n)
    };
    if total > b.len() {
        return None;
    }
    let info = u8_at(b, p)?;
    p += 1;
    let stream = b.get(p..p + bs_len)?;
    let label = poly_label(lbl);
    let reg = ShiftReg::new(stream, info, extra_bit, false);
    let coords = coords(reg, at(centre, shift, d_lon, d_lat), shift);
    Some((
        RawObject {
            kind,
            typ,
            label,
            coords,
        },
        total,
    ))
}

fn poly_label(raw: u32) -> Label {
    let offset = raw & 0x3F_FFFF;
    if raw & 0x80_0000 != 0 {
        // Unlike LBL, the first NET1 record can start at zero.
        Label::Net(offset)
    } else if offset == 0 {
        Label::None
    } else {
        Label::Lbl(offset)
    }
}

/// An extended line or polygon.
fn decode_poly2(
    b: &[u8],
    centre: (i32, i32),
    shift: u32,
    kind: Kind,
) -> Option<(RawObject, usize)> {
    let t = u32::from(u8_at(b, 0)?);
    let sub = u8_at(b, 1)?;
    let d_lon = i64::from(i16_at(b, 2)?);
    let d_lat = i64::from(i16_at(b, 4)?);
    let first = u8_at(b, 6)?;
    let (bs_len, mut p) = if first & 1 == 0 {
        let v = usize::from(u16_at(b, 6)?);
        ((v >> 2).checked_sub(1)?, 8)
    } else {
        (usize::from(first >> 1).checked_sub(1)?, 7)
    };
    let mut total = p + bs_len + 1;
    let has_label = sub & 0x20 != 0;
    if has_label {
        total += 3;
    }
    if total > b.len() {
        return None;
    }
    let info = u8_at(b, p)?;
    p += 1;
    let stream = b.get(p..p + bs_len)?;
    let label = if has_label {
        poly_label(u24_at(b, p + bs_len)?)
    } else {
        Label::None
    };
    if sub & 0x80 != 0 {
        total += extra_size(b.get(total..)?)?;
    }
    let reg = ShiftReg::new(stream, info, false, true);
    let coords = coords(reg, at(centre, shift, d_lon, d_lat), shift);
    Some((
        RawObject {
            kind,
            typ: 0x10000 + (t << 8) + u32::from(sub & 0x1F),
            label,
            coords,
        },
        total,
    ))
}

/// The vertices: the first at `origin`, the rest as deltas from the bitstream.
fn coords(mut reg: ShiftReg, origin: (i64, i64), shift: u32) -> Vec<(i32, i32)> {
    let (mut x, mut y) = origin;
    let mut out = vec![(clamp_unit(x), clamp_unit(y))];
    while let Some((dx, dy)) = reg.next() {
        if out.len() >= MAX_VERTICES_PER_OBJECT {
            break;
        }
        x += dx << shift;
        y += dy << shift;
        out.push((clamp_unit(x), clamp_unit(y)));
    }
    out
}

/// Bits for one coordinate delta, from the 4-bit base in the stream info byte.
fn base_bits(base: u8, signed: bool) -> u32 {
    let base = u32::from(base);
    let n = 2 + if base <= 9 { base } else { 2 * base - 9 };
    n + u32::from(signed)
}

/// Reads the delta bitstream: a few sign bits, then pairs of x/y deltas.
struct ShiftReg<'a> {
    data: &'a [u8],
    reg: u64,
    bits: u32,
    bx: u32,
    by: u32,
    per_pair: u32,
    extra_bit: bool,
    x_signed: bool,
    x_negative: bool,
    y_signed: bool,
    y_negative: bool,
}

impl<'a> ShiftReg<'a> {
    fn new(data: &'a [u8], info: u8, extra_bit: bool, v2: bool) -> Self {
        let first = u8_at(data, 0).unwrap_or(0);
        let mut mask = 1u8;
        let mut sign_bits = 2;
        let x_same = first & mask != 0;
        mask <<= 1;
        let mut x_negative = false;
        if x_same {
            x_negative = first & mask != 0;
            mask <<= 1;
            sign_bits += 1;
        }
        let y_same = first & mask != 0;
        mask <<= 1;
        let mut y_negative = false;
        if y_same {
            y_negative = first & mask != 0;
            mask <<= 1;
            sign_bits += 1;
        }
        let mut bx = base_bits(info & 0x0F, !x_same);
        let mut by = base_bits(info >> 4, !y_same);
        if v2 {
            sign_bits += 1;
            if first & mask != 0 {
                bx += 1;
                by += 1;
            }
        }
        let per_pair = bx + by + u32::from(extra_bit);
        let mut sr = Self {
            data,
            reg: 0,
            bits: 0,
            bx,
            by,
            per_pair,
            extra_bit,
            x_signed: !x_same,
            x_negative,
            y_signed: !y_same,
            y_negative,
        };
        sr.fill(per_pair + sign_bits);
        if sr.bits >= sign_bits {
            sr.reg >>= sign_bits;
            sr.bits -= sign_bits;
        } else {
            sr.bits = 0;
        }
        sr
    }

    fn fill(&mut self, want: u32) {
        while self.bits < want
            && let Some((&b, rest)) = self.data.split_first()
        {
            self.reg |= u64::from(b) << self.bits;
            self.bits += 8;
            self.data = rest;
        }
    }

    fn take(&mut self, n: u32) -> Option<i64> {
        if self.bits < n {
            return None;
        }
        let v = (self.reg & ((1u64 << n) - 1)) as i64;
        self.reg >>= n;
        self.bits -= n;
        Some(v)
    }

    /// One signed delta. A value equal to the sign bit alone means "add this much and read
    /// another value": it extends the range for long jumps.
    fn signed(&mut self, n: u32, refill: u32) -> Option<i64> {
        let sign = 1i64 << (n - 1);
        let mut acc = 0i64;
        loop {
            let peek = (self.reg & ((1u64 << n) - 1)) as i64;
            if peek != sign {
                break;
            }
            acc += peek - 1;
            self.take(n)?;
            self.fill(refill);
        }
        let tmp = self.take(n)?;
        Some(if tmp < sign {
            acc + tmp
        } else {
            tmp - 2 * sign - acc
        })
    }

    fn next(&mut self) -> Option<(i64, i64)> {
        if self.bits < self.per_pair {
            return None;
        }
        if self.extra_bit {
            self.take(1)?;
        }
        let x = if self.x_signed {
            self.signed(self.bx, self.bx + self.by)?
        } else {
            let v = self.take(self.bx)?;
            if self.x_negative { -v } else { v }
        };
        let y = if self.y_signed {
            self.signed(self.by, self.by)?
        } else {
            let v = self.take(self.by)?;
            if self.y_negative { -v } else { v }
        };
        self.fill(self.per_pair);
        Some((x, y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_widths_follow_the_base_table() {
        assert!(base_bits(9, false) < base_bits(10, false));
        assert_eq!(base_bits(0, true), base_bits(0, false) + 1);
    }
}
