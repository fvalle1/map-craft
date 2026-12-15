// Part of MapCraft, a GPL-3.0-or-later trip planner.
//
// Ported from QMapShack, CGarminImg::readSubfileBasics and CGarminImg::level
// (src/qmapshack/map/garmin/CGarminImg.cpp, CGarminImg.h):
//     Copyright (C) 2014 Oliver Eichler <oliver.eichler@gmx.de>
//     This program is free software: you can redistribute it and/or modify it under the terms
//     of the GNU General Public License as published by the Free Software Foundation, either
//     version 3 of the License, or (at your option) any later version. See
//     <http://www.gnu.org/licenses/>.
// Ported to Rust for MapCraft: split into a cheap header read (bounds and levels, done when a
// map opens) and a lazy subdivision read (done when a tile is first drawn); every offset and
// count is checked against the part sizes.

//! TRE: a tile's bounds, its detail levels and the subdivisions of each level.

use crate::bytes::{signed24, u8_at, u16_at, u24_at, u32_at, units_to_deg};
use crate::error::{Error, Result, format};
use crate::map::Rect;
use crate::part::PartReader;

/// The fixed part of a subfile header: length, then "GARMIN XXX".
const COMMON: usize = 0x15;
/// The most TRE header we read; longer headers only add fields we don't use.
const TRE_HEADER_MAX: u32 = 0x200;
const MAX_LEVELS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub level: u8,
    /// Resolution: coordinates are stored in units of 2^(24 - bits).
    pub bits: u8,
    /// An inherited level holds no data of its own (an overview map draws it).
    pub inherited: bool,
    pub subdivs: u16,
}

#[derive(Clone, Debug)]
pub(crate) struct TreHeader {
    pub bounds: Rect,
    pub levels: Vec<Level>,
    pub credit: String,
    tre2: (u32, u32),
    tre7: Option<(u32, u32, u16)>,
}

/// Checks the common subfile header and returns its declared length.
pub(crate) fn check_common(head: &[u8], kind: &str) -> Result<usize> {
    let len = usize::from(u16_at(head, 0).ok_or_else(|| format(format!("{kind}: no header")))?);
    let magic = head
        .get(2..12)
        .ok_or_else(|| format(format!("{kind}: no header")))?;
    if magic != format!("GARMIN {kind}").as_bytes() {
        return Err(format(format!("{kind}: bad signature")));
    }
    if len < COMMON {
        return Err(format(format!("{kind}: header too short")));
    }
    if u8_at(head, 0x0D).unwrap_or(0) & 0x80 != 0 {
        return Err(Error::Unsupported("the map is locked (encrypted)".into()));
    }
    Ok(len)
}

