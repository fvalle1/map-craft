#![forbid(unsafe_code)]
mod cycling;
use geo::Coord;
use osm::{Extract, Way};
use route::{
    Area, ElevationSource, Failure, Graph, Mode, NoElevation, Optimize, Plan, Profile, RoutePoint,
    Sac, Status,
};
use std::sync::Arc;

// Invented paths: a direct east-west trail with a middle point and a northern bypass.
fn c(y: f64, x: f64) -> Coord {
    Coord::new(y / 1000., x / 1000.).unwrap()
}
fn way(id: i64, nodes: &[i64], tags: &[(&str, &str)]) -> Way {
    let mut way = Way {
        id,
        nodes: nodes.to_vec(),
        tags: [("highway".into(), "path".into())].into(),
    };
    for &(k, v) in tags {
        way.tags.insert(k.into(), v.into());
    }
    way
}
fn trails(tags: &[(&str, &str)]) -> Extract {
    Extract {
        nodes: [
            (1, c(0., 0.)),
            (2, c(0., 5.)),
            (3, c(0., 10.)),
            (4, c(2., 5.)),
            (5, c(-2., 5.)),
        ]
        .into(),
        ways: vec![way(1, &[1, 2, 3], tags), way(2, &[1, 4, 3], &[])],
        ..Extract::default()
    }
}
fn walk(g: &Graph, p: &Profile) -> route::Leg {
    g.route(c(0., 0.), c(0., 10.), p, &NoElevation)
}
#[test]
fn lower_sac_never_shortens_the_shortest_route() {
    for scale in [
        "mountain_hiking",
        "demanding_mountain_hiking",
        "alpine_hiking",
        "demanding_alpine_hiking",
        "difficult_alpine_hiking",
    ] {
        let g = Graph::build(&trails(&[("sac_scale", scale)]));
        let mut p = Profile {
            optimize: Optimize::Distance,
            max_sac: Sac::T6,
            ..Profile::default()
        };
        let direct = walk(&g, &p);
        let mut last = direct.stats.distance_m;
        for grade in [Sac::T5, Sac::T4, Sac::T3, Sac::T2, Sac::T1] {
            p.max_sac = grade;
            let leg = walk(&g, &p);
            assert_eq!(leg.status, Status::Routed);
            assert!(leg.stats.distance_m >= last);
            last = leg.stats.distance_m;
        }
        assert!(last > direct.stats.distance_m);
    }
}
#[test]
fn avoids_features_and_respects_foot_override() {
    for tag in [
        ("via_ferrata_scale", "3"),
        ("glacier", "yes"),
        ("aerialway", "gondola"),
        ("route", "ferry"),
        ("trail_visibility", "horrible"),
        ("access", "private"),
        ("foot", "no"),
        ("seasonal", "yes"),
        ("access:conditional", "no @ (Nov-Apr)"),
    ] {
        let g = Graph::build(&trails(&[tag]));
        let p = Profile::default();
        assert!(walk(&g, &p).geometry.contains(&c(2., 5.)), "{tag:?}");
        let open = Profile {
            avoid: Default::default(),
            ..p
        };
        assert!(walk(&g, &open).geometry.contains(&c(0., 5.)));
    }
    let g = Graph::build(&trails(&[("access", "no"), ("foot", "yes")]));
    assert!(walk(&g, &Profile::default()).geometry.contains(&c(0., 5.)));
}
#[test]
fn motor_traffic_is_a_weight_and_closure_is_a_barrier() {
    let g = Graph::build(&trails(&[("highway", "primary")]));
    let mut p = Profile::default();
    let direct = walk(&g, &p);
    p.avoid.traffic = 1.;
    assert!(walk(&g, &p).stats.distance_m > direct.stats.distance_m);
    let g = Graph::build(&trails(&[("highway", "construction")]));
    p.avoid = Default::default();
    let leg = g.route(c(0., 1.), c(0., 9.), &p, &NoElevation);
    assert!(leg.geometry.contains(&c(2., 5.)));
    assert!(!leg.geometry.contains(&c(0., 5.)));
}
#[test]
fn snaps_inside_segments_and_clips_geometry() {
    let g = Graph::build(&trails(&[]));
    let p = Profile::default();
    let a = c(0.1, 2.);
    let b = c(0., 3.);
    let snap = g.snap(a, &p).unwrap();
    assert!(snap.distance(c(0., 2.)) < a.distance(c(0., 2.)));
    let leg = g.route(a, b, &p, &NoElevation);
    assert!(leg.stats.distance_m > 0. && leg.stats.distance_m < walk(&g, &p).stats.distance_m);
    assert_eq!(leg.geometry.first(), Some(&snap));
    assert!(!leg.geometry.contains(&c(0., 5.)));
    assert!(g.snap(c(10., 10.), &p).is_none());
}
#[test]
fn connects_only_at_shared_ids() {
    let mut data = trails(&[]);
    data.ways.pop();
    data.ways.push(way(3, &[5, 2], &[]));
    let p = Profile::default();
    let leg = Graph::build(&data).route(c(-2., 5.), c(0., 10.), &p, &NoElevation);
    assert!(leg.geometry.contains(&c(0., 5.)));
    data.nodes.insert(6, c(0., 5.));
    data.ways[1].nodes = vec![5, 6];
    let leg = Graph::build(&data).route(c(-2., 5.), c(0., 10.), &p, &NoElevation);
    assert_eq!(leg.status, Status::Failed(Failure::NoPath));
    data.nodes.remove(&2);
    assert_eq!(
        walk(&Graph::build(&data), &p).status,
        Status::Failed(Failure::NoPath)
    );
}

