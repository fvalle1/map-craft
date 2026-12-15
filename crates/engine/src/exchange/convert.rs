//! Retain one GPX fragment per item so links, sensors and unknown XML survive
//! edits. A selection export never includes sibling items or source filenames.
use super::failure;
use crate::{CancelToken, Error};
use geo::Coord;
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
        items.push(track_item(t, fallback, cancel, true)?);
    }
    Ok(items)
}

/// Accumulate both import formats without manufacturing a GPX XML tree for FIT.
#[derive(Default)]
pub(super) struct TrackBuilder {
    segments: Vec<Segment>,
    current: Segment,
    times: Vec<Option<i64>>,
    samples: Vec<library::SensorSample>,
    partial: serde_json::Map<String, Value>,
    readings: std::collections::BTreeMap<usize, Vec<library::SensorSample>>,
    first: Option<i64>,
}

impl TrackBuilder {
    pub fn push(
        &mut self,
        at: Coord,
        time: Option<i64>,
        elevation: Option<f64>,
        sample: library::SensorSample,
    ) {
        self.first = self.first.or(time);
        self.current.points.push(at);
        self.current.elevation.push(elevation);
        self.times.push(time);
        self.samples.push(sample);
    }
    pub fn end_segment(&mut self) {
        let index = self.segments.len();
        let mut segment = std::mem::take(&mut self.current);
        let times = std::mem::take(&mut self.times);
        let samples = std::mem::take(&mut self.samples);
        if samples
            .iter()
            .any(|s| *s != library::SensorSample::default())
        {
            self.readings.insert(index, samples);
        }
        if segment.elevation.iter().all(Option::is_none) {
            segment.elevation.clear();
        }
        if times.iter().all(Option::is_some) {
            segment.times = times.into_iter().flatten().collect();
        } else if times.iter().any(Option::is_some) {
            self.partial.insert(index.to_string(), json!(times));
        }
        self.segments.push(segment);
    }
    pub fn finish(self, line: &Line, fallback: i64) -> Item {
        let mut item = line_item(
            line,
            Geometry::Track {
                segments: self.segments,
            },
            self.first.unwrap_or(fallback),
        );
        item.sensors = self.readings;
        if !self.partial.is_empty() {
            item.extra["partial_times"] = Value::Object(self.partial);
        }
        item
    }
}

pub(crate) fn track_item(
    t: gpx::Track,
    fallback: i64,
    cancel: &CancelToken,
    keep_xml: bool,
) -> Result<Item, Error> {
    let mut builder = TrackBuilder::default();
    for segment in &t.segments {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        for p in &segment.points {
            builder.push(p.point.at, p.point.time, p.point.ele, sample(p));
        }
        builder.end_segment();
    }
    let mut item = builder.finish(&t.line, fallback);
    if keep_xml {
        save(
            &mut item,
            Gpx {
                tracks: vec![t],
                ..Default::default()
            },
        );
    }
    Ok(item)
}

fn update_line(line: &mut Line, item: &Item) {
    line.name = Some(item.name.clone());
    if notes(&line.desc, &line.cmt) != item.notes {
        line.desc = Some(item.notes.clone());
    }
    line.kind = item.activity.clone();
    line.color = item.color.map(gpx::Color);
}

fn sample(p: &gpx::TrackPoint) -> library::SensorSample {
    let power = p.point.extensions.iter().find_map(|e| {
        let field = if e.is(gpx::NS_TPX2, "TrackPointExtension") {
            e.child(gpx::NS_TPX2, "Extensions")
                .and_then(|ext| ext.child(gpx::NS_MC, "power"))
                .or_else(|| e.child(gpx::NS_TPX2, "power"))
        } else {
            (e.name == "power").then_some(e)
        }?;
        field.text().parse::<f64>().ok().filter(|v| v.is_finite())
    });
    library::SensorSample {
        heart_rate: p.sensors.heart_rate,
        cadence: p.sensors.cadence,
        temperature: p.sensors.air_temp,
        power,
    }
}

