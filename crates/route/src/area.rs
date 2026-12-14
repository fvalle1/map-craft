use geo::Coord;

#[derive(Clone, Debug)]
pub struct Area {
    vertices: Vec<Coord>,
    pub enabled: bool,
}
type XY = (f64, f64);
fn cross(a: XY, b: XY, c: XY) -> f64 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}
fn intersects(a: XY, b: XY, c: XY, d: XY) -> bool {
    let overlap = |a: f64, b: f64, c: f64, d: f64| a.min(b) <= c.max(d) && c.min(d) <= a.max(b);
    overlap(a.0, b.0, c.0, d.0)
        && overlap(a.1, b.1, c.1, d.1)
        && cross(a, b, c) * cross(a, b, d) <= 0.
        && cross(c, d, a) * cross(c, d, b) <= 0.
}

impl Area {
    /// A local polygon, implicitly closed. Boundary contact counts as entry.
    pub fn new(vertices: Vec<Coord>) -> Option<Self> {
        (vertices.len() >= 3).then_some(Self {
            vertices,
            enabled: true,
        })
    }

    pub fn blocks(&self, start: Coord, end: Coord) -> bool {
        if !self.enabled {
            return false;
        }
        let Some(&origin) = self.vertices.first() else {
            return false;
        };
        let xy = |p: Coord| (origin.delta_lon(p), p.lat());
        let a = xy(start);
        let b = (a.0 + start.delta_lon(end), end.lat());
        let mut inside = false;
        for (&p, &q) in self
            .vertices
            .iter()
            .zip(self.vertices.iter().cycle().skip(1))
        {
            let (c, d) = (xy(p), xy(q));
            if intersects(a, b, c, d) {
                return true;
            }
            if (c.1 > a.1) != (d.1 > a.1) && a.0 < c.0 + (d.0 - c.0) * (a.1 - c.1) / (d.1 - c.1) {
                inside = !inside
            }
        }
        inside
    }
}
