use super::{map_fixture::*, *};
use gmap::MapSource;
use route::Activity;

fn point(x: i32, y: i32) -> Coord {
    let degrees = |n| f64::from(n) * 360. / 16_777_216.;
    Coord::new(degrees(units(LAT) + y), degrees(units(LON) + x)).unwrap()
}

#[test]
fn network_joins_shared_vertices_and_tiles_without_doubling_overlays() {
    let dir = tempfile::tempdir().unwrap();
    let map = MapSource::open(&network(dir.path())).unwrap();
    let (graph, report) = Graph::from_map(&map, map.coverage().unwrap()).unwrap();
    // Two road halves west, one road east, two T4 halves, two bypasses and a spur.
    assert_eq!(graph.edge_count(), 8);
    assert_eq!(report.unmatched_border_ends, 2);
    assert_eq!(report.unknown_types, 2);
    assert_eq!(report.unknown_grades, 5);
    let mut profile = Profile {
        optimize: Optimize::Distance,
        snap_radius_m: 2.,
        max_sac: Sac::T4,
        ..Profile::default()
    };
    let centre = point(-200, 0);
    let east = point(400, 0);
    let north = point(-200, 200);
    let south = point(-200, -200);
    let from_south = graph.route(south, east, &profile, &NoElevation);
    assert_eq!(from_south.status, Status::Routed);
    assert_eq!(
        from_south.geometry,
        [south, centre, point(0, 0), point(200, 0), east]
    );
    let sum: f64 = from_south
        .geometry
        .windows(2)
        .map(|p| p[0].distance(p[1]))
        .sum();
    assert!((sum - from_south.stats.distance_m).abs() < 1e-6);
    let high = graph.route(north, east, &profile, &NoElevation);
    profile.max_sac = Sac::T3;
    let low = graph.route(north, east, &profile, &NoElevation);
    assert_eq!(low.status, Status::Routed);
    assert!(low.geometry.contains(&point(-400, 0)));
    // The known track wins over the shorter unknown-class line.
    assert!(low.geometry.contains(&point(-380, 130)));
    assert!(low.stats.distance_m > high.stats.distance_m);
    // The non-NET diagonal cannot provide a way out of the south end.
    assert!(matches!(
        graph.route(south, east, &profile, &NoElevation).status,
        Status::Failed(_)
    ));
    let unknown = point(-350, -150);
    assert!(graph.snap(unknown, &profile).is_some());
    for activity in [Activity::Cycling, Activity::Mtb] {
        profile.activity = activity;
        assert!(graph.snap(unknown, &profile).is_none());
        assert!(graph.snap(south, &profile).is_none());
        assert_eq!(
            graph.route(east, centre, &profile, &NoElevation).status,
            Status::Routed
        );
    }
}

#[test]
fn local_map_routes() {
    let Some(dir) = std::env::var_os("MAPCRAFT_TEST_GMAP") else {
        eprintln!("Skipped: set MAPCRAFT_TEST_GMAP to a Maps folder or a single .gmap");
        return;
    };
    let pbf = std::env::var_os("MAPCRAFT_TEST_PBF").map(|path| {
        let file = std::fs::File::open(path).unwrap();
        Graph::build(&osm::read_pbf(std::io::BufReader::new(file)).unwrap())
    });
    let bundles = gmap::discover(&[dir.into()]);
    assert!(!bundles.is_empty(), "No installed bundles found");
    let mut matched = false;
    for path in bundles {
        let map = MapSource::open(&path).unwrap();
        let name = map.name().to_ascii_lowercase();
        let (region, start, end) = if name.contains("freizeitkarte") {
            ("Alpine", (47.101, 9.609), (47.0599, 9.6132))
        } else if name.contains("ital") {
            ("Urban", (44.389, 7.546), (44.394, 7.551))
        } else {
            continue;
        };
        let a = Coord::new(start.0, start.1).unwrap();
        let b = Coord::new(end.0, end.1).unwrap();
        if !map
            .coverage()
            .is_some_and(|r| r.contains(a.lon(), a.lat()) && r.contains(b.lon(), b.lat()))
        {
            continue;
        }
        let area = gmap::Rect {
            west: a.lon().min(b.lon()) - 0.045,
            east: a.lon().max(b.lon()) + 0.045,
            south: a.lat().min(b.lat()) - 0.03,
            north: a.lat().max(b.lat()) + 0.03,
        };
        let start = std::time::Instant::now();
        let (graph, report) = Graph::from_map(&map, area).unwrap();
        let elapsed = start.elapsed();
        let profile = Activity::Alpine.profile();
        let leg = graph.route(a, b, &profile, &NoElevation);
        eprintln!(
            "{region}: {:.0} m, build {elapsed:?}, estimated {} bytes retained, {report:?}",
            leg.stats.distance_m,
            graph.estimated_bytes()
        );
        assert_eq!(leg.status, Status::Routed);
        assert!(leg.stats.distance_m > 0.);
        if let Some(osm) = &pbf {
            let comparison = osm.route(a, b, &profile, &NoElevation);
            if comparison.status == Status::Routed {
                eprintln!(
                    "{region}: map minus OSM {:+.0} m",
                    leg.stats.distance_m - comparison.stats.distance_m
                );
            } else {
                eprintln!("{region}: no comparison route in this extract");
            }
        }
        matched = true;
    }
    if !matched {
        eprintln!("Skipped: no map covering the two opt-in test areas");
    }
}
