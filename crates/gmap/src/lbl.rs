// Part of MapCraft, a GPL-3.0-or-later trip planner.
//
// Ported from QMapShack:
//   src/qmapshack/map/garmin/IGarminStrTbl.cpp, CGarminStrTbl6.cpp, CGarminStrTbl8.cpp,
//   CGarminStrTblUtf8.cpp
//     Copyright (C) 2008 Oliver Eichler <oliver.eichler@gmx.de>
//   src/qmapshack/map/garmin/CGarminImg.cpp (LBL and NET header fields)
//     Copyright (C) 2014 Oliver Eichler <oliver.eichler@gmx.de>
//   All: This program is free software: you can redistribute it and/or modify it under the
//   terms of the GNU General Public License as published by the Free Software Foundation,
//   either version 3 of the License, or (at your option) any later version. See
//   <http://www.gnu.org/licenses/>.
// Ported to Rust for MapCraft: code pages are decoded with encoding_rs, reads go through a
// small block cache, and every offset is checked against the section it points into.

//! LBL: the string table, in 6-bit, 8-bit (code page) or UTF-8 coding; NET1 road records
//! and LBL6 POI records point into it.

use crate::bytes::{u8_at, u16_at, u24_at, u32_at};
use crate::error::Result;
use crate::part::PartReader;
use crate::rgn::Label;
use crate::tre::check_common;
use std::collections::HashMap;

