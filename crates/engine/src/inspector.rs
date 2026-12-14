//! Property edits run in the engine's transaction, including multi-selection.
use crate::{Command, Error, Outcome};
use geo::Coord;
use library::{Geometry, Item, ItemId, Kind, Library};
use serde::Deserialize;
use std::collections::HashSet;

/// High-contrast map colours in RGB, from the project's visual identity.
pub const TRACK_COLORS: &[(&str, u32)] = &[
    ("Pine", 0x00695B),
    ("Blue", 0x225898),
    ("Violet", 0x733D96),
    ("Ochre", 0x9D4214),
    ("Red", 0xAB2C42),
    ("Slate", 0x374E5B),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Update {
    items: Vec<ItemId>,
    name: Option<String>,
    notes: Option<String>,
    activity: Option<String>,
    symbol: Option<String>,
    color: Option<u32>,
    location: Option<[f64; 2]>,
    elevation: Option<f64>,
    #[serde(default)]
    clear_elevation: bool,
    /// Optional zero-based segment and point indices for a track row.
    sample: Option<[usize; 2]>,
    #[serde(skip)]
    before: Vec<Item>,
}

fn invalid(reason: &str) -> Error {
    Error::BadArgs {
        id: "item.update".into(),
        reason: reason.into(),
    }
}

impl Update {
    fn update(&self, item: &mut Item) -> Result<(), Error> {
        if item.trashed_at.is_some() {
            return Err(invalid("Restore the item before editing it"));
        }
        if let Some(name) = &self.name {
            if name.trim().is_empty() || self.items.len() != 1 {
                return Err(invalid("Enter a name for one item"));
            }
            item.name = name.trim().to_owned();
        }
        if let Some(notes) = &self.notes {
            item.notes.clone_from(notes);
        }
        if let Some(activity) = &self.activity {
            item.activity = Some(activity.trim().to_owned()).filter(|s| !s.is_empty());
        }
        if let Some(symbol) = &self.symbol {
            if item.kind() != Kind::Waypoint {
                return Err(invalid("Only waypoints have symbols"));
            }
            item.symbol = Some(symbol.trim().to_owned()).filter(|s| !s.is_empty());
        }
        if let Some(rgb) = self.color {
            if item.kind() != Kind::Track || !TRACK_COLORS.iter().any(|(_, c)| *c == rgb) {
                return Err(invalid("Select tracks and a colour from the track palette"));
            }
            item.color = Some(rgb);
        }
        if self.location.is_none() && self.elevation.is_none() && !self.clear_elevation {
            return if self.sample.is_none() {
                Ok(())
            } else {
                Err(invalid("Enter a change for the selected point"))
            };
        }
        if self.items.len() != 1 {
            return Err(invalid("Edit one point at a time"));
        }
        let location = self
            .location
            .map(|[lat, lon]| {
                Coord::new(lat, lon).ok_or_else(|| invalid("Invalid latitude or longitude"))
            })
            .transpose()?;
        if self
            .elevation
            .is_some_and(|value| self.clear_elevation || !(value as f32).is_finite())
        {
            return Err(invalid("Invalid elevation"));
        }
        let set_height = self.elevation.is_some() || self.clear_elevation;
        match (&mut item.geometry, self.sample) {
            (Geometry::Waypoint { at, elevation }, None) => {
                if let Some(c) = location {
                    *at = c;
                }
                if set_height {
                    *elevation = self.elevation;
                }
            }
            (Geometry::Track { segments }, Some([segment, index])) => {
                let seg = segments
                    .get_mut(segment)
                    .ok_or_else(|| invalid("Unknown segment"))?;
                let point = seg
                    .points
                    .get_mut(index)
                    .ok_or_else(|| invalid("Unknown track point"))?;
                if let Some(c) = location {
                    *point = c;
                }
                if set_height {
                    seg.elevation.resize(seg.points.len(), None);
                    *seg.elevation
                        .get_mut(index)
                        .ok_or_else(|| invalid("Unknown track point"))? = self.elevation;
                    if seg.elevation.iter().all(Option::is_none) {
                        seg.elevation.clear();
                    }
                }
            }
            _ => return Err(invalid("Select a waypoint or a track point")),
        }
        Ok(())
    }
}

impl Command for Update {
    fn id(&self) -> &'static str {
        "item.update"
    }
    fn changed(&self) -> bool {
        !self.before.is_empty()
    }
    fn apply(&mut self, lib: &Library, now: i64) -> Result<Outcome, Error> {
        if self.items.is_empty() {
            return Err(invalid("Select at least one item"));
        }
        let mut before = Vec::new();
        let mut seen = HashSet::new();
        for &id in &self.items {
            if !seen.insert(id) {
                continue;
            }
            let original = lib.get_item(id)?;
            let mut item = original.clone();
            self.update(&mut item)?;
            if item != original {
                item.modified_at = now;
                lib.put_item(&item)?;
                before.push(original);
            }
        }
        let message = match before.len() {
            0 => "No changes".into(),
            1 => "Updated 1 item".into(),
            count => format!("Updated {count} items"),
        };
        self.before = before;
        Ok(Outcome {
            message,
            ..Default::default()
        })
    }

    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        for item in &self.before {
            lib.put_item(item)?;
        }
        Ok(())
    }
}

