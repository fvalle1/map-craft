//! The device extensions MapCraft understands (`docs/spec/formats/gpx-extensions.md`).

use crate::xml::{Element, Node};
use crate::{Role, Sensors};
use geo::Coord;

pub const NS_GPXX: &str = "http://www.garmin.com/xmlschemas/GpxExtensions/v3";
pub const NS_TRP: &str = "http://www.garmin.com/xmlschemas/TripExtensions/v1";
pub const NS_TPX1: &str = "http://www.garmin.com/xmlschemas/TrackPointExtension/v1";
pub const NS_TPX2: &str = "http://www.garmin.com/xmlschemas/TrackPointExtension/v2";
/// MapCraft's own namespace, for data with no standard home. An identifier only.
pub const NS_MC: &str = "https://github.com/fvalle1/map-craft/xmlschemas/v1";

/// An sRGB colour, 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color(pub u32);

/// The named colours devices accept, with the RGB values we display them as.
const NAMED: &[(&str, u32)] = &[
    ("Black", 0x000000),
    ("DarkRed", 0x8B0000),
    ("DarkGreen", 0x006400),
    ("DarkYellow", 0x8B8B00),
    ("DarkBlue", 0x00008B),
    ("DarkMagenta", 0x8B008B),
    ("DarkCyan", 0x008B8B),
    ("LightGray", 0xD3D3D3),
    ("DarkGray", 0xA9A9A9),
    ("Red", 0xFF0000),
    ("Green", 0x00FF00),
    ("Yellow", 0xFFFF00),
    ("Blue", 0x0000FF),
    ("Magenta", 0xFF00FF),
    ("Cyan", 0x00FFFF),
    ("White", 0xFFFFFF),
];

impl Color {
    pub fn from_hex(s: &str) -> Option<Self> {
        let h = s.trim().strip_prefix('#')?;
        (h.len() == 6)
            .then(|| u32::from_str_radix(h, 16).ok().map(Color))
            .flatten()
    }
    pub fn to_hex(self) -> String {
        format!("#{:06X}", self.0 & 0xFF_FFFF)
    }
    pub fn from_device_name(name: &str) -> Option<Self> {
        NAMED
            .iter()
            .find(|(n, _)| *n == name.trim())
            .map(|(_, c)| Color(*c))
    }
    /// The closest named device colour (squared RGB distance).
    pub fn device_name(self) -> &'static str {
        let (r, g, b) = ((self.0 >> 16) & 0xFF, (self.0 >> 8) & 0xFF, self.0 & 0xFF);
        let dist = |c: u32| {
            let d = |a: u32, b: u32| (i64::from(a) - i64::from(b)).pow(2);
            d(r, (c >> 16) & 0xFF) + d(g, (c >> 8) & 0xFF) + d(b, c & 0xFF)
        };
        NAMED
            .iter()
            .min_by_key(|(_, c)| dist(*c))
            .map_or("Black", |(n, _)| n)
    }
}

/// The container element a line's display colour lives in.
pub fn color_container(is_route: bool) -> &'static str {
    if is_route {
        "RouteExtension"
    } else {
        "TrackExtension"
    }
}

pub fn read_color(exts: &[Element], is_route: bool) -> Option<Color> {
    let exact = exts
        .iter()
        .find(|e| e.is(NS_MC, "Color"))
        .and_then(|e| Color::from_hex(&e.text()));
    exact.or_else(|| {
        exts.iter()
            .find(|e| e.is(NS_GPXX, color_container(is_route)))
            .and_then(|c| c.child(NS_GPXX, "DisplayColor"))
            .and_then(|d| Color::from_device_name(&d.text()))
    })
}

/// Makes the extensions say `color`, keeping every other element as it was.
pub fn write_color(exts: &mut Vec<Element>, color: Option<Color>, is_route: bool) {
    let container = color_container(is_route);
    if read_color(exts, is_route) == color {
        return; // unchanged: keep the file's own encoding untouched
    }
    exts.retain(|e| !e.is(NS_MC, "Color"));
    match color {
        Some(c) => {
            exts.push(Element::new(Some(NS_MC), Some("mc"), "Color").with_text(&c.to_hex()));
            let name = c.device_name();
            match exts.iter_mut().find(|e| e.is(NS_GPXX, container)) {
                Some(cont) => match cont.child_mut(NS_GPXX, "DisplayColor") {
                    Some(d) => d.set_text(name),
                    None => cont.children.insert(
                        0,
                        crate::Node::Element(
                            Element::new(Some(NS_GPXX), Some("gpxx"), "DisplayColor")
                                .with_text(name),
                        ),
                    ),
                },
                None => {
                    let mut cont = Element::new(Some(NS_GPXX), Some("gpxx"), container);
                    cont.push(
                        Element::new(Some(NS_GPXX), Some("gpxx"), "DisplayColor").with_text(name),
                    );
                    exts.push(cont);
                }
            }
        }
        None => {
            for cont in exts.iter_mut().filter(|e| e.is(NS_GPXX, container)) {
                cont.remove_children(|e| e.is(NS_GPXX, "DisplayColor"));
            }
            exts.retain(|e| !(e.is(NS_GPXX, container) && e.children.is_empty()));
        }
    }
}