/// mkgmap writes at most 170 characters (12 bits each in 6-bit coding, 4 bytes in UTF-8).
const MAX_LABEL_BYTES: u32 = 1024;
const BLOCK: u32 = 4096;
const MAX_BLOCKS: usize = 256;
const MAX_CACHED_LABELS: usize = 1 << 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Coding {
    SixBit,
    EightBit,
    Utf8,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct LblHeader {
    lbl1: (u32, u32),
    shift: u8,
    coding: Coding,
    codepage: u16,
    lbl6: (u32, u32),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct NetHeader {
    net1: (u32, u32),
    shift: u8,
}

pub(crate) fn read_lbl_header(lbl: &mut PartReader) -> Result<Option<LblHeader>> {
    let head = lbl.read_clamped(0, 0x100)?;
    let len = check_common(&head, "LBL")?;
    let u32h = |o| u32_at(&head, o).unwrap_or(0);
    if len < 0x1F
        || len > lbl.size() as usize
        || u32h(0x15)
            .checked_add(u32h(0x19))
            .is_none_or(|end| end > lbl.size())
    {
        return Err(crate::error::format("LBL: truncated header or label table"));
    }
    let coding = match u8_at(&head, 0x1E) {
        Some(0x06) => Coding::SixBit,
        Some(0x09) => Coding::EightBit,
        Some(0x0A) => Coding::Utf8,
        // An unknown coding: the map draws without labels.
        _ => return Ok(None),
    };
    let codepage = if len > 0xAA {
        u16_at(&head, 0xAA).unwrap_or(0)
    } else {
        0
    };
    let lbl6 = if len >= 0x5F {
        (u32h(0x57), u32h(0x5B))
    } else {
        (0, 0)
    };
    Ok(Some(LblHeader {
        lbl1: (u32h(0x15), u32h(0x19)),
        shift: u8_at(&head, 0x1D).unwrap_or(0).min(8),
        coding,
        codepage,
        lbl6,
    }))
}

pub(crate) fn read_net_header(net: &mut PartReader) -> Result<NetHeader> {
    let head = net.read_clamped(0, 0x40)?;
    check_common(&head, "NET")?;
    Ok(NetHeader {
        net1: (
            u32_at(&head, 0x15).unwrap_or(0),
            u32_at(&head, 0x19).unwrap_or(0),
        ),
        shift: u8_at(&head, 0x1D).unwrap_or(0).min(8),
    })
}

/// Reads a part through a small cache of aligned blocks.
struct Blocks<'a> {
    part: PartReader<'a>,
    blocks: HashMap<u32, Vec<u8>>,
}

impl<'a> Blocks<'a> {
    fn new(part: PartReader<'a>) -> Self {
        Self {
            part,
            blocks: HashMap::new(),
        }
    }

    /// Up to `len` bytes at `offset`; fewer at the end of the part, none past it.
    fn bytes(&mut self, offset: u32, len: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let end = offset.saturating_add(len).min(self.part.size());
        let mut at = offset;
        while at < end {
            let index = at / BLOCK;
            if !self.blocks.contains_key(&index) {
                if self.blocks.len() >= MAX_BLOCKS {
                    self.blocks.clear();
                }
                let block = self
                    .part
                    .read_clamped(index * BLOCK, BLOCK)
                    .unwrap_or_default();
                self.blocks.insert(index, block);
            }
            let Some(block) = self.blocks.get(&index) else {
                break;
            };
            let from = (at - index * BLOCK) as usize;
            let to = ((end - index * BLOCK) as usize).min(block.len());
            let Some(chunk) = block.get(from..to).filter(|c| !c.is_empty()) else {
                break;
            };
            out.extend_from_slice(chunk);
            at += chunk.len() as u32;
        }
        out
    }
}

/// Resolves label references of one tile to text.
pub(crate) struct Labels<'a> {
    lbl: Blocks<'a>,
    header: LblHeader,
    net: Option<(Blocks<'a>, NetHeader)>,
    cache: HashMap<Label, Option<String>>,
}

impl<'a> Labels<'a> {
    pub fn new(
        lbl: PartReader<'a>,
        header: LblHeader,
        net: Option<(PartReader<'a>, NetHeader)>,
    ) -> Self {
        Self {
            lbl: Blocks::new(lbl),
            header,
            net: net.map(|(r, h)| (Blocks::new(r), h)),
            cache: HashMap::new(),
        }
    }

    /// The label's display text, or `None` if it has none or can't be read.
    pub fn get(&mut self, label: Label) -> Option<String> {
        if label == Label::None {
            return None;
        }
        if let Some(hit) = self.cache.get(&label) {
            return hit.clone();
        }
        let text = self.resolve(label).filter(|t| !t.trim().is_empty());
        if self.cache.len() >= MAX_CACHED_LABELS {
            self.cache.clear();
        }
        self.cache.insert(label, text.clone());
        text
    }

    fn resolve(&mut self, label: Label) -> Option<String> {
        match label {
            Label::None => None,
            Label::Lbl(o) => self.decode(o),
            Label::Poi(o) => {
                let (off, size) = self.header.lbl6;
                if o.checked_add(3)? > size {
                    return None;
                }
                let rec = self.lbl.bytes(off.checked_add(o)?, 3);
                self.decode(u24_at(&rec, 0)? & 0x3F_FFFF)
            }
            Label::Net(o) => {
                let names = self.net_labels(o);
                let texts: Vec<String> = names.into_iter().filter_map(|n| self.decode(n)).collect();
                texts.into_iter().next()
            }
        }
    }

    /// A road record holds up to four label offsets; the last has bit 23 set.
    fn net_labels(&mut self, offset: u32) -> Vec<u32> {
        let Some((net, header)) = self.net.as_mut() else {
            return Vec::new();
        };
        let Some(rel) = offset.checked_shl(u32::from(header.shift)) else {
            return Vec::new();
        };
        let (off, size) = header.net1;
        if rel >= size {
            return Vec::new();
        }
        let Some(start) = off.checked_add(rel) else {
            return Vec::new();
        };
        let rec = net.bytes(start, 12);
        let mut out = Vec::new();
        for i in 0..4 {
            let Some(v) = u24_at(&rec, i * 3) else { break };
            if v & 0x40_0000 != 0 {
                break;
            }
            out.push(v & 0x3F_FFFF);
            if v & 0x80_0000 != 0 {
                break;
            }
        }
        out
    }

    /// Decodes the string at `offset` (before the address shift) in LBL1.
    fn decode(&mut self, offset: u32) -> Option<String> {
        let rel = offset.checked_shl(u32::from(self.header.shift))?;
        let (off, size) = self.header.lbl1;
        if rel >= size {
            return None;
        }
        let want = (size - rel).min(MAX_LABEL_BYTES);
        let raw = self.lbl.bytes(off.checked_add(rel)?, want);
        let bytes = match self.header.coding {
            Coding::SixBit => six_bit(&raw),
            Coding::EightBit | Coding::Utf8 => raw.into_iter().take_while(|&b| b != 0).collect(),
        };
        let codepage = if self.header.coding == Coding::Utf8 {
            65001
        } else {
            self.header.codepage
        };
        Some(display(&bytes, codepage))
    }
}

const SIX_BIT_MAIN: &[u8; 48] = b" ABCDEFGHIJKLMNOPQRSTUVWXYZ\0\0\0\0\x000123456789\0\0\0\0\0\0";
const SIX_BIT_SYMBOLS: &[u8; 48] =
    b"@!\"#$%&'()*+,-./\0\0\0\0\0\0\0\0\0\0:;<=>?\0\0\0\0\0\0\0\0\0\0\0[\\]^_";
const SIX_BIT_LOWER: &[u8; 27] = b"`abcdefghijklmnopqrstuvwxyz";

/// A 6-bit reader: characters are taken from the top of a 32-bit register.
struct SixBits<'a> {
    bytes: std::slice::Iter<'a, u8>,
    reg: u32,
    bits: u32,
}

impl SixBits<'_> {
    fn fill(&mut self) {
        if self.bits < 6 {
            // Past the data: all ones, which reads as the terminator.
            let b = u32::from(self.bytes.next().copied().unwrap_or(0xFF));
            self.reg |= b << (24 - self.bits);
            self.bits += 8;
        }
    }

    fn next(&mut self) -> u8 {
        let c = (self.reg >> 26) as u8;
        self.reg <<= 6;
        self.bits = self.bits.saturating_sub(6);
        self.fill();
        c
    }
}

