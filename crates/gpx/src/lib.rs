#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! GPX 1.0 and 1.1 reading, and GPX 1.1 writing, without losing extensions.
//!
//! Every `<extensions>` element is kept as an XML tree and written back unchanged. The
//! device extensions in `docs/spec/formats/gpx-extensions.md` are also read into typed
//! fields: route and track colour, via/shaping route points, the computed route path and
//! track-point sensor values. Colour and route-point roles are written back from the typed
//! fields, so editing them in the app updates the file; the others are read-only views.
//!
//! Standard GPX elements without a typed field (`magvar`, `fix`, `hdop`, metadata `author`,
//! `bounds`, …) are kept in `other` and written back in schema order. GPX 1.0 track-point
//! `course` and `speed`, which GPX 1.1 lacks, are moved into our own namespace.

mod ext;
mod read;
mod write;
mod xml;

pub use ext::{Color, NS_GPXX, NS_MC, NS_TPX1, NS_TPX2, NS_TRP};
pub use read::parse;
pub use read::{NS_GPX10, NS_GPX11};
pub use write::to_string;
pub use xml::{Element, Node};

use geo::Coord;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not valid XML: {0}")]
    Xml(String),
    #[error("not a GPX file: {0}")]
    NotGpx(String),
    #[error("invalid {what}: {detail}")]
    Invalid { what: &'static str, detail: String },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Link {
    pub href: String,
    pub text: Option<String>,
    /// MIME type, from the link's `type` child.
    pub mime: Option<String>,
}

/// Fields shared by waypoints, route points and track points.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub at: Coord,
    pub ele: Option<f64>,
    /// Unix milliseconds, UTC.
    pub time: Option<i64>,
    pub name: Option<String>,
    pub cmt: Option<String>,
    pub desc: Option<String>,
    pub src: Option<String>,
    pub sym: Option<String>,
    pub kind: Option<String>,
    pub links: Vec<Link>,
    /// Other standard GPX children (`magvar`, `geoidheight`, `fix`, `sat`, `hdop`, …).
    pub other: Vec<Element>,
    /// The children of `<extensions>`, as read.
    pub extensions: Vec<Element>,
}

impl Point {
    pub fn new(at: Coord) -> Self {
        Self {
            at,
            ele: None,
            time: None,
            name: None,
            cmt: None,
            desc: None,
            src: None,
            sym: None,
            kind: None,
            links: Vec::new(),
            other: Vec::new(),
            extensions: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    /// No role given in the file.
    #[default]
    Unspecified,
    /// A stop the device announces.
    Via,
    /// Bends the route without being announced.
    Shaping,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoutePoint {
    pub point: Point,
    pub role: Role,
    /// Computed path from this point towards the next, from `gpxx:rpt`. Read-only.
    pub path: Vec<Coord>,
}

/// Sensor values on a track point, from the track-point extension. Read-only: they are
/// written back only through the extension they came in, never invented.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sensors {
    pub heart_rate: Option<f64>,
    pub cadence: Option<f64>,
    pub air_temp: Option<f64>,
    pub water_temp: Option<f64>,
    pub depth: Option<f64>,
    /// Metres per second, from the v2 extension or a GPX 1.0 `speed`.
    pub speed: Option<f64>,
    /// Direction of travel in degrees, from the v2 extension or a GPX 1.0 `course`.
    pub course: Option<f64>,
    /// Bearing to the next point in degrees (v2 extension).
    pub bearing: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackPoint {
    pub point: Point,
    pub sensors: Sensors,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Segment {
    pub points: Vec<TrackPoint>,
    pub extensions: Vec<Element>,
}

/// Fields shared by routes and tracks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub name: Option<String>,
    pub cmt: Option<String>,
    pub desc: Option<String>,
    pub src: Option<String>,
    pub number: Option<u32>,
    pub kind: Option<String>,
    pub links: Vec<Link>,
    /// Exact colour if the file has ours, else the nearest named device colour.
    pub color: Option<Color>,
    pub extensions: Vec<Element>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Route {
    pub line: Line,
    pub points: Vec<RoutePoint>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub line: Line,
    pub segments: Vec<Segment>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metadata {
    pub name: Option<String>,
    pub desc: Option<String>,
    pub time: Option<i64>,
    pub links: Vec<Link>,
    /// Other standard GPX children (`author`, `copyright`, `keywords`, `bounds`).
    pub other: Vec<Element>,
    pub extensions: Vec<Element>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gpx {
    /// `1.0` or `1.1`, as read. Output is always 1.1.
    pub version: String,
    pub creator: Option<String>,
    pub metadata: Metadata,
    pub waypoints: Vec<Point>,
    pub routes: Vec<Route>,
    pub tracks: Vec<Track>,
    pub extensions: Vec<Element>,
}
