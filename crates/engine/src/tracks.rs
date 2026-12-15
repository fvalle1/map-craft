//! Track-only edits use complete GPX points as the unit of movement. This
//! keeps sparse attributes, sensors and unknown XML attached to their samples.
use crate::{CancelToken, Command, Error, Outcome, exchange::convert};
use gpx::{Gpx, Track};
use library::{Geometry, Item, ItemId, Kind, Library, ListId, RoutePoint};
use serde::Deserialize;
use serde_json::{Value, json};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
enum Edit {
    #[serde(rename = "item.reverse")]
    Reverse { item: ItemId },
    #[serde(rename = "item.join")]
    Join { items: Vec<ItemId> },
    #[serde(rename = "item.split")]
    Split { item: ItemId, point: usize },
    #[serde(rename = "track.trim")]
    Trim {
        item: ItemId,
        start: usize,
        end: usize,
        #[serde(default)]
        copy: bool,
    },
    #[serde(rename = "track.simplify")]
    Simplify { item: ItemId, max_points: usize },
}

pub(super) fn build(id: &'static str, args: Value) -> Result<Box<dyn Command>, Error> {
    let edit = serde_json::from_value(json!({(id):args})).map_err(|e| Error::BadArgs {
        id: id.into(),
        reason: e.to_string(),
    })?;
    Ok(Box::new(TrackEdit {
        id,
        edit,
        change: None,
    }))
}

struct TrackEdit {
    id: &'static str,
    edit: Edit,
    change: Option<Change>,
}

#[derive(Default)]
struct Change {
    before: Option<Item>,
    after: Vec<Item>,
    lists: Vec<ListId>,
    outcome: Outcome,
}

impl Command for TrackEdit {
    fn id(&self) -> &'static str {
        self.id
    }
    fn changed(&self) -> bool {
        self.change.as_ref().is_some_and(|c| !c.after.is_empty())
    }
    fn apply(&mut self, lib: &Library, now: i64) -> Result<Outcome, Error> {
        if self.change.is_none() {
            self.change = Some(self.prepare(lib, now)?);
        }
        let change = self.change.as_ref().ok_or(Error::NothingToRedo)?;
        for item in &change.after {
            lib.put_item(item)?;
            if change.before.as_ref().is_none_or(|old| old.id != item.id) {
                for &list in &change.lists {
                    lib.add_to_list(list, &[item.id])?;
                }
            }
        }
        Ok(change.outcome.clone())
    }
    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        let change = self.change.as_ref().ok_or(Error::NothingToUndo)?;
        for item in &change.after {
            if let Some(old) = change.before.as_ref().filter(|old| old.id == item.id) {
                lib.put_item(old)?;
            } else {
                lib.delete_item(item.id)?;
            }
        }
        Ok(())
    }
}

fn as_track(item: &Item) -> Result<Track, Error> {
    if item.kind() != Kind::Track || item.trashed_at.is_some() {
        return Err(Error::Task("Choose a track outside Trash".into()));
    }
    let mut doc = Gpx::default();
    convert::append(&mut doc, item.clone())?;
    doc.tracks
        .pop()
        .ok_or_else(|| Error::Task("Missing track".into()))
}

pub(super) fn point_count(track: &Track) -> usize {
    track.segments.iter().map(|s| s.points.len()).sum()
}

