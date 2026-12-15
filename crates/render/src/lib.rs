#![forbid(unsafe_code)]
//! Offline vector sources. The spatial query and drawing stages are independent.
mod paint;
mod product;
use geo::Coord;
use image::RgbaImage;
use rstar::{AABB, Envelope, RTree, RTreeObject};
use std::{fs::File, io, io::BufReader, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Land,
    Forest,
    Lake,
    Contour,
    Stream,
    Road,
    Trail,
    Point,
}
#[derive(Debug, Clone)]
pub struct Feature {
    pub kind: Kind,
    pub points: Vec<Coord>,
    pub label: String,
}
const HALF: f64 = std::f64::consts::PI * 6378137.;
fn world(c: Coord) -> [f64; 2] {
    let (x, y) = c.mercator();
    [(x + HALF) / (2. * HALF), (HALF - y) / (2. * HALF)]
}

impl RTreeObject for Feature {
    type Envelope = AABB<[f64; 2]>;
    fn envelope(&self) -> Self::Envelope {
        self.points.iter().fold(AABB::new_empty(), |a, p| {
            a.merged(&AABB::from_point(world(*p)))
        })
    }
}
#[derive(Clone, Copy)]
pub struct View {
    bounds: AABB<[f64; 2]>,
    z: u8,
    x: u32,
    y: u32,
}
impl View {
    fn new(z: u8, x: u32, y: u32) -> io::Result<Self> {
        if z > 22 || x >= 1 << z || y >= 1 << z {
            return Err(io::Error::other("Invalid map tile"));
        }
        let n = f64::from(1u32 << z);
        let edge = |i: u32, p: f64| (f64::from(i) + p) / n;
        let bounds =
            AABB::from_corners([edge(x, -0.5), edge(y, -0.5)], [edge(x, 1.5), edge(y, 1.5)]);
        Ok(Self { bounds, z, x, y })
    }
    fn pixel(self, c: Coord) -> (f32, f32) {
        let [x, y] = world(c);
        let scale = f64::from(1u32 << self.z);
        (
            ((x * scale - f64::from(self.x)) * 256.) as f32,
            ((y * scale - f64::from(self.y)) * 256.) as f32,
        )
    }
}
#[derive(Debug)]
enum Data {
    Product(Box<gmap::MapSource>),
    Index(RTree<Feature>),
}
#[derive(Debug)]
pub struct Map {
    data: Data,
    pub center: Coord,
    pub credit: String,
}
impl Map {
    /// Path of the installed base map when it has network data. Only the
    /// detailed line query can tell whether a given area is routable.
    pub fn network_path(&self) -> Option<&Path> {
        match &self.data {
            Data::Product(map)
                if map.path().extension()?.eq_ignore_ascii_case("gmap")
                    && map.has_network_files() =>
            {
                Some(map.path())
            }
            _ => None,
        }
    }

    pub fn from_features(features: Vec<Feature>, credit: String) -> io::Result<Self> {
        let index = RTree::bulk_load(
            features
                .into_iter()
                .filter(|f| !f.points.is_empty())
                .collect(),
        );
        let center = index
            .iter()
            .find_map(|f| f.points.first().copied())
            .ok_or_else(|| io::Error::other("No drawable features"))?;
        Ok(Self {
            data: Data::Index(index),
            center,
            credit,
        })
    }
    pub fn open(path: &Path) -> io::Result<Self> {
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("gmap") || s.eq_ignore_ascii_case("img"))
        {
            return product::open(path);
        }
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("pbf"))
        {
            return Err(io::Error::other(
                "Choose a .gmap folder, .img map or .osm.pbf walking network",
            ));
        }
        let extract = osm::read_pbf(BufReader::new(File::open(path)?))?;
        let features = extract
            .ways
            .into_iter()
            .filter_map(|w| {
                let kind = match w.tags.get("highway")?.as_str() {
                    "path" | "footway" | "bridleway" | "steps" | "track" => Kind::Trail,
                    _ => Kind::Road,
                };
                let points = w
                    .nodes
                    .iter()
                    .map(|n| extract.nodes.get(n).copied())
                    .collect::<Option<Vec<_>>>()?;
                Some(Feature {
                    kind,
                    points,
                    label: String::new(),
                })
            })
            .collect();
        Self::from_features(
            features,
            "Walking network only · © OpenStreetMap contributors".into(),
        )
    }
    pub fn features(&self, z: u8, x: u32, y: u32) -> io::Result<Vec<Feature>> {
        let view = View::new(z, x, y)?;
        match &self.data {
            Data::Product(map) => product::features(map, view),
            Data::Index(tree) => {
                let mut count = 0usize;
                tree.locate_in_envelope_intersecting(&view.bounds)
                    .map(|feature| {
                        count = count.saturating_add(feature.points.len());
                        if count > 500_000 {
                            return Err(io::Error::other("Too much detail, zoom in"));
                        }
                        Ok(feature.clone())
                    })
                    .collect()
            }
        }
    }
    pub fn tile(&self, z: u8, x: u32, y: u32) -> io::Result<RgbaImage> {
        let view = View::new(z, x, y)?;
        if let Data::Product(map) = &self.data {
            return product::tile(map, view);
        }
        let features = self.features(z, x, y)?;
        if features.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "No vector coverage here",
            ));
        }
        paint::draw(view, features)
    }
}
