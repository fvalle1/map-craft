//! Source timestamps, generated IDs and destination-only attributes are not
//! source changes. Compare geometry at the precision the library can retain.
use geo::Coord;
use library::{Geometry, Item};

fn point(p: Coord) -> (i64, i64) {
    (
        (p.lat() * 1e7).round() as i64,
        (p.lon() * 1e7).round() as i64,
    )
}
fn height(v: Option<f64>) -> Option<f32> {
    v.map(|z| z as f32)
}
fn line(a: &[Coord], b: &[Coord]) -> bool {
    a.iter()
        .copied()
        .map(point)
        .eq(b.iter().copied().map(point))
}

pub fn same_content(a: &Item, b: &Item) -> bool {
    if a.name != b.name
        || a.notes != b.notes
        || a.symbol != b.symbol
        || a.activity != b.activity
        || a.color != b.color
        || a.extra != b.extra
    {
        return false;
    }
    match (&a.geometry, &b.geometry) {
        (
            Geometry::Waypoint {
                at: p,
                elevation: x,
            },
            Geometry::Waypoint {
                at: q,
                elevation: y,
            },
        ) => point(*p) == point(*q) && height(*x) == height(*y),
        (Geometry::Route { points: p, path: x }, Geometry::Route { points: q, path: y }) => {
            p.len() == q.len()
                && p.iter()
                    .zip(q)
                    .all(|(m, n)| m.shaping == n.shaping && point(m.at) == point(n.at))
                && line(x, y)
        }
        (Geometry::Track { segments: p }, Geometry::Track { segments: q }) => {
            p.len() == q.len()
                && p.iter().zip(q).all(|(m, n)| {
                    m.times == n.times
                        && line(&m.points, &n.points)
                        && m.elevation.iter().copied().map(height).eq(n
                            .elevation
                            .iter()
                            .copied()
                            .map(height))
                })
        }
        _ => false,
    }
}
