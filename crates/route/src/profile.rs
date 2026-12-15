use crate::Area;
use crate::bicycle::Bicycle;
use osm::Tags;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    Hiking,
    Walking,
    Alpine,
    Cycling,
    Mtb,
    Direct,
}

impl Activity {
    pub const ALL: [Self; 6] = [
        Self::Hiking,
        Self::Walking,
        Self::Alpine,
        Self::Cycling,
        Self::Mtb,
        Self::Direct,
    ];
    pub fn id(self) -> &'static str {
        match self {
            Self::Hiking => "hiking",
            Self::Walking => "walking",
            Self::Alpine => "alpine",
            Self::Cycling => "cycling",
            Self::Mtb => "mtb",
            Self::Direct => "direct",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Hiking => "Hiking",
            Self::Walking => "Walking",
            Self::Alpine => "Alpine",
            Self::Cycling => "Cycling (touring)",
            Self::Mtb => "Mountain bike",
            Self::Direct => "Direct",
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == id)
    }
    pub fn from_activity(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "bicycle" | "touring bicycle" => Some(Self::Cycling),
            "mountaineering" => Some(Self::Alpine),
            id => Self::ALL
                .into_iter()
                .find(|a| a.id() == id || a.label().eq_ignore_ascii_case(id)),
        }
    }
    pub fn cycling(self) -> bool {
        matches!(self, Self::Cycling | Self::Mtb)
    }
    pub fn failure(self, reason: crate::Failure) -> &'static str {
        match reason {
            crate::Failure::NoPath if self.cycling() => {
                "No cycling route between these points with these settings."
            }
            _ => reason.message(),
        }
    }
    pub fn model(self) -> &'static str {
        match self {
            Self::Cycling => "Touring speed",
            Self::Mtb => "MTB speed",
            _ => "Tobler",
        }
    }
    pub fn profile(self) -> Profile {
        Profile {
            activity: self,
            max_sac: if self == Self::Alpine {
                Sac::T4
            } else {
                Sac::T1
            },
            ..Profile::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Sac {
    T1 = 1,
    T2,
    T3,
    T4,
    T5,
    T6,
}
impl Sac {
    pub(crate) fn decode(n: u8) -> Option<Self> {
        match n {
            1 => Some(Self::T1),
            2 => Some(Self::T2),
            3 => Some(Self::T3),
            4 => Some(Self::T4),
            5 => Some(Self::T5),
            6 => Some(Self::T6),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Optimize {
    Time,
    Distance,
}

#[derive(Clone, Debug, Default)]
pub struct Avoid {
    pub climbing: bool,
    pub glaciers: bool,
    pub lifts: bool,
    pub ferries: bool,
    pub faint: bool,
    pub private: bool,
    pub seasonal: bool,
    /// From zero (indifferent) to one (strong avoidance).
    pub traffic: f64,
}

#[derive(Clone, Debug)]
pub struct Profile {
    pub activity: Activity,
    pub unpaved_tolerance: f64,
    pub max_mtb: u8,
    pub optimize: Optimize,
    pub minimize_ascent: bool,
    pub max_sac: Sac,
    pub avoid: Avoid,
    pub areas: Vec<Area>,
    pub pace: f64,
    pub snap_radius_m: f64,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            activity: Activity::Hiking,
            unpaved_tolerance: 0.5,
            max_mtb: 2,
            optimize: Optimize::Time,
            minimize_ascent: false,
            max_sac: Sac::T1,
            avoid: Avoid {
                climbing: true,
                glaciers: true,
                lifts: true,
                ferries: true,
                faint: true,
                private: true,
                seasonal: true,
                traffic: 0.,
            },
            areas: Vec::new(),
            pace: 1.,
            snap_radius_m: 200.,
        }
    }
}
impl Profile {
    pub(crate) fn valid(&self) -> bool {
        self.pace.is_finite()
            && (0.0..=1.0).contains(&self.unpaved_tolerance)
            && self.max_mtb <= 6
            && self.pace > 0.
            && self.snap_radius_m.is_finite()
            && self.snap_radius_m >= 0.
            && (0.0..=1.0).contains(&self.avoid.traffic)
    }
}

const CLIMB: u16 = 1;
const ICE: u16 = 2;
const LIFT: u16 = 4;
const FERRY: u16 = 8;
const FAINT: u16 = 16;
const PRIVATE: u16 = 32;
const SEASON: u16 = 64;
const TRAFFIC: u16 = 128;
const LEVEL: u16 = 256;
const NO_WALK: u16 = 512;
pub(crate) const UNKNOWN_MAP_TYPE: u16 = 1024;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Attributes {
    pub bike: Bicycle,
    pub grade: Sac,
    pub flags: u16,
}

pub(crate) fn value<'a>(tags: &'a Tags, key: &str) -> &'a str {
    tags.get(key).map_or("", String::as_str)
}
pub(crate) fn active(tags: &Tags, key: &str) -> bool {
    !matches!(value(tags, key), "" | "no" | "false" | "0")
}

impl Attributes {
    pub fn from_tags(t: &Tags, signed: bool) -> Option<Self> {
        let road = value(t, "highway");
        let lift = matches!(
            value(t, "aerialway"),
            "cable_car"
                | "gondola"
                | "chair_lift"
                | "mixed_lift"
                | "drag_lift"
                | "t-bar"
                | "j-bar"
                | "platter"
                | "rope_tow"
                | "magic_carpet"
        );
        let ferry = value(t, "route") == "ferry";
        let climb = active(t, "via_ferrata_scale")
            || road == "via_ferrata"
            || value(t, "sport") == "climbing";
        let foot = value(t, "foot");
        let explicit = matches!(foot, "yes" | "designated" | "permissive" | "official");
        if matches!(
            road,
            "closed" | "construction" | "proposed" | "abandoned" | "razed"
        ) || active(t, "closed")
            || value(t, "access") == "closed"
        {
            return None;
        }
        let bike = Bicycle::from_tags(t, signed);
        let walking = !matches!(foot, "closed" | "use_sidepath")
            && (lift
                || ferry
                || climb
                || explicit
                || matches!(
                    road,
                    "footway"
                        | "bridleway"
                        | "path"
                        | "steps"
                        | "track"
                        | "pedestrian"
                        | "living_street"
                        | "service"
                        | "residential"
                        | "unclassified"
                        | "road"
                        | "tertiary"
                        | "secondary"
                        | "primary"
                        | "tertiary_link"
                        | "secondary_link"
                        | "primary_link"
                        | "corridor"
                        | "platform"
                ));
        if !walking && bike.0 == 0 {
            return None;
        }
        let mut flags = if walking { 0 } else { NO_WALK };
        let access = if foot.is_empty() {
            value(t, "access")
        } else {
            foot
        };
        let seasonal = active(t, "seasonal")
            || ["foot:conditional", "access:conditional"].iter().any(|k| {
                value(t, k).split(';').any(|s| {
                    s.trim_start().starts_with("no") || s.trim_start().starts_with("private")
                })
            });
        let traffic = !matches!(
            road,
            "" | "path"
                | "steps"
                | "footway"
                | "pedestrian"
                | "bridleway"
                | "via_ferrata"
                | "corridor"
                | "platform"
        ) && value(t, "motor_vehicle") != "no"
            && value(t, "vehicle") != "no";
        for (flag, on) in [
            (CLIMB, climb),
            (
                ICE,
                active(t, "glacier") || value(t, "natural") == "glacier",
            ),
            (LIFT, lift),
            (FERRY, ferry),
            (
                FAINT,
                matches!(
                    value(t, "trail_visibility"),
                    "bad" | "horrible" | "very_bad" | "no"
                ),
            ),
            (
                PRIVATE,
                matches!(
                    access,
                    "private"
                        | "no"
                        | "customers"
                        | "permit"
                        | "agricultural"
                        | "forestry"
                        | "destination"
                ),
            ),
            (SEASON, seasonal),
            (TRAFFIC, traffic),
            (LEVEL, active(t, "bridge") || active(t, "tunnel")),
        ] {
            if on {
                flags |= flag
            }
        }
        let grade = match value(t, "sac_scale") {
            "mountain_hiking" => Sac::T2,
            "demanding_mountain_hiking" => Sac::T3,
            "alpine_hiking" => Sac::T4,
            "demanding_alpine_hiking" => Sac::T5,
            "difficult_alpine_hiking" => Sac::T6,
            _ => Sac::T1,
        };
        Some(Self { flags, grade, bike })
    }
    pub fn permitted(self, p: &Profile) -> bool {
        let a = &p.avoid;
        let cycling = p.activity.cycling();
        (if cycling {
            self.bike.permits(p)
        } else {
            self.flags & NO_WALK == 0 && self.grade <= p.max_sac
        }) && ![
            (CLIMB, a.climbing),
            (ICE, a.glaciers),
            (LIFT, a.lifts),
            (FERRY, a.ferries),
            (FAINT, a.faint),
            (PRIVATE, !cycling && a.private),
            (SEASON, !cycling && a.seasonal),
        ]
        .iter()
        .any(|(flag, avoid)| *avoid && self.flags & flag != 0)
    }
    pub fn level(self) -> bool {
        self.flags & LEVEL != 0
    }
    pub fn weight(self, p: &Profile) -> f64 {
        let base = if p.activity.cycling() {
            self.bike.weight(p)
        } else if self.flags & UNKNOWN_MAP_TYPE != 0 {
            3.
        } else {
            1.
        };
        if self.flags & TRAFFIC != 0 && !(p.activity.cycling() && self.bike.cycleway()) {
            base + 9. * p.avoid.traffic
        } else {
            base
        }
    }
    pub fn valid(self) -> bool {
        self.flags < UNKNOWN_MAP_TYPE * 2 && self.bike.valid()
    }
}

impl Attributes {
    pub fn at_node(mut self, t: &Tags) -> Option<Self> {
        let foot = value(t, "foot");
        if active(t, "closed") || value(t, "access") == "closed" {
            return None;
        }
        if foot == "closed" {
            self.flags |= NO_WALK;
        }
        self.bike.at_node(t);
        if self.flags & NO_WALK != 0 && self.bike.0 == 0 {
            return None;
        }
        if matches!(foot, "no" | "private")
            || (foot.is_empty()
                && (matches!(value(t, "access"), "no" | "private")
                    || matches!(value(t, "barrier"), "wall" | "fence")))
        {
            self.flags |= PRIVATE;
        }
        Some(self)
    }
}
