//! Confirmed codes from steps 7–10 of docs/spec/formats/legacy-library.md.
//! The item also keeps the raw value, since several codes share a MapCraft symbol.

use crate::gdb::{Route, Waypoint};
use crate::{Issue, Severity, Track};
use library::track_colors;

/// One-based DisplayColor values mapped to the track swatches from
/// docs/design/visual-identity.md. Match by family so greys stay neutral.
pub(crate) fn color(index: u32) -> Option<u32> {
    Some(match index {
        1 | 8 | 9 | 16 => track_colors::SLATE,
        2 | 10 => track_colors::RED,
        3 | 7 | 11 => track_colors::PINE,
        4 | 12 => track_colors::OCHRE,
        5 | 13 | 15 => track_colors::BLUE,
        6 | 14 => track_colors::VIOLET,
        _ => return None,
    })
}

pub(crate) fn activity(code: u32) -> Option<&'static str> {
    Some(match code {
        1 => "Driving",
        2 => "Motorcycling",
        3 => "Walking",
        4 => "Bicycle",
        5 => "Lorry",
        6 => "Direct",
        7 => "Hiking",
        8 => "Mountaineering",
        9 => "Touring bicycle",
        10 => "Mountain bike",
        11 => "Quad bike",
        12 => "Off-road motorcycle",
        13 => "Motorhome",
        14 => "Off-road vehicle",
        _ => return None,
    })
}

pub(crate) fn symbol(code: u16) -> Option<&'static str> {
    Some(match code {
        10 | 240 => "hut",
        11 | 13 | 47 | 77 | 82 | 231 => "food",
        14 | 19 | 54 | 65 => "danger",
        38 | 84 => "camp",
        39 => "toilet",
        41 => "spring",
        44 => "info",
        45 | 262 => "parking",
        48 => "photo",
        59 => "bivouac",
        93 => "bridge",
        106 => "summit",
        229 => "bus-stop",
        // Coloured shapes, flags, pins and markers use the nearest pin.
        2 | 15 | 24 | 26 | 34 | 70..=72 | 142 | 145 | 148 | 166 | 170 | 173 | 219 => "pin-pine",
        3 | 16 | 20 | 28..=30 | 52 | 53 | 64 | 140 | 143 | 146 | 165 | 169 | 172 | 220 => "pin-red",
        235 | 258 => "pin-red", // red tracks and heart
        5 | 23 | 141 | 144 | 147 | 167 | 168 | 171 | 174 | 175 | 218 | 265 => "pin-blue",
        21 | 27 | 116 => "pin-ochre",
        31 => "pin-violet",
        // A–D and 0–9 each have red, green and blue variants, in that order.
        176..=217 => match (code - 176) % 3 {
            0 => "pin-red",
            1 => "pin-pine",
            _ => "pin-blue",
        },
        // 150 was obscured in the picker. Never infer a symbol for an unknown code.
        150 | 266.. => return None,
        // A neutral marker for dots and documented pictograms without an equivalent.
        _ => "pin-slate",
    })
}

// Report at read time so the preview, CLI dry run and actual import agree.
pub(crate) fn report(
    waypoints: &[Waypoint],
    routes: &[Route],
    tracks: &[Track],
    issues: &mut Vec<Issue>,
) {
    for w in waypoints {
        if let Some(code) = w.after_proximity.map(|d| d.symbol_code)
            && symbol(code).is_none()
        {
            unknown(issues, "waypoint", &w.name, "symbol", code.into());
        }
    }
    for r in routes {
        if let Some(code) = r.activity_code
            && activity(code).is_none()
        {
            unknown(issues, "route", &r.name, "activity", code);
        }
    }
    for t in tracks {
        if let Some(index) = t.color_index
            && color(index).is_none()
        {
            unknown(issues, "track", &t.name, "colour", index);
        }
    }
    for (subject, count) in [
        (
            "waypoint symbols",
            waypoints
                .iter()
                .filter(|w| w.after_proximity.is_none())
                .count(),
        ),
        (
            "route activities",
            routes.iter().filter(|r| r.activity_code.is_none()).count(),
        ),
        (
            "track colours",
            tracks.iter().filter(|t| t.color_index.is_none()).count(),
        ),
    ] {
        if count > 0 {
            issues.push(Issue {
                severity: Severity::NotImportedYet,
                subject: subject.into(),
                reason: format!(
                    "{count} missing or unreadable. MapCraft leaves these fields unset."
                ),
            });
        }
    }
}

fn unknown(issues: &mut Vec<Issue>, kind: &str, name: &str, field: &str, code: u32) {
    issues.push(Issue {
        severity: Severity::Partial,
        subject: format!("{kind} “{name}”"),
        reason: format!(
            "Unknown {field} code {code}. MapCraft keeps the code and leaves the {field} unset."
        ),
    });
}
