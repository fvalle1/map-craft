use super::*;
use route::Activity::{Cycling, Direct, Mtb};

fn road(tags: &[(&str, &str)]) -> Graph {
    let mut data = trails(tags);
    data.ways.truncate(1);
    Graph::build(&data)
}

fn cached(g: &Graph) -> Graph {
    let mut bytes = Vec::new();
    g.save(&mut bytes).unwrap();
    let copy = Graph::load(&bytes).unwrap();
    bytes[..8].copy_from_slice(b"MCGRAPH1");
    assert!(Graph::load(&bytes).is_err());
    copy
}

#[test]
fn separate_access_for_bikes_and_walkers() {
    let mut bike = Cycling.profile();
    bike.avoid.private = false;
    for tags in [
        vec![("bicycle", "no")],
        vec![("bicycle", "dismount")],
        vec![("highway", "footway")],
        vec![("highway", "steps")],
        vec![("access", "private"), ("foot", "yes")],
        vec![("highway", "steps"), ("ramp", "yes"), ("bicycle", "no")],
    ] {
        let g = cached(&road(&tags));
        assert_eq!(walk(&g, &Profile::default()).status, Status::Routed);
        assert!(
            matches!(walk(&g, &bike).status, Status::Failed(_)),
            "{tags:?}"
        );
    }
    for tags in [
        vec![("highway", "steps"), ("ramp:bicycle", "yes")],
        vec![("highway", "footway"), ("bicycle", "designated")],
        vec![("access", "no"), ("bicycle", "yes")],
    ] {
        assert_eq!(walk(&road(&tags), &bike).status, Status::Routed);
    }
    let g = road(&[("highway", "cycleway")]);
    assert_eq!(walk(&g, &bike).status, Status::Routed);
    assert!(matches!(
        walk(&g, &Profile::default()).status,
        Status::Failed(_)
    ));
    let mut data = trails(&[]);
    data.ways.truncate(1);
    data.node_tags
        .insert(2, [("bicycle".into(), "no".into())].into());
    assert!(matches!(
        walk(&Graph::build(&data), &bike).status,
        Status::Failed(_)
    ));
}

#[test]
fn one_way_applies_to_partial_edges_and_respects_contraflow() {
    for (tags, forward, back) in [
        (vec![("oneway", "yes")], true, false),
        (vec![("oneway", "-1")], false, true),
        (
            vec![("oneway", "yes"), ("oneway:bicycle", "no")],
            true,
            true,
        ),
        (
            vec![("oneway", "yes"), ("cycleway", "opposite_lane")],
            true,
            true,
        ),
        (
            vec![("oneway", "no"), ("oneway:bicycle", "yes")],
            true,
            false,
        ),
    ] {
        let g = cached(&road(&tags));
        let ok = |x, y, p: &Profile| {
            g.route(c(0., x), c(0., y), p, &NoElevation).status == Status::Routed
        };
        for p in [Cycling.profile(), Mtb.profile()] {
            assert_eq!(ok(2., 8., &p), forward);
            assert_eq!(ok(8., 2., &p), back);
            assert_eq!(ok(10., 0., &p), back);
        }
        assert!(ok(8., 2., &Profile::default()));
    }
}

#[test]
fn prefers_infrastructure_and_signed_routes_and_obeys_surface_tolerance() {
    let p = Cycling.profile();
    let bypass = |d: &Extract, p: &Profile| {
        walk(&cached(&Graph::build(d)), p)
            .geometry
            .contains(&c(2., 5.))
    };
    let mut d = trails(&[("highway", "primary")]);
    d.ways[1] = way(2, &[1, 4, 3], &[("highway", "cycleway")]);
    assert!(bypass(&d, &p));
    d.ways[0] = way(1, &[1, 2, 3], &[("highway", "residential")]);
    d.ways[1] = way(2, &[1, 4, 3], &[("highway", "residential")]);
    assert!(!bypass(&d, &p));
    d.cycle_routes.insert(2);
    assert!(bypass(&d, &p));
    d.ways[1]
        .tags
        .insert("smoothness".into(), "very_bad".into());
    assert!(!bypass(&d, &p));
    d.ways[1].tags.remove("smoothness");
    d.ways[1].tags.insert("surface".into(), "gravel".into());
    let g = cached(&Graph::build(&d));
    let mut last = f64::INFINITY;
    for n in (0..=10).rev() {
        let mut profile = p.clone();
        profile.unpaved_tolerance = f64::from(n) / 10.;
        let leg = walk(&g, &profile);
        assert_eq!(leg.status, Status::Routed);
        assert!(leg.stats.unpaved_m <= last);
        last = leg.stats.unpaved_m;
        if n == 10 {
            assert!(last > 0.);
        }
    }
    assert_eq!(last, 0.);
    assert!(bypass(&d, &Mtb.profile()));
    d.ways[1].tags.insert("mtb:scale".into(), "3".into());
    assert!(!bypass(&d, &Mtb.profile()));
    assert!(bypass(
        &d,
        &Profile {
            max_mtb: 3,
            ..Mtb.profile()
        }
    ));
}

struct Slope(f64);
impl ElevationSource for Slope {
    fn elevation_m(&self, at: Coord) -> Option<f64> {
        Some(at.lon() * self.0)
    }
}

#[test]
fn cycling_time_is_directional_and_descent_is_capped() {
    let g = road(&[]);
    for activity in [Cycling, Mtb] {
        let duration = |rise| {
            g.route(c(0., 0.), c(0., 10.), &activity.profile(), &Slope(rise))
                .stats
                .seconds
        };
        assert!(duration(6000.) > duration(0.));
        assert!(duration(0.) > duration(-6000.));
        assert_eq!(duration(-50000.), duration(-80000.));
    }
    assert!(walk(&g, &Cycling.profile()).stats.seconds < walk(&g, &Mtb.profile()).stats.seconds);
}

#[test]
fn direct_crosses_disconnected_terrain_without_snapping_or_adding_controls() {
    struct Ridge;
    impl ElevationSource for Ridge {
        fn elevation_m(&self, p: Coord) -> Option<f64> {
            Some(100. - (p.lon() - 0.005).abs() * 20000.)
        }
    }
    let (a, b) = (c(0., 0.), c(0., 10.));
    for g in [
        Graph::default(),
        Graph::build(&trails(&[("access", "private")])),
    ] {
        let direct = g.route(a, b, &Direct.profile(), &Ridge);
        assert_eq!(direct.status, Status::Straight);
        assert_eq!(direct.geometry, [a, b]);
        assert_eq!(direct.stats.distance_m, a.distance(b));
        assert!(direct.stats.ascent_m > 90. && direct.stats.descent_m > 90.);
        assert!(
            direct.stats.seconds > g.route(a, b, &Direct.profile(), &NoElevation).stats.seconds
        );
    }
}
