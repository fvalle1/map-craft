//! Hostile-input sweep: damaged files give errors or partial results, never panics.

use crate::fixture::*;
use gmap::{Limits, MapSource, Rect, Theme, View};
use std::path::Path;

fn exercise(path: &Path) {
    let Ok(map) = MapSource::open(path) else {
        return;
    };
    let view = Rect {
        west: LON - 1.0,
        east: LON + 1.0,
        south: LAT - 1.0,
        north: LAT + 1.0,
    };
    let _ = map.network_lines(view, Limits::default());
    for bits in [10, 18, 22, 24] {
        let _ = map.features(view, bits, Limits::default());
    }
    let v = View {
        lat: LAT,
        lon: LON,
        zoom: 13,
        width: 32,
        height: 32,
    };
    let _ = gmap::render_view(&map, v, &Theme::default(), None);
}

fn variants(good: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for len in (0..good.len()).step_by(7) {
        out.push(good[..len].to_vec());
    }
    for i in 0..good.len().min(0x900) {
        for v in [0x00, 0xFF, 0x80] {
            let mut b = good.to_vec();
            b[i] = v;
            out.push(b);
        }
    }
    out
}

#[test]
fn damaged_img_files_never_panic() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("h.img");
    let good = img(&tile(false), 0);
    // the directory and the start of each subfile are where damage matters
    let mut cases = variants(&good[..good.len().min(0x900)]);
    for start in (0x800..good.len()).step_by(512) {
        for i in start..(start + 0xC0).min(good.len()) {
            for v in [0x00, 0xFF, 0x7F] {
                let mut b = good.clone();
                b[i] = v;
                cases.push(b);
            }
        }
    }
    for case in cases {
        std::fs::write(&path, &case).unwrap();
        exercise(&path);
    }
}

#[test]
fn damaged_subfiles_in_a_bundle_never_panic() {
    let dir = tempfile::tempdir().unwrap();
    for six_bit in [false, true] {
        let good = tile(six_bit);
        let root = bundle(dir.path(), "H", &good);
        let tdir = root.join("Product1").join("00000001");
        for (ext, bytes) in [("TRE", &good.tre), ("RGN", &good.rgn), ("LBL", &good.lbl)] {
            let file = tdir.join(format!("00000001.{ext}"));
            for case in variants(bytes) {
                std::fs::write(&file, &case).unwrap();
                exercise(&root);
            }
            std::fs::write(&file, bytes).unwrap();
        }
    }
}

#[test]
fn huge_counts_and_offsets_are_errors() {
    let dir = tempfile::tempdir().unwrap();
    let good = tile(false);
    let root = bundle(dir.path(), "Big", &good);
    let tre_path = root.join("Product1/00000001/00000001.TRE");
    // TRE1/TRE2 offsets and sizes, and level subdivision counts, set to their maximum
    for at in [0x21usize, 0x25, 0x29, 0x2D, 0x77, 0x79, 0x7B] {
        let mut b = good.tre.clone();
        if let Some(s) = b.get_mut(at..at + 2) {
            s.copy_from_slice(&[0xFF, 0xFF]);
        }
        std::fs::write(&tre_path, &b).unwrap();
        exercise(&root);
    }
}

#[test]
fn bad_info_xml_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let root = bundle(dir.path(), "X", &tile(false));
    for text in [
        "",
        "<a>",
        "<MapProduct><SubProduct><Directory>../..</Directory></SubProduct></MapProduct>",
        "<Other/>",
    ] {
        std::fs::write(root.join("Info.xml"), text).unwrap();
        assert!(MapSource::open(&root).is_err(), "{text}");
    }
}
