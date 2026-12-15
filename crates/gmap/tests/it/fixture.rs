//! Builds tiny map tiles in the layout of docs/spec/formats/img-format.md. All bytes are
//! made here; names and coordinates are invented.

use std::path::{Path, PathBuf};

pub const LAT: f64 = 46.0;
pub const LON: f64 = 7.0;
/// Half the tile's size in degrees.
pub const HALF: f64 = 0.1;

pub fn units(deg: f64) -> i32 {
    (deg * 16_777_216.0 / 360.0).round() as i32
}

fn u24(v: i32) -> [u8; 3] {
    let b = (v as u32 & 0xFF_FFFF).to_le_bytes();
    [b[0], b[1], b[2]]
}

fn header(len: usize, kind: &str) -> Vec<u8> {
    let mut h = vec![0u8; len];
    h[0..2].copy_from_slice(&(len as u16).to_le_bytes());
    h[2..12].copy_from_slice(format!("GARMIN {kind}").as_bytes());
    h[12] = 1;
    h
}

/// Writes x/y deltas LSB first after two sign-info bits (both "signed").
struct Bits {
    out: Vec<u8>,
    n: usize,
}

impl Bits {
    fn push(&mut self, v: u32, bits: usize) {
        for i in 0..bits {
            if self.n.is_multiple_of(8) {
                self.out.push(0);
            }
            if v >> i & 1 == 1 {
                *self.out.last_mut().unwrap() |= 1 << (self.n % 8);
            }
            self.n += 1;
        }
    }
}

/// A delta bitstream with base 6 (9 signed bits per coordinate).
fn stream(deltas: &[(i32, i32)]) -> (u8, Vec<u8>) {
    let mut b = Bits {
        out: Vec::new(),
        n: 0,
    };
    b.push(0, 2);
    for &(x, y) in deltas {
        b.push(x as u32 & 0x1FF, 9);
        b.push(y as u32 & 0x1FF, 9);
    }
    (0x66, b.out)
}

fn poly(typ: u8, label: u32, start: (i16, i16), deltas: &[(i32, i32)]) -> Vec<u8> {
    let (info, bits) = stream(deltas);
    let mut o = vec![typ];
    o.extend(u24(label as i32));
    o.extend(start.0.to_le_bytes());
    o.extend(start.1.to_le_bytes());
    o.push(bits.len() as u8);
    o.push(info);
    o.extend(bits);
    o
}

fn point(typ: u8, sub: Option<u8>, label: u32, at: (i16, i16)) -> Vec<u8> {
    let flag = if sub.is_some() { 0x80_0000 } else { 0 };
    let mut o = vec![typ];
    o.extend(u24((label | flag) as i32));
    o.extend(at.0.to_le_bytes());
    o.extend(at.1.to_le_bytes());
    if let Some(s) = sub {
        o.push(s);
    }
    o
}

pub struct Tile {
    pub tre: Vec<u8>,
    pub rgn: Vec<u8>,
    pub lbl: Vec<u8>,
}

/// Label offsets in LBL1.
pub const PEAK: &str = "Piz Test (3000)";
pub const TRAIL: &str = "Sentiero Zürich";
pub const LAKE: &str = "Lago";