pub(crate) fn read_header(tre: &mut PartReader) -> Result<TreHeader> {
    let head = tre.read_clamped(0, TRE_HEADER_MAX)?;
    let len = check_common(&head, "TRE")?;
    let need = |o: usize| -> Result<()> {
        if o > len || o > head.len() {
            Err(format("TRE: header too short"))
        } else {
            Ok(())
        }
    };
    need(0x31)?;
    let get24 = |o| u24_at(&head, o).map(signed24).unwrap_or(0);
    let north = units_to_deg(get24(0x15).into());
    let mut east = units_to_deg(get24(0x18).into());
    let south = units_to_deg(get24(0x1B).into());
    let west = units_to_deg(get24(0x1E).into());
    // A tile across 180° has its east edge west of its west edge: unwrap it.
    if east <= west {
        east += 360.0;
    }
    let bounds = Rect {
        west,
        south: south.min(north),
        east,
        north: north.max(south),
    };
    let u32h = |o| u32_at(&head, o).unwrap_or(0);
    let (t1_off, t1_size) = (u32h(0x21), u32h(0x25));
    // The first NUL-terminated notice between the header and TRE1 is the
    // product credit displayed by the desktop. It is optional.
    let notice_len = t1_off.saturating_sub(len as u32).min(1024);
    let notice = tre.read_clamped(len as u32, notice_len)?;
    let notice = notice.split(|&b| b == 0).next().unwrap_or_default();
    // Map builders write the notice in the map's 8-bit code page, usually
    // Windows-1252 ("©" is 0xA9). Keep UTF-8 when the bytes are valid UTF-8.
    let notice = match std::str::from_utf8(notice) {
        Ok(text) => text.to_owned(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(notice).0.into_owned(),
    };
    let credit = notice.split_whitespace().collect::<Vec<_>>().join(" ");
    let tre2 = (u32h(0x29), u32h(0x2D));
    let tre7 = (len >= 0x9A && head.len() >= 0x86)
        .then(|| (u32h(0x7C), u32h(0x80), u16_at(&head, 0x84).unwrap_or(0)))
        .filter(|&(_, size, rec)| size > 0 && rec >= 13);

    let count = (t1_size / 4) as usize;
    if count == 0 || count > MAX_LEVELS {
        return Err(format(format!("TRE: {count} detail levels")));
    }
    let raw = tre.read(t1_off, t1_size - t1_size % 4)?;
    let mut levels = Vec::with_capacity(count);
    for chunk in raw.as_chunks::<4>().0 {
        let zoom = u8_at(chunk, 0).unwrap_or(0);
        let bits = u8_at(chunk, 1).unwrap_or(0);
        if bits == 0 || bits > 24 {
            return Err(format(format!("TRE: level with {bits} bits")));
        }
        levels.push(Level {
            level: zoom & 0x0F,
            bits,
            inherited: zoom & 0x80 != 0,
            subdivs: u16_at(chunk, 2).unwrap_or(0),
        });
    }
    Ok(TreHeader {
        bounds,
        levels,
        credit,
        tre2,
        tre7,
    })
}

impl TreHeader {
    /// The level to draw at resolution `bits`: the finest level with data not finer than
    /// `bits`. `None` if every level with data is finer.
    pub fn level_for(&self, bits: u8) -> Option<Level> {
        self.levels
            .iter()
            .filter(|l| !l.inherited && l.bits <= bits)
            .max_by_key(|l| l.bits)
            .copied()
    }

    /// The coarsest level with data.
    pub fn coarsest(&self) -> Option<Level> {
        self.levels
            .iter()
            .filter(|l| !l.inherited)
            .min_by_key(|l| l.bits)
            .copied()
    }
}

/// Where a subdivision's objects are in RGN.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Section {
    pub start: u32,
    pub end: u32,
}