impl TrackEdit {
    fn prepare(&self, lib: &Library, now: i64) -> Result<Change, Error> {
        let invalid = |reason: &str| Error::BadArgs {
            id: self.id.into(),
            reason: reason.into(),
        };
        let id = match &self.edit {
            Edit::Join { items } => {
                if items.len() < 2 || items.iter().collect::<HashSet<_>>().len() != items.len() {
                    return Err(invalid("Choose at least two different tracks"));
                }
                *items.first().ok_or_else(|| invalid("Choose tracks"))?
            }
            Edit::Trim { item, .. }
            | Edit::Split { item, .. }
            | Edit::Reverse { item }
            | Edit::Simplify { item, .. } => *item,
        };
        let source = lib.get_item(id)?;
        if let Edit::Split { point, .. } = self.edit
            && let Geometry::Route { points, path } = &source.geometry
            && source.trashed_at.is_none()
        {
            let count = if path.is_empty() {
                points.len()
            } else {
                path.len()
            };
            if point == 0 || point >= count.saturating_sub(1) {
                return Err(invalid("Choose an interior point to split the route"));
            }
            return split_route(lib, source, point, now);
        }
        let mut track = as_track(&source)?;
        let count = point_count(&track);
        if count < 2 {
            return Err(invalid("The track needs at least two points"));
        }
        let mut keep_xml = source.extra.get("gpx").is_some();
        let mut second = None;
        let mut copy_name = None;
        let mut change = Change::default();
        let message = match &self.edit {
            Edit::Reverse { .. } => {
                track.segments.reverse();
                for s in &mut track.segments {
                    s.points.reverse();
                }
                "Reversed track".into()
            }
            Edit::Join { items } => {
                for &other in items.iter().skip(1) {
                    let item = lib.get_item(other)?;
                    let other = as_track(&item)?;
                    if point_count(&other) == 0 {
                        return Err(invalid("Cannot join an empty track"));
                    }
                    keep_xml |= item.extra.get("gpx").is_some();
                    track.segments.extend(other.segments);
                }
                copy_name = Some(format!("{} · Joined", source.name));
                format!("Joined {} tracks into a new track", items.len())
            }
            Edit::Split { point, .. } => {
                if *point == 0 || *point >= count - 1 {
                    return Err(invalid("Choose an interior point to split the track"));
                }
                let mut tail = track.clone();
                retain_range(&mut tail, *point, count - 1);
                retain_range(&mut track, 0, *point);
                second = Some(tail);
                "Split track into two".into()
            }
            Edit::Trim {
                start, end, copy, ..
            } => {
                if start >= end || *end >= count {
                    return Err(invalid(
                        "Choose a range of at least two points within the track",
                    ));
                }
                if *copy {
                    copy_name = Some(format!("{} · Selection", source.name));
                } else if *start == 0 && *end == count - 1 {
                    change.outcome.message = "The selected range covers the entire track".into();
                    return Ok(change);
                }
                retain_range(&mut track, *start, *end);
                if *copy {
                    "Created track from range".into()
                } else {
                    "Trimmed track".into()
                }
            }
            Edit::Simplify { max_points, .. } => {
                if *max_points >= count {
                    change.outcome.message = format!("Track already has {count} points");
                    return Ok(change);
                }
                simplify(&mut track, *max_points)
                    .ok_or_else(|| invalid("The point limit must keep each segment's endpoints"))?;
                format!("Simplified track from {count} to {max_points} points")
            }
        };
        change.outcome.message = message;
        change.lists = lib.memberships(id)?.into_iter().map(|m| m.list).collect();
        let mut add = |track: Track, name: Option<String>| -> Result<(), Error> {
            let mut item = source.clone();
            if let Some(name) = name {
                item.id = ItemId::new();
                item.name = name;
                item.created_at = now;
                change.outcome.created.push(item.id.0.to_string());
            } else {
                change.before = Some(source.clone());
            }
            item.modified_at = now;
            let converted = convert::track_item(track, now, &CancelToken::default(), keep_xml)?;
            item.geometry = converted.geometry;
            item.sensors = converted.sensors;
            let fields = item
                .extra
                .as_object_mut()
                .ok_or_else(|| invalid("Invalid track metadata"))?;
            for key in ["partial_times", "gpx"] {
                fields.remove(key);
                if let Some(value) = converted.extra.get(key) {
                    fields.insert(key.into(), value.clone());
                }
            }
            change.after.push(item);
            Ok(())
        };
        add(track, copy_name)?;
        if let Some(tail) = second {
            add(tail, Some(format!("{} · Part 2", source.name)))?;
        }
        Ok(change)
    }
}

/// Zero-based inclusive point indices across segments, preserving breaks.
fn retain_range(track: &mut Track, start: usize, end: usize) {
    let mut index = 0;
    track.segments.retain_mut(|s| {
        s.points.retain(|_| {
            let keep = (start..=end).contains(&index);
            index += 1;
            keep
        });
        !s.points.is_empty()
    });
}

/// Remove the smallest detours first. A heap entry remembers its two
/// neighbours, so stale scores can be discarded after an adjacent removal.
/// Endpoints never enter the heap. Memory is linear and work is O(n log n).
pub(super) fn simplify(track: &mut Track, limit: usize) -> Option<()> {
    let count = point_count(track);
    let minimum: usize = track.segments.iter().map(|s| s.points.len().min(2)).sum();
    if limit < minimum {
        return None;
    }
    let mut links = vec![None; count];
    let mut coords = Vec::with_capacity(count);
    for s in &track.segments {
        let start = coords.len();
        coords.extend(s.points.iter().map(|p| p.point.at));
        for i in start + 1..coords.len().saturating_sub(1) {
            *links.get_mut(i)? = Some((i - 1, i + 1));
        }
    }
    let score = |i: usize, (left, right): (usize, usize)| {
        let a = *coords.get(left)?;
        let b = *coords.get(i)?;
        let c = *coords.get(right)?;
        let extra = (a.distance(b) + b.distance(c) - a.distance(c)).max(0.);
        Some(Reverse((extra.to_bits(), i, left, right)))
    };
    let mut heap = BinaryHeap::new();
    for (i, pair) in links.iter().enumerate() {
        if let Some(pair) = pair {
            heap.push(score(i, *pair)?);
        }
    }
    let mut keep = vec![true; count];
    let mut remaining = count;
    while remaining > limit {
        let Reverse((_, i, left, right)) = heap.pop()?;
        if *links.get(i)? != Some((left, right)) {
            continue;
        }
        *links.get_mut(i)? = None;
        *keep.get_mut(i)? = false;
        remaining -= 1;
        if let Some(pair) = links.get_mut(left)? {
            pair.1 = right;
            heap.push(score(left, *pair)?);
        }
        if let Some(pair) = links.get_mut(right)? {
            pair.0 = left;
            heap.push(score(right, *pair)?);
        }
    }
    let mut keep = keep.into_iter();
    for segment in &mut track.segments {
        segment.points.retain(|_| keep.next() == Some(true));
    }
    Some(())
}

