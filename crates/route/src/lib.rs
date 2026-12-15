#![forbid(unsafe_code)]
//! Offline walking, cycling and direct routes.
mod area;
mod bicycle;
mod graph;
mod profile;
pub use area::Area;
pub use graph::Graph;
pub use graph::map::MapReport;
pub use profile::{Activity, Avoid, Optimize, Profile, Sac};
mod plan;
mod search;
use geo::Coord;
pub use plan::{Mode, Plan, PointKind, RoutePoint};

pub use geo::ElevationSource;
pub struct NoElevation;
impl ElevationSource for NoElevation {
    fn elevation_m(&self, _: Coord) -> Option<f64> {
        None
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub distance_m: f64,
    pub unpaved_m: f64,
    pub ascent_m: f64,
    pub descent_m: f64,
    pub seconds: f64,
    /// Length for which at least one endpoint height was missing.
    pub flat_fallback_m: f64,
}
impl Stats {
    fn add(&mut self, other: Self) {
        self.distance_m += other.distance_m;
        self.unpaved_m += other.unpaved_m;
        self.ascent_m += other.ascent_m;
        self.descent_m += other.descent_m;
        self.seconds += other.seconds;
        self.flat_fallback_m += other.flat_fallback_m;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    NoPath,
    Blocked,
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}
impl Failure {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoPath => "no path near this point",
            Self::Blocked => "blocked by an avoid area",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Routed,
    Straight,
    Failed(Failure),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Leg {
    pub status: Status,
    pub geometry: Vec<Coord>,
    pub stats: Stats,
}
impl Leg {
    fn failed(reason: Failure) -> Self {
        Self {
            status: Status::Failed(reason),
            geometry: Vec::new(),
            stats: Stats::default(),
        }
    }
}