fn polygon() -> Area {
    Area::new(vec![c(-0.2, 2.), c(-0.2, 3.), c(0.2, 3.), c(0.2, 2.)]).unwrap()
}
#[test]
fn polygons_test_whole_segments_and_diagnose_disconnections() {
    let mut data = trails(&[]);
    let mut p = Profile {
        areas: vec![polygon()],
        ..Default::default()
    };
    let detour = walk(&Graph::build(&data), &p);
    assert!(detour.geometry.contains(&c(2., 5.)));
    assert!(
        detour
            .geometry
            .windows(2)
            .all(|pair| !polygon().blocks(pair[0], pair[1]))
    );
    data.ways.pop();
    let g = Graph::build(&data);
    let failed = walk(&g, &p);
    assert_eq!(failed.status, Status::Failed(Failure::Blocked));
    assert!(failed.geometry.is_empty());
    assert_eq!(
        g.route(c(0., 2.5), c(0., 5.), &p, &NoElevation).status,
        Status::Failed(Failure::Blocked)
    );
    assert_eq!(
        g.route(c(0., 4.), c(0., 5.), &p, &NoElevation).status,
        Status::Routed
    );
    assert_eq!(
        g.route(c(50., 50.), c(0., 5.), &p, &NoElevation).status,
        Status::Failed(Failure::NoPath)
    );
    p.areas[0].enabled = false;
    assert_eq!(walk(&g, &p).status, Status::Routed);
}

struct Hill;
impl ElevationSource for Hill {
    fn elevation_m(&self, p: Coord) -> Option<f64> {
        Some(if p == c(0., 5.) { 250. } else { 0. })
    }
}

