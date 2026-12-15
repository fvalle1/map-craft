#![forbid(unsafe_code)]
use geo::Coord;
use render::{Feature, Kind, Map};
#[test]
fn opt_in_loose_map() {
    let Some(path) = std::env::var_os("MAPCRAFT_TEST_GMAP") else {
        eprintln!("Skipping local map check without MAPCRAFT_TEST_GMAP");
        return;
    };
    let map = Map::open(std::path::Path::new(&path)).unwrap();
    let mut lines = 0;
    let mut labels = 0;
    let (mx, my) = map.center.mercator();
    let half = std::f64::consts::PI * 6378137.;
    for z in 10..=16 {
        let n = f64::from(1u32 << z);
        let x = ((mx / half + 1.) * n * 0.5) as u32;
        let y = ((1. - my / half) * n * 0.5) as u32;
        let features = map.features(z, x, y).unwrap();
        lines += features.iter().filter(|f| f.points.len() > 1).count();
        labels += features.iter().filter(|f| !f.label.is_empty()).count();
        if !features.is_empty() {
            map.tile(z, x, y).unwrap();
        }
    }
    assert!(lines > 0 && labels > 0);
}

fn point(lat: f64, lon: f64) -> Coord {
    Coord::new(lat, lon).unwrap()
}
#[test]
fn layers_and_edges_are_independent_of_feature_order() {
    let area = Feature {
        kind: Kind::Lake,
        points: vec![
            point(10., -5.),
            point(10., 5.),
            point(20., 5.),
            point(20., -5.),
        ],
        label: String::new(),
    };
    let path = Feature {
        kind: Kind::Stream,
        points: vec![point(13., -4.), point(13., 4.)],
        label: String::new(),
    };
    let trail = Feature {
        kind: Kind::Trail,
        points: vec![point(12., -4.), point(16., -4.)],
        label: String::new(),
    };
    let marker = Feature {
        kind: Kind::Point,
        points: vec![point(14., -3.)],
        label: "Spring".into(),
    };
    let build = |f| Map::from_features(f, "Example".into()).unwrap();
    let map = build(vec![
        marker.clone(),
        path.clone(),
        area.clone(),
        trail.clone(),
    ]);
    let left = map.tile(4, 7, 7).unwrap();
    let right = map.tile(4, 8, 7).unwrap();
    let reverse = build(vec![area.clone(), trail, path, marker]);
    assert_eq!(left, reverse.tile(4, 7, 7).unwrap());
    let water = build(vec![area]).tile(4, 7, 7).unwrap();
    assert!(
        (0..256).any(|y| left.get_pixel(255, y) != water.get_pixel(255, y)
            && left.get_pixel(255, y) == right.get_pixel(0, y))
    );
    assert!(map.tile(4, 1, 1).is_err());
    assert!(map.tile(31, 0, 0).is_err());
    assert!(map.tile(4, u32::MAX, 0).is_err());
}

fn header(name: &[u8]) -> Vec<u8> {
    let mut h = vec![0; 64];
    h[0] = 64;
    h[2..12].copy_from_slice(name);
    h[21] = 64;
    h
}
#[test]
fn synthetic_loose_product_and_hostile_sections() {
    let temp = tempfile::Builder::new().suffix(".gmap").tempdir().unwrap();
    let root = temp.path();
    let dir = root.join("Product1/1234");
    std::fs::create_dir_all(&dir).unwrap();
    let mut tre = header(b"GARMIN TRE");
    for at in [21, 24] {
        tre[at..at + 3].copy_from_slice(&[0, 16, 0]);
    }
    for at in [27, 30] {
        tre[at..at + 3].copy_from_slice(&[0, 240, 255]);
    }
    tre[33] = 64;
    tre[37] = 4;
    tre[41] = 68;
    tre[45] = 18;
    tre.extend([
        0, 24, 1, 0, 0, 0, 0, 16, 0, 0, 0, 0, 0, 0, 0, 16, 0, 16, 8, 0, 0, 0,
    ]);
    let mut rgn = header(b"GARMIN RGN");
    rgn[25] = 8;
    rgn.extend([1, 1, 0, 0, 25, 0, 25, 0]);
    let mut lbl = header(b"GARMIN LBL");
    lbl[25] = 8;
    lbl[30] = 9;
    lbl.extend(b"\0Summit\0");
    let sections = [("1234.TRE", tre), ("1234.RGN", rgn), ("1234.LBL", lbl)];
    for (name, data) in &sections {
        std::fs::write(dir.join(name), data).unwrap();
    }
    let read = || Map::open(root)?.features(15, 16384, 16383);
    assert!(
        read()
            .unwrap()
            .iter()
            .any(|f| f.kind == Kind::Point && f.label == "Summit")
    );
    for (name, data) in &sections {
        let path = dir.join(name);
        for n in 0..data.len() {
            std::fs::write(&path, &data[..n]).unwrap();
            assert!(read().is_err(), "{name} truncated at {n}");
        }
        for i in 0..data.len() {
            let mut mutated = data.clone();
            mutated[i] = 255;
            std::fs::write(&path, mutated).unwrap();
            let _ = read();
        }
        std::fs::write(&path, data).unwrap();
    }
}
