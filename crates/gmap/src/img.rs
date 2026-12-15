// Part of MapCraft, a GPL-3.0-or-later trip planner.
//
// Ported from QMapShack, CGarminImg::readBasics (src/qmapshack/map/garmin/CGarminImg.cpp):
//     Copyright (C) 2014 Oliver Eichler <oliver.eichler@gmx.de>
//     This program is free software: you can redistribute it and/or modify it under the terms
//     of the GNU General Public License as published by the Free Software Foundation, either
//     version 3 of the License, or (at your option) any later version. See
//     <http://www.gnu.org/licenses/>.
// Ported to Rust for MapCraft: bounds-checked, returns errors instead of throwing, and reads
// the directory with plain seeks.

//! The `.img` container: a header, a directory of 512-byte entries ("FAT"), and the subfile
//! parts it points to. The whole file may be XORed with the first byte.

use crate::bytes::{u8_at, u16_at, u32_at};
use crate::error::{Error, Result, format, io_err};
use crate::part::Part;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

const HEADER: usize = 0x600;
const ENTRY: usize = 0x200;
/// More directory entries than this is not a map we can trust.
const MAX_ENTRIES: usize = 1 << 16;

/// The parts of one map tile, keyed by subfile type ("TRE", "RGN", ...).
#[derive(Clone, Debug, Default)]
pub(crate) struct TileParts {
    pub name: String,
    pub parts: BTreeMap<String, Part>,
}

/// Reads the directory of an `.img` file and groups its parts by tile name.
pub(crate) fn read_img(path: &Path) -> Result<Vec<TileParts>> {
    let mut file = File::open(path).map_err(|e| io_err(path, e))?;
    let size = file.metadata().map_err(|e| io_err(path, e))?.len();
    if size > u64::from(u32::MAX) {
        return Err(format("an .img file is at most 4 GB"));
    }
    let mut header = vec![0; HEADER];
    read_at(&mut file, path, 0, &mut header)?;
    let xor = u8_at(&header, 0).unwrap_or(0);
    unmask(&mut header, xor);
    if header.get(0x10..0x17) != Some(b"DSKIMG\0") || header.get(0x41..0x48) != Some(b"GARMIN\0") {
        return Err(format("not an .img file (bad signature)"));
    }
    let e1 = u32::from(u8_at(&header, 0x61).unwrap_or(0));
    let e2 = u32::from(u8_at(&header, 0x62).unwrap_or(0));
    if e1 + e2 > 30 {
        return Err(format("bad block size"));
    }
    let block = 1u64 << (e1 + e2);
    let path = Arc::new(path.to_path_buf());

    let mut tiles: BTreeMap<String, TileParts> = BTreeMap::new();
    let mut seen = std::collections::HashSet::new();
    let mut offset = HEADER as u64;
    let mut entry = vec![0; ENTRY];
    let mut started = false;
    for _ in 0..MAX_ENTRIES {
        if offset + ENTRY as u64 > size {
            break;
        }
        read_at(&mut file, &path, offset, &mut entry)?;
        unmask(&mut entry, xor);
        offset += ENTRY as u64;
        let flag = u8_at(&entry, 0).unwrap_or(0);
        if flag == 0 && !started {
            // dummy entries before the directory
            continue;
        }
        if flag != 1 {
            break;
        }
        started = true;
        let name = ascii(entry.get(1..9).unwrap_or_default());
        let kind = ascii(entry.get(9..12).unwrap_or_default());
        let part_size = u32_at(&entry, 0x0C).unwrap_or(0);
        // Only the first entry of a part carries its size; later ones continue its block list.
        if part_size == 0 || name.starts_with(' ') || name.is_empty() {
            continue;
        }
        if !seen.insert(format!("{name}.{kind}")) {
            continue;
        }
        if name == "MAPSOURC" || name == "SENDMAP2" {
            continue;
        }
        let first_block = u64::from(u16_at(&entry, 0x20).unwrap_or(0));
        let start = first_block * block;
        if start + u64::from(part_size) > size {
            continue;
        }
        let tile = tiles.entry(name.clone()).or_insert_with(|| TileParts {
            name: name.clone(),
            ..TileParts::default()
        });
        tile.parts.insert(
            kind,
            Part {
                path: path.clone(),
                offset: start,
                size: part_size,
                xor,
            },
        );
    }
    if !started {
        return Err(format("no subfile directory"));
    }
    if tiles.values().any(|t| t.parts.contains_key("GMP")) {
        return Err(Error::Unsupported("NT-format map (GMP subfiles)".into()));
    }
    Ok(tiles.into_values().collect())
}

fn read_at(file: &mut File, path: &Path, offset: u64, buf: &mut [u8]) -> Result<()> {
    file.seek(SeekFrom::Start(offset))
        .and_then(|_| file.read_exact(buf))
        .map_err(|e| io_err(path, e))
}

fn unmask(buf: &mut [u8], xor: u8) {
    if xor != 0 {
        for b in buf {
            *b ^= xor;
        }
    }
}

fn ascii(b: &[u8]) -> String {
    b.iter()
        .take_while(|&&c| c != 0)
        .map(|&c| {
            if c.is_ascii_graphic() || c == b' ' {
                c as char
            } else {
                '?'
            }
        })
        .collect::<String>()
        .trim_end()
        .to_string()
}
