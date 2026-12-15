//! Hand-assembled library files in the documented layout. Names, places and times are
//! invented for these tests; no bytes come from a real library.

pub const UUID_A: &str = "11111111-2222-4333-8444-555555555555";

pub fn semi(deg: f64) -> i32 {
    (deg * 2_147_483_648.0 / 180.0).round() as i32
}

fn u32le(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn i32le(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn cstr(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
    out.push(0);
}

pub fn header(magic: &[u8; 6]) -> Vec<u8> {
    let mut out = magic.to_vec();
    out.extend_from_slice(&record(b'D', &[0x77, 0]));
    let mut stamp = vec![1, 2];
    cstr(&mut stamp, "stamp");
    cstr(&mut stamp, "Jan 01 2001");
    cstr(&mut stamp, "00:00:00");
    out.extend_from_slice(&record(b'A', &stamp));
    cstr(&mut out, "SynthWriter");
    out
}

pub fn record(ty: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    u32le(&mut out, payload.len() as u32);
    out.push(ty);
    out.extend_from_slice(payload);
    out
}

pub fn end_record() -> Vec<u8> {
    let mut p = Vec::new();
    cstr(&mut p, "EndOfFile");
    record(b'X', &p)
}

pub fn waypoint(name: &str, class: u32, lat: f64, lon: f64, comment: &str, time: u32) -> Vec<u8> {
    waypoint_with(name, class, lat, lon, comment, time, &[0x42; 23]) // fields we do not decode
}

/// The bytes before the time stamps when a waypoint has an elevation (`Some`) or none.
/// `raw` overrides the 8 value bytes, for hostile values.
pub fn elevation_tail(ele: Option<f64>, raw: Option<[u8; 8]>) -> Vec<u8> {
    let mut p = vec![0x42; 7];
    match (ele, raw) {
        (Some(v), None) => {
            p.extend_from_slice(&[0, 1]);
            p.extend_from_slice(&v.to_le_bytes());
        }
        (_, Some(bytes)) => {
            p.extend_from_slice(&[0, 1]);
            p.extend_from_slice(&bytes);
        }
        (None, None) => p.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0, 0]),
    }
    p.extend_from_slice(&[0; 6]);
    p
}

pub fn waypoint_with(
    name: &str,
    class: u32,
    lat: f64,
    lon: f64,
    comment: &str,
    time: u32,
    before_times: &[u8],
) -> Vec<u8> {
    let mut p = Vec::new();
    cstr(&mut p, name);
    u32le(&mut p, class);
    i32le(&mut p, semi(lat));
    i32le(&mut p, semi(lon));
    cstr(&mut p, comment);
    p.extend_from_slice(before_times);
    p.push(1);
    u32le(&mut p, time);
    p.extend_from_slice(&[0; 10]);
    p.push(1);
    u32le(&mut p, time);
    p.extend_from_slice(&[0; 15]);
    record(b'W', &p)
}

fn bbox(out: &mut Vec<u8>, pts: &[(f64, f64)]) {
    let lat: Vec<i32> = pts.iter().map(|p| semi(p.0)).collect();
    let lon: Vec<i32> = pts.iter().map(|p| semi(p.1)).collect();
    for v in [
        *lat.iter().max().unwrap(),
        *lon.iter().max().unwrap(),
        *lat.iter().min().unwrap(),
        *lon.iter().min().unwrap(),
    ] {
        i32le(out, v);
    }
}

fn points(out: &mut Vec<u8>, pts: &[(f64, f64)]) {
    for p in pts {
        i32le(out, semi(p.0));
        i32le(out, semi(p.1));
    }
}

/// A route-style point list: count, points, `00`, bounding box.
fn route_list(out: &mut Vec<u8>, pts: &[(f64, f64)]) {
    u32le(out, pts.len() as u32);
    points(out, pts);
    out.push(0);
    bbox(out, pts);
}

/// A route point: name, class, and the path from it towards the next point.
pub type Stop<'a> = (&'a str, u32, Vec<(f64, f64)>);

