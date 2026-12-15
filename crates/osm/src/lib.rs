#![forbid(unsafe_code)]
//! Offline OSM snapshot import. Pass one selects ways, pass two resolves their nodes.
mod wire;

use geo::Coord;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::{Error, ErrorKind, Read, Result, Seek},
};
use wire::{Fields, Numbers, signed};

pub type Tags = BTreeMap<String, String>;
#[derive(Debug)]
pub struct Way {
    pub id: i64,
    pub nodes: Vec<i64>,
    pub tags: Tags,
}

#[derive(Default, Debug)]
pub struct Extract {
    pub nodes: HashMap<i64, Coord>,
    pub ways: Vec<Way>,
    pub node_tags: HashMap<i64, Tags>,
    /// OSM way ids in local through international signed bicycle routes.
    pub cycle_routes: HashSet<i64>,
}

fn invalid() -> Error {
    Error::new(ErrorKind::InvalidData, "invalid or unsupported OSM PBF")
}
const LIMIT: usize = 32 * 1024 * 1024;

fn blob(data: &[u8]) -> Result<Vec<u8>> {
    let (mut raw, mut size, mut z) = (None, None, None);
    let mut fields = Fields(data);
    while let Some((id, v)) = fields.next()? {
        match id {
            1 => raw = Some(v.bytes()?),
            2 => size = Some(usize::try_from(v.number()?).map_err(|_| invalid())?),
            3 => z = Some(v.bytes()?),
            4..=7 => return Err(invalid()),
            _ => (),
        }
    }
    match (raw, z, size) {
        (Some(b), None, n) if n.is_none_or(|n| n == b.len()) => Ok(b.to_vec()),
        (None, Some(b), Some(n)) if n <= LIMIT => {
            let out = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(b, n)
                .map_err(|_| invalid())?;
            if out.len() != n {
                return Err(invalid());
            }
            Ok(out)
        }
        _ => Err(invalid()),
    }
}

fn scan(input: &mut impl Read, mut block: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
    let (mut header, mut data) = (false, false);
    loop {
        let mut len = [0; 4];
        let (first, rest) = len.split_at_mut(1);
        if input.read(first)? == 0 {
            break;
        }
        input.read_exact(rest)?;
        let n = u32::from_be_bytes(len) as usize;
        if n >= 65536 {
            return Err(invalid());
        }
        let mut buf = vec![0; n];
        input.read_exact(&mut buf)?;
        let (mut kind, mut size) = (None, None);
        let mut fields = Fields(&buf);
        while let Some((id, v)) = fields.next()? {
            match id {
                1 => kind = Some(v.bytes()?),
                3 => size = Some(v.number()?),
                _ => (),
            }
        }
        let count = size.filter(|n| *n <= LIMIT as u64).ok_or_else(invalid)?;
        let mut bytes = Vec::new();
        input.by_ref().take(count).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != count {
            return Err(invalid());
        }
        let bytes = blob(&bytes)?;
        match kind {
            Some(b"OSMHeader") if !header => {
                let mut fields = Fields(&bytes);
                while let Some((id, v)) = fields.next()? {
                    if id == 4 {
                        match v.bytes()? {
                            b"OsmSchema-V0.6" => header = true,
                            b"DenseNodes" | b"LocationsOnWays" => (),
                            _ => return Err(invalid()),
                        }
                    }
                }
                if !header {
                    return Err(invalid());
                }
            }
            Some(b"OSMData") if header => {
                block(&bytes)?;
                data = true;
            }
            _ => return Err(invalid()),
        }
    }
    if data { Ok(()) } else { Err(invalid()) }
}

struct Block<'a> {
    strings: Vec<&'a [u8]>,
    granularity: i64,
    lat: i64,
    lon: i64,
}

