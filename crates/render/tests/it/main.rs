#![forbid(unsafe_code)]
use geo::Coord;
use render::{Feature, Kind, Map};
use std::{fs, path::Path};

#[path = "../../../gmap/tests/it/fixture.rs"]
mod fixture;

#[test]
fn only_installed_products_with_network_data_are_routing_candidates() {
    let temp = tempfile::tempdir().unwrap();
    let plain = fixture::bundle(temp.path(), "Plain", &fixture::tile(false));
    let network = fixture::network(temp.path());
    assert!(Map::open(&plain).unwrap().network_path().is_none());
    assert_eq!(
        Map::open(&network).unwrap().network_path(),
        Some(network.as_path())
    );
}

fn products(path: &Path) -> Vec<std::path::PathBuf> {
    let paths = gmap::discover(&[path.into()]);
    assert!(
        !paths.is_empty(),
        "No .gmap products in the selected folder"
    );
    paths
}

#[test]
fn opt_in_local_maps() {
    let Some(path) = std::env::var_os("MAPCRAFT_TEST_GMAP") else {
        eprintln!("Skipped: set MAPCRAFT_TEST_GMAP to a Maps folder or a single .gmap bundle");
        return;
    };
    for path in products(Path::new(&path)) {
        let map = Map::open(&path).unwrap();
        if has_detail(&map, map.center) {
            continue;
        }
        // A coastal product may have only open water at its first tile centre.
        let source = gmap::MapSource::open(&path).unwrap();
        assert!(
            source
                .tiles()
                .iter()
                .filter(|t| !t.basemap)
                .take(20)
                .any(|tile| {
                    let (lon, lat) = tile.bounds.center();
                    has_detail(&map, point(lat, (lon + 180.).rem_euclid(360.) - 180.))
                }),
            "No lines and labels found at detail tile centres"
        );
    }
}

fn xyz(center: Coord, z: u8) -> (u32, u32) {
    let (mx, my) = center.mercator();
    let half = std::f64::consts::PI * 6378137.;
    let n = f64::from(1u32 << z);
    (
        ((mx / half + 1.) * n * 0.5) as u32,
        ((1. - my / half) * n * 0.5) as u32,
    )
}

fn has_detail(map: &Map, center: Coord) -> bool {
    let mut lines = 0;
    let mut labels = 0;
    for z in 10..=16 {
        let (x, y) = xyz(center, z);
        let features = map.features(z, x, y).unwrap();
        lines += features.iter().filter(|f| f.points.len() > 1).count();
        labels += features.iter().filter(|f| !f.label.is_empty()).count();
        if !features.is_empty() {
            map.tile(z, x, y).unwrap();
        }
    }
    lines > 0 && labels > 0
}

#[test]
fn folder_and_individual_products_render_loose_and_packed_tiles() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let paths = [
        fixture::bundle(root, "Loose", &fixture::tile(false)),
        root.join("Packed.GMAP"),
    ];
    let product = paths[1].join("Region");
    fs::create_dir_all(&product).unwrap();
    fs::write(
        paths[1].join("Info.xml"),
        "<MapProduct><SubProduct><Directory>Region</Directory></SubProduct></MapProduct>",
    )
    .unwrap();
    let img = product.join("details.img");
    let mut tile = fixture::tile(true);
    let notice = b"Example  survey\0";
    for offset in [0x21, 0x29] {
        tile.tre[offset] += notice.len() as u8;
    }
    tile.tre.splice(0x74..0x74, notice.iter().copied());
    fs::write(&img, fixture::img(&tile, 0x5a)).unwrap();
    assert_eq!(products(root), paths);
    for path in &paths {
        assert_eq!(products(path), std::slice::from_ref(path));
        let map = Map::open(path).unwrap();
        assert!(has_detail(&map, map.center));
        assert!(map.center.distance(point(fixture::LAT, fixture::LON)) < 3.);
        assert_eq!(
            map.tile(13, 0, 0).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
        assert!(map.tile(35, 0, 0).is_err());
    }
    let packed = Map::open(&paths[1]).unwrap();
    assert!(packed.credit.contains("Example survey"));
    let standalone = Map::open(&img).unwrap();
    // Sample the trail itself, offset from the tile centre.
    let (x, y) = xyz(point(45.95, 6.94), 13);
    let features = packed.features(13, x, y).unwrap();
    assert!(
        features
            .iter()
            .any(|f| f.kind == Kind::Trail && f.label == fixture::six_text(fixture::TRAIL))
    );
    let pixels = packed.tile(13, x, y).unwrap();
    assert_eq!(pixels, standalone.tile(13, x, y).unwrap());
    assert!(pixels.pixels().any(|p| p != pixels.get_pixel(0, 0)));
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
