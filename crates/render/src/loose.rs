//! Renderer input for unpacked standard, unlocked product sections only.
//! Packed IMG, custom TYP and extended object streams are separate formats.
use super::{Coord, Feature, Kind, View, world};
use rstar::{AABB, Envelope};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid or unsupported loose map section",
    )
}
fn take<'a>(s: &mut &'a [u8], n: usize) -> io::Result<&'a [u8]> {
    let (a, b) = s.split_at_checked(n).ok_or_else(invalid)?;
    *s = b;
    Ok(a)
}
fn num(s: &mut &[u8], n: usize) -> io::Result<usize> {
    Ok(take(s, n)?
        .iter()
        .rev()
        .fold(0, |v, b| (v << 8) | usize::from(*b)))
}
fn signed(s: &mut &[u8], n: usize) -> io::Result<i64> {
    let shift = 64 - n * 8;
    Ok(((num(s, n)? as i64) << shift) >> shift)
}
fn field(s: &[u8], at: usize, n: usize) -> io::Result<usize> {
    num(&mut s.get(at..).ok_or_else(invalid)?, n)
}
fn coord(x: i64, y: i64) -> io::Result<Coord> {
    let unit = 360. / 16777216.;
    Coord::new(y as f64 * unit, x as f64 * unit).ok_or_else(invalid)
}
fn regular(p: &Path) -> io::Result<bool> {
    let meta = fs::symlink_metadata(p)?;
    Ok(meta.is_file() && meta.len() <= 256 * 1024 * 1024)
}
fn header(path: &Path, signature: &[u8]) -> io::Result<(File, Vec<u8>)> {
    if !regular(path)? {
        return Err(invalid());
    }
    let mut f = File::open(path)?;
    let mut bytes = vec![0; 64];
    f.read_exact(&mut bytes)?;
    if bytes.get(2..12) != Some(signature) || field(&bytes, 13, 1)? != 0 {
        return Err(invalid());
    }
    Ok((f, bytes))
}
fn block(f: &mut File, offset: usize, len: usize, limit: usize) -> io::Result<Vec<u8>> {
    if len > limit
        || offset
            .checked_add(len)
            .is_none_or(|end| end as u64 > f.metadata().map_or(0, |m| m.len()))
    {
        return Err(invalid());
    }
    f.seek(SeekFrom::Start(offset as u64))?;
    let mut bytes = vec![0; len];
    f.read_exact(&mut bytes)?;
    Ok(bytes)
}
#[derive(Debug)]
struct Section {
    tree: PathBuf,
    bounds: AABB<[f64; 2]>,
}
#[derive(Debug)]
pub(super) struct Bundle(Vec<Section>);
pub(super) fn open(path: &Path) -> io::Result<(Bundle, Coord, String)> {
    let root = path.canonicalize()?;
    if root
        .ancestors()
        .any(|a| a.extension().is_some_and(|s| s.eq_ignore_ascii_case("app")))
    {
        return Err(invalid());
    }
    let mut sections = Vec::new();
    let mut credit = String::new();
    let mut center = None;
    for product in fs::read_dir(root)?.take(1024) {
        let product = product?;
        if !product.file_type()?.is_dir() {
            continue;
        }
        for entry in fs::read_dir(product.path())?.take(32768) {
            let entry = entry?;
            if !entry.file_type()?.is_dir()
                || !entry
                    .file_name()
                    .to_string_lossy()
                    .bytes()
                    .all(|b| b.is_ascii_digit())
            {
                continue;
            }
            let tree = entry.path().join(entry.file_name()).with_extension("TRE");
            if !tree.exists() {
                continue;
            }
            let (mut file, h) = header(&tree, b"GARMIN TRE")?;
            let mut s = h.get(21..).ok_or_else(invalid)?;
            let north = signed(&mut s, 3)?;
            let east = signed(&mut s, 3)?;
            let south = signed(&mut s, 3)?;
            let west = signed(&mut s, 3)?;
            let (a, b) = (coord(west, north)?, coord(east, south)?);
            if north <= south || east <= west || sections.len() >= 32768 {
                return Err(invalid());
            }
            if credit.is_empty() {
                let offset = field(&h, 0, 2)?;
                let len = field(&h, 33, 4)?.saturating_sub(offset).min(1024);
                let bytes = block(&mut file, offset, len, 1024)?;
                credit = String::from_utf8_lossy(&bytes)
                    .split('\0')
                    .next()
                    .unwrap_or_default()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
            }
            if center.is_none() {
                center = Some(coord((west + east) / 2, (north + south) / 2)?)
            }
            sections.push(Section {
                tree,
                bounds: AABB::from_corners(world(a), world(b)),
            });
        }
    }
    let center = center.ok_or_else(|| {
        io::Error::other("No loose map tiles. Packed IMG maps are not supported yet.")
    })?;
    if credit.is_empty() {
        credit = "Local vector map · attribution unavailable".into()
    }
    Ok((Bundle(sections), center, credit))
}

