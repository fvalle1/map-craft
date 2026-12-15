mod fixture;
mod hostile;
mod local;

use fixture::*;
use gmap::{FeatureKind, Limits, MapSource, Rect, Theme, TileCache, View};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path;

fn around(half: f64) -> Rect {
    Rect {
        west: LON - half,
        east: LON + half,
        south: LAT - half,
        north: LAT + half,
    }
}

fn labels(map: &MapSource, bits: u8) -> Vec<String> {
    map.features(around(HALF), bits, Limits::default())
        .unwrap()
        .items
        .into_iter()
        .filter_map(|f| f.label)
        .collect()
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

#[test]
fn an_img_file_opens_with_its_tile_bounds_and_objects() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "t.img", &img(&tile(false), 0));
    let map = MapSource::open(&path).unwrap();
    let cov = map.coverage().unwrap();
    assert!(cov.west < LON && LON < cov.east && cov.south < LAT && LAT < cov.north);
    let f = map.features(around(HALF), 22, Limits::default()).unwrap();
    let kinds: Vec<FeatureKind> = f.items.iter().map(|i| i.kind).collect();
    for k in [FeatureKind::Point, FeatureKind::Line, FeatureKind::Area] {
        assert!(kinds.contains(&k), "{k:?} missing");
    }
    let names = labels(&map, 22);
    for want in [PEAK, TRAIL, LAKE] {
        assert!(names.iter().any(|n| n == want), "{want} not in {names:?}");
    }
}

#[test]
fn a_masked_img_reads_the_same_as_a_plain_one() {
    let dir = tempfile::tempdir().unwrap();
    let plain = MapSource::open(&write(dir.path(), "a.img", &img(&tile(false), 0))).unwrap();
    let masked = MapSource::open(&write(dir.path(), "b.img", &img(&tile(false), 0x5A))).unwrap();
    let a = plain.features(around(HALF), 22, Limits::default()).unwrap();
    let b = masked
        .features(around(HALF), 22, Limits::default())
        .unwrap();
    assert_eq!(a.items, b.items);
}

#[test]
fn six_bit_labels_decode_to_their_text() {
    let dir = tempfile::tempdir().unwrap();
    let map = MapSource::open(&write(dir.path(), "t.img", &img(&tile(true), 0))).unwrap();
    let names = labels(&map, 22);
    assert!(names.contains(&six_text(TRAIL)), "{names:?}");
    assert!(names.contains(&six_text(LAKE)), "{names:?}");
}

#[test]
fn a_bundle_is_found_and_reads_like_the_img() {
    let dir = tempfile::tempdir().unwrap();
    let t = tile(false);
    let bundle = bundle(dir.path(), "Test Topo", &t);
    // a map inside an application bundle is never used
    let app = dir.path().join("Some.app");
    fixture::bundle(&app, "Hidden", &t);
    assert_eq!(
        gmap::discover(&[dir.path().to_path_buf(), app.clone()]),
        vec![bundle.clone()]
    );
    assert!(MapSource::open(&app.join("Hidden.gmap")).is_err());

    let map = MapSource::open(&bundle).unwrap();
    assert_eq!(map.name(), "Test Topo");
    assert_eq!(map.info().id, Some(4242));
    assert_eq!(map.tile_count(), 1);
    let from_img = MapSource::open(&write(dir.path(), "t.img", &img(&t, 0))).unwrap();
    assert_eq!(
        map.features(around(HALF), 22, Limits::default())
            .unwrap()
            .items,
        from_img
            .features(around(HALF), 22, Limits::default())
            .unwrap()
            .items
    );
}

#[test]
#[cfg(unix)]
fn application_maps_stay_excluded_through_links() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let hidden = bundle(&dir.path().join("Sample.app"), "Hidden", &tile(false));
    let link = dir.path().join("Link.gmap");
    symlink(&hidden, &link).unwrap();
    assert!(gmap::discover(&[dir.path().into(), link.clone()]).is_empty());
    assert!(MapSource::open(&link).is_err());

    let outer = dir.path().join("Outside.gmap");
    std::fs::create_dir(&outer).unwrap();
    std::fs::copy(hidden.join("Info.xml"), outer.join("Info.xml")).unwrap();
    symlink(hidden.join("Product1"), outer.join("Product1")).unwrap();
    assert!(MapSource::open(&outer).is_err());
}

#[test]
fn zooming_in_never_shows_fewer_details_in_the_same_area() {
    let dir = tempfile::tempdir().unwrap();
    let map = MapSource::open(&write(dir.path(), "t.img", &img(&tile(false), 0))).unwrap();
    let mut last = 0;
    for bits in [18, 20, 22, 24] {
        let f = map.features(around(HALF), bits, Limits::default()).unwrap();
        assert!(f.vertices >= last, "{bits} bits: {} < {last}", f.vertices);
        last = f.vertices;
    }
    assert!(last > 0);
}

#[test]
fn a_view_outside_coverage_draws_nothing_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let map = MapSource::open(&write(dir.path(), "t.img", &img(&tile(false), 0))).unwrap();
    let view = View {
        lat: -30.0,
        lon: 120.0,
        zoom: 14,
        width: 64,
        height: 64,
    };
    let r = gmap::render_view(&map, view, &Theme::default(), None).unwrap();
    assert!(!r.stats.in_coverage);
    assert!(!r.stats.drew_anything());
}

