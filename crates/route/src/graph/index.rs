//! Balanced bounding-volume tree. Only edge ids move during construction.
//! The index is derived, so cache files never supply tree pointers or depth.
use geo::{Bounds, Coord};

pub(super) struct Index {
    extent: Bounds,
    contents: Contents,
}

enum Contents {
    Leaf(Vec<usize>),
    Branch(Box<Index>, Box<Index>),
}
impl Index {
    pub(super) fn heap_bytes(&self) -> usize {
        match &self.contents {
            Contents::Leaf(edges) => edges.capacity() * size_of::<usize>(),
            Contents::Branch(a, b) => 2 * size_of::<Self>() + a.heap_bytes() + b.heap_bytes(),
        }
    }

    pub fn build(entries: &mut [(usize, Bounds)]) -> Option<Self> {
        let (_, first) = entries.first()?;
        let extent = entries.iter().fold(*first, |b, (_, e)| b.union(*e));
        let contents = if entries.len() <= 16 {
            Contents::Leaf(entries.iter().map(|(i, _)| *i).collect())
        } else {
            let latitude =
                extent.max().lat() - extent.min().lat() > extent.max().lon() - extent.min().lon();
            let center = |b: Bounds| {
                if latitude {
                    b.min().lat() + b.max().lat()
                } else {
                    b.min().lon() + b.max().lon()
                }
            };
            let mid = entries.len() / 2;
            entries.select_nth_unstable_by(mid, |(i, a), (j, b)| {
                center(*a).total_cmp(&center(*b)).then(i.cmp(j))
            });
            let (left, right) = entries.split_at_mut(mid);
            Contents::Branch(Box::new(Self::build(left)?), Box::new(Self::build(right)?))
        };
        Some(Self { extent, contents })
    }

    pub fn candidates(&self, p: Coord, radius: f64, ids: &mut Vec<usize>) {
        if self.extent.lower_bound_m(p) > radius {
            return;
        }
        match &self.contents {
            Contents::Leaf(edges) => ids.extend_from_slice(edges),
            Contents::Branch(a, b) => {
                a.candidates(p, radius, ids);
                b.candidates(p, radius, ids);
            }
        }
    }
}
