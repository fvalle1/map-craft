//! Versioned little-endian records, with a checksum over the complete payload.
//! The reader never reserves from a count before verifying the available bytes.
use super::{Attributes, Coord, Edge, Graph, Span};
use crate::Sac;
use std::io::{Error, ErrorKind, Result, Write};

const MAGIC: &[u8; 8] = b"MCGRAPH2";
fn invalid() -> Error {
    Error::new(ErrorKind::InvalidData, "invalid routing graph cache")
}
struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (bytes, rest) = self.0.split_first_chunk().ok_or_else(invalid)?;
        self.0 = rest;
        Ok(*bytes)
    }
    fn coord(&mut self) -> Result<Coord> {
        Coord::new(
            f64::from_le_bytes(self.take()?),
            f64::from_le_bytes(self.take()?),
        )
        .ok_or_else(invalid)
    }
}

fn coord(out: &mut Vec<u8>, p: Coord) {
    out.extend(p.lat().to_le_bytes());
    out.extend(p.lon().to_le_bytes());
}

impl Graph {
    pub fn save(&self, mut writer: impl Write) -> Result<()> {
        let mut out = Vec::new();
        for e in &self.edges {
            out.extend(e.a.to_le_bytes());
            out.extend(e.b.to_le_bytes());
            out.push(e.attrs.grade as u8);
            out.extend(e.attrs.flags.to_le_bytes());
            out.extend(e.attrs.bike.0.to_le_bytes());
            if let Some(s) = e.span {
                coord(&mut out, s.start);
                coord(&mut out, s.end);
                out.extend(s.offset.to_le_bytes());
                out.extend(s.length.to_le_bytes());
            }
            let n = u32::try_from(e.points.len()).map_err(|_| invalid())?;
            out.extend(n.to_le_bytes());
            for &p in &e.points {
                coord(&mut out, p)
            }
        }
        writer.write_all(MAGIC)?;
        writer.write_all(&adler2::adler32_slice(&out).to_le_bytes())?;
        writer.write_all(&out)
    }
    pub fn load(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader(bytes);
        let magic = r.take::<8>()?;
        if &magic == b"MCGRAPH1" {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "Old routing graph. Rebuild it from the OSM extract.",
            ));
        }
        if &magic != MAGIC || u32::from_le_bytes(r.take()?) != adler2::adler32_slice(r.0) {
            return Err(invalid());
        }
        let mut graph = Self::default();
        let mut junctions = std::collections::HashMap::new();
        while !r.0.is_empty() {
            let a = i64::from_le_bytes(r.take()?);
            let b = i64::from_le_bytes(r.take()?);
            let grade = Sac::decode(u8::from_le_bytes(r.take()?)).ok_or_else(invalid)?;
            let attrs = Attributes {
                grade,
                flags: u16::from_le_bytes(r.take()?),
                bike: crate::bicycle::Bicycle(u16::from_le_bytes(r.take()?)),
            };
            if !attrs.valid() {
                return Err(invalid());
            }
            let span = if attrs.level() {
                let s = Span {
                    start: r.coord()?,
                    end: r.coord()?,
                    offset: f64::from_le_bytes(r.take()?),
                    length: f64::from_le_bytes(r.take()?),
                };
                if !s.length.is_finite() || !(0.0..=s.length).contains(&s.offset) {
                    return Err(invalid());
                }
                Some(s)
            } else {
                None
            };
            let n = u32::from_le_bytes(r.take()?) as usize;
            if n < 2 || n > r.0.len() / 16 {
                return Err(invalid());
            }
            let points = (0..n).map(|_| r.coord()).collect::<Result<Vec<_>>>()?;
            for (id, p) in [(a, points.first()), (b, points.last())] {
                let p = *p.ok_or_else(invalid)?;
                if junctions.insert(id, p).is_some_and(|prev| prev != p) {
                    return Err(invalid());
                }
            }
            graph.add(Edge {
                a,
                b,
                points,
                attrs,
                span,
            });
        }
        Ok(graph.indexed())
    }
}
