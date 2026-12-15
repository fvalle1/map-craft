#![forbid(unsafe_code)]
//! WGS84 positions in degrees, lengths in metres, initial bearings clockwise from north.
use geographiclib_rs::{DirectGeodesic, Geodesic, InverseGeodesic};
use std::sync::LazyLock;

mod coordinates;

static EARTH: LazyLock<Geodesic> = LazyLock::new(Geodesic::wgs84);
const R: f64 = 6_378_137.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coord {
    lat: f64,
    lon: f64,
}

/// A height in metres, or None where no elevation is available.
pub trait ElevationSource {
    fn elevation_m(&self, point: Coord) -> Option<f64>;
}

impl Coord {
    pub fn new(lat: f64, lon: f64) -> Option<Self> {
        ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon))
            .then_some(Self { lat, lon })
    }
    pub fn lat(self) -> f64 {
        self.lat
    }
    pub fn lon(self) -> f64 {
        self.lon
    }

    pub fn distance(self, to: Self) -> f64 {
        EARTH.inverse(self.lat, self.lon, to.lat, to.lon)
    }

    pub fn bearing(self, to: Self) -> f64 {
        let (_, azimuth, _, _): (f64, f64, f64, f64) =
            EARTH.inverse(self.lat, self.lon, to.lat, to.lon);
        azimuth.rem_euclid(360.0)
    }

    /// Follow the initial bearing clockwise from north on WGS84.
    pub fn at_distance(self, bearing_deg: f64, distance_m: f64) -> Option<Self> {
        if !bearing_deg.is_finite() || !distance_m.is_finite() || distance_m < 0. {
            return None;
        }
        let (lat, lon): (f64, f64) = EARTH.direct(self.lat, self.lon, bearing_deg, distance_m);
        Self::new(lat, lon)
    }

    pub fn mercator(self) -> (f64, f64) {
        let limit = std::f64::consts::PI.sinh().atan();
        (
            R * self.lon.to_radians(),
            R * self.lat.to_radians().clamp(-limit, limit).tan().asinh(),
        )
    }

    pub fn from_mercator(x: f64, y: f64) -> Option<Self> {
        if !y.is_finite() {
            return None;
        }
        Self::new(
            (y / R).sinh().atan().to_degrees(),
            (x / R).to_degrees().clamp(-180., 180.),
        )
        .filter(|_| x.abs() <= R * std::f64::consts::PI)
    }

    /// Signed shortest longitude displacement across the date line.
    pub fn delta_lon(self, to: Self) -> f64 {
        let d = to.lon - self.lon;
        if d > 180. {
            d - 360.
        } else if d < -180. {
            d + 360.
        } else {
            d
        }
    }

    /// Closest position on a short map segment in local equirectangular coordinates.
    pub fn project(self, a: Self, b: Self) -> (Self, f64) {
        let scale = self.lat.to_radians().cos();
        let dx = a.delta_lon(b) * scale;
        let dy = b.lat - a.lat;
        let len = dx * dx + dy * dy;
        if len == 0. || self == a {
            return (a, 0.);
        }
        if self == b {
            return (b, 1.);
        }
        let t = (a.delta_lon(self) * scale * dx + (self.lat - a.lat) * dy) / len;
        if t <= 0. {
            return (a, 0.);
        }
        if t >= 1. {
            return (b, 1.);
        }
        let lon = a.lon + a.delta_lon(b) * t;
        let lon = if lon > 180. {
            lon - 360.
        } else if lon < -180. {
            lon + 360.
        } else {
            lon
        };
        (
            Self {
                lat: a.lat + dy * t,
                lon,
            },
            t,
        )
    }
}

/// Non-wrapping WGS84 extent.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    min: Coord,
    max: Coord,
}

impl Bounds {
    pub fn new(a: Coord, b: Coord) -> Self {
        Self {
            min: Coord {
                lat: a.lat.min(b.lat),
                lon: a.lon.min(b.lon),
            },
            max: Coord {
                lat: a.lat.max(b.lat),
                lon: a.lon.max(b.lon),
            },
        }
    }
    pub fn min(self) -> Coord {
        self.min
    }
    pub fn max(self) -> Coord {
        self.max
    }
    pub fn contains(self, point: Coord) -> bool {
        (self.min.lat..=self.max.lat).contains(&point.lat)
            && (self.min.lon..=self.max.lon).contains(&point.lon)
    }

    pub fn union(self, other: Self) -> Self {
        Self::new(
            Self::new(self.min, other.min).min,
            Self::new(self.max, other.max).max,
        )
    }

    /// Conservative metric lower bound for short segments inside this box.
    /// Ignore longitude for boxes that may wrap across the date line.
    pub fn lower_bound_m(self, p: Coord) -> f64 {
        let dlat = (p.lat - p.lat.clamp(self.min.lat, self.max.lat)).abs();
        let dlon = if self.max.lon - self.min.lon > 180.
            || (self.min.lon..=self.max.lon).contains(&p.lon)
        {
            0.
        } else {
            p.delta_lon(self.min).abs().min(p.delta_lon(self.max).abs())
        };
        let max_lat = self.min.lat.abs().max(self.max.lat.abs()).max(p.lat.abs());
        // Meridian curvature radius exceeds 6,300 km. The second bound uses
        // the horizontal chord of a circle at the most polar latitude.
        6_300_000.
            * dlat
                .to_radians()
                .max(2. * max_lat.to_radians().cos() * (dlon.to_radians() / 2.).sin())
    }
}