#[test]
fn time_distance_and_ascent_choose_different_paths() {
    let g = Graph::build(&trails(&[]));
    let run = |p: &Profile| g.route(c(0., 0.), c(0., 10.), p, &Hill);
    let mut p = Profile::default();
    let fast = run(&p);
    p.optimize = Optimize::Distance;
    let short = run(&p);
    assert!(
        fast.stats.seconds < short.stats.seconds && fast.stats.distance_m > short.stats.distance_m
    );
    p.minimize_ascent = true;
    assert!(run(&p).stats.ascent_m < short.stats.ascent_m);
    p.pace *= 2.;
    assert!(run(&p).stats.seconds < fast.stats.seconds);
    assert!(walk(&g, &p).stats.flat_fallback_m > short.stats.flat_fallback_m);
}
#[test]
fn directional_tobler_and_structure_levelling_survive_splits() {
    for structure in ["bridge", "tunnel"] {
        let mut data = trails(&[]);
        data.ways.pop();
        data.ways.push(way(3, &[5, 2], &[]));
        let p = Profile::default();
        let g = Graph::build(&data);
        let up = g.route(c(0., 0.), c(0., 5.), &p, &Hill);
        let down = g.route(c(0., 5.), c(0., 0.), &p, &Hill);
        assert!(up.stats.seconds > down.stats.seconds);
        assert!(
            up.stats.ascent_m > down.stats.ascent_m && down.stats.descent_m > up.stats.descent_m
        );
        data.ways[0].tags.insert(structure.into(), "yes".into());
        let level = Graph::build(&data).route(c(0., 0.), c(0., 10.), &p, &Hill);
        assert_eq!(level.status, Status::Routed);
        assert!(
            level.stats.ascent_m < up.stats.ascent_m
                && level.stats.descent_m < down.stats.descent_m
        );
    }
}
#[test]
fn loops_and_local_shaping_edits() {
    let g = Graph::build(&trails(&[]));
    let p = Profile::default();
    let mut plan = Plan::new(&g, &p, &NoElevation).unwrap();
    for x in [0., 2., 8., 10., 0.] {
        plan.push(RoutePoint::via(c(0., x)), Mode::Routed).unwrap();
    }
    assert!(plan.push(RoutePoint::via(c(0., 0.)), Mode::Routed).is_err());
    plan.insert_shaping(1, c(0., 5.)).unwrap();
    let before = plan.legs().to_vec();
    let distance = plan.stats().distance_m;
    plan.move_point(2, c(2., 5.)).unwrap();
    for (i, (old, new)) in before.iter().zip(plan.legs()).enumerate() {
        assert_eq!(Arc::ptr_eq(old, new), !matches!(i, 1 | 2));
    }
    assert!(plan.stats().distance_m > distance);
    let line = plan.geometry().unwrap();
    assert_eq!(line.first(), line.last());
}
#[test]
fn explicit_straight_recovery_only() {
    let g = Graph::build(&trails(&[]));
    let p = Profile::default();
    let mut plan = Plan::new(&g, &p, &NoElevation).unwrap();
    for point in [c(0., 0.), c(0.1, 5.), c(20., 20.)] {
        plan.push(RoutePoint::via(point), Mode::Routed).unwrap();
    }
    assert!(plan.geometry().is_none());
    plan.set_mode(1, Mode::Straight).unwrap();
    assert_eq!(plan.legs()[1].status, Status::Straight);
    assert_eq!(
        plan.legs()[1].geometry.first(),
        plan.legs()[0].geometry.last()
    );
    assert!(plan.geometry().is_some());
}
#[test]
fn cache_roundtrip_and_hostile_inputs() {
    let g = Graph::build(&trails(&[
        ("tunnel", "yes"),
        ("sac_scale", "alpine_hiking"),
    ]));
    let mut bytes = Vec::new();
    g.save(&mut bytes).unwrap();
    let restored = Graph::load(&bytes).unwrap();
    for max_sac in [Sac::T1, Sac::T6] {
        let p = Profile {
            max_sac,
            ..Default::default()
        };
        assert_eq!(walk(&g, &p), walk(&restored, &p));
    }
    for i in 0..bytes.len() {
        assert!(Graph::load(&bytes[..i]).is_err());
        let mut corrupt = bytes.clone();
        corrupt[i] ^= 255;
        assert!(Graph::load(&corrupt).is_err());
        let checksum = adler2::adler32_slice(&corrupt[12..]);
        corrupt[8..12].copy_from_slice(&checksum.to_le_bytes());
        let _ = Graph::load(&corrupt);
        assert!(Graph::load(&vec![i as u8; i]).is_err());
    }
}

#[test]
fn regional_snap_index_preserves_nearest_trail_after_reload() {
    let mut data = Extract::default();
    for i in -120..120 {
        data.nodes.insert(i * 2, c(f64::from(i as i32), 0.));
        data.nodes.insert(i * 2 + 1, c(f64::from(i as i32), 10.));
        data.ways.push(way(i, &[i * 2, i * 2 + 1], &[]));
    }
    let g = Graph::build(&data);
    let mut bytes = Vec::new();
    g.save(&mut bytes).unwrap();
    let reloaded = Graph::load(&bytes).unwrap();
    for row in [-120., -60., 0., 30., 119.] {
        let goal = c(row, 4.);
        let click = c(row + 0.35, 4.);
        for graph in [&g, &reloaded] {
            let snapped = graph.snap(click, &Profile::default()).unwrap();
            assert!(goal.distance(snapped) < goal.distance(click));
        }
    }
}

#[test]
fn edit_track_preview_and_recalculate() {
    let g = Graph::build(&trails(&[]));
    let mut limited = Profile::default();
    limited.areas.push(polygon());
    let p = Profile::default();
    let track = [
        c(0., 0.),
        c(0., 1.),
        c(0., 5.),
        c(0., 5.),
        c(0., 7.),
        c(0., 10.),
    ];
    let mut plan = Plan::from_track(&g, &p, &NoElevation, &track, 3).unwrap();
    assert!(plan.points().len() < track.len());
    let original = plan.geometry().unwrap();
    assert_eq!(original.first(), track.first());
    assert_eq!(original.last(), track.last());
    plan.insert_shaping(0, c(2., 5.)).unwrap();
    assert_ne!(plan.geometry().unwrap(), original);
    plan.remove_shaping().unwrap();
    assert_eq!(plan.geometry().unwrap(), original);
    let tail = plan.split_at(1).unwrap();
    assert_eq!(
        plan.geometry().unwrap().last(),
        tail.geometry().unwrap().first()
    );
    plan.join(&tail, Mode::Routed).unwrap();
    assert_eq!(plan.geometry().unwrap(), original);
    plan.reverse();
    assert_eq!(plan.geometry().unwrap().first(), track.last());
    plan.recalculate(&limited).unwrap();
    assert!(plan.geometry().unwrap().contains(&c(2., 5.)));
}

mod map;
#[path = "../../../gmap/tests/it/fixture.rs"]
pub mod map_fixture;
