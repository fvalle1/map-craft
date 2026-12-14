//! Compact per-point blobs: coordinates as 1e-7° integers, delta + zigzag varint encoded.

use crate::Error;
use geo::Coord;

const SCALE: f64 = 1e7;

fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}
fn unzigzag(v: u64) -> i64 {
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn get_varint(buf: &[u8], pos: &mut usize) -> Result<u64, Error> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *buf.get(*pos).ok_or(Error::Corrupt("truncated varint"))?;
        *pos += 1;
        v |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(v);
        }
    }
    Err(Error::Corrupt("varint too long"))
}

/// Fixed-point value stored for a coordinate; round trips are exact at this precision (~1 cm).
pub fn quantize(c: Coord) -> (i64, i64) {
    (
        (c.lat() * SCALE).round() as i64,
        (c.lon() * SCALE).round() as i64,
    )
}

pub fn encode_coords(points: &[Coord]) -> Vec<u8> {
    let mut out = Vec::with_capacity(points.len() * 4 + 4);
    put_varint(&mut out, points.len() as u64);
    let (mut plat, mut plon) = (0i64, 0i64);
    for &p in points {
        let (lat, lon) = quantize(p);
        put_varint(&mut out, zigzag(lat - plat));
        put_varint(&mut out, zigzag(lon - plon));
        (plat, plon) = (lat, lon);
    }
    out
}

pub fn decode_coords(buf: &[u8]) -> Result<Vec<Coord>, Error> {
    let mut pos = 0;
    let n = get_varint(buf, &mut pos)?;
    // Each point takes at least 2 bytes; reject counts the buffer cannot hold.
    if n > (buf.len() as u64) / 2 {
        return Err(Error::Corrupt("point count exceeds data"));
    }
    let mut out = Vec::with_capacity(n as usize);
    let (mut lat, mut lon) = (0i64, 0i64);
    for _ in 0..n {
        lat = lat.saturating_add(unzigzag(get_varint(buf, &mut pos)?));
        lon = lon.saturating_add(unzigzag(get_varint(buf, &mut pos)?));
        let c = Coord::new(lat as f64 / SCALE, lon as f64 / SCALE)
            .ok_or(Error::Corrupt("coordinate out of range"))?;
        out.push(c);
    }
    if pos != buf.len() {
        return Err(Error::Corrupt("trailing bytes after points"));
    }
    Ok(out)
}

/// Elevations as little-endian f32; `None` is stored as NaN.
pub fn encode_elevation(values: &[Option<f64>]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|v| (v.map_or(f32::NAN, |m| m as f32)).to_le_bytes())
        .collect()
}

pub fn decode_elevation(buf: &[u8]) -> Result<Vec<Option<f64>>, Error> {
    if !buf.len().is_multiple_of(4) {
        return Err(Error::Corrupt("elevation blob length"));
    }
    Ok(buf
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| {
            let v = f32::from_le_bytes(*c);
            (!v.is_nan()).then_some(f64::from(v))
        })
        .collect())
}

/// Unix-millisecond times, delta + zigzag varint.
pub fn encode_times(values: &[i64]) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * 2 + 2);
    put_varint(&mut out, values.len() as u64);
    let mut prev = 0i64;
    for &t in values {
        put_varint(&mut out, zigzag(t.wrapping_sub(prev)));
        prev = t;
    }
    out
}

pub fn decode_times(buf: &[u8]) -> Result<Vec<i64>, Error> {
    let mut pos = 0;
    let n = get_varint(buf, &mut pos)?;
    if n > buf.len() as u64 {
        return Err(Error::Corrupt("time count exceeds data"));
    }
    let mut out = Vec::with_capacity(n as usize);
    let mut t = 0i64;
    for _ in 0..n {
        t = t.wrapping_add(unzigzag(get_varint(buf, &mut pos)?));
        out.push(t);
    }
    if pos != buf.len() {
        return Err(Error::Corrupt("trailing bytes after times"));
    }
    Ok(out)
}
