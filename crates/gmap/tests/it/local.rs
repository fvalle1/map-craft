//! Opt-in: reads the user's own maps in place. Set MAPCRAFT_TEST_GMAP to a folder of
//! `.gmap` bundles (e.g. ~/Library/Application Support/Garmin/Maps). Nothing is copied.

use gmap::{MapSource, Theme, TileCache, View};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Instant;

fn stamp(names: &[std::path::PathBuf]) -> u64 {
    let mut h = DefaultHasher::new();
    for f in names {
        std::fs::read(f).unwrap_or_default().hash(&mut h);
    }
    h.finish()
}

#[test]
fn the_users_maps_list_and_render() {
    let Some(dir) = std::env::var_os("MAPCRAFT_TEST_GMAP") else {
        eprintln!("skipped: set MAPCRAFT_TEST_GMAP to a folder of .gmap bundles to run this test");
        return;
    };
    let bundles = gmap::discover(&[dir.into()]);
    assert!(
        !bundles.is_empty(),
        "no .gmap bundles in MAPCRAFT_TEST_GMAP"
    );
    let font = gmap::find_system_font().and_then(|p| gmap::Font::load(&p).ok());
    let cache_dir = tempfile::tempdir().unwrap();
    let cache = TileCache::new(cache_dir.path(), 64 << 20).unwrap();
    for path in bundles {
        let start = Instant::now();
        let map = MapSource::open(&path).unwrap();
        assert!(
            start.elapsed().as_secs_f64() < 1.0,
            "{} opened slowly",
            map.name()
        );
        let cov = map.coverage().unwrap();
        // a view at the centre of a detail tile with lines there (some centres are sea)
        let view_at = |lat, lon, zoom| View {
            lat,
            lon,
            zoom,
            width: 512,
            height: 512,
        };
        let (tile, r) = map
            .tiles()
            .into_iter()
            .filter(|t| !t.basemap)
            .take(20)
            .find_map(|t| {
                let (lon, lat) = t.bounds.center();
                let r = gmap::render_view(
                    &map,
                    view_at(lat, lon, 15),
                    &Theme::default(),
                    font.as_ref(),
                )
                .unwrap();
                (r.stats.lines > 0).then_some((t, r))
            })
            .unwrap_or_else(|| panic!("{}: no lines drawn at any tile centre", map.name()));
        let (lon, lat) = tile.bounds.center();
        let view = |zoom| view_at(lat, lon, zoom);
        if font.is_some() {
            assert!(r.stats.labels > 0, "{}: no labels", map.name());
        }
        assert!(!r.stats.truncated, "{}: hit the memory limit", map.name());
        assert!(map.cached_indexes() <= 48);
        // the same area at a finer level holds at least as much
        let bits = |z| gmap::zoom_to_bits(z);
        let area = gmap::Rect {
            west: lon - 0.01,
            east: lon + 0.01,
            south: lat - 0.01,
            north: lat + 0.01,
        };
        let coarse = map.features(area, bits(13), Default::default()).unwrap();
        let fine = map.features(area, bits(15), Default::default()).unwrap();
        assert!(fine.vertices >= coarse.vertices, "{}", map.name());
        // outside coverage nothing is drawn
        let away = View {
            lat: if cov.north < 80.0 { 85.0 } else { -85.0 },
            ..view(10)
        };
        let r = gmap::render_view(&map, away, &Theme::default(), None).unwrap();
        assert!(!r.stats.in_coverage && !r.stats.drew_anything());
        // a tile is cached; the source files are unchanged
        let files: Vec<_> = map
            .files()
            .into_iter()
            .filter(|f| f.to_string_lossy().contains(&tile.name))
            .collect();
        let before = stamp(&files);
        let n = 2f64.powi(14);
        let x = ((lon + 180.0) / 360.0 * n) as u32;
        let lr = lat.to_radians();
        let y = ((1.0 - (lr.tan() + 1.0 / lr.cos()).ln() / std::f64::consts::PI) / 2.0 * n) as u32;
        let (_, a) =
            gmap::render_tile(&map, 14, x, y, &Theme::default(), None, Some(&cache)).unwrap();
        let (_, b) =
            gmap::render_tile(&map, 14, x, y, &Theme::default(), None, Some(&cache)).unwrap();
        assert!(!a.from_cache && b.from_cache);
        assert_eq!(stamp(&files), before);
    }
}
