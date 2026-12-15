use geo::{Bounds, Coord};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! id_type {
    ($name:ident) => {
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
        )]
        pub struct $name(pub Uuid);
        impl $name {
            /// New time-ordered id.
            pub fn new() -> Self {
                Self(Uuid::now_v7())
            }
        }
        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
    };
}
id_type!(ItemId);
id_type!(FolderId);
id_type!(ListId);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Waypoint,
    Route,
    Track,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Waypoint => "waypoint",
            Kind::Route => "route",
            Kind::Track => "track",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "waypoint" => Some(Kind::Waypoint),
            "route" => Some(Kind::Route),
            "track" => Some(Kind::Track),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoutePoint {
    pub at: Coord,
    /// A shaping point bends the route without being announced as a stop.
    pub shaping: bool,
}

/// One track segment. `elevation` and `times` are either empty or one entry per point.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Segment {
    pub points: Vec<Coord>,
    pub elevation: Vec<Option<f64>>,
    pub times: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Geometry {
    Waypoint {
        at: Coord,
        elevation: Option<f64>,
    },
    Route {
        points: Vec<RoutePoint>,
        /// Cached computed path between the points; empty until routed.
        path: Vec<Coord>,
    },
    Track {
        segments: Vec<Segment>,
    },
}

impl Geometry {
    pub fn kind(&self) -> Kind {
        match self {
            Geometry::Waypoint { .. } => Kind::Waypoint,
            Geometry::Route { .. } => Kind::Route,
            Geometry::Track { .. } => Kind::Track,
        }
    }

    pub fn bounds(&self) -> Option<Bounds> {
        let mut it: Box<dyn Iterator<Item = Coord> + '_> = match self {
            Geometry::Waypoint { at, .. } => Box::new(std::iter::once(*at)),
            Geometry::Route { points, path } => {
                Box::new(points.iter().map(|p| p.at).chain(path.iter().copied()))
            }
            Geometry::Track { segments } => {
                Box::new(segments.iter().flat_map(|s| s.points.iter().copied()))
            }
        };
        let first = it.next()?;
        Some(it.fold(Bounds::new(first, first), |b, c| b.union(Bounds::new(c, c))))
    }
}

/// One sample at a track point, in bpm, rpm, degrees Celsius and watts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SensorSample {
    pub heart_rate: Option<f64>,
    pub cadence: Option<f64>,
    pub temperature: Option<f64>,
    pub power: Option<f64>,
}

/// A waypoint, route or track with everything the library stores about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: ItemId,
    pub name: String,
    pub notes: String,
    pub symbol: Option<String>,
    /// 0xRRGGBB
    pub color: Option<u32>,
    pub activity: Option<String>,
    /// Unix milliseconds, UTC.
    pub created_at: i64,
    pub modified_at: i64,
    pub trashed_at: Option<i64>,
    /// Data without a column of its own: links, address, legacy symbol name.
    pub extra: serde_json::Value,
    pub geometry: Geometry,
    /// Segment number to samples in point order. Absent for segments without readings.
    pub sensors: std::collections::BTreeMap<usize, Vec<SensorSample>>,
}

impl Item {
    pub fn new(name: impl Into<String>, geometry: Geometry, now_ms: i64) -> Self {
        Self {
            id: ItemId::new(),
            name: name.into(),
            notes: String::new(),
            symbol: None,
            color: None,
            activity: None,
            created_at: now_ms,
            modified_at: now_ms,
            trashed_at: None,
            extra: serde_json::Value::Object(Default::default()),
            geometry,
            sensors: Default::default(),
        }
    }
    pub fn kind(&self) -> Kind {
        self.geometry.kind()
    }
}

/// The columns needed for lists and filtering, without geometry.
#[derive(Clone, Debug)]
pub struct Summary {
    pub id: ItemId,
    pub kind: Kind,
    pub name: String,
    pub notes: String,
    pub symbol: Option<String>,
    pub activity: Option<String>,
    pub created_at: i64,
    pub modified_at: i64,
    pub bounds: Option<Bounds>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub id: FolderId,
    pub parent: Option<FolderId>,
    pub name: String,
    pub position: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub id: ListId,
    pub folder: Option<FolderId>,
    pub name: String,
    pub position: i64,
    /// Present for smart lists.
    pub rule: Option<crate::Rule>,
    pub note: String,
}
