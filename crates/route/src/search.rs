use crate::{
    Activity, ElevationSource, Failure, Graph, Leg, Optimize, Profile, Stats, Status,
    graph::{Edge, Snap},
};
use geo::Coord;
use std::{
    cmp::Ordering,
    collections::{BinaryHeap, HashMap},
};

impl Profile {
    // Flat and maximum speeds in km/h. The maximum is also the A* bound.
    fn speeds(&self) -> (f64, f64) {
        match self.activity {
            Activity::Cycling => (18., 45.),
            Activity::Mtb => (14., 35.),
            _ => (6., 6.),
        }
    }
    fn seconds(&self, distance: f64, grade: f64) -> f64 {
        let (flat, cap) = self.speeds();
        if !self.activity.cycling() {
            return distance / (flat / 3.6) * (3.5 * (grade + 0.05).abs()).exp() / self.pace;
        }
        // A 5% climb halves flat speed. Apply the downhill cap after pace.
        let speed = if grade >= 0. {
            flat / (1. + 20. * grade)
        } else {
            flat * (1. - 10. * grade)
        };
        distance * 3.6 / (speed * self.pace).min(cap)
    }
    fn max_mps(&self) -> f64 {
        let cap = self.speeds().1 / 3.6;
        if self.activity.cycling() {
            cap
        } else {
            cap * self.pace
        }
    }
}

fn sample(dem: &dyn ElevationSource, p: Coord) -> Option<f64> {
    dem.elevation_m(p).filter(|h| h.is_finite())
}