/// `stops`: route points with the path from each one to the next; the last has none.
/// `steps` are extra instruction steps placed after the first route point.
pub fn route(name: &str, stops: &[Stop<'_>], steps: &[Vec<(f64, f64)>]) -> Vec<u8> {
    route_with(name, stops, steps, &[0; 16])
}

pub fn route_with(
    name: &str,
    stops: &[Stop<'_>],
    steps: &[Vec<(f64, f64)>],
    tail: &[u8],
) -> Vec<u8> {
    let mut p = Vec::new();
    cstr(&mut p, name);
    p.push(1);
    u32le(&mut p, stops.len() as u32);
    for (i, (stop, class, links)) in stops.iter().enumerate() {
        cstr(&mut p, stop);
        u32le(&mut p, *class);
        p.push(0); // empty country code
        u32le(&mut p, 3);
        i32le(&mut p, -1);
        p.extend_from_slice(&[0; 10]);
        if links.is_empty() {
            u32le(&mut p, 0);
            p.push(1);
        } else {
            route_list(&mut p, links);
        }
        p.extend_from_slice(&[0xff; 8]);
        p.extend_from_slice(&[0; 15]);
        if i == 0 {
            for step in steps {
                u32le(&mut p, 7); // an unrelated count, as instructions carry
                p.extend_from_slice(b"\x05\x00Turn left\0");
                route_list(&mut p, step);
                p.extend_from_slice(&[0xff; 8]);
            }
        }
    }
    p.extend_from_slice(&[0; 24]);
    p.extend_from_slice(tail);
    record(b'R', &p)
}

/// A track with one segment stored in blocks of at most `block` points; adjacent blocks
/// repeat their boundary point, as observed.
pub fn track(name: &str, time: u32, pts: &[(f64, f64)], block: usize, file: &str) -> Vec<u8> {
    track_with(name, time, pts, block, file, None, None)
}

pub fn track_with(
    name: &str,
    time: u32,
    pts: &[(f64, f64)],
    block: usize,
    file: &str,
    color: Option<u32>,
    after_bounds: Option<f64>,
) -> Vec<u8> {
    let mut p = Vec::new();
    cstr(&mut p, name);
    u32le(&mut p, 0);
    p.push(u8::from(color.is_some()));
    if let Some(index) = color {
        u32le(&mut p, index);
    }
    p.extend_from_slice(&[0; 18]);
    p.push(0);
    bbox(&mut p, pts);
    p.push(u8::from(after_bounds.is_some()));
    if let Some(value) = after_bounds {
        p.extend_from_slice(&value.to_le_bytes());
    }
    p.extend_from_slice(&1234.5f64.to_le_bytes());
    p.push(1);
    u32le(&mut p, time);
    u32le(&mut p, 1);
    let mut blocks = Vec::new();
    let mut start = 0;
    while start + 1 < pts.len() || blocks.is_empty() {
        let end = (start + block).min(pts.len());
        blocks.push(&pts[start..end]);
        if end == pts.len() {
            break;
        }
        start = end - 1;
    }
    u32le(&mut p, blocks.len() as u32);
    for b in &blocks {
        p.push(0);
        bbox(&mut p, b);
        u32le(&mut p, b.len() as u32);
        points(&mut p, b);
    }
    u32le(&mut p, pts.len() as u32);
    cstr(&mut p, file);
    p.extend_from_slice(&[0; 25]);
    record(b'T', &p)
}

pub fn segment_file(attrs: &[(Option<f64>, Option<u32>)]) -> Vec<u8> {
    let mut out = header(b"MsRcf\0");
    u32le(&mut out, attrs.len() as u32);
    for (ele, time) in attrs {
        match ele {
            Some(e) => {
                out.push(1);
                out.extend_from_slice(&e.to_le_bytes());
            }
            None => out.push(0),
        }
        match time {
            Some(t) => {
                out.push(1);
                u32le(&mut out, *t);
            }
            None => out.push(0),
        }
        out.extend_from_slice(&[0; 15]);
    }
    out
}

pub fn folder(id: i32, name: &str, parent: i32, children: &[(u32, i32)]) -> Vec<u8> {
    let mut p = Vec::new();
    i32le(&mut p, id);
    cstr(&mut p, name);
    i32le(&mut p, parent);
    u32le(&mut p, children.len() as u32);
    for (kind, child) in children {
        u32le(&mut p, *kind);
        i32le(&mut p, *child);
    }
    u32le(&mut p, 1);
    p.push(0);
    u32le(&mut p, 1_600_000_000);
    p.push(0);
    record(b'F', &p)
}

pub fn list(id: u32, name: &str, kind: u32, parent: i32) -> Vec<u8> {
    let mut p = Vec::new();
    u32le(&mut p, id);
    cstr(&mut p, name);
    u32le(&mut p, kind);
    i32le(&mut p, parent);
    if kind == 3 {
        p.extend_from_slice(&[0; 20]); // the smart-list rule, not decoded
    }
    record(b'I', &p)
}

pub fn member(ty: u8, list: u32, name: &str) -> Vec<u8> {
    let mut p = Vec::new();
    u32le(&mut p, list);
    cstr(&mut p, name);
    u32le(&mut p, 0);
    record(ty, &p)
}

pub const T0: u32 = 1_700_000_000;

/// Track points: a short invented walk.
pub fn walk(n: usize) -> Vec<(f64, f64)> {
    (0..n)
        .map(|i| (46.1 + i as f64 * 1e-4, 9.2 + (i as f64 * 0.3).sin() * 1e-3))
        .collect()
}

/// A complete small library: three waypoints, a route through two of them, a track,
/// a folder with a list, a smart list and the unlisted list.
pub struct Library {
    pub data: Vec<u8>,
    pub folders: Vec<u8>,
    pub segment: Vec<u8>,
}

pub fn library() -> Library {
    let mut data = header(b"MsRcf\0");
    data.extend(waypoint_with(
        "Alpha hut",
        0,
        46.1,
        9.2,
        "A made-up hut",
        T0,
        &elevation_tail(Some(2105.5), None),
    ));
    data.extend(waypoint("Beta pass", 0, 46.11, 9.21, "", T0 + 60));
    data.extend(waypoint(
        "Gamma lake",
        8,
        46.12,
        9.19,
        "line one\nline two",
        T0 + 120,
    ));
    let leg1 = vec![(46.1, 9.2), (46.105, 9.205)];
    let step = vec![(46.105, 9.205), (46.108, 9.207), (46.11, 9.21)];
    data.extend(route(
        "Hut to pass",
        &[("Alpha hut", 0, leg1), ("Beta pass", 0, vec![])],
        &[step],
    ));
    let pts = walk(130);
    data.extend(track("Morning walk", T0 + 600, &pts, 100, UUID_A));
    data.extend(record(b'V', &[0, 1]));
    data.extend(record(b'E', &[0; 8]));
    data.extend(end_record());

    let attrs: Vec<(Option<f64>, Option<u32>)> = (0..pts.len())
        .map(|i| (Some(1500.0 + i as f64), Some(T0 + 600 + i as u32 * 5)))
        .collect();
    let segment = segment_file(&attrs);

    let mut folders = header(b"DifGf\0");
    folders.extend(folder(-1, "Root", -1, &[(1, 0), (0, 0)]));
    folders.extend(folder(0, "Trips", -1, &[(0, 1), (0, 2)]));
    folders.extend(list(0, "Unlisted Data", 8, -1));
    folders.extend(list(1, "Summer", 0, 0));
    folders.extend(list(2, "Recent", 3, 0));
    folders.extend(member(b'W', 1, "Alpha hut"));
    folders.extend(member(b'R', 1, "Hut to pass"));
    folders.extend(member(b'T', 0, "Morning walk"));
    folders.extend(member(b'W', 2, "Alpha hut"));
    folders.extend(member(b'T', 2, "Morning walk"));
    Library {
        data,
        folders,
        segment,
    }
}

impl Library {
    /// Writes the files into `dir` in the layout of a library folder.
    pub fn write(&self, dir: &std::path::Path) {
        let db = dir.join("Database").join("4.8");
        std::fs::create_dir_all(db.join("TrackSegments")).unwrap();
        std::fs::write(db.join("AllData.gdb"), &self.data).unwrap();
        std::fs::write(db.join("AllData.gdb.bak"), &self.data).unwrap();
        std::fs::write(db.join("FolderData.gfi"), &self.folders).unwrap();
        std::fs::write(db.join("TrackSegments").join(UUID_A), &self.segment).unwrap();
        std::fs::create_dir_all(db.join("Adventures")).unwrap();
        std::fs::write(db.join("Adventures").join("trip.adb"), b"not read").unwrap();
    }
}