impl Section {
    pub fn len(self) -> u32 {
        self.end.saturating_sub(self.start)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Subdiv {
    pub level: u8,
    pub shift: u32,
    pub center_lon: i32,
    pub center_lat: i32,
    pub bounds: Rect,
    pub has_points: bool,
    pub has_idx_points: bool,
    pub has_lines: bool,
    pub has_polygons: bool,
    /// Classic objects.
    pub rgn: Section,
    /// Extended objects (types 0x10000 and up) in their own RGN areas.
    pub polygons2: Section,
    pub lines2: Section,
    pub points2: Section,
}

/// Offsets of RGN's data areas, from its header.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RgnHeader {
    pub data: Section,
    pub polygons2: Section,
    pub lines2: Section,
    pub points2: Section,
}

pub(crate) fn read_rgn_header(rgn: &mut PartReader) -> Result<RgnHeader> {
    let head = rgn.read_clamped(0, 0x80)?;
    let len = check_common(&head, "RGN")?;
    let size = rgn.size();
    let section = |o: usize| -> Section {
        if o + 8 > len {
            return Section::default();
        }
        let start = u32_at(&head, o).unwrap_or(0);
        let length = u32_at(&head, o + 4).unwrap_or(0);
        match start.checked_add(length) {
            Some(end) if end <= size => Section { start, end },
            _ => Section::default(),
        }
    };
    let data = section(0x15);
    if len < 0x1D
        || len > size as usize
        || (data.len() == 0 && u32_at(&head, 0x19).is_some_and(|n| n != 0))
    {
        return Err(format("RGN: truncated header or data"));
    }
    Ok(RgnHeader {
        data,
        polygons2: section(0x1D),
        lines2: section(0x39),
        points2: section(0x55),
    })
}

/// Reads all subdivisions of a tile. The number is bounded by the TRE part's size.
pub(crate) fn read_subdivs(
    tre: &mut PartReader,
    header: &TreHeader,
    rgn: &RgnHeader,
) -> Result<Vec<Subdiv>> {
    let total: usize = header.levels.iter().map(|l| usize::from(l.subdivs)).sum();
    let last = header.levels.last().map_or(0, |l| usize::from(l.subdivs));
    let long = total - last;
    let need = long * 16 + last * 14;
    let (t2_off, t2_size) = header.tre2;
    if (t2_size as usize) < need
        || t2_off
            .checked_add(t2_size)
            .is_none_or(|end| end > tre.size())
    {
        return Err(format("TRE: subdivision table too short"));
    }
    let raw = tre.read(t2_off, need as u32)?;
    let mut subdivs = Vec::with_capacity(total);
    let mut at = 0usize;
    let mut starts = Vec::with_capacity(total);
    for level in &header.levels {
        let shift = 24 - u32::from(level.bits);
        for _ in 0..level.subdivs {
            let rec = if subdivs.len() < long { 16 } else { 14 };
            let r = raw
                .get(at..at + rec)
                .ok_or_else(|| format("TRE: subdivision table too short"))?;
            at += rec;
            let rgn_off = u24_at(r, 0).unwrap_or(0);
            let elements = u8_at(r, 3).unwrap_or(0);
            let cx = signed24(u24_at(r, 4).unwrap_or(0));
            let cy = signed24(u24_at(r, 7).unwrap_or(0));
            let width = i64::from(u16_at(r, 10).unwrap_or(0) & 0x7FFF) << shift;
            let height = i64::from(u16_at(r, 12).unwrap_or(0)) << shift;
            let (cx64, cy64) = (i64::from(cx), i64::from(cy));
            starts.push(rgn.data.start.checked_add(rgn_off));
            subdivs.push(Subdiv {
                level: level.level,
                shift,
                center_lon: cx,
                center_lat: cy,
                bounds: Rect {
                    west: units_to_deg(cx64 - width),
                    east: units_to_deg(cx64 + width + 1),
                    south: units_to_deg(cy64 - height),
                    north: units_to_deg(cy64 + height + 1),
                },
                has_points: elements & 0x10 != 0,
                has_idx_points: elements & 0x20 != 0,
                has_lines: elements & 0x40 != 0,
                has_polygons: elements & 0x80 != 0,
                rgn: Section::default(),
                polygons2: Section::default(),
                lines2: Section::default(),
                points2: Section::default(),
            });
        }
    }
    // A subdivision's data ends where the next one's starts; the last ends with the area.
    for i in 0..subdivs.len() {
        let start = starts.get(i).copied().flatten();
        let end = match starts.get(i + 1) {
            Some(next) => *next,
            None => Some(rgn.data.end),
        };
        if let (Some(start), Some(end), Some(s)) = (start, end, subdivs.get_mut(i))
            && start <= end
            && end <= rgn.data.end
        {
            s.rgn = Section { start, end };
        }
    }
    if let Some((off, size, rec)) = header.tre7 {
        read_extended(tre, off, size, rec, rgn, &mut subdivs)?;
    }
    Ok(subdivs)
}

/// TRE7: per subdivision, offsets into RGN's extended areas.
fn read_extended(
    tre: &mut PartReader,
    off: u32,
    size: u32,
    rec: u16,
    rgn: &RgnHeader,
    subdivs: &mut [Subdiv],
) -> Result<()> {
    let rec = usize::from(rec);
    let n = (size as usize / rec).min(subdivs.len() + 1);
    let raw = tre.read(off, (n * rec) as u32)?;
    // Records shorter or longer than 13 bytes carry no usable point offsets.
    let with_points = rec == 13;
    let offsets: Vec<[u32; 3]> = raw
        .chunks_exact(rec)
        .map(|r| {
            [
                u32_at(r, 0).unwrap_or(0),
                u32_at(r, 4).unwrap_or(0),
                u32_at(r, 8).unwrap_or(0),
            ]
        })
        .collect();
    let area = |i: usize| match i {
        0 => rgn.polygons2,
        1 => rgn.lines2,
        _ => rgn.points2,
    };
    for (i, s) in subdivs.iter_mut().enumerate() {
        let Some(cur) = offsets.get(i) else { break };
        let next = offsets.get(i + 1);
        for k in 0..3 {
            if k == 2 && !with_points {
                continue;
            }
            let a = area(k);
            let start = a.start.checked_add(cur[k]);
            let end = match next {
                Some(n) => a.start.checked_add(n[k]),
                None => Some(a.end),
            };
            let section = match (start, end) {
                (Some(start), Some(end)) if start <= end && end <= a.end => Section { start, end },
                _ => Section::default(),
            };
            match k {
                0 => s.polygons2 = section,
                1 => s.lines2 = section,
                _ => s.points2 = section,
            }
        }
    }
    Ok(())
}
