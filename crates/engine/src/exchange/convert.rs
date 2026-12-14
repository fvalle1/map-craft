//! Retain one GPX fragment per item so links, sensors and unknown XML survive
//! edits. A selection export never includes sibling items or source filenames.
use super::failure;
use crate::{CancelToken, Error};
use gpx::{Gpx, Line, Point, Role};
use library::{Geometry, Item, RoutePoint, Segment};
use serde_json::{Value, json};

fn notes(desc: &Option<String>, cmt: &Option<String>) -> String {
    desc.as_ref().or(cmt.as_ref()).cloned().unwrap_or_default()
}

fn line_item(line: &Line, geometry: Geometry, time: i64) -> Item {
    let mut item = Item::new(
        line.name
            .clone()
            .unwrap_or_else(|| geometry.kind().as_str().to_string()),
        geometry,
        time,
    );
    item.notes = notes(&line.desc, &line.cmt);
    item.activity = line.kind.clone();
    item.color = line.color.map(|c| c.0);
    item
}

fn save(item: &mut Item, doc: Gpx) {
    item.extra["gpx"] = Value::String(gpx::to_string(&doc));
}

pub(super) fn import(doc: Gpx, cancel: &CancelToken) -> Result<Vec<Item>, Error> {
    let mut items = Vec::new();
    let fallback = doc.metadata.time.unwrap_or_default();
    for p in doc.waypoints {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let mut item = Item::new(
            p.name.clone().unwrap_or_else(|| "waypoint".into()),
            Geometry::Waypoint {
                at: p.at,
                elevation: p.ele,
            },
            p.time.unwrap_or(fallback),
        );
        item.notes = notes(&p.desc, &p.cmt);
        item.symbol = p.sym.clone();
        item.activity = p.kind.clone();
        save(
            &mut item,
            Gpx {
                waypoints: vec![p],
                ..Default::default()
            },
        );
        items.push(item);
    }
    for r in doc.routes {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let points = r
            .points
            .iter()
            .map(|p| RoutePoint {
                at: p.point.at,
                shaping: p.role == Role::Shaping,
            })
            .collect();
        let path = r
            .points
            .iter()
            .flat_map(|p| p.path.iter().copied())
            .collect();
        let time = r
            .points
            .iter()
            .find_map(|p| p.point.time)
            .unwrap_or(fallback);
        let mut item = line_item(&r.line, Geometry::Route { points, path }, time);
        save(
            &mut item,
            Gpx {
                routes: vec![r],
                ..Default::default()
            },
        );
        items.push(item);
    }
    for t in doc.tracks {
        let mut segments = Vec::new();
        let mut partial = serde_json::Map::new();
        let mut first = None;
        for (index, segment) in t.segments.iter().enumerate() {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let mut s = Segment::default();
            let mut times = Vec::new();
            for p in &segment.points {
                first = first.or(p.point.time);
                s.points.push(p.point.at);
                s.elevation.push(p.point.ele);
                times.push(p.point.time);
            }
            if s.elevation.iter().all(Option::is_none) {
                s.elevation.clear();
            }
            if times.iter().all(Option::is_some) {
                s.times = times.into_iter().flatten().collect();
            } else if times.iter().any(Option::is_some) {
                partial.insert(index.to_string(), json!(times));
            }
            segments.push(s);
        }
        let mut item = line_item(
            &t.line,
            Geometry::Track { segments },
            first.unwrap_or(fallback),
        );
        if !partial.is_empty() {
            item.extra["partial_times"] = Value::Object(partial);
        }
        save(
            &mut item,
            Gpx {
                tracks: vec![t],
                ..Default::default()
            },
        );
        items.push(item);
    }
    Ok(items)
}

fn update_line(line: &mut Line, item: &Item) {
    line.name = Some(item.name.clone());
    if notes(&line.desc, &line.cmt) != item.notes {
        line.desc = Some(item.notes.clone());
    }
    line.kind = item.activity.clone();
    line.color = item.color.map(gpx::Color);
}

fn track_segment(
    mut old: gpx::Segment,
    segment: &Segment,
    partial: Option<&Value>,
) -> Result<gpx::Segment, Error> {
    let times = partial
        .map(|v| serde_json::from_value::<Vec<Option<i64>>>(v.clone()))
        .transpose()
        .map_err(failure)?;
    if times
        .as_ref()
        .is_some_and(|t| t.len() != segment.points.len())
    {
        return Err(failure("Invalid partial timestamps"));
    }
    let mut points = std::mem::take(&mut old.points).into_iter();
    for (i, &at) in segment.points.iter().enumerate() {
        let mut p = points.next().unwrap_or_else(|| gpx::TrackPoint {
            point: Point::new(at),
            sensors: Default::default(),
        });
        p.point.at = at;
        p.point.ele = segment.elevation.get(i).copied().flatten();
        p.point.time = segment
            .times
            .get(i)
            .copied()
            .or_else(|| times.as_ref()?.get(i).copied().flatten());
        old.points.push(p);
    }
    Ok(old)
}

pub(super) fn append(doc: &mut Gpx, item: Item) -> Result<(), Error> {
    let mut prior = match item.extra.get("gpx") {
        Some(Value::String(xml)) => gpx::parse(xml.as_bytes()).map_err(failure)?,
        Some(_) => return Err(failure("Invalid stored GPX fragment")),
        None => Gpx::default(),
    };
    match &item.geometry {
        Geometry::Waypoint { at, elevation } => {
            let mut p = prior.waypoints.pop().unwrap_or_else(|| Point::new(*at));
            p.at = *at;
            p.ele = *elevation;
            p.name = Some(item.name);
            if notes(&p.desc, &p.cmt) != item.notes {
                p.desc = Some(item.notes);
            }
            p.sym = item.symbol;
            p.kind = item.activity;
            if p.time.is_none() && item.created_at != 0 {
                p.time = Some(item.created_at);
            }
            doc.waypoints.push(p);
        }
        Geometry::Route { points, .. } => {
            let mut r = prior.routes.pop().unwrap_or_default();
            update_line(&mut r.line, &item);
            let mut original = std::mem::take(&mut r.points).into_iter();
            for point in points {
                let mut p = original.next().unwrap_or_else(|| gpx::RoutePoint {
                    point: Point::new(point.at),
                    role: Role::Via,
                    path: vec![],
                });
                p.point.at = point.at;
                if point.shaping {
                    p.role = Role::Shaping;
                } else if p.role == Role::Shaping {
                    p.role = Role::Via;
                }
                r.points.push(p);
            }
            doc.routes.push(r);
        }
        Geometry::Track { segments } => {
            let mut t = prior.tracks.pop().unwrap_or_default();
            update_line(&mut t.line, &item);
            let mut original = std::mem::take(&mut t.segments).into_iter();
            for (index, seg) in segments.iter().enumerate() {
                let partial = item
                    .extra
                    .get("partial_times")
                    .and_then(|v| v.get(index.to_string()));
                t.segments.push(track_segment(
                    original.next().unwrap_or_default(),
                    seg,
                    partial,
                )?);
            }
            doc.tracks.push(t);
        }
    }
    Ok(())
}