impl<'a> Block<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self> {
        let mut b = Self {
            strings: Vec::new(),
            granularity: 100,
            lat: 0,
            lon: 0,
        };
        let mut fields = Fields(bytes);
        while let Some((id, v)) = fields.next()? {
            match id {
                1 => {
                    let mut table = Fields(v.bytes()?);
                    while let Some((id, v)) = table.next()? {
                        if id == 1 {
                            if b.strings.len() >= 1_000_000 {
                                return Err(invalid());
                            }
                            b.strings.push(v.bytes()?);
                        }
                    }
                }
                17 => b.granularity = v.number()? as i64,
                19 => b.lat = v.number()? as i64,
                20 => b.lon = v.number()? as i64,
                _ => (),
            }
        }
        if b.granularity <= 0 || b.strings.first().is_none_or(|s| !s.is_empty()) {
            return Err(invalid());
        }
        Ok(b)
    }
    fn coord(&self, lat: i64, lon: i64) -> Result<Coord> {
        let degrees = |v: i64, offset: i64| {
            v.checked_mul(self.granularity)
                .and_then(|v| v.checked_add(offset))
                .map(|n| n as f64 / 1e9)
                .ok_or_else(invalid)
        };
        Coord::new(degrees(lat, self.lat)?, degrees(lon, self.lon)?).ok_or_else(invalid)
    }
    fn string(&self, n: u64) -> Result<&str> {
        let i = usize::try_from(n).map_err(|_| invalid())?;
        let bytes = self.strings.get(i).ok_or_else(invalid)?;
        std::str::from_utf8(bytes).map_err(|_| invalid())
    }
    fn tag(&self, tags: &mut Tags, k: u64, v: u64) -> Result<()> {
        let key = self.string(k)?;
        let value = self.string(v)?;
        if matches!(
            key,
            "highway"
                | "sac_scale"
                | "trail_visibility"
                | "access"
                | "foot"
                | "bridge"
                | "tunnel"
                | "aerialway"
                | "route"
                | "via_ferrata_scale"
                | "glacier"
                | "natural"
                | "ice_road"
                | "seasonal"
                | "access:conditional"
                | "foot:conditional"
                | "area"
                | "closed"
                | "barrier"
                | "motor_vehicle"
                | "vehicle"
                | "bicycle"
                | "bicycle:forward"
                | "bicycle:backward"
                | "bicycle:conditional"
                | "network"
                | "oneway"
                | "oneway:bicycle"
                | "junction"
                | "ramp"
                | "ramp:bicycle"
                | "surface"
                | "smoothness"
                | "mtb:scale"
                | "cycleway"
                | "sport"
        ) || (key.starts_with("cycleway:") && key.len() <= 64)
        {
            if value.len() > 1024 {
                return Err(invalid());
            }
            tags.insert(key.to_owned(), value.to_owned());
        }
        Ok(())
    }
    fn tags(&self, keys: &Numbers, values: &Numbers) -> Result<Tags> {
        let mut tags = Tags::new();
        let mut vs = values.iter();
        for k in keys.iter() {
            self.tag(&mut tags, k, vs.next().ok_or_else(invalid)?)?
        }
        if vs.next().is_some() {
            return Err(invalid());
        }
        Ok(tags)
    }
    fn way(&self, bytes: &[u8]) -> Result<Option<Way>> {
        let (mut keys, mut vals, mut refs) =
            (Numbers::default(), Numbers::default(), Numbers::default());
        let mut id = None;
        let mut fields = Fields(bytes);
        while let Some((key, v)) = fields.next()? {
            match key {
                1 => id = Some(v.number()? as i64),
                2 => keys.add(v)?,
                3 => vals.add(v)?,
                8 => refs.add(v)?,
                _ => (),
            }
        }
        let tags = self.tags(&keys, &vals)?;
        let is = |key, val| tags.get(key).is_some_and(|s| s == val);
        if is("area", "yes")
            || !(tags.contains_key("highway")
                || is("route", "ferry")
                || tags.contains_key("aerialway")
                || tags.contains_key("via_ferrata_scale"))
        {
            return Ok(None);
        }
        let mut nodes = Vec::new();
        let mut last = 0i64;
        for delta in refs.iter() {
            last = last.checked_add(signed(delta)).ok_or_else(invalid)?;
            nodes.push(last);
        }
        Ok((nodes.len() >= 2).then_some(Way {
            id: id.ok_or_else(invalid)?,
            nodes,
            tags,
        }))
    }

    fn cycle_relation(&self, bytes: &[u8], ways: &mut HashSet<i64>) -> Result<()> {
        let (mut keys, mut values) = (Numbers::default(), Numbers::default());
        let mut fields = Fields(bytes);
        while let Some((id, field)) = fields.next()? {
            match id {
                2 => keys.add(field)?,
                3 => values.add(field)?,
                _ => (),
            }
        }
        let tags = self.tags(&keys, &values)?;
        if tags.get("route").map(String::as_str) != Some("bicycle")
            || !matches!(
                tags.get("network").map(String::as_str),
                Some("icn" | "ncn" | "rcn" | "lcn")
            )
        {
            return Ok(());
        }
        let (mut members, mut types) = (Numbers::default(), Numbers::default());
        let mut fields = Fields(bytes);
        while let Some((id, field)) = fields.next()? {
            match id {
                9 => members.add(field)?,
                10 => types.add(field)?,
                _ => (),
            }
        }
        // Deltas span all member types, including stops and subrelations.
        let mut id = 0i64;
        let mut types = types.iter();
        for delta in members.iter() {
            id = id.checked_add(signed(delta)).ok_or_else(invalid)?;
            match types.next() {
                Some(1) => {
                    ways.insert(id);
                }
                Some(0 | 2) => (),
                _ => return Err(invalid()),
            }
        }
        if types.next().is_some() {
            return Err(invalid());
        }
        Ok(())
    }

    fn nodes(
        &self,
        bytes: &[u8],
        dense: bool,
        wanted: &HashSet<i64>,
        out: &mut Extract,
    ) -> Result<()> {
        let (mut ids, mut lats, mut lons) =
            (Numbers::default(), Numbers::default(), Numbers::default());
        let (mut keys, mut vals, mut pairs) =
            (Numbers::default(), Numbers::default(), Numbers::default());
        let mut fields = Fields(bytes);
        while let Some((key, v)) = fields.next()? {
            match key {
                1 => ids.add(v)?,
                2 if !dense => keys.add(v)?,
                3 if !dense => vals.add(v)?,
                8 => lats.add(v)?,
                9 => lons.add(v)?,
                10 if dense => pairs.add(v)?,
                _ => (),
            }
        }
        let (mut id, mut lat, mut lon) = (0i64, 0i64, 0i64);
        let (mut ys, mut xs, mut kv) = (lats.iter(), lons.iter(), pairs.iter().peekable());
        let tagged = kv.peek().is_some();
        if !dense && ids.iter().count() != 1 {
            return Err(invalid());
        }
        for delta in ids.iter() {
            id = id.checked_add(signed(delta)).ok_or_else(invalid)?;
            lat = lat
                .checked_add(signed(ys.next().ok_or_else(invalid)?))
                .ok_or_else(invalid)?;
            lon = lon
                .checked_add(signed(xs.next().ok_or_else(invalid)?))
                .ok_or_else(invalid)?;
            let coord = self.coord(lat, lon)?;
            let mut tags = Tags::new();
            if tagged {
                loop {
                    let key = kv.next().ok_or_else(invalid)?;
                    if key == 0 {
                        break;
                    }
                    self.tag(&mut tags, key, kv.next().ok_or_else(invalid)?)?;
                }
            } else if !dense {
                tags = self.tags(&keys, &vals)?
            }
            if wanted.contains(&id) {
                if out.nodes.insert(id, coord).is_some() {
                    return Err(invalid());
                }
                if !tags.is_empty() {
                    out.node_tags.insert(id, tags);
                }
            }
        }
        if ys.next().is_some() || xs.next().is_some() || kv.next().is_some() {
            return Err(invalid());
        }
        Ok(())
    }
}

pub fn read_pbf(mut input: impl Read + Seek) -> Result<Extract> {
    let mut out = Extract::default();
    let mut wanted = HashSet::new();
    for ways in [true, false] {
        input.rewind()?;
        scan(&mut input, |bytes| {
            let block = Block::parse(bytes)?;
            let mut fields = Fields(bytes);
            while let Some((key, v)) = fields.next()? {
                if key != 2 {
                    continue;
                }
                let mut group = Fields(v.bytes()?);
                while let Some((kind, object)) = group.next()? {
                    match kind {
                        4 if ways => {
                            block.cycle_relation(object.bytes()?, &mut out.cycle_routes)?
                        }
                        3 if ways => {
                            if let Some(way) = block.way(object.bytes()?)? {
                                wanted.extend(way.nodes.iter().copied());
                                out.ways.push(way);
                            }
                        }
                        1 | 2 if !ways => {
                            block.nodes(object.bytes()?, kind == 2, &wanted, &mut out)?
                        }
                        _ => (),
                    }
                }
            }
            Ok(())
        })?;
    }
    Ok(out)
}