/// Keep imported link metadata intact and display links as inert text.
pub fn waypoint_links(item: &Item) -> Result<Vec<String>, Error> {
    let Some(xml) = item.extra.get("gpx").and_then(|v| v.as_str()) else {
        return Ok(Vec::new());
    };
    let mut doc = gpx::parse(xml.as_bytes()).map_err(|e| Error::Task(e.to_string()))?;
    Ok(doc
        .waypoints
        .pop()
        .into_iter()
        .flat_map(|p| p.links)
        .map(|l| l.href)
        .collect())
}

/// Distances and elevations in metres, durations in seconds, speeds in m/s.
/// Only successive samples in one segment can contribute a slope or speed.
#[derive(Default, Debug)]
pub struct TrackStats {
    pub distance: f64,
    pub ascent: f64,
    pub descent: f64,
    pub min_height: Option<f64>,
    pub max_height: Option<f64>,
    pub mean_height: Option<f64>,
    pub elapsed: f64,
    pub moving: f64,
    pub max_speed: Option<f64>,
    timed_distance: f64,
}

impl TrackStats {
    pub fn from_item(item: &Item) -> Option<Self> {
        let Geometry::Track { segments } = &item.geometry else {
            return None;
        };
        let mut stats = Self::default();
        let mut heights = 0.;
        let mut sum = 0.;
        for (part, seg) in segments.iter().enumerate() {
            let partial = item
                .extra
                .get("partial_times")
                .and_then(|v| v.get(part.to_string()));
            let time = |i: usize| {
                seg.times
                    .get(i)
                    .copied()
                    .or_else(|| partial?.get(i)?.as_i64())
            };
            let height = |i: usize| {
                seg.elevation
                    .get(i)
                    .copied()
                    .flatten()
                    .filter(|v| v.is_finite())
            };
            for (i, &point) in seg.points.iter().enumerate() {
                if let Some(h) = height(i) {
                    stats.min_height = Some(stats.min_height.map_or(h, |m| m.min(h)));
                    stats.max_height = Some(stats.max_height.map_or(h, |m| m.max(h)));
                    sum += h;
                    heights += 1.;
                }
                let Some(j) = i.checked_sub(1) else { continue };
                let Some(previous) = seg.points.get(j) else {
                    continue;
                };
                let distance = previous.distance(point);
                stats.distance += distance;
                if let (Some(a), Some(b)) = (height(j), height(i)) {
                    stats.ascent += (b - a).max(0.);
                    stats.descent += (a - b).max(0.);
                }
                if let (Some(a), Some(b)) = (time(j), time(i))
                    && b > a
                {
                    let seconds = (i128::from(b) - i128::from(a)) as f64 / 1000.;
                    let speed = distance / seconds;
                    stats.elapsed += seconds;
                    stats.timed_distance += distance;
                    if distance > 0. {
                        stats.moving += seconds;
                    }
                    stats.max_speed = Some(stats.max_speed.map_or(speed, |s| s.max(speed)));
                }
            }
        }
        if heights > 0. {
            stats.mean_height = Some(sum / heights);
        }
        Some(stats)
    }

    pub fn average_speed(&self) -> Option<f64> {
        (self.elapsed > 0.).then(|| self.timed_distance / self.elapsed)
    }

    pub fn moving_speed(&self) -> Option<f64> {
        (self.moving > 0.).then(|| self.timed_distance / self.moving)
    }
}