impl Bundle {
    pub fn features(&self, view: View) -> io::Result<Vec<Feature>> {
        let mut out = Vec::new();
        let mut budget = 500_000;
        for (i, s) in self
            .0
            .iter()
            .filter(|s| s.bounds.intersects(&view.bounds))
            .enumerate()
        {
            if i >= 96 {
                return Err(io::Error::other("Too many map sections in view, zoom in"));
            }
            s.read(view, &mut out, &mut budget)?;
        }
        Ok(out)
    }
}
struct Labels {
    bytes: Vec<u8>,
    factor: usize,
}
impl Labels {
    fn read(path: &Path) -> io::Result<Self> {
        let (mut file, h) = header(path, b"GARMIN LBL")?;
        if field(&h, 30, 1)? != 9 {
            return Ok(Self {
                bytes: Vec::new(),
                factor: 1,
            });
        }
        let bytes = block(
            &mut file,
            field(&h, 21, 4)?,
            field(&h, 25, 4)?,
            8 * 1024 * 1024,
        )?;
        let factor = 1usize
            .checked_shl(field(&h, 29, 1)? as u32)
            .filter(|x| *x <= 256)
            .ok_or_else(invalid)?;
        Ok(Self { bytes, factor })
    }
    fn text(&self, id: usize) -> String {
        let start = (id & 0x3fffff) * self.factor;
        if start == 0 {
            return String::new();
        }
        self.bytes
            .get(start..)
            .unwrap_or_default()
            .iter()
            .copied()
            .take(64)
            .take_while(|b| *b != 0)
            .filter(|b| *b >= 32 && !(127..160).contains(b))
            .map(char::from)
            .collect()
    }
}
impl Section {
    fn read(&self, view: View, out: &mut Vec<Feature>, budget: &mut usize) -> io::Result<()> {
        let (mut file, h) = header(&self.tree, b"GARMIN TRE")?;
        let levels = block(&mut file, field(&h, 33, 4)?, field(&h, 37, 4)?, 128)?;
        let subs = block(
            &mut file,
            field(&h, 41, 4)?,
            field(&h, 45, 4)?,
            4 * 1024 * 1024,
        )?;
        let mut cursor = subs.as_slice();
        let (mut rgn, r) = header(&self.tree.with_extension("RGN"), b"GARMIN RGN")?;
        let base = field(&r, 21, 4)?;
        let length = field(&r, 25, 4)?;
        let labels = Labels::read(&self.tree.with_extension("LBL"))?;
        let mut found = false;
        let (records, trailing) = levels.as_chunks::<4>();
        if !trailing.is_empty() {
            return Err(invalid());
        }
        for level in records {
            let bits = field(level, 1, 1)?;
            if !(1..=24).contains(&bits) {
                return Err(invalid());
            }
            let leaf = field(level, 0, 1)? == 0;
            let use_level = leaf || (field(level, 0, 1)? < 128 && bits >= usize::from(view.z) + 10);
            let scale = 1i64 << (24 - bits);
            for _ in 0..field(level, 2, 2)? {
                let mut sub = take(&mut cursor, if leaf { 14 } else { 16 })?;
                if !use_level {
                    continue;
                }
                let start = num(&mut sub, 3)?;
                let end = field(cursor, 0, 3)?;
                let mask = num(&mut sub, 1)?;
                let x = signed(&mut sub, 3)?;
                let y = signed(&mut sub, 3)?;
                let w = (num(&mut sub, 2)? & 0x7fff) as i64 * scale;
                let h = num(&mut sub, 2)? as i64 * scale;
                if mask == 0 || start == end {
                    continue;
                }
                let bounds =
                    AABB::from_corners(world(coord(x - w, y + h)?), world(coord(x + w, y - h)?));
                if !bounds.intersects(&view.bounds) {
                    continue;
                }
                if start > end || end > length {
                    return Err(invalid());
                }
                let data = block(&mut rgn, base + start, end - start, 65536)?;
                let region = Region {
                    x,
                    y,
                    scale,
                    labels: &labels,
                };
                region.draw(&data, mask, out, budget)?;
            }
            if use_level {
                found = true;
                break;
            }
        }
        if !found {
            return Err(invalid());
        }
        Ok(())
    }
}
struct Region<'a> {
    x: i64,
    y: i64,
    scale: i64,
    labels: &'a Labels,
}
impl Region<'_> {
    fn draw(
        &self,
        data: &[u8],
        mask: usize,
        out: &mut Vec<Feature>,
        budget: &mut usize,
    ) -> io::Result<()> {
        let kinds: Vec<_> = [16, 32, 64, 128]
            .into_iter()
            .filter(|v| mask & v != 0)
            .collect();
        let mut table = data;
        let mut start = kinds.len().saturating_sub(1) * 2;
        for (i, k) in kinds.iter().enumerate() {
            let end = if i + 1 == kinds.len() {
                data.len()
            } else {
                num(&mut table, 2)?
            };
            let mut s = data.get(start..end).ok_or_else(invalid)?;
            start = end;
            while !s.is_empty() {
                *budget = budget.checked_sub(1).ok_or_else(invalid)?;
                let code = num(&mut s, 1)?;
                let label = num(&mut s, 3)?;
                let mut x = self.x + signed(&mut s, 2)? * self.scale;
                let mut y = self.y + signed(&mut s, 2)? * self.scale;
                let mut points = vec![coord(x, y)?];
                let kind = if *k < 64 {
                    if label & 0x800000 != 0 {
                        take(&mut s, 1)?;
                    }
                    Kind::Point
                } else {
                    let len = num(&mut s, if code & 128 != 0 { 2 } else { 1 })?;
                    let sizes = num(&mut s, 1)?;
                    let mut stream = Bits(take(&mut s, len)?, 0);
                    let dx = stream.axis(sizes & 15)?;
                    let dy = stream.axis(sizes >> 4)?;
                    let extra = label & 0x400000 != 0;
                    if extra {
                        stream.read(1)?;
                    }
                    while stream.remaining() >= dx.0 + dy.0 + usize::from(extra) {
                        let Some(a) = stream.delta(dx) else { break };
                        let Some(b) = stream.delta(dy) else { break };
                        if extra && stream.read(1).is_err() {
                            break;
                        }
                        if a == 0 && b == 0 {
                            continue;
                        }
                        *budget = budget.checked_sub(1).ok_or_else(invalid)?;
                        x += a * self.scale;
                        y += b * self.scale;
                        points.push(coord(x, y)?);
                    }
                    if *k == 128 {
                        match code & 127 {
                            0x28 | 0x32 | 0x3b..=0x49 => Kind::Lake,
                            0x14..=0x18 | 0x50 => Kind::Forest,
                            _ => Kind::Land,
                        }
                    } else {
                        match code & 63 {
                            0x20..=0x25 => Kind::Contour,
                            0x15 | 0x18 | 0x1f => Kind::Stream,
                            0x0a | 0x16 | 0x0d | 0x0e => Kind::Trail,
                            _ => Kind::Road,
                        }
                    }
                };
                let label =
                    if (*k == 64 && label & 0x800000 != 0) || (*k < 64 && label & 0x400000 != 0) {
                        String::new()
                    } else {
                        self.labels.text(label)
                    };
                out.push(Feature {
                    kind,
                    points,
                    label,
                });
            }
        }
        Ok(())
    }
}
struct Bits<'a>(&'a [u8], usize);
impl Bits<'_> {
    fn remaining(&self) -> usize {
        self.0.len() * 8 - self.1
    }
    fn read(&mut self, n: usize) -> io::Result<i64> {
        if self.remaining() < n {
            return Err(invalid());
        }
        let mut result = 0;
        for i in 0..n {
            let byte = self.0.get(self.1 / 8).ok_or_else(invalid)?;
            result |= i64::from((byte >> (self.1 % 8)) & 1) << i;
            self.1 += 1;
        }
        Ok(result)
    }
    fn axis(&mut self, size: usize) -> io::Result<(usize, i64)> {
        let bits = if size < 10 { size + 2 } else { 2 * size - 7 };
        Ok(if self.read(1)? == 0 {
            (bits + 1, 0)
        } else if self.read(1)? == 0 {
            (bits, 1)
        } else {
            (bits, -1)
        })
    }
    fn delta(&mut self, (bits, sign): (usize, i64)) -> Option<i64> {
        let mut v = self.read(bits).ok()?;
        if sign != 0 {
            return Some(sign * v);
        }
        let high = 1i64 << (bits - 1);
        let mut extension = 0;
        while v == high {
            extension += high - 1;
            v = self.read(bits).ok()?
        }
        Some(if v < high {
            v + extension
        } else {
            v - 2 * high - extension
        })
    }
}
