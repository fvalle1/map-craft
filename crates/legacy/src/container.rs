//! The container shared by every library file: a magic string, two small header records,
//! the creator's name, then a chain of `u32` length + `u8` type + payload records.

use crate::Error;
use crate::bytes::Reader;
use geo::Coord;

pub(crate) const MAGIC_DATA: &[u8; 6] = b"MsRcf\0";
pub(crate) const MAGIC_FOLDERS: &[u8; 6] = b"DifGf\0";

/// Largest record we accept. Real records are far smaller; this only stops a hostile
/// length from making us trust gigabytes of input.
const MAX_RECORD: usize = 256 * 1024 * 1024;

/// Checks the header and returns the offset of the first record.
pub(crate) fn header(buf: &[u8], magic: &[u8; 6], file: &'static str) -> Result<usize, Error> {
    let bad = |why: &str| Error::Format {
        file,
        reason: why.to_owned(),
    };
    let mut r = Reader::new(buf);
    if r.take(6) != Some(&magic[..]) {
        return Err(bad(
            "this is not a library file of the expected kind (wrong magic)",
        ));
    }
    // Two header records: a 'D' version record and an 'A' build-stamp record.
    for expected in *b"DA" {
        let len = r.u32().ok_or_else(|| bad("the header is truncated"))? as usize;
        let ty = r.u8().ok_or_else(|| bad("the header is truncated"))?;
        if ty != expected || len > 4096 {
            return Err(bad("the header is not in the expected layout"));
        }
        r.skip(len).ok_or_else(|| bad("the header is truncated"))?;
    }
    let creator = r
        .strict_cstr(64)
        .ok_or_else(|| bad("the header has no creator name"))?;
    if creator.is_empty() {
        return Err(bad("the header has no creator name"));
    }
    Ok(r.pos())
}

pub(crate) struct Record<'a> {
    pub offset: usize,
    pub ty: u8,
    pub payload: &'a [u8],
}

/// How the record chain ended.
pub(crate) enum End {
    /// Reached the `X` end-of-file record.
    Marker,
    /// Ran out of bytes exactly at a record boundary.
    Eof,
    /// A record claimed more bytes than remain; the rest of the file was not read.
    Truncated { offset: usize, unread: usize },
}

pub(crate) fn records(buf: &[u8], start: usize) -> (Vec<Record<'_>>, End) {
    let mut out = Vec::new();
    let mut r = Reader::at(buf, start);
    loop {
        if r.is_empty() {
            return (out, End::Eof);
        }
        let offset = r.pos();
        let truncated = End::Truncated {
            offset,
            unread: r.remaining(),
        };
        let (Some(len), Some(ty)) = (r.u32(), r.u8()) else {
            return (out, truncated);
        };
        let len = len as usize;
        if len > MAX_RECORD {
            return (out, truncated);
        }
        let Some(payload) = r.take(len) else {
            return (out, truncated);
        };
        if ty == b'X' {
            return (out, End::Marker);
        }
        out.push(Record {
            offset,
            ty,
            payload,
        });
    }
}

/// Semicircles to degrees: 2³¹ semicircles are 180°.
pub(crate) fn semicircles(lat: i32, lon: i32) -> Option<Coord> {
    let scale = 180.0 / 2_147_483_648.0;
    Coord::new(f64::from(lat) * scale, f64::from(lon) * scale)
}

/// Unix seconds in the plausible range for user data (1990..2100), else `None`.
pub(crate) fn plausible_time(secs: u32) -> Option<i64> {
    let secs = i64::from(secs);
    let dt = chrono::DateTime::from_timestamp(secs, 0)?;
    let year = chrono::Datelike::year(&dt.date_naive());
    (1990..2100).contains(&year).then_some(secs)
}