pub fn read_role(exts: &[Element]) -> Role {
    if exts.iter().any(|e| e.is(NS_TRP, "ShapingPoint")) {
        Role::Shaping
    } else if exts.iter().any(|e| e.is(NS_TRP, "ViaPoint")) {
        Role::Via
    } else {
        Role::Unspecified
    }
}

pub fn write_role(exts: &mut Vec<Element>, role: Role) {
    if read_role(exts) == role {
        return;
    }
    exts.retain(|e| !(e.is(NS_TRP, "ViaPoint") || e.is(NS_TRP, "ShapingPoint")));
    match role {
        Role::Unspecified => {}
        Role::Via => exts.push(Element::new(Some(NS_TRP), Some("trp"), "ViaPoint")),
        Role::Shaping => exts.push(Element::new(Some(NS_TRP), Some("trp"), "ShapingPoint")),
    }
}

/// The computed route geometry following a route point.
pub fn read_path(exts: &[Element]) -> Vec<Coord> {
    exts.iter()
        .filter(|e| e.is(NS_GPXX, "RoutePointExtension"))
        .flat_map(|e| e.elements().filter(|c| c.is(NS_GPXX, "rpt")))
        .filter_map(|rpt| {
            let lat = rpt.attr("lat")?.trim().parse().ok()?;
            let lon = rpt.attr("lon")?.trim().parse().ok()?;
            Coord::new(lat, lon)
        })
        .collect()
}

/// Keep the original XML, including nested directions, for unchanged legs.
/// Recalculation invalidates the old geometry and its per-vertex directions.
pub fn write_path(exts: &mut Vec<Element>, path: &[Coord]) {
    if read_path(exts) == path {
        return;
    }
    const CONTAINER: &str = "RoutePointExtension";
    for e in exts.iter_mut().filter(|e| e.is(NS_GPXX, CONTAINER)) {
        e.remove_children(|e| e.is(NS_GPXX, "rpt"));
    }
    exts.retain(|e| !(e.is(NS_GPXX, CONTAINER) && e.children.is_empty() && e.attrs.is_empty()));
    if path.is_empty() {
        return;
    }
    let mut new = Element::new(Some(NS_GPXX), Some("gpxx"), CONTAINER);
    let container = exts.iter_mut().find(|e| e.is(NS_GPXX, CONTAINER));
    let create = container.is_none();
    let target = container.unwrap_or(&mut new);
    // The device schema puts rpt before the optional Extensions child.
    let at = target
        .children
        .iter()
        .position(|node| matches!(node, Node::Element(e) if e.is(NS_GPXX, "Extensions")))
        .unwrap_or(target.children.len());
    target.children.splice(
        at..at,
        path.iter().map(|p| {
            let mut rpt = Element::new(Some(NS_GPXX), Some("gpxx"), "rpt");
            rpt.attrs.push(("lat".into(), p.lat().to_string()));
            rpt.attrs.push(("lon".into(), p.lon().to_string()));
            Node::Element(rpt)
        }),
    );
    if create {
        exts.push(new);
    }
}

/// Reads track-point values from the v1 or v2 track-point extension (v2 adds speed,
/// course and bearing), falling back to our namespace for GPX 1.0 speed and course.
pub fn read_sensors(exts: &[Element]) -> Sensors {
    let number = |e: &Element| e.text().parse::<f64>().ok().filter(|v| v.is_finite());
    let tpx = exts
        .iter()
        .find(|e| e.is(NS_TPX2, "TrackPointExtension") || e.is(NS_TPX1, "TrackPointExtension"));
    let from_tpx = |name: &str| {
        let tpx = tpx?;
        tpx.child(tpx.ns.as_deref()?, name).and_then(number)
    };
    let from_mc = |name: &str| exts.iter().find(|e| e.is(NS_MC, name)).and_then(number);
    Sensors {
        heart_rate: from_tpx("hr"),
        cadence: from_tpx("cad"),
        air_temp: from_tpx("atemp"),
        water_temp: from_tpx("wtemp"),
        depth: from_tpx("depth"),
        speed: from_tpx("speed").or_else(|| from_mc("speed")),
        course: from_tpx("course").or_else(|| from_mc("course")),
        bearing: from_tpx("bearing"),
    }
}
