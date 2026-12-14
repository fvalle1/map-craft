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
