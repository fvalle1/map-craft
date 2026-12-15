//! Bicycle access is independent of pedestrian access. Keep the two direction
//! bits separate so even a fractional traversal after snapping respects one-way tags.
use crate::profile::{active, value};
use crate::{Activity, Profile};
use osm::Tags;

const FORWARD: u16 = 1;
const BACKWARD: u16 = 2;
const BOTH: u16 = FORWARD | BACKWARD;
const INFRA: u16 = 4;
const SIGNED: u16 = 8;
const UNPAVED: u16 = 16;
const ROUGH: u16 = 32;
const BUSY: u16 = 64;
const RESTRICTED: u16 = 128;
const CYCLEWAY: u16 = 256;
const SCALE: u32 = 9;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Bicycle(pub u16);

fn access(t: &Tags) -> &str {
    ["bicycle", "vehicle", "access"]
        .into_iter()
        .find_map(|k| t.get(k).map(String::as_str))
        .unwrap_or("")
}
fn allowed(v: &str) -> bool {
    matches!(v, "yes" | "permissive" | "designated" | "official")
}
fn lanes(t: &Tags) -> impl Iterator<Item = &str> {
    [
        "cycleway",
        "cycleway:left",
        "cycleway:right",
        "cycleway:both",
    ]
    .into_iter()
    .filter_map(|k| t.get(k).map(String::as_str))
}

impl Bicycle {
    pub fn from_tags(t: &Tags, signed: bool) -> Self {
        let road = value(t, "highway");
        let explicit = allowed(value(t, "bicycle"));
        let ramp = match value(t, "ramp:bicycle") {
            "" => value(t, "ramp") == "yes",
            v => allowed(v),
        };
        let default = matches!(
            road,
            "cycleway"
                | "path"
                | "track"
                | "living_street"
                | "residential"
                | "service"
                | "unclassified"
                | "road"
                | "tertiary"
                | "secondary"
                | "primary"
                | "tertiary_link"
                | "secondary_link"
                | "primary_link"
        );
        if !(default || explicit || (road == "steps" && ramp))
            || (!access(t).is_empty() && !allowed(access(t)))
            || matches!(value(t, "smoothness"), "impassable")
            || active(t, "via_ferrata_scale")
            || value(t, "sport") == "climbing"
        {
            return Self(0);
        }
        let one = match value(t, "oneway:bicycle") {
            "" if lanes(t).any(|s| {
                matches!(
                    s,
                    "opposite" | "opposite_lane" | "opposite_track" | "opposite_share_busway"
                )
            }) || [
                "cycleway:left:oneway",
                "cycleway:right:oneway",
                "cycleway:both:oneway",
            ]
            .iter()
            .any(|k| value(t, k) == "no") =>
            {
                "no"
            }
            "" if value(t, "oneway").is_empty() && value(t, "junction") == "roundabout" => "yes",
            "" => value(t, "oneway"),
            v => v,
        };
        let mut flags = match one {
            "yes" | "1" | "true" => FORWARD,
            "-1" | "reverse" => BACKWARD,
            "" | "no" | "0" | "false" => BOTH,
            _ => return Self(0),
        };
        for (key, bit) in [("bicycle:forward", FORWARD), ("bicycle:backward", BACKWARD)] {
            if let Some(v) = t.get(key) {
                if allowed(v) {
                    flags |= bit
                } else {
                    flags &= !bit
                }
            }
        }
        if road == "cycleway" {
            flags |= CYCLEWAY;
        }
        if road == "cycleway"
            || lanes(t).any(|s| {
                matches!(
                    s,
                    "lane"
                        | "track"
                        | "opposite_lane"
                        | "opposite_track"
                        | "shared_lane"
                        | "share_busway"
                )
            })
        {
            flags |= INFRA;
        }
        if signed {
            flags |= SIGNED;
        }
        let surface = value(t, "surface");
        if !matches!(
            surface,
            "asphalt"
                | "paved"
                | "concrete"
                | "concrete:plates"
                | "concrete:lanes"
                | "paving_stones"
                | "sett"
                | "cobblestone"
        ) && (!surface.is_empty() || matches!(road, "path" | "track"))
        {
            flags |= UNPAVED;
        }
        if matches!(
            value(t, "smoothness"),
            "bad" | "very_bad" | "horrible" | "very_horrible"
        ) || matches!(
            surface,
            "mud"
                | "sand"
                | "rock"
                | "cobblestone"
                | "sett"
                | "ground"
                | "grass"
                | "earth"
                | "stone"
        ) {
            flags |= ROUGH;
        }
        if matches!(
            road,
            "primary" | "secondary" | "trunk" | "primary_link" | "secondary_link" | "trunk_link"
        ) {
            flags |= BUSY;
        }
        if active(t, "seasonal")
            || ["access:conditional", "bicycle:conditional"]
                .iter()
                .any(|key| active(t, key))
        {
            flags |= RESTRICTED;
        }
        let scale = value(t, "mtb:scale").trim_end_matches(['+', '-']);
        if !scale.is_empty() {
            let Ok(n @ 0..=6) = scale.parse::<u16>() else {
                return Self(0);
            };
            flags |= n << SCALE;
        }
        Self(flags)
    }

    pub fn valid(self) -> bool {
        self.0 >> SCALE <= 6
    }
    pub fn permits(self, p: &Profile) -> bool {
        self.0 & BOTH != 0
            && (self.0 & RESTRICTED == 0 || !p.avoid.seasonal)
            && self.0 >> SCALE
                <= match p.activity {
                    Activity::Mtb => u16::from(p.max_mtb),
                    _ => 0,
                }
    }
    pub fn direction(self, reverse: bool) -> bool {
        self.0 & if reverse { BACKWARD } else { FORWARD } != 0
    }
    pub fn at_node(&mut self, t: &Tags) {
        if (!access(t).is_empty() && !allowed(access(t)))
            || (!allowed(value(t, "bicycle"))
                && matches!(
                    value(t, "barrier"),
                    "wall" | "fence" | "stile" | "turnstile"
                ))
        {
            self.0 = 0;
        }
    }
    pub fn cycleway(self) -> bool {
        self.0 & CYCLEWAY != 0
    }
    pub fn unpaved(self) -> bool {
        self.0 & UNPAVED != 0
    }
    pub fn weight(self, p: &Profile) -> f64 {
        // Penalties only, so geodesic distance remains an admissible lower bound.
        let mut w = 1.0;
        if self.0 & INFRA == 0 {
            w += 0.35;
        }
        if self.0 & SIGNED == 0 {
            w += 0.18;
        }
        if self.0 & BUSY != 0 {
            w += 0.65;
        }
        if self.0 & ROUGH != 0 && p.activity == Activity::Cycling {
            w += 1.5;
        }
        w
    }
}
