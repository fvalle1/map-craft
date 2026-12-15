#![forbid(unsafe_code)]
use geo::{Bounds, Coord};

#[test]
fn shortest_geodesic_crosses_date_line() {
    let a = Coord::new(45., 179.).unwrap();
    let b = Coord::new(45., -179.).unwrap();
    let c = Coord::new(45., 0.).unwrap();
    assert!(a.distance(b) < a.distance(c));
    assert!(a.bearing(b) < b.bearing(a));
    let (near, _) = Coord::new(46., 180.).unwrap().project(a, b);
    assert!(a.distance(near) < a.distance(b));
    assert!((a.distance(near) - b.distance(near)).abs() < 1e-6);
}

#[test]
fn valid_bounds_and_projection() {
    assert!(Coord::new(f64::NAN, 0.).is_none());
    assert!(Coord::new(91., 0.).is_none());
    let a = Coord::new(-35., 120.).unwrap();
    let b = Coord::new(45., -100.).unwrap();
    assert!(Bounds::new(a, b).contains(Coord::new(0., 0.).unwrap()));
    for point in [a, b] {
        let (x, y) = point.mercator();
        assert!(point.distance(Coord::from_mercator(x, y).unwrap()) < 1e-6);
    }
}

#[test]
fn direct_geodesic_matches_inverse_across_the_date_line() {
    let a = Coord::new(72.0, 179.0).unwrap();
    let b = Coord::new(71.1, -178.5).unwrap();
    let midpoint = a.at_distance(a.bearing(b), a.distance(b) / 2.).unwrap();
    assert!((a.distance(midpoint) - midpoint.distance(b)).abs() < 1e-6);
    let end = a.at_distance(a.bearing(b), a.distance(b)).unwrap();
    assert!(end.distance(b) < 1e-6);
    assert!(a.at_distance(f64::NAN, 1.).is_none());
    assert!(a.at_distance(0., -1.).is_none());
}
