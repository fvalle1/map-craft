//! `AllData.gdb`: waypoints (`W`), routes (`R`) and track headers (`T`).
//!
//! Only the fields listed as confirmed in `docs/spec/formats/legacy-library.md`, plus the
//! self-checking structures described below, are decoded. Anything else is reported.

use crate::bytes::Reader;
use crate::container::{self, End, MAGIC_DATA, plausible_time, semicircles};
use crate::{Error, Issue, ItemType, Severity};
use geo::Coord;

const MAX_NAME: usize = 1024;
const MAX_TEXT: usize = 64 * 1024;
const MAX_POINTS: usize = 2_000_000;
/// Point comparisons allowed per record while searching for point lists, so a hostile
/// record cannot make the search quadratic in practice.
const SCAN_BUDGET: usize = 50_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Waypoint {
    pub name: String,
    /// The `u32` after the name: 0 for waypoints the user placed; other values were seen
    /// on waypoints made by the router. Kept for reference only.
    pub class: u32,
    pub after_proximity: Option<WaypointDetails>,
    pub at: Coord,
    pub comment: String,
    /// Creation time, Unix seconds, when it could be decoded.
    pub created: Option<i64>,
    /// Elevation in metres, when the record stores one in the layout we recognise.
    pub elevation: Option<f64>,
    /// Stable identity of the source record, for re-imports.
    pub key: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaypointDetails {
    /// Picker position, including codes with no known meaning.
    pub symbol_code: u16,
    /// Two raw words retained for compatibility when both are complete.
    pub words: Option<[u32; 2]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoutePoint {
    pub name: String,
    pub at: Coord,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub name: String,
    pub activity_code: Option<u32>,
    pub points: Vec<RoutePoint>,
    /// The path the reference app computed between the points.
    pub path: Vec<Coord>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackHeader {
    pub name: String,
    pub color_index: Option<u32>,
    pub created: Option<i64>,
    /// One entry per segment: its positions and the name of its `TrackSegments` file.
    pub segments: Vec<(Vec<Coord>, Option<String>)>,
    pub key: String,
}

#[derive(Clone, Debug, Default)]
pub struct AllData {
    pub waypoints: Vec<Waypoint>,
    pub routes: Vec<Route>,
    pub tracks: Vec<TrackHeader>,
    pub issues: Vec<Issue>,
}

pub fn parse(buf: &[u8]) -> Result<AllData, Error> {
    let start = container::header(buf, MAGIC_DATA, "AllData.gdb")?;
    let (records, end) = container::records(buf, start);
    let mut out = AllData::default();
    let mut keys = Keys::default();
    let mut routes = Vec::new();
    for rec in &records {
        match rec.ty {
            b'W' => match waypoint(rec.payload) {
                Ok(mut w) => {
                    w.key = keys.unique(format!(
                        "W:{}:{}:{}:{}",
                        w.name,
                        w.at.lat(),
                        w.at.lon(),
                        w.created.map_or(String::from("-"), |t| t.to_string())
                    ));
                    out.waypoints.push(w);
                }
                Err(reason) => out.issues.push(skipped(ItemType::Waypoint, rec, reason)),
            },
            // Routes may name waypoints that come later in the file: decode them last.
            b'R' => routes.push(rec),
            b'T' => match track(rec.payload) {
                Ok(mut t) => {
                    let id = t
                        .segments
                        .first()
                        .and_then(|(_, f)| f.clone())
                        .unwrap_or_else(|| format!("{:016x}", fnv(rec.payload)));
                    t.key = keys.unique(format!("T:{id}"));
                    out.tracks.push(t);
                }
                Err(reason) => out.issues.push(skipped(ItemType::Track, rec, reason)),
            },
            b'V' | b'E' => {}
            other => out.issues.push(Issue {
                severity: Severity::Note,
                subject: format!("record at byte {}", rec.offset),
                reason: format!(
                    "unknown record type {:?} ({} bytes) was skipped",
                    char::from(other),
                    rec.payload.len()
                ),
            }),
        }
    }
    for rec in routes {
        match route(rec.payload, &out.waypoints) {
            Ok(mut r) => {
                r.key = keys.unique(format!("R:{:016x}", fnv(rec.payload)));
                out.routes.push(r);
            }
            Err(reason) => out.issues.push(skipped(ItemType::Route, rec, reason)),
        }
    }
    match end {
        End::Marker => {}
        End::Eof => out.issues.push(Issue {
            severity: Severity::Note,
            subject: "AllData.gdb".into(),
            reason: "the file has no end marker; it may have been cut short".into(),
        }),
        End::Truncated { offset, unread } => out.issues.push(Issue {
            severity: Severity::Skipped,
            subject: "AllData.gdb".into(),
            reason: format!(
                "the file is damaged at byte {offset}: the last {unread} bytes could not be read, \
                 so any items stored there are missing"
            ),
        }),
    }
    Ok(out)
}

fn skipped(ty: ItemType, rec: &container::Record<'_>, reason: String) -> Issue {
    let name = Reader::new(rec.payload).strict_cstr(MAX_NAME);
    Issue {
        severity: Severity::Skipped,
        subject: match name {
            Some(n) => format!("{} \u{201c}{n}\u{201d}", ty.as_str()),
            None => format!("{} at byte {}", ty.as_str(), rec.offset),
        },
        reason: format!("{reason}. Export it from the reference app as GPX instead."),
    }
}

/// Makes identity keys unique within one file, so two identical records stay two items.
#[derive(Default)]
struct Keys(std::collections::HashMap<String, usize>);
impl Keys {
    fn unique(&mut self, key: String) -> String {
        let n = self.0.entry(key.clone()).or_insert(0);
        *n += 1;
        if *n == 1 { key } else { format!("{key}#{n}") }
    }
}

/// FNV-1a, 64 bit: a stable fingerprint for records that have no identity of their own.
pub(crate) fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

// ---- waypoints ---------------------------------------------------------------------------

fn waypoint(p: &[u8]) -> Result<Waypoint, String> {
    let mut r = Reader::new(p);
    let name = r.cstr(MAX_NAME).ok_or("the name is unreadable")?;
    let class = r.u32().ok_or("the record is truncated")?;
    let (lat, lon) = (
        r.i32().ok_or("the record is truncated")?,
        r.i32().ok_or("the record is truncated")?,
    );
    let at = semicircles(lat, lon).ok_or("the position is out of range")?;
    let comment = r.cstr(MAX_TEXT).ok_or("the comment is unreadable")?;
    let created = waypoint_time(p);
    // A short optional field must not borrow bytes from the timestamp pair.
    let end = if created.is_some() {
        p.len().saturating_sub(35)
    } else {
        p.len()
    };
    Ok(Waypoint {
        name,
        class,
        after_proximity: p.get(r.pos()..end).and_then(waypoint_details),
        at,
        comment,
        created,
        elevation: waypoint_elevation(p),
        key: String::new(),
    })
}

fn waypoint_details(bytes: &[u8]) -> Option<WaypointDetails> {
    let mut r = Reader::new(bytes);
    match r.u8()? {
        0 => (),
        1 => r.skip(8)?,
        _ => return None,
    }
    let flag = r.u32()?;
    // Only the low two bytes of the second word belong to the symbol.
    Some(WaypointDetails {
        symbol_code: u16::from_le_bytes(r.clone().take(2)?.try_into().ok()?),
        words: r.u32().map(|word| [flag, word]),
    })
}

/// Elevation: `01` + `f64` metres, then six zero bytes, then the two time stamps (see
/// `waypoint_time`). The byte before the `01` closes an optional field that is empty
/// (`00`) in every observed record. Only that exact shape is trusted. An all-zero value
/// can't be told apart from "no elevation" followed by unrelated bytes, so it is left
/// unknown, as is any value outside the range of real terrain.
fn waypoint_elevation(p: &[u8]) -> Option<f64> {
    waypoint_time(p)?;
    let n = p.len();
    let flag = n.checked_sub(50)?;
    if p.get(flag) != Some(&1) || p.get(flag.checked_sub(1)?) != Some(&0) {
        return None;
    }
    if p.get(n - 41..n - 35)?.iter().any(|&b| b != 0) {
        return None;
    }
    let bytes: [u8; 8] = p.get(flag + 1..flag + 9)?.try_into().ok()?;
    if bytes == [0; 8] {
        return None;
    }
    let v = f64::from_le_bytes(bytes);
    (v.is_finite() && (-500.0..=9_000.0).contains(&v)).then_some(v)
}

/// The two time stamps sit at a fixed distance from the end of every observed waypoint
/// record: `01` + time, ten zero bytes, `01` + time, then 15 bytes. Only that exact shape
/// is trusted; anything else leaves the time unknown.
fn waypoint_time(p: &[u8]) -> Option<i64> {
    let n = p.len();
    let first = n.checked_sub(35)?;
    let second = n.checked_sub(20)?;
    let gap = p.get(first + 5..second)?;
    if p.get(first) != Some(&1) || p.get(second) != Some(&1) || gap.iter().any(|&b| b != 0) {
        return None;
    }
    let mut r = Reader::at(p, first + 1);
    plausible_time(r.u32()?)
}

// ---- point lists -------------------------------------------------------------------------

type Raw = (i32, i32);

/// Max lat, max lon, min lat, min lon of a non-empty list.
fn extremes(points: &[Raw]) -> Option<[i32; 4]> {
    let first = points.first()?;
    Some(points.iter().fold(
        [first.0, first.1, first.0, first.1],
        |[a, b, c, d], &(lat, lon)| [a.max(lat), b.max(lon), c.min(lat), d.min(lon)],
    ))
}

fn read_points(r: &mut Reader<'_>, count: usize) -> Option<Vec<Raw>> {
    if count > MAX_POINTS || count.checked_mul(8)? > r.remaining() {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push((r.i32()?, r.i32()?));
    }
    Some(out)
}

/// Takes `n` from the search budget, or empties it and fails.
fn spend(budget: &mut usize, n: usize) -> Option<()> {
    match budget.checked_sub(n) {
        Some(left) => {
            *budget = left;
            Some(())
        }
        None => {
            *budget = 0;
            None
        }
    }
}

fn read_bbox(r: &mut Reader<'_>) -> Option<[i32; 4]> {
    Some([r.i32()?, r.i32()?, r.i32()?, r.i32()?])
}

/// A route-style point list: `u32 count`, the points, `00`, then their bounding box.
/// The box must equal the points' own extremes, which makes false matches very unlikely.
fn route_list_at(p: &[u8], at: usize, budget: &mut usize) -> Option<(Vec<Raw>, usize)> {
    let mut r = Reader::at(p, at);
    let count = r.u32()? as usize;
    if count == 0 || count > MAX_POINTS || count.checked_mul(8)? + 17 > r.remaining() {
        return None;
    }
    let mut b = Reader::at(p, at + 4 + count * 8);
    if b.u8()? != 0 {
        return None;
    }
    let bbox = read_bbox(&mut b)?;
    if bbox[0] < bbox[2] || bbox[1] < bbox[3] {
        return None;
    }
    spend(budget, count)?;
    let points = read_points(&mut r, count)?;
    (extremes(&points)? == bbox).then_some((points, b.pos()))
}

/// A track-style block: `00`, bounding box, `u32 count`, then the points.
fn track_block_at(p: &[u8], at: usize, budget: &mut usize) -> Option<(Vec<Raw>, usize)> {
    let mut r = Reader::at(p, at);
    if r.u8()? != 0 {
        return None;
    }
    let bbox = read_bbox(&mut r)?;
    if bbox[0] < bbox[2] || bbox[1] < bbox[3] {
        return None;
    }
    let count = r.u32()? as usize;
    if count == 0 || count > MAX_POINTS || count.checked_mul(8)? > r.remaining() {
        return None;
    }
    spend(budget, count)?;
    let points = read_points(&mut r, count)?;
    (extremes(&points)? == bbox).then_some((points, r.pos()))
}

fn coords(raw: &[Raw]) -> Result<Vec<Coord>, String> {
    raw.iter()
        .map(|&(lat, lon)| semicircles(lat, lon).ok_or_else(|| "a position is out of range".into()))
        .collect()
}

// ---- tracks ------------------------------------------------------------------------------

/// One segment group: `u32 blocks`, the blocks, `u32 total points`, segment file name.
fn track_group_at(
    p: &[u8],
    at: usize,
    budget: &mut usize,
) -> Option<(Vec<Raw>, Option<String>, usize)> {
    let mut r = Reader::at(p, at);
    let blocks = r.u32()? as usize;
    if blocks == 0 || blocks > 100_000 {
        return None;
    }
    let mut pos = r.pos();
    let mut all: Vec<Vec<Raw>> = Vec::new();
    for _ in 0..blocks {
        let (pts, end) = track_block_at(p, pos, budget)?;
        all.push(pts);
        pos = end;
    }
    let mut r = Reader::at(p, pos);
    let total = r.u32()? as usize;
    let sum: usize = all.iter().map(Vec::len).sum();
    // Adjacent blocks may repeat their boundary point; the total counts it once.
    let shared = all
        .windows(2)
        .all(|w| matches!(w, [a, b] if a.last().is_some() && a.last() == b.first()));
    let points: Vec<Raw> = if sum == total {
        all.concat()
    } else if shared && sum.checked_sub(blocks - 1) == Some(total) {
        let mut out = Vec::with_capacity(total);
        for (i, block) in all.iter().enumerate() {
            out.extend_from_slice(if i == 0 { block } else { block.get(1..)? });
        }
        out
    } else {
        return None;
    };
    let file = r.cstr(64)?;
    let file = if file.is_empty() {
        None
    } else if file.len() <= 64 && file.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        Some(file)
    } else {
        return None;
    };
    Some((points, file, r.pos()))
}

fn track(p: &[u8]) -> Result<TrackHeader, String> {
    let mut r = Reader::new(p);
    let name = r.cstr(MAX_NAME).ok_or("the name is unreadable")?;
    let mut budget = SCAN_BUDGET;
    let mut found = None;
    for at in r.pos()..p.len() {
        if let Some(g) = track_group_at(p, at, &mut budget) {
            found = Some((at, g));
            break;
        }
        if budget == 0 {
            break;
        }
    }
    let (start, (points, file, mut end)) =
        found.ok_or("the track's point blocks are not in a layout we recognise")?;
    // The optional field following the bounds changes the header length.
    // Read the colour from the front, independently of the segment search.
    let color_index = start
        .checked_sub(9) // reserve the time and segment count
        .and_then(|end| p.get(r.pos()..end))
        .and_then(track_color);
    let mut segments = vec![(coords(&points)?, file)];
    // The `u32` before the first group was 1 for the single-segment track observed.
    // Treat larger values as a segment count only if every further group checks out.
    let declared = start
        .checked_sub(4)
        .and_then(|o| Reader::at(p, o).u32())
        .unwrap_or(1) as usize;
    if (2..=10_000).contains(&declared) {
        for _ in 1..declared {
            let (pts, file, next) = track_group_at(p, end, &mut budget)
                .ok_or("the track has several segments in a layout not decoded yet")?;
            segments.push((coords(&pts)?, file));
            end = next;
        }
    }
    let created = start
        .checked_sub(9)
        .and_then(|o| {
            let mut t = Reader::at(p, o);
            (t.u8()? == 1).then_some(())?;
            t.u32()
        })
        .and_then(plausible_time);
    Ok(TrackHeader {
        name,
        color_index,
        created,
        segments,
        key: String::new(),
    })
}

fn track_color(header: &[u8]) -> Option<u32> {
    let mut r = Reader::new(header);
    r.skip(4)?;
    if r.u8()? != 1 {
        return None;
    }
    r.u32()
}

// ---- routes ------------------------------------------------------------------------------

fn route_activity(tail: &[u8]) -> Option<u32> {
    let mut r = Reader::at(tail, tail.len().checked_sub(16)?);
    if r.take(2)? != [1, 0] {
        return None;
    }
    r.u32()
}

/// A route point: name, `u32` class, country code, 4 bytes, `i32 -1`, 10 bytes, then its
/// link list (positions towards the next point) or, for the last point, an empty list
/// marked `01`.
fn route_point_at(p: &[u8], at: usize, budget: &mut usize) -> Option<(String, Option<Raw>, usize)> {
    let mut r = Reader::at(p, at);
    let name = r.strict_cstr(MAX_NAME)?;
    let class = r.u32()?;
    if class > 0xffff {
        return None;
    }
    let cc = r.cstr(8)?;
    if !cc.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    r.skip(4)?;
    if r.i32()? != -1 {
        return None;
    }
    r.skip(10)?;
    let list = r.pos();
    let count = r.u32()?;
    if count == 0 {
        return (r.u8()? == 1).then_some((name, None, r.pos()));
    }
    let (points, end) = route_list_at(p, list, budget)?;
    Some((name, points.first().copied(), end))
}

fn route(p: &[u8], waypoints: &[Waypoint]) -> Result<Route, String> {
    let mut r = Reader::new(p);
    let name = r.cstr(MAX_NAME).ok_or("the name is unreadable")?;
    r.skip(1).ok_or("the record is truncated")?;
    let declared = r.u32().ok_or("the record is truncated")? as usize;
    if declared == 0 || declared > 100_000 {
        return Err("the number of route points is not plausible".into());
    }
    let mut budget = SCAN_BUDGET;
    // Every route point, found by its signature; the first must start right here.
    let first = r.pos();
    let mut found = Vec::new();
    let mut at = first;
    while at < p.len() && budget > 0 {
        match route_point_at(p, at, &mut budget) {
            Some((name, pos, end)) => {
                found.push((at, name, pos, end));
                at = end;
            }
            None => at += 1,
        }
    }
    if found.first().map(|f| f.0) != Some(first) {
        return Err("the route points are not in a layout we recognise".into());
    }
    if found.len() != declared {
        // Instruction steps can look like route points; keep only names of real waypoints.
        found.retain(|(_, n, _, _)| waypoints.iter().any(|w| &w.name == n));
    }
    if found.len() != declared {
        return Err(format!(
            "found {} of {declared} route points; the route-point layout is not fully decoded yet",
            found.len()
        ));
    }
    let activity_code = found
        .last()
        .and_then(|&(_, _, _, end)| route_activity(p.get(end..)?));
    let mut points = Vec::with_capacity(found.len());
    for (_, name, pos, _) in found {
        let at = match pos {
            Some((lat, lon)) => semicircles(lat, lon).ok_or("a position is out of range")?,
            None => {
                let mut same = waypoints.iter().filter(|w| w.name == name);
                match (same.next(), same.next()) {
                    (Some(w), None) => w.at,
                    _ => {
                        return Err(format!(
                            "the position of route point \u{201c}{name}\u{201d} could not be resolved"
                        ));
                    }
                }
            }
        };
        points.push(RoutePoint { name, at });
    }
    // The cached path: every self-checking point list, in file order.
    let mut path: Vec<Coord> = Vec::new();
    let mut at = first;
    while at < p.len() && budget > 0 {
        match route_list_at(p, at, &mut budget) {
            Some((pts, end)) => {
                for c in coords(&pts)? {
                    if path.last() != Some(&c) {
                        path.push(c);
                    }
                }
                at = end;
            }
            None => at += 1,
        }
    }
    if budget == 0 {
        return Err("the route record is too complex to decode".into());
    }
    Ok(Route {
        name,
        activity_code,
        points,
        path,
        key: String::new(),
    })
}
