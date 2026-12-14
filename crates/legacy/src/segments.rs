//! `TrackSegments/<UUID>`: per-point elevation and time for one track segment, in the same
//! order as the positions in the track's `T` record. The file holds no positions.

use crate::Error;
use crate::bytes::Reader;
use crate::container::{self, MAGIC_DATA, plausible_time};

/// Every entry is a fixed series of optional fields, each led by a `00`/`01` presence
/// byte. Sizes of fields seen present in real files; `None` = never seen present, so its
/// size is unknown and an entry using it is reported rather than guessed.
/// 0 elevation (f64 m), 1 time (u32 Unix s), 5 a f64 (likely temperature),
/// 6 and 7 one byte each (likely heart rate and cadence).
const FIELDS: [Option<usize>; 17] = [
    Some(8),
    Some(4),
    None,
    None,
    None,
    Some(8),
    Some(1),
    Some(1),
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointAttrs {
    pub elevation: Option<f64>,
    /// Unix seconds.
    pub time: Option<i64>,
    /// Other sensor data (temperature, heart rate, cadence) is present but not kept.
    pub sensors: bool,
}

pub fn parse(buf: &[u8]) -> Result<Vec<PointAttrs>, Error> {
    let bad = |why: &str| Error::Format {
        file: "TrackSegments",
        reason: why.to_owned(),
    };
    let start = container::header(buf, MAGIC_DATA, "TrackSegments")?;
    let mut r = Reader::at(buf, start);
    let count = r.u32().ok_or_else(|| bad("the point count is missing"))? as usize;
    if count.saturating_mul(FIELDS.len()) > r.remaining() {
        return Err(bad("the point count is larger than the file"));
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let mut point = PointAttrs::default();
        for (i, size) in FIELDS.iter().enumerate() {
            match (r.u8(), size) {
                (None, _) => return Err(bad("the file is truncated")),
                (Some(0), _) => {}
                (Some(1), Some(size)) => {
                    let mut f =
                        Reader::new(r.take(*size).ok_or_else(|| bad("the file is truncated"))?);
                    match i {
                        0 => {
                            point.elevation = f.f64().filter(|e| e.is_finite() && e.abs() < 1.0e24)
                        }
                        1 => point.time = f.u32().and_then(plausible_time),
                        _ => point.sensors = true,
                    }
                }
                _ => return Err(bad("a point entry is not in a layout we recognise")),
            }
        }
        out.push(point);
    }
    if !r.is_empty() {
        return Err(bad("the point entries do not fill the file exactly"));
    }
    Ok(out)
}
