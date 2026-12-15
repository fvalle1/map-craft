//! Build the same graph as the OSM reader, but use exact map coordinates
//! as node identities. Crossing segments do not by themselves imply a junction.
use super::{Attributes, Coord, Edge, Graph, HashMap, HashSet};
use crate::{Sac, bicycle::Bicycle, profile::UNKNOWN_MAP_TYPE};
use gmap::{Feature, Limits, MapSource, Rect};
use std::io;

type Vertex = (i32, i32);

/// Quality counts for this area, after merging duplicate overlays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MapReport {
    pub unknown_types: usize,
    pub unknown_grades: usize,
    pub unmatched_border_ends: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Road,
    Track,
    Path,
    Alpine,
    Steps,
    Ferry,
    Lift,
    Closed,
    Unknown,
}

// These are style conventions, not access permissions. Extended codes are
// product-specific. See img-format.md §§5,8 for the observed trail/road pair.
fn class(freizeit: bool, typ: u32) -> Class {
    use Class::*;
    match typ {
        0x11f07 if freizeit => Alpine,
        0x11f19 if freizeit => Road,
        0x01 | 0x09 | 0x14 => Closed,
        0x02..=0x08 | 0x0b..=0x0c => Road,
        0x0a => Track,
        0x16 => Path,
        0x0e => Steps,
        0x1a | 0x1b => Ferry,
        0x11 => Lift,
        _ => Unknown,
    }
}

fn grade(label: &str) -> Option<Sac> {
    label
        .as_bytes()
        .windows(4)
        .filter_map(|s| match s {
            [b'(', b'T', n @ b'1'..=b'6', b')'] => Sac::decode(n - b'0'),
            _ => None,
        })
        .max()
}

impl Class {
    fn attributes(self, explicit: Option<Sac>) -> Option<Attributes> {
        use Class::*;
        let (key, value) = match self {
            Road => ("highway", "road"),
            Track => ("highway", "track"),
            Path | Alpine | Unknown => ("highway", "path"),
            Steps => ("highway", "steps"),
            Ferry => ("route", "ferry"),
            Lift => ("aerialway", "cable_car"),
            Closed => return None,
        };
        let mut attrs = Attributes::from_tags(&[(key.into(), value.into())].into(), false)?;
        attrs.grade = explicit.unwrap_or(if self == Alpine { Sac::T2 } else { Sac::T1 });
        if !matches!(self, Road | Track | Path) || attrs.grade > Sac::T1 {
            attrs.bike = Bicycle::default();
        }
        if self == Unknown {
            attrs.flags |= UNKNOWN_MAP_TYPE;
        }
        Some(attrs)
    }
}

fn node((x, y): Vertex) -> i64 {
    (i64::from(x) << 32) | i64::from(y as u32)
}

fn border((x, y): (f64, f64), bounds: Rect) -> bool {
    y == bounds.south
        || y == bounds.north
        || [bounds.west, bounds.east]
            .into_iter()
            .any(|b| (x - b).rem_euclid(360.) == 0.)
}

struct Line {
    class: Class,
    grade: Option<Sac>,
    units: Vec<Vertex>,
    tile: usize,
}

impl Graph {
    /// Build only the detailed road lines in the requested area. Lengths are
    /// measured from every retained WGS84 shape point by the normal search.
    pub fn from_map(map: &MapSource, area: Rect) -> io::Result<(Self, MapReport)> {
        let lines = map
            .network_lines(area, Limits::default())
            .map_err(io::Error::other)?;
        let freizeit = map.name().to_ascii_lowercase().contains("freizeitkarte");
        let mut report = MapReport::default();
        let mut ways = Vec::new();
        let mut borders = HashSet::new();
        for mut feature in lines.items {
            for (x, _) in &mut feature.units {
                // Both representations of the antimeridian name the same node.
                *x = (*x + (1 << 23)).rem_euclid(1 << 24) - (1 << 23);
            }
            feature.units.dedup();
            if feature.units.len() < 2 {
                continue;
            }
            if feature.units.iter().cmp(feature.units.iter().rev()).is_gt() {
                feature.units.reverse();
            }
            if let Some(bounds) = map.tile_bounds(feature.tile) {
                for &vertex in feature
                    .units
                    .first()
                    .into_iter()
                    .chain(feature.units.last())
                {
                    if border(Feature::degrees(vertex), bounds) {
                        borders.insert((vertex, feature.tile));
                    }
                }
            }
            ways.push(Line {
                class: class(freizeit, feature.typ),
                grade: grade(feature.label.as_deref().unwrap_or_default()),
                units: feature.units,
                tile: feature.tile,
            });
        }
        // Stable ordering also makes exactly tied snaps deterministic. Keep
        // known classes and the steepest annotation regardless of draw order.
        ways.sort_by(|a, b| a.units.cmp(&b.units));
        ways.dedup_by(|other, kept| {
            if other.units != kept.units {
                return false;
            }
            kept.grade = kept.grade.max(other.grade);
            if kept.class == Class::Unknown || other.class == Class::Closed {
                kept.class = other.class;
            }
            true
        });
        let mut first_tile = HashMap::new();
        let mut junctions = HashSet::new();
        for way in &ways {
            for &v in &way.units {
                if let Some(previous) = first_tile.insert(v, way.tile) {
                    junctions.insert(v);
                    if previous != way.tile {
                        borders.remove(&(v, previous));
                        borders.remove(&(v, way.tile));
                    }
                }
            }
        }
        report.unmatched_border_ends = borders.len();

        let mut graph = Self::default();
        for way in ways {
            let Some(attrs) = way.class.attributes(way.grade) else {
                continue;
            };
            report.unknown_types += usize::from(way.class == Class::Unknown);
            report.unknown_grades += usize::from(way.grade.is_none());
            let mut start = 0;
            for (i, &v) in way.units.iter().enumerate().skip(1) {
                if i + 1 != way.units.len() && !junctions.contains(&v) {
                    continue;
                }
                let Some(segment) = way.units.get(start..=i) else {
                    continue;
                };
                let Some(&first) = segment.first() else {
                    continue;
                };
                let points = segment
                    .iter()
                    .map(|&v| {
                        let (lon, lat) = Feature::degrees(v);
                        Coord::new(lat, lon).ok_or_else(|| io::Error::other("Invalid map vertex"))
                    })
                    .collect::<io::Result<_>>()?;
                graph.add(Edge {
                    a: node(first),
                    b: node(v),
                    points,
                    attrs,
                    span: None,
                });
                start = i;
            }
        }
        Ok((graph.indexed(), report))
    }
}