#[test]
fn a_view_inside_coverage_draws_areas_lines_and_labels() {
    let dir = tempfile::tempdir().unwrap();
    let map = MapSource::open(&write(dir.path(), "t.img", &img(&tile(false), 0))).unwrap();
    let view = View {
        lat: LAT,
        lon: LON,
        zoom: 13,
        width: 2048,
        height: 2048,
    };
    let font = gmap::find_system_font().map(|p| gmap::Font::load(&p).unwrap());
    let r = gmap::render_view(&map, view, &Theme::default(), font.as_ref()).unwrap();
    assert!(r.stats.in_coverage);
    assert!(
        r.stats.areas > 0 && r.stats.lines > 0 && r.stats.points > 0,
        "{:?}",
        r.stats
    );
    if font.is_some() {
        assert!(r.stats.labels > 0);
    } else {
        assert!(r.stats.labels_skipped_no_font);
    }
    // something other than the background was painted
    let first = r.rgba().get(..4).unwrap().to_vec();
    assert!(r.rgba().chunks(4).any(|p| p != first.as_slice()));
}

fn hash_files(map: &MapSource) -> u64 {
    let mut h = DefaultHasher::new();
    for f in map.files() {
        std::fs::read(&f).unwrap().hash(&mut h);
    }
    h.finish()
}

#[test]
fn a_second_render_of_a_tile_comes_from_the_cache_and_sources_stay_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = bundle(dir.path(), "Cached", &tile(false));
    let map = MapSource::open(&bundle).unwrap();
    let before = hash_files(&map);
    let cache = TileCache::new(dir.path().join("cache"), 1 << 20).unwrap();
    // the z13 tile holding the fixture's centre
    let n = 2f64.powi(13);
    let x = ((LON + 180.0) / 360.0 * n) as u32;
    let lat = LAT.to_radians();
    let y = ((1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * n) as u32;
    let (a, s1) = gmap::render_tile(&map, 13, x, y, &Theme::default(), None, Some(&cache)).unwrap();
    let (b, s2) = gmap::render_tile(&map, 13, x, y, &Theme::default(), None, Some(&cache)).unwrap();
    assert!(!s1.from_cache && s2.from_cache);
    assert_eq!(a, b);
    assert!(cache.size() > 0);
    assert_eq!(cache.clear().unwrap(), 1);
    assert_eq!(cache.size(), 0);
    assert_eq!(hash_files(&map), before, "a source file changed");
}

#[test]
fn the_cache_stays_within_its_cap() {
    let dir = tempfile::tempdir().unwrap();
    let cache = TileCache::new(dir.path(), 3000).unwrap();
    for i in 0..10 {
        cache.put(&format!("k{i}"), &[0u8; 1000]).unwrap();
    }
    assert!(cache.size() <= 3000);
}

#[test]
fn query_limits_bound_what_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let map = MapSource::open(&write(dir.path(), "t.img", &img(&tile(false), 0))).unwrap();
    let limits = Limits {
        max_features: 1,
        max_vertices: 1000,
    };
    let f = map.features(around(HALF), 22, limits).unwrap();
    assert!(f.items.len() <= 1 && f.truncated);
}

#[test]
fn road_query_preserves_zero_net_offset_and_skips_decorations_and_distant_tiles() {
    let dir = tempfile::tempdir().unwrap();
    let map = MapSource::open(&network(dir.path())).unwrap();
    let view = Rect {
        east: LON - 0.0001,
        ..around(HALF)
    };
    let roads = map.network_lines(view, Limits::default()).unwrap();
    assert_eq!(roads.tiles_read, 1);
    assert_eq!(roads.subdivs_read, 1);
    assert!(roads.items.iter().all(|f| f.net_offset.is_some()));
    assert!(
        roads
            .items
            .iter()
            .any(|f| f.net_offset == Some(0) && f.label.as_deref() == Some("Elm"))
    );
    assert!(
        roads
            .items
            .iter()
            .any(|f| f.label.as_deref() == Some("Ridge (T4)"))
    );
    let all = map.features(view, 24, Limits::default()).unwrap();
    assert_eq!(roads.items.len() + 1, all.items.len());
    assert!(
        map.network_lines(
            view,
            Limits {
                max_vertices: 1,
                ..Limits::default()
            }
        )
        .is_err()
    );
}

/// Puts a credit notice between the TRE header and TRE1, as map builders do.
fn with_notice(mut tile: Tile, notice: &[u8]) -> Tile {
    let at = usize::from(u16::from_le_bytes([tile.tre[0], tile.tre[1]]));
    let mut bytes = notice.to_vec();
    bytes.push(0);
    let n = bytes.len() as u32;
    for field in [0x21, 0x29] {
        let v = u32::from_le_bytes(tile.tre[field..field + 4].try_into().unwrap());
        tile.tre[field..field + 4].copy_from_slice(&(v + n).to_le_bytes());
    }
    tile.tre.splice(at..at, bytes);
    tile
}

#[test]
fn map_credits_in_the_8_bit_code_page_keep_the_copyright_sign() {
    let dir = tempfile::tempdir().unwrap();
    // "© 2026 Test map" in Windows-1252: 0xA9 is not valid UTF-8 on its own.
    let cp1252 = with_notice(tile(false), b"\xA9 2026 Test map");
    let map = MapSource::open(&fixture::bundle(dir.path(), "Legacy", &cp1252)).unwrap();
    assert_eq!(map.credit(), Some("© 2026 Test map"));
    assert!(!map.credit().unwrap().contains('\u{FFFD}'));

    let utf8 = with_notice(tile(false), "© 2026 Modern map".as_bytes());
    let map = MapSource::open(&fixture::bundle(dir.path(), "Modern", &utf8)).unwrap();
    assert_eq!(map.credit(), Some("© 2026 Modern map"));
}