fn split_route(lib: &Library, source: Item, index: usize, now: i64) -> Result<Change, Error> {
    let Geometry::Route { points, path } = &source.geometry else {
        return Err(Error::Task("Choose a route".into()));
    };
    let point_sources = points
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, point)| (Some(i), point));
    let (mut leading, mut trailing): (Vec<_>, Vec<_>) = if path.is_empty() {
        (
            point_sources.clone().take(index).collect(),
            point_sources.clone().skip(index + 1).collect(),
        )
    } else {
        // Match route controls against the remaining line in travel order. A
        // snapped stop may lie off the stored line, so fall back to proximity.
        let mut cursor = 0;
        point_sources.clone().partition(|(_, control)| {
            if let Some(after) = path.get(cursor..) {
                cursor += after
                    .iter()
                    .position(|&at| at == control.at)
                    .or_else(|| {
                        after
                            .iter()
                            .enumerate()
                            .min_by(|(_, a), (_, b)| {
                                a.distance(control.at).total_cmp(&b.distance(control.at))
                            })
                            .map(|(i, _)| i)
                    })
                    .unwrap_or_default();
            }
            cursor <= index
        })
    };
    let at = if path.is_empty() {
        points.get(index).map(|p| p.at)
    } else {
        path.get(index).copied()
    }
    .ok_or_else(|| Error::Task("Invalid route split point".into()))?;
    let original_control = if path.is_empty() {
        Some(index)
    } else if leading.last().is_some_and(|(_, p)| p.at == at) {
        leading.pop().and_then(|(i, _)| i)
    } else {
        None
    };
    let boundary = (original_control, RoutePoint { at, shaping: false });
    leading.push(boundary);
    trailing.insert(0, boundary);
    // Older route records may omit controls for one or both path endpoints.
    if leading.iter().filter(|(_, p)| !p.shaping).count() < 2
        && let Some(&start) = path.first()
    {
        leading.insert(
            0,
            (
                None,
                RoutePoint {
                    at: start,
                    shaping: false,
                },
            ),
        );
    }
    if trailing.iter().filter(|(_, p)| !p.shaping).count() < 2
        && let Some(&end) = path.last()
    {
        trailing.push((
            None,
            RoutePoint {
                at: end,
                shaping: false,
            },
        ));
    }

    // Reuse the original point records where available. Export reassigns the
    // stored path vertices within each half to the outgoing GPX legs.
    let mut doc = if let Some(xml) = source.extra.get("gpx").and_then(Value::as_str) {
        gpx::parse(xml.as_bytes()).map_err(|error| Error::Task(error.to_string()))?
    } else {
        Gpx::default()
    };
    let prior = doc.routes.pop();
    let mut half =
        |controls: Vec<(Option<usize>, RoutePoint)>, path: &[geo::Coord]| -> Result<Item, Error> {
            let mut item = source.clone();
            if let Some(prior) = &prior {
                let mut route = prior.clone();
                route.points = controls
                    .iter()
                    .map(|(index, control)| {
                        let mut point = index
                            .and_then(|i| prior.points.get(i))
                            .cloned()
                            .unwrap_or_else(|| gpx::RoutePoint {
                                point: gpx::Point::new(control.at),
                                role: gpx::Role::Via,
                                path: vec![],
                            });
                        point.role = if control.shaping {
                            gpx::Role::Shaping
                        } else {
                            gpx::Role::Via
                        };
                        point.path.clear();
                        point
                    })
                    .collect();
                doc.routes = vec![route];
                let fields = item
                    .extra
                    .as_object_mut()
                    .ok_or_else(|| Error::Task("Invalid route metadata".into()))?;
                fields.insert("gpx".into(), Value::String(gpx::to_string(&doc)));
            }
            item.geometry = Geometry::Route {
                points: controls.into_iter().map(|(_, p)| p).collect(),
                path: path.to_vec(),
            };
            item.modified_at = now;
            Ok(item)
        };

    let head_path = if path.is_empty() {
        path
    } else {
        path.get(..=index)
            .ok_or_else(|| Error::Task("Invalid route split point".into()))?
    };
    let tail_path = if path.is_empty() {
        path
    } else {
        path.get(index..)
            .ok_or_else(|| Error::Task("Invalid route split point".into()))?
    };
    let head = half(leading, head_path)?;
    let mut tail = half(trailing, tail_path)?;
    tail.id = ItemId::new();
    tail.name = format!("{} · Part 2", source.name);
    tail.created_at = now;
    let created = vec![tail.id.0.to_string()];
    Ok(Change {
        lists: lib
            .memberships(source.id)?
            .into_iter()
            .map(|m| m.list)
            .collect(),
        before: Some(source),
        after: vec![head, tail],
        outcome: Outcome {
            message: "Split route into two".into(),
            created,
        },
    })
}