/// A tile with two levels: 18 bits (one coarse line) and 22 bits (a peak, a trail with
/// four vertices and a lake), centred on LAT/LON. `six_bit` codes labels in 6 bits.
pub fn tile(six_bit: bool) -> Tile {
    // LBL1: a leading 0 so that offset 0 means "no label"
    let mut lbl1 = vec![0u8];
    let mut offsets = Vec::new();
    for text in [PEAK, TRAIL, LAKE] {
        offsets.push(lbl1.len() as u32);
        if six_bit {
            lbl1.extend(six(text));
        } else {
            let (bytes, _, _) = encoding_rs::WINDOWS_1252.encode(text);
            lbl1.extend(bytes.iter());
            lbl1.push(0);
        }
    }
    let mut lbl = header(0xAC, "LBL");
    lbl[0x15..0x19].copy_from_slice(&(0xACu32).to_le_bytes());
    lbl[0x19..0x1D].copy_from_slice(&(lbl1.len() as u32).to_le_bytes());
    lbl[0x1D] = 0;
    lbl[0x1E] = if six_bit { 6 } else { 9 };
    lbl[0xAA..0xAC].copy_from_slice(&1252u16.to_le_bytes());
    lbl.extend(lbl1);

    // RGN: coarse subdivision (lines only), then fine (points, lines, polygons)
    let coarse = poly(0x16, offsets[1], (-60, -40), &[(120, 80)]);
    let mut fine_pts = point(0x66, Some(0x16), offsets[0], (100, 200));
    fine_pts.extend(point(0x2B, None, 0, (-300, 150)));
    let fine_line = poly(
        0x16,
        offsets[1],
        (-1000, -600),
        &[(200, 100), (150, -80), (180, 120)],
    );
    let fine_poly = poly(
        0x3C,
        offsets[2],
        (400, -900),
        &[(200, 0), (0, 200), (-200, 0)],
    );
    let mut fine = Vec::new();
    let lines_at = 4 + fine_pts.len();
    let polys_at = lines_at + fine_line.len();
    fine.extend((lines_at as u16).to_le_bytes());
    fine.extend((polys_at as u16).to_le_bytes());
    fine.extend(fine_pts);
    fine.extend(fine_line);
    fine.extend(fine_poly);
    let data_start = 0x1Du32;
    let mut rgn = header(0x1D, "RGN");
    rgn[0x15..0x19].copy_from_slice(&data_start.to_le_bytes());
    rgn[0x19..0x1D].copy_from_slice(&((coarse.len() + fine.len()) as u32).to_le_bytes());
    let fine_off = coarse.len() as i32;
    rgn.extend(&coarse);
    rgn.extend(&fine);

    // TRE
    let (cx, cy, half) = (units(LON), units(LAT), units(HALF));
    let mut tre = header(0x74, "TRE");
    tre[0x15..0x18].copy_from_slice(&u24(cy + half));
    tre[0x18..0x1B].copy_from_slice(&u24(cx + half));
    tre[0x1B..0x1E].copy_from_slice(&u24(cy - half));
    tre[0x1E..0x21].copy_from_slice(&u24(cx - half));
    let levels: Vec<u8> = vec![1, 18, 1, 0, 0, 22, 1, 0];
    let mut subdivs = Vec::new();
    // level 1 (16-byte record with "next")
    subdivs.extend(u24(0));
    subdivs.push(0x40);
    subdivs.extend(u24(cx));
    subdivs.extend(u24(cy));
    subdivs.extend((((half >> 6) as u16) | 0x8000).to_le_bytes());
    subdivs.extend(((half >> 6) as u16).to_le_bytes());
    subdivs.extend(2u16.to_le_bytes());
    // level 0 (14-byte record)
    subdivs.extend(u24(fine_off));
    subdivs.push(0x10 | 0x40 | 0x80);
    subdivs.extend(u24(cx));
    subdivs.extend(u24(cy));
    subdivs.extend((((half >> 2) as u16) | 0x8000).to_le_bytes());
    subdivs.extend(((half >> 2) as u16).to_le_bytes());
    let t1 = tre.len() as u32;
    tre[0x21..0x25].copy_from_slice(&t1.to_le_bytes());
    tre[0x25..0x29].copy_from_slice(&(levels.len() as u32).to_le_bytes());
    tre.extend(&levels);
    let t2 = tre.len() as u32;
    tre[0x29..0x2D].copy_from_slice(&t2.to_le_bytes());
    tre[0x2D..0x31].copy_from_slice(&(subdivs.len() as u32).to_le_bytes());
    tre.extend(&subdivs);
    Tile { tre, rgn, lbl }
}

/// 6-bit coding: upper case, digits and space; anything else becomes a space.
fn six(text: &str) -> Vec<u8> {
    let mut b: Vec<u8> = Vec::new();
    let mut n = 0usize;
    let mut put = |v: u8| {
        for i in (0..6).rev() {
            if n.is_multiple_of(8) {
                b.push(0);
            }
            if v >> i & 1 == 1 {
                *b.last_mut().unwrap() |= 0x80 >> (n % 8);
            }
            n += 1;
        }
    };
    for c in text.to_uppercase().chars() {
        let v = match c {
            'A'..='Z' => c as u8 - b'A' + 1,
            '0'..='9' => c as u8 - b'0' + 0x20,
            _ => 0,
        };
        put(v);
    }
    put(0x3F);
    b
}

