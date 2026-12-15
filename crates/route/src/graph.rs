use crate::{Profile, profile::Attributes};
use geo::{Bounds, Coord};
use osm::Extract;
use std::collections::{HashMap, HashSet};

mod cache;
mod index;
pub(crate) mod map;

#[derive(Clone, Copy)]
pub(crate) struct Span {
    pub start: Coord,
    pub end: Coord,
    pub offset: f64,
    pub length: f64,
}

pub(crate) struct Edge {
    pub a: i64,
    pub b: i64,
    pub points: Vec<Coord>,
    pub attrs: Attributes,
    pub span: Option<Span>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Snap {
    pub edge: usize,
    /// Index of the shape point plus a fractional segment offset.
    pub pos: f64,
    pub point: Coord,
}

#[derive(Default)]
pub struct Graph {
    pub(crate) edges: Vec<Edge>,
    pub(crate) adjacent: HashMap<i64, Vec<usize>>,
    index: Option<index::Index>,
}

impl Graph {
    /// Junction identity follows OSM node ids, including repeated ids in one way.
    pub fn build(data: &Extract) -> Self {
        let mut seen = HashSet::new();
        let mut junctions = HashSet::new();
        let ways: Vec<_> = data
            .ways
            .iter()
            .filter_map(|way| {
                let attrs = Attributes::from_tags(&way.tags, data.cycle_routes.contains(&way.id))?;
                for &id in &way.nodes {
                    if !seen.insert(id) || data.node_tags.contains_key(&id) {
                        junctions.insert(id);
                    }
                }
                Some((way, attrs))
            })
            .collect();
        let mut graph = Self::default();
        for (way, attrs) in ways {
            // A missing reference breaks the chain. Never bridge a gap at an extract boundary.
            for run in way.nodes.split(|id| !data.nodes.contains_key(id)) {
                let coords: Vec<_> = run
                    .iter()
                    .filter_map(|id| data.nodes.get(id).copied())
                    .collect();
                let (Some(&start), Some(&end)) = (coords.first(), coords.last()) else {
                    continue;
                };
                let mut span = attrs.level().then(|| Span {
                    start,
                    end,
                    offset: 0.,
                    length: length(&coords),
                });
                let mut from = 0;
                for (i, &id) in run.iter().enumerate().skip(1) {
                    if i + 1 != run.len() && !junctions.contains(&id) {
                        continue;
                    }
                    let (Some(&a), Some(points)) = (run.get(from), coords.get(from..=i)) else {
                        continue;
                    };
                    let mut edge_attrs = Some(attrs);
                    for node in [a, id] {
                        if let Some(tags) = data.node_tags.get(&node) {
                            edge_attrs = edge_attrs.and_then(|attr| attr.at_node(tags));
                        }
                    }
                    if let Some(attrs) = edge_attrs {
                        graph.add(Edge {
                            a,
                            b: id,
                            points: points.to_vec(),
                            attrs,
                            span,
                        });
                    }
                    if let Some(s) = &mut span {
                        s.offset += length(points)
                    }
                    from = i;
                }
            }
        }
        graph.indexed()
    }

    fn indexed(mut self) -> Self {
        let mut entries: Vec<_> = self
            .edges
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let (&first, rest) = e.points.split_first()?;
                let bounds = rest.iter().fold(Bounds::new(first, first), |b, &p| {
                    b.union(Bounds::new(p, p))
                });
                Some((i, bounds))
            })
            .collect();
        self.index = index::Index::build(&mut entries);
        self
    }

    fn add(&mut self, edge: Edge) {
        let index = self.edges.len();
        self.adjacent.entry(edge.a).or_default().push(index);
        if edge.a != edge.b {
            self.adjacent.entry(edge.b).or_default().push(index);
        }
        self.edges.push(edge);
    }
    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    /// Approximate retained graph memory, excluding allocator and hash-table
    /// overhead and temporary allocations during the build and route search.
    pub fn estimated_bytes(&self) -> usize {
        size_of::<Self>()
            + self.edges.capacity() * size_of::<Edge>()
            + self
                .edges
                .iter()
                .map(|e| e.points.capacity() * size_of::<Coord>())
                .sum::<usize>()
            + self.adjacent.capacity() * size_of::<(i64, Vec<usize>)>()
            + self
                .adjacent
                .values()
                .map(|v| v.capacity() * size_of::<usize>())
                .sum::<usize>()
            + self.index.as_ref().map_or(0, index::Index::heap_bytes)
    }

    pub fn snap(&self, p: Coord, profile: &Profile) -> Option<Coord> {
        if profile.activity == crate::Activity::Direct {
            return Some(p);
        }
        self.nearest(p, profile, true).map(|s| s.point)
    }
    pub(crate) fn nearest(&self, p: Coord, profile: &Profile, areas: bool) -> Option<Snap> {
        if !profile.valid() || (areas && profile.areas.iter().any(|a| a.blocks(p, p))) {
            return None;
        }
        let mut radius = profile.snap_radius_m;
        let mut best = None;
        let mut candidates = Vec::new();
        self.index.as_ref()?.candidates(p, radius, &mut candidates);
        candidates.sort_unstable();
        for edge in candidates {
            let e = self.edges.get(edge)?;
            if !e.attrs.permitted(profile) {
                continue;
            }
            for (i, (&a, &b)) in e.points.iter().zip(e.points.iter().skip(1)).enumerate() {
                if Bounds::new(a, b).lower_bound_m(p) > radius {
                    continue;
                }
                let (point, t) = p.project(a, b);
                let d = p.distance(point);
                if d <= radius && !(areas && profile.areas.iter().any(|a| a.blocks(p, point))) {
                    best = Some(Snap {
                        edge,
                        pos: i as f64 + t,
                        point,
                    });
                    radius = d;
                    if d == 0. {
                        return best;
                    }
                }
            }
        }
        best
    }
}
fn length(points: &[Coord]) -> f64 {
    points
        .iter()
        .zip(points.iter().skip(1))
        .map(|(&a, &b)| a.distance(b))
        .sum()
}
