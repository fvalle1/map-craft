//! FIT mapping uses the GPX track converter so missing times and edits behave alike.
use crate::{CancelToken, Error, TrackStats};
use fit::FitFile;
use library::{Geometry, Item, SensorSample};

#[derive(Default)]
pub(super) struct Details {
    pub course: Option<String>,
    pub report: String,
}

fn sport(session: &fit::Session) -> (Option<&'static str>, String) {
    let (activity, note) = match (session.sport.as_str(), session.sub_sport.as_str()) {
        ("hiking", _) | ("walking", "hiking") => ("Hiking", ""),
        ("walking", _) => ("Walking", ""),
        ("mountaineering", _) => ("Mountaineering", ""),
        ("running", _) => ("Walking", "Recorded as running"),
        ("cycling", "mountain" | "gravel_cycling" | "gravel") => ("Mountain bike", ""),
        ("e_biking", _) | ("cycling", "e_bike_mountain" | "e_bike_fitness") => {
            ("Cycling (touring)", "e-bike")
        }
        ("cycling", _) => ("Cycling (touring)", ""),
        (other, _) => return (None, other.to_owned()),
    };
    (Some(activity), note.into())
}

fn symbol(kind: &str) -> &'static str {
    match kind {
        "summit" | "peak" | "hors_categorie" => "summit",
        "water" => "spring",
        "food" => "food",
        "danger" => "danger",
        "first_aid" => "pin-red",
        "left" | "right" | "straight" | "u_turn" | "slight_left" | "slight_right"
        | "sharp_left" | "sharp_right" => "junction",
        _ => "pin-blue",
    }
}

fn describe(file: &FitFile) -> gpx::Line {
    let mut line = gpx::Line::default();
    let mut notes = Vec::new();
    if let Some(session) = file.sessions.first() {
        let (activity, note) = sport(session);
        line.kind = activity.map(str::to_owned);
        if !note.is_empty() {
            notes.push(note);
        }
    }
    for session in &file.sessions {
        let totals = [
            ("distance", session.distance, "m"),
            ("moving time", session.moving, "s"),
            ("ascent", session.ascent, "m"),
            ("descent", session.descent, "m"),
        ]
        .into_iter()
        .filter_map(|(label, v, unit)| Some(format!("{label} {} {unit}", v?)))
        .collect::<Vec<_>>();
        if !totals.is_empty() {
            notes.push(format!("Recorded {}", totals.join(", ")));
        }
    }
    if !notes.is_empty() {
        line.desc = Some(notes.join("\n"));
    }
    let name = if file.kind == "course" {
        if file.course.is_empty() {
            "Course".into()
        } else {
            file.course.clone()
        }
    } else {
        let sport = file
            .sessions
            .first()
            .map(|s| s.sport.replace('_', " "))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Activity".into());
        let mut chars = sport.chars();
        let initial = chars
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_default();
        format!(
            "{initial}{} {}",
            chars.as_str(),
            file.local_start().unwrap_or_default()
        )
        .trim()
        .to_owned()
    };
    line.name = Some(name);
    line
}

pub(super) fn map(file: FitFile, cancel: &CancelToken) -> Result<(Vec<Item>, Details), Error> {
    let damage = file
        .damage_report()
        .map(|r| format!(" {r}"))
        .unwrap_or_default();
    if !matches!(file.kind.as_str(), "activity" | "course") {
        return Err(Error::Task(format!(
            "FIT {} is not a track or course.{damage}",
            file.kind
        )));
    }
    let line = describe(&file);
    let mut track = super::convert::TrackBuilder::default();
    let mut located = false;
    let mut unlocated = Vec::new();
    for r in file.records {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let sample = SensorSample {
            heart_rate: r.heart_rate,
            cadence: r.cadence,
            temperature: r.temperature,
            power: r.power,
        };
        let Some(at) = r.at else {
            if sample != SensorSample::default() {
                unlocated.push((r.time, sample));
            }
            continue;
        };
        if r.new_segment && located {
            track.end_segment();
        }
        track.push(at, r.time, r.elevation, sample);
        located = true;
    }
    if !located {
        return Err(Error::Task(format!(
            "No decodable FIT records with a position.{damage}"
        )));
    }
    track.end_segment();
    let mut item = track.finish(&line, file.created.unwrap_or_default());
    if !unlocated.is_empty() {
        item.extra["fit_unlocated_samples"] = serde_json::json!(unlocated);
    }
    let mut report = format!("FIT {} · {}.{damage}", file.kind, item.name);
    if let Some(total) = file.sessions.iter().map(|s| s.ascent).sum::<Option<f64>>()
        && !file.sessions.is_empty()
        && let Some(stats) = TrackStats::from_item(&item)
    {
        report += &format!(
            " Ascent {:.1} m, recorded {total:.1} m (difference {:+.1} m).",
            stats.ascent,
            stats.ascent - total
        );
    }
    let course = (file.kind == "course").then(|| item.name.clone());
    let mut items = vec![item];
    if course.is_some() {
        let count = file.course_points.len();
        for p in file.course_points {
            let Some(at) = p.at else { continue };
            let mut waypoint = Item::new(
                if p.name.is_empty() {
                    p.kind.clone()
                } else {
                    p.name
                },
                Geometry::Waypoint {
                    at,
                    elevation: None,
                },
                p.time.or(file.created).unwrap_or_default(),
            );
            waypoint.symbol = Some(symbol(&p.kind).into());
            waypoint.extra["course_point_type"] = p.kind.into();
            items.push(waypoint);
        }
        report += &format!(
            " {} of {count} course points had a position.",
            items.len() - 1
        );
    }
    Ok((items, Details { course, report }))
}