/// The text `six` keeps of a label.
pub fn six_text(text: &str) -> String {
    text.to_uppercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Packs the tile into an `.img` container, XORed with `xor`.
pub fn img(tile: &Tile, xor: u8) -> Vec<u8> {
    let parts = [("TRE", &tile.tre), ("RGN", &tile.rgn), ("LBL", &tile.lbl)];
    let mut out = vec![0u8; 0x600];
    out[0x10..0x17].copy_from_slice(b"DSKIMG\0");
    out[0x41..0x48].copy_from_slice(b"GARMIN\0");
    out[0x61] = 9; // 512-byte blocks
    out[0x62] = 0;
    let dir_end = 0x600 + 0x200 * parts.len();
    let mut block = dir_end / 512;
    let mut data = Vec::new();
    for (kind, bytes) in parts {
        let mut e = vec![0u8; 0x200];
        e[0] = 1;
        e[1..9].copy_from_slice(b"00000001");
        e[9..12].copy_from_slice(kind.as_bytes());
        e[0x0C..0x10].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        e[0x20..0x22].copy_from_slice(&(block as u16).to_le_bytes());
        out.extend(e);
        let mut chunk = bytes.clone();
        chunk.resize(bytes.len().div_ceil(512) * 512, 0);
        block += chunk.len() / 512;
        data.extend(chunk);
    }
    out.extend(data);
    if xor != 0 {
        for b in &mut out {
            *b ^= xor;
        }
    }
    out
}

/// Writes a `.gmap` bundle with the tile as loose subfiles. Returns the bundle path.
pub fn bundle(dir: &Path, name: &str, tile: &Tile) -> PathBuf {
    let root = dir.join(format!("{name}.gmap"));
    let tdir = root.join("Product1").join("00000001");
    std::fs::create_dir_all(&tdir).unwrap();
    std::fs::write(
        root.join("Info.xml"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<MapProduct xmlns="http://www.garmin.com/xmlschemas/MapProduct/v1">
 <Name>{name}</Name><DataVersion>100</DataVersion><ID>4242</ID>
 <SubProduct><Name>{name}</Name><ID>1</ID><BaseMap>none</BaseMap><Directory>Product1</Directory></SubProduct>
</MapProduct>"#
        ),
    )
    .unwrap();
    for (ext, bytes) in [("TRE", &tile.tre), ("RGN", &tile.rgn), ("LBL", &tile.lbl)] {
        std::fs::write(tdir.join(format!("00000001.{ext}")), bytes).unwrap();
    }
    root
}

/// Two detail tiles meeting at LON. The west tile has a north-south
/// T4 trail through the middle of an east-west road, an easier bypass
/// from the west end to the north, and a decorative diagonal.
pub fn network(dir: &Path) -> PathBuf {
    const NET: u32 = 0x80_0000;
    let x = units(LON);
    let mut root = PathBuf::new();
    for (number, offset) in [(1, -200), (2, 200)] {
        let mut tile = tile(false);
        let mut lines = poly(0x06, NET, (-200, 0), &[(200, 0), (200, 0)]);
        if number == 1 {
            lines.extend(poly(0x16, NET + 3, (0, -200), &[(0, 200), (0, 200)]));
            // Same geometry reversed, another type, no grade on the overlay.
            lines.extend(poly(0x0a, NET, (0, 200), &[(0, -200), (0, -200)]));
            lines.extend(poly(0x0a, NET, (-200, 0), &[(20, 130), (180, 70)]));
            // A shorter, unknown-class alternative to the bypass.
            lines.extend(poly(0x3e, NET, (-200, 0), &[(200, 200)]));
            lines.extend(poly(0x16, 1, (0, -200), &[(200, 200)]));
            lines.extend(poly(0x3e, NET, (0, 0), &[(-150, -150)]));
        }
        let fine = 0x74 + 8 + 16;
        tile.tre[0x74 + 5] = 24;
        tile.tre[0x18..0x1b].copy_from_slice(&u24(x + offset + 200));
        tile.tre[0x1e..0x21].copy_from_slice(&u24(x + offset - 200));
        tile.tre[fine + 3] = 0x40;
        tile.tre[fine + 4..fine + 7].copy_from_slice(&u24(x + offset));
        let data = 0x1d + usize::from(tile.tre[fine]);
        tile.rgn.truncate(data);
        tile.rgn.extend(lines);
        let len = (tile.rgn.len() - 0x1d) as u32;
        tile.rgn[0x19..0x1d].copy_from_slice(&len.to_le_bytes());
        let names = b"\0Elm\0Ridge (T4)\0";
        tile.lbl.truncate(0xac);
        tile.lbl.extend(names);
        tile.lbl[0x19..0x1d].copy_from_slice(&(names.len() as u32).to_le_bytes());
        let mut net = header(0x20, "NET");
        net[0x15..0x19].copy_from_slice(&0x20u32.to_le_bytes());
        net[0x19..0x1d].copy_from_slice(&6u32.to_le_bytes());
        net.extend(u24((NET + 1) as i32));
        net.extend(u24((NET + 5) as i32));
        if number == 1 {
            root = bundle(dir, "Local Trails", &tile);
        }
        let place = root.join("Product1").join(format!("{number:08}"));
        std::fs::create_dir_all(&place).unwrap();
        for (ext, bytes) in [
            ("TRE", tile.tre),
            ("LBL", tile.lbl),
            ("RGN", tile.rgn),
            ("NET", net),
        ] {
            std::fs::write(place.join(format!("{number:08}.{ext}")), bytes).unwrap();
        }
    }
    root
}
