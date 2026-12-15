// Part of MapCraft, a GPL-3.0-or-later trip planner.
//
// The XOR handling follows CGarminImg::readFile from QMapShack
// (src/qmapshack/map/garmin/CGarminImg.cpp):
//     Copyright (C) 2014 Oliver Eichler <oliver.eichler@gmx.de>
//     This program is free software: you can redistribute it and/or modify it under the terms
//     of the GNU General Public License as published by the Free Software Foundation, either
//     version 3 of the License, or (at your option) any later version. See
//     <http://www.gnu.org/licenses/>.
// Ported to Rust for MapCraft.

//! A subfile part: a byte range of a file on disk, read with plain seeks. Never mapped,
//! never copied.

use crate::error::{Result, format, io_err};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::Arc;

/// Largest single read. Subdivisions and string-table blocks are far smaller; this bounds
/// memory if a damaged header claims a huge range.
pub(crate) const MAX_READ: u32 = 16 * 1024 * 1024;

/// Where a subfile part (TRE, RGN, LBL, ...) lives.
#[derive(Clone, Debug)]
pub(crate) struct Part {
    pub path: Arc<PathBuf>,
    /// Offset of the part inside its file (0 for loose subfiles in a bundle).
    pub offset: u64,
    pub size: u32,
    /// Byte every data byte is XORed with (0 for none).
    pub xor: u8,
}

impl Part {
    pub fn open(&self) -> Result<PartReader<'_>> {
        let file = File::open(self.path.as_ref()).map_err(|e| io_err(&self.path, e))?;
        Ok(PartReader { part: self, file })
    }
}

pub(crate) struct PartReader<'a> {
    part: &'a Part,
    file: File,
}

impl PartReader<'_> {
    pub fn size(&self) -> u32 {
        self.part.size
    }

    /// Reads exactly `len` bytes at `offset` within the part.
    pub fn read(&mut self, offset: u32, len: u32) -> Result<Vec<u8>> {
        if offset
            .checked_add(len)
            .is_none_or(|end| end > self.part.size)
        {
            return Err(format(format!("read past the end of {}", self.name())));
        }
        if len > MAX_READ {
            return Err(format(format!("oversized read in {}", self.name())));
        }
        let mut buf = vec![0; len as usize];
        self.file
            .seek(SeekFrom::Start(self.part.offset + u64::from(offset)))
            .and_then(|_| self.file.read_exact(&mut buf))
            .map_err(|e| io_err(&self.part.path, e))?;
        if self.part.xor != 0 {
            for b in &mut buf {
                *b ^= self.part.xor;
            }
        }
        Ok(buf)
    }

    /// Reads up to `len` bytes at `offset`, fewer at the end of the part.
    pub fn read_clamped(&mut self, offset: u32, len: u32) -> Result<Vec<u8>> {
        let len = len.min(self.part.size.saturating_sub(offset));
        if len == 0 {
            return Ok(Vec::new());
        }
        self.read(offset, len)
    }

    fn name(&self) -> String {
        self.part.path.display().to_string()
    }
}