fn measure(
    points: &[Coord],
    edge: Option<(&Edge, f64, bool)>,
    dem: &dyn ElevationSource,
    profile: &Profile,
) -> Stats {
    let mut stats = Stats::default();
    let Some((&first, rest)) = points.split_first() else {
        return stats;
    };
    let span = edge.and_then(|(e, _, _)| e.span);
    let heights = span.and_then(|s| Some((sample(dem, s.start)?, sample(dem, s.end)?)));
    let height = |p, offset: f64| {
        if let Some(s) = span {
            let (a, b) = heights?;
            Some(if s.length > 0. {
                a + (b - a) * (offset / s.length).clamp(0., 1.)
            } else {
                a
            })
        } else {
            sample(dem, p)
        }
    };
    let reverse = edge.is_some_and(|(_, _, rev)| rev);
    let mut offset = edge.map_or(0., |(_, d, _)| d);
    if reverse && span.is_some() {
        offset += points
            .iter()
            .zip(rest)
            .map(|(&a, &b)| a.distance(b))
            .sum::<f64>();
    }
    let mut prev = first;
    let mut z = height(first, offset);
    for &p in rest {
        let d = prev.distance(p);
        if d <= 0. {
            continue;
        }
        offset += if reverse { -d } else { d };
        let next = height(p, offset);
        let rise = match (z, next) {
            (Some(a), Some(b)) => b - a,
            _ => {
                stats.flat_fallback_m += d;
                0.
            }
        };
        stats.distance_m += d;
        stats.ascent_m += rise.max(0.);
        stats.descent_m += (-rise).max(0.);
        stats.seconds += profile.seconds(d, rise / d);
        prev = p;
        z = next;
    }
    stats
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
enum Vertex {
    Start,
    Node(i64),
    End,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Cost {
    climb: f64,
    weighted: f64,
}
impl Eq for Cost {}
impl Ord for Cost {
    fn cmp(&self, other: &Self) -> Ordering {
        self.climb
            .total_cmp(&other.climb)
            .then_with(|| self.weighted.total_cmp(&other.weighted))
    }
}
impl PartialOrd for Cost {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

struct Best {
    cost: Cost,
    parent: Vertex,
    points: Vec<Coord>,
    stats: Stats,
}

impl Edge {
    fn endpoint(&self, index: usize, at_end: bool) -> Option<Snap> {
        let (point, pos) = if at_end {
            (self.points.last()?, self.points.len().checked_sub(1)?)
        } else {
            (self.points.first()?, 0)
        };
        Some(Snap {
            edge: index,
            pos: pos as f64,
            point: *point,
        })
    }

    fn section(&self, from: Snap, to: Snap) -> (Vec<Coord>, f64) {
        let mut points = vec![from.point];
        let mut offset = self.span.map_or(0., |s| s.offset);
        let mut prev = self.points.first().copied();
        for (i, &p) in self.points.iter().enumerate() {
            if i as f64 <= from.pos {
                if self.span.is_some()
                    && let Some(last) = prev
                {
                    offset += last.distance(p)
                }
                prev = Some(p);
            } else if (i as f64) < to.pos {
                points.push(p)
            } else {
                break;
            }
        }
        if self.span.is_some()
            && let Some(last) = prev
        {
            offset += last.distance(from.point)
        }
        if from.pos != to.pos {
            points.push(to.point)
        }
        (points, offset)
    }
}

impl Graph {
    pub fn route(&self, start: Coord, end: Coord, p: &Profile, dem: &dyn ElevationSource) -> Leg {
        if p.activity == Activity::Direct {
            return Self::straight(start, end, p, dem);
        }
        let find = |areas| {
            self.search(
                self.nearest(start, p, areas)?,
                self.nearest(end, p, areas)?,
                p,
                dem,
                areas,
            )
        };
        if let Some(leg) = find(true) {
            return leg;
        }
        if p.areas.iter().any(|a| a.enabled) && find(false).is_some() {
            Leg::failed(Failure::Blocked)
        } else {
            Leg::failed(Failure::NoPath)
        }
    }

    pub fn straight(start: Coord, end: Coord, p: &Profile, dem: &dyn ElevationSource) -> Leg {
        if !p.valid() {
            return Leg::failed(Failure::NoPath);
        }
        if p.activity != Activity::Direct && p.areas.iter().any(|a| a.blocks(start, end)) {
            return Leg::failed(Failure::Blocked);
        }
        let geometry = vec![start, end];
        let stats = if p.activity == Activity::Direct {
            // Sample terrain along the geodesic without adding any route points.
            let d = start.distance(end);
            let bearing = start.bearing(end);
            let count = (d / 50.).ceil().clamp(1., 16384.) as usize;
            let samples: Vec<_> = std::iter::once(start)
                .chain(
                    (1..count)
                        .filter_map(|i| start.at_distance(bearing, d * i as f64 / count as f64)),
                )
                .chain(std::iter::once(end))
                .collect();
            let mut stats = measure(&samples, None, dem, p);
            if stats.flat_fallback_m == stats.distance_m {
                stats.flat_fallback_m = d;
            }
            stats.distance_m = d;
            stats
        } else {
            measure(&geometry, None, dem, p)
        };
        Leg {
            status: Status::Straight,
            geometry,
            stats,
        }
    }

    fn search(
        &self,
        start: Snap,
        end: Snap,
        p: &Profile,
        dem: &dyn ElevationSource,
        areas: bool,
    ) -> Option<Leg> {
        use std::cmp::Reverse;
        let mut queue = BinaryHeap::new();
        let mut best = HashMap::new();
        queue.push(Reverse((Cost::default(), Vertex::Start, Cost::default())));
        let goal = self.edges.get(end.edge)?;
        while let Some(Reverse((_, v, cost))) = queue.pop() {
            if v == Vertex::End {
                let mut geometry = Vec::new();
                let mut stats = Stats::default();
                let mut current = v;
                while current != Vertex::Start {
                    let step = best.remove(&current)?;
                    let Best {
                        points,
                        stats: part,
                        parent,
                        ..
                    } = step;
                    stats.add(part);
                    geometry.extend(points.into_iter().rev());
                    current = parent;
                }
                geometry.reverse();
                geometry.dedup();
                return Some(Leg {
                    status: Status::Routed,
                    geometry,
                    stats,
                });
            }
            if best.get(&v).is_some_and(|b: &Best| b.cost < cost) {
                continue;
            }
            let mut visit = |from: Snap, to: Snap, next: Vertex| {
                let Some(e) = self.edges.get(from.edge) else {
                    return;
                };
                if !e.attrs.permitted(p) {
                    return;
                }
                let reverse = from.pos > to.pos;
                if p.activity.cycling() && from.pos != to.pos && !e.attrs.bike.direction(reverse) {
                    return;
                }
                let (mut points, offset) = if reverse {
                    e.section(to, from)
                } else {
                    e.section(from, to)
                };
                if areas
                    && p.areas.iter().any(|area| {
                        points
                            .iter()
                            .zip(points.iter().skip(1))
                            .any(|(&a, &b)| area.blocks(a, b))
                    })
                {
                    return;
                }
                if reverse {
                    points.reverse()
                }
                let mut stats = measure(&points, Some((e, offset, reverse)), dem, p);
                if e.attrs.bike.unpaved() {
                    stats.unpaved_m = stats.distance_m;
                }
                let (base, heuristic) = match p.optimize {
                    Optimize::Distance => (stats.distance_m, to.point.distance(end.point)),
                    Optimize::Time => (stats.seconds, to.point.distance(end.point) / p.max_mps()),
                };
                // Add a constant cost per unpaved metre, independent of edge speed
                // and traffic, so lowering tolerance cannot select more dirt.
                let penalty = if p.activity == Activity::Cycling {
                    let units = match p.optimize {
                        Optimize::Distance => 1.,
                        Optimize::Time => 3.6 / (p.speeds().0 * p.pace),
                    };
                    5. * (1. - p.unpaved_tolerance) * stats.unpaved_m * units
                } else {
                    0.
                };
                let g = Cost {
                    climb: cost.climb
                        + if p.minimize_ascent {
                            stats.ascent_m
                        } else {
                            0.
                        },
                    weighted: cost.weighted + base * e.attrs.weight(p) + penalty,
                };
                if !g.weighted.is_finite() || best.get(&next).is_some_and(|b| b.cost <= g) {
                    return;
                }
                best.insert(
                    next,
                    Best {
                        cost: g,
                        parent: v,
                        points,
                        stats,
                    },
                );
                queue.push(Reverse((
                    Cost {
                        weighted: g.weighted + heuristic,
                        ..g
                    },
                    next,
                    g,
                )));
            };
            match v {
                Vertex::Start => {
                    if start.edge == end.edge {
                        visit(start, end, Vertex::End)
                    }
                    let e = self.edges.get(start.edge)?;
                    visit(start, e.endpoint(start.edge, false)?, Vertex::Node(e.a));
                    visit(start, e.endpoint(start.edge, true)?, Vertex::Node(e.b));
                }
                Vertex::Node(id) => {
                    if goal.a == id {
                        visit(goal.endpoint(end.edge, false)?, end, Vertex::End)
                    }
                    if goal.b == id {
                        visit(goal.endpoint(end.edge, true)?, end, Vertex::End)
                    }
                    for &index in self.adjacent.get(&id)? {
                        let e = self.edges.get(index)?;
                        let reverse = id == e.b;
                        visit(
                            e.endpoint(index, reverse)?,
                            e.endpoint(index, !reverse)?,
                            Vertex::Node(if reverse { e.a } else { e.b }),
                        );
                    }
                }
                Vertex::End => return None,
            }
        }
        None
    }
}