/// Unpacks 6-bit coded text to bytes (ASCII plus the separator codes).
fn six_bit(raw: &[u8]) -> Vec<u8> {
    let mut r = SixBits {
        bytes: raw.iter(),
        reg: 0,
        bits: 0,
    };
    r.fill();
    let mut out = Vec::new();
    while out.len() < MAX_LABEL_BYTES as usize {
        let c = r.next();
        if c > 0x2F {
            break;
        }
        let main = SIX_BIT_MAIN.get(usize::from(c)).copied().unwrap_or(0);
        if main != 0 {
            out.push(main);
            continue;
        }
        match c {
            0x1C => {
                let s = r.next();
                if let Some(&ch) = SIX_BIT_SYMBOLS.get(usize::from(s)).filter(|&&ch| ch != 0) {
                    out.push(ch);
                }
            }
            0x1B => {
                let s = r.next();
                if let Some(&ch) = SIX_BIT_LOWER.get(usize::from(s)) {
                    out.push(ch);
                } else if s == 0x2B || s == 0x2C {
                    // the separators 0x1B/0x1C, written as a lower-case escape + 0x10
                    out.push(s - 0x10);
                }
            }
            0x1D..=0x1F => out.push(c),
            // shield codes 0x01-0x06, written as code + 0x29
            0x2A..=0x2F => out.push(c - 0x29),
            _ => {}
        }
    }
    out
}

/// Turns raw label bytes into display text: decodes the code page, drops shield codes
/// (0x01-0x06) and the abbreviation markers (0x1B, 0x1C), stops at 0x1D (a second name
/// follows) and shows 0x1E/0x1F as spaces.
pub(crate) fn display(bytes: &[u8], codepage: u16) -> String {
    let end = bytes.iter().position(|&b| b == 0x1D).unwrap_or(bytes.len());
    let mut out = String::new();
    let mut chunk = Vec::new();
    for &b in bytes.get(..end).unwrap_or_default() {
        match b {
            0x01..=0x06 | 0x1B | 0x1C => {
                out.push_str(&decode_cp(&std::mem::take(&mut chunk), codepage))
            }
            0x1E | 0x1F => {
                out.push_str(&decode_cp(&std::mem::take(&mut chunk), codepage));
                out.push(' ');
            }
            _ => chunk.push(b),
        }
    }
    out.push_str(&decode_cp(&chunk, codepage));
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode_cp(bytes: &[u8], codepage: u16) -> String {
    use encoding_rs::*;
    let enc: Option<&'static Encoding> = match codepage {
        1250 => Some(WINDOWS_1250),
        1251 => Some(WINDOWS_1251),
        1252 => Some(WINDOWS_1252),
        1253 => Some(WINDOWS_1253),
        1254 => Some(WINDOWS_1254),
        1255 => Some(WINDOWS_1255),
        1256 => Some(WINDOWS_1256),
        1257 => Some(WINDOWS_1257),
        1258 => Some(WINDOWS_1258),
        874 => Some(WINDOWS_874),
        932 => Some(SHIFT_JIS),
        936 => Some(GBK),
        949 => Some(EUC_KR),
        950 => Some(BIG5),
        0 | 65001 => Some(UTF_8),
        _ => None,
    };
    match enc {
        Some(e) => e.decode_without_bom_handling(bytes).0.into_owned(),
        // Unknown code pages (e.g. 850) fall back to Latin-1.
        None => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separators_become_spaces_and_shields_vanish() {
        assert_eq!(display(b"\x02A7\x1fSouth", 1252), "A7 South");
        assert_eq!(display(b"Main\x1dSecond", 1252), "Main");
    }

    #[test]
    fn code_page_bytes_decode_to_unicode() {
        assert_eq!(display(b"Z\xfcrich", 1252), "Zürich");
    }
}
