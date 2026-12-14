use super::*;
use dem::{Sample, Segment, Totals, ascent_descent, sample_profile};

#[test]
fn flat_hgt_profile_has_no_gain_or_loss() {
    let dir = Folder::new();
    dir.tile("N01E001.hgt", 1201, 1493, &[]);
    let points = [c(1.05, 1.04), c(1.07, 1.14), c(1.21, 1.17)];
    let spacing_m = 123.;
    let samples = sample_profile(&dir.dem(), &points, spacing_m, &[]).unwrap();
    assert!(samples.len() > points.len());
    assert_eq!(samples.first().unwrap().point, points[0]);
    assert_eq!(samples.last().unwrap().point, points[2]);
    assert!(samples.windows(2).all(|p| {
        let step = p[1].distance_m - p[0].distance_m;
        step > 0.
            && step <= spacing_m + 1e-6
            && (step - p[0].point.distance(p[1].point)).abs() < 1e-6
    }));
    assert_eq!(ascent_descent(&samples, 0.).unwrap(), Totals::default());
}

#[test]
fn ramp_gain_survives_threshold_larger_than_one_step() {
    let dir = Folder::new();
    let posts: Vec<_> = (0..=1200)
        .map(|row| (row, 600, 1200 - row as i16))
        .collect();
    dir.tile("N00E000.hgt", 1201, 0, &posts);
    let points = [c(0., 0.5), c(1., 0.5)];
    let samples = sample_profile(&dir.dem(), &points, 73., &[]).unwrap();
    let start = samples.first().unwrap().elevation_m.unwrap();
    let end = samples.last().unwrap().elevation_m.unwrap();
    assert!(end > start);
    let rise = ascent_descent(&samples, 3.).unwrap();
    assert!((rise.ascent_m - (end - start)).abs() < 1e-8);
    assert_eq!(rise.descent_m, 0.);
}

fn heights(values: &[Option<f64>]) -> Vec<Sample> {
    values
        .iter()
        .enumerate()
        .map(|(i, &elevation_m)| Sample {
            point: c(0., 0.),
            distance_m: i as f64,
            elevation_m,
        })
        .collect()
}

#[test]
fn threshold_never_adds_climb_and_gaps_are_not_bridged() {
    let noisy = heights(&[
        Some(0.),
        Some(2.),
        Some(1.),
        Some(3.),
        Some(2.),
        Some(5.),
        None,
        Some(500.),
        Some(499.),
        Some(500.),
    ]);
    let raw = ascent_descent(&noisy, 0.).unwrap();
    let smooth = ascent_descent(&noisy, 2.).unwrap();
    assert!(smooth.ascent_m < raw.ascent_m && smooth.descent_m < raw.descent_m);
    assert_eq!(
        smooth.ascent_m,
        noisy[5].elevation_m.unwrap() - noisy[0].elevation_m.unwrap()
    );
    for code in 0..4usize.pow(6) {
        let run = heights(
            &(0..6)
                .map(|i| Some(((code >> (2 * i)) & 3) as f64))
                .collect::<Vec<_>>(),
        );
        let mut previous = ascent_descent(&run, 0.).unwrap();
        for threshold in [1., 2., 3., 4.] {
            let next = ascent_descent(&run, threshold).unwrap();
            assert!(
                next.ascent_m <= previous.ascent_m && next.descent_m <= previous.descent_m,
                "{run:?} threshold {threshold}"
            );
            previous = next;
        }
    }
}

struct Valley;
impl ElevationSource for Valley {
    fn elevation_m(&self, p: Coord) -> Option<f64> {
        if p.lon() < 0. {
            None
        } else if p.lon() == 0. {
            Some(40.)
        } else if p.lon() == 2. {
            Some(100.)
        } else {
            Some(0.)
        }
    }
}

#[test]
fn contiguous_structures_are_levelled_by_distance_in_both_directions() {
    for flag in [Segment::Bridge, Segment::Tunnel] {
        let mut points = [c(0., 0.), c(0., 0.25), c(0., 2.)];
        for _ in 0..2 {
            let raw = sample_profile(&Valley, &points, 10_000., &[]).unwrap();
            let level = sample_profile(&Valley, &points, 10_000., &[flag, flag]).unwrap();
            let left = level.first().unwrap();
            let right = level.last().unwrap();
            for s in &level {
                let t = s.distance_m / right.distance_m;
                let target = (1. - t) * left.elevation_m.unwrap() + t * right.elevation_m.unwrap();
                assert!((s.elevation_m.unwrap() - target).abs() < 1e-8);
            }
            assert!(
                ascent_descent(&level, 0.).unwrap().ascent_m
                    < ascent_descent(&raw, 0.).unwrap().ascent_m
            );
            points.reverse();
        }
    }
}

#[test]
fn structures_stop_at_different_flags_and_handle_missing_anchors() {
    let points = [c(0., -1.), c(0., 0.), c(0., 0.5), c(0., 1.), c(0., 2.)];
    let flags = [
        Segment::Bridge,
        Segment::Bridge,
        Segment::Ground,
        Segment::Tunnel,
    ];
    let profile = sample_profile(&Valley, &points, 1e6, &flags).unwrap();
    assert!(profile[1].elevation_m.is_none());
    assert_eq!(profile[2].elevation_m, Valley.elevation_m(points[2]));
    assert_eq!(profile[3].elevation_m, Valley.elevation_m(points[3]));
    let change = sample_profile(
        &Valley,
        &points[1..],
        1e6,
        &[Segment::Bridge, Segment::Tunnel, Segment::Tunnel],
    )
    .unwrap();
    assert_eq!(change[1].elevation_m, Valley.elevation_m(points[2]));
    assert!(change[2].elevation_m.unwrap() > Valley.elevation_m(points[3]).unwrap());
}

#[test]
fn malformed_profile_requests_are_bounded() {
    let points = [c(0., 0.), c(0., 1.)];
    for spacing in [0., -1., f64::INFINITY, f64::NAN, f64::MIN_POSITIVE] {
        assert!(sample_profile(&Valley, &points, spacing, &[]).is_err());
    }
    for threshold in [-1., f64::INFINITY, f64::NAN] {
        assert!(ascent_descent(&[], threshold).is_err())
    }
    assert!(sample_profile(&Valley, &[], 1., &[]).unwrap().is_empty());
    assert!(sample_profile(&Valley, &points, 1., &[Segment::Ground; 2]).is_err());
    let repeated = sample_profile(&Valley, &[points[0]; 3], 1., &[Segment::Bridge; 2]).unwrap();
    assert_eq!(
        repeated,
        sample_profile(&Valley, &points[..1], 1., &[]).unwrap()
    );
}

#[test]
fn spacing_continues_across_vertices_and_the_date_line() {
    let points = [c(45., 179.99), c(45., 179.995), c(45., -179.99)];
    let spacing_m = points[0].distance(points[1]) * 1.5;
    let profile = sample_profile(&Valley, &points, spacing_m, &[]).unwrap();
    let grid: Vec<_> = profile
        .iter()
        .filter(|s| !points.contains(&s.point))
        .collect();
    assert!(grid.len() > 1);
    assert!(grid.iter().all(|s| s.point.lon().abs() > 179.));
    for (i, s) in grid.iter().enumerate() {
        assert!((s.distance_m - spacing_m * (i + 1) as f64).abs() < 1e-8);
    }
}