fn write_sample(p: &mut gpx::TrackPoint, s: library::SensorSample) {
    use gpx::{Element, NS_TPX2, Node};
    // Keep an imported GPX point's original extension tree, including unknown fields.
    if s == library::SensorSample::default() || sample(p) == s {
        return;
    }
    let element = |name| Element::new(Some(NS_TPX2), Some("gpxtpx"), name);
    let mut ext = element("TrackPointExtension");
    for (name, value) in [
        ("atemp", s.temperature),
        ("hr", s.heart_rate),
        ("cad", s.cadence),
    ] {
        if let Some(v) = value {
            ext.children
                .push(Node::Element(element(name).with_text(&v.to_string())));
        }
    }
    // TPX v2 provides an extension slot but no standard watts field.
    if let Some(power) = s.power {
        let mut extra = element("Extensions");
        extra.children.push(Node::Element(
            Element::new(Some(gpx::NS_MC), Some("mc"), "power").with_text(&power.to_string()),
        ));
        ext.children.push(Node::Element(extra));
    }
    p.sensors.heart_rate = s.heart_rate;
    p.sensors.cadence = s.cadence;
    p.sensors.air_temp = s.temperature;
    p.point.extensions.push(ext);
}

fn track_segment(
    mut old: gpx::Segment,
    segment: &Segment,
    partial: Option<&Value>,
    samples: Option<&[library::SensorSample]>,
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
        if let Some(sample) = samples.and_then(|v| v.get(i)) {
            write_sample(&mut p, *sample);
        }
        old.points.push(p);
    }
    Ok(old)
}

// The library codec stores route positions in units of 1e-7 degrees. Compare
// at that precision so an unedited import keeps its original GPX vertices,
// leg boundaries and any directions nested under rpt.
fn stored_position(p: Coord) -> (i64, i64) {
    (
        (p.lat() * 1e7).round() as i64,
        (p.lon() * 1e7).round() as i64,
    )
}

fn route_points(
    original: Vec<gpx::RoutePoint>,
    points: &[RoutePoint],
    path: &[Coord],
) -> Result<Vec<gpx::RoutePoint>, Error> {
    let same_stops = original
        .iter()
        .map(|p| (stored_position(p.point.at), p.role == Role::Shaping))
        .eq(points.iter().map(|p| (stored_position(p.at), p.shaping)));
    if same_stops
        && original
            .iter()
            .flat_map(|p| p.path.iter().copied())
            .map(stored_position)
            .eq(path.iter().copied().map(stored_position))
    {
        return Ok(original);
    }

    let mut stops = Vec::new();
    let mut prior = original.into_iter();
    for p in points {
        let old = prior.next();
        // Without a cached path, shaping points are still needed to draw the route.
        if p.shaping && !path.is_empty() {
            continue;
        }
        let mut stop = old
            .filter(|old| stored_position(old.point.at) == stored_position(p.at))
            .unwrap_or_else(|| gpx::RoutePoint {
                point: Point::new(p.at),
                role: Role::Via,
                path: Vec::new(),
            });
        stop.point.at = p.at;
        stop.role = if p.shaping { Role::Shaping } else { Role::Via };
        stop.path.clear();
        stops.push(stop);
    }
    if !path.is_empty() {
        split_path(&mut stops, path)?;
    }
    Ok(stops)
}

/// A cached library route has a single ordered path. Assign each vertex to
/// exactly one outgoing leg, consuming the shared boundary on arrival.
fn split_path(stops: &mut [gpx::RoutePoint], mut path: &[Coord]) -> Result<(), Error> {
    let Some((_, mut legs)) = stops.split_last_mut().filter(|(_, legs)| !legs.is_empty()) else {
        return Err(failure("A calculated route needs at least two via points"));
    };
    while let Some((leg, rest)) = legs.split_first_mut() {
        let Some(next) = rest.first() else {
            leg.path.extend_from_slice(path);
            break;
        };
        let via = next.point.at;
        // Stops picked off a trail can differ from their snapped vertices.
        // Prefer the first exact occurrence on loops and out-and-back routes.
        let boundary = path.iter().position(|&p| p == via).or_else(|| {
            path.iter()
                .enumerate()
                .map(|(i, p)| (i, p.distance(via)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i)
        });
        if let Some((head, tail)) = boundary.and_then(|i| path.split_at_checked(i + 1)) {
            leg.path.extend_from_slice(head);
            path = tail;
        }
        legs = rest;
    }
    Ok(())
}

pub(crate) fn append(doc: &mut Gpx, item: Item) -> Result<(), Error> {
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
        Geometry::Route { points, path } => {
            let mut r = prior.routes.pop().unwrap_or_default();
            update_line(&mut r.line, &item);
            r.points = route_points(r.points, points, path)?;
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
                    item.sensors.get(&index).map(Vec::as_slice),
                )?);
            }
            doc.tracks.push(t);
        }
    }
    Ok(())
}
