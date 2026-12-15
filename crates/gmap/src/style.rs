//! The built-in map style: colour and size tokens, and a rule per object type.
//!
//! Object types follow the conventions widely used for these maps (the classic type codes).
//! A map's own TYP file can redefine them; reading TYP files is not done yet, so this style
//! is an approximation that keeps water, forest, glaciers, roads, trails and contours apart.

use crate::map::FeatureKind;

/// An RGBA colour.
pub type Rgba = [u8; 4];

/// Colour and size tokens for the built-in style.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub background: Rgba,
    pub land: Rgba,
    pub urban: Rgba,
    pub building: Rgba,
    pub industrial: Rgba,
    pub park: Rgba,
    pub forest: Rgba,
    pub scrub: Rgba,
    pub meadow: Rgba,
    pub glacier: Rgba,
    pub wetland: Rgba,
    pub water: Rgba,
    pub water_line: Rgba,
    pub contour: Rgba,
    pub contour_major: Rgba,
    pub road_major: Rgba,
    pub road_minor: Rgba,
    pub road_casing: Rgba,
    pub track: Rgba,
    pub trail: Rgba,
    pub rail: Rgba,
    pub lift: Rgba,
    pub boundary: Rgba,
    pub power: Rgba,
    /// Lines whose type the built-in style doesn't know.
    pub other_line: Rgba,
    pub poi: Rgba,
    pub peak: Rgba,
    pub text: Rgba,
    pub text_water: Rgba,
    pub text_halo: Rgba,
    /// Label sizes in pixels.
    pub text_size: f32,
    pub text_size_place: f32,
    /// Halo width around labels, in pixels.
    pub halo: f32,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            background: [246, 244, 238, 255],
            land: [246, 244, 238, 255],
            urban: [232, 226, 220, 255],
            building: [205, 192, 182, 255],
            industrial: [226, 218, 228, 255],
            park: [214, 236, 200, 255],
            forest: [190, 218, 172, 255],
            scrub: [210, 226, 186, 255],
            meadow: [232, 238, 212, 255],
            glacier: [232, 244, 252, 255],
            wetland: [206, 228, 222, 255],
            water: [166, 204, 236, 255],
            water_line: [84, 148, 212, 255],
            contour: [190, 150, 110, 200],
            contour_major: [160, 116, 76, 230],
            road_major: [244, 186, 96, 255],
            road_minor: [255, 255, 255, 255],
            road_casing: [150, 140, 130, 255],
            track: [150, 112, 70, 255],
            trail: [196, 40, 40, 255],
            rail: [90, 90, 90, 255],
            lift: [60, 60, 60, 255],
            boundary: [150, 80, 160, 200],
            power: [130, 130, 130, 160],
            other_line: [110, 100, 92, 220],
            poi: [120, 90, 70, 255],
            peak: [110, 70, 40, 255],
            text: [40, 36, 32, 255],
            text_water: [30, 90, 160, 255],
            text_halo: [255, 255, 255, 220],
            text_size: 11.0,
            text_size_place: 14.0,
            halo: 2.5,
        }
    }
}

/// What a label is, which sets its priority and colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum LabelClass {
    Place,
    Peak,
    Water,
    Road,
    Trail,
    Contour,
    Poi,
}

#[derive(Clone, Debug)]
pub(crate) enum Rule {
    Area {
        fill: Rgba,
        order: u8,
    },
    Line {
        color: Rgba,
        width: f32,
        dash: Option<[f32; 2]>,
        casing: Option<Rgba>,
        order: u8,
        label: Option<LabelClass>,
    },
    Point {
        color: Rgba,
        radius: f32,
        peak: bool,
        label: LabelClass,
        min_zoom: u8,
    },
    Hidden,
}

pub(crate) fn rule(t: &Theme, kind: FeatureKind, typ: u32) -> Rule {
    match kind {
        FeatureKind::Area => area(t, typ),
        FeatureKind::Line => line(t, typ),
        FeatureKind::Point => point(t, typ),
    }
}

fn area(t: &Theme, typ: u32) -> Rule {
    let (fill, order) = match typ {
        0x4B | 0x4A => (t.land, 0),
        0x01..=0x03 => (t.urban, 10),
        0x04 | 0x0C | 0x0E => (t.industrial, 12),
        0x05..=0x0B | 0x0D | 0x0F..=0x12 => (t.urban, 11),
        0x13 => (t.building, 40),
        0x14..=0x1F => (t.park, 14),
        0x4E | 0x4F => (t.scrub, 5),
        0x50 => (t.forest, 6),
        0x51 => (t.wetland, 7),
        0x52 | 0x53 => (t.meadow, 4),
        0x4D => (t.glacier, 8),
        0x28 | 0x29 | 0x32 | 0x3B..=0x42 | 0x44..=0x49 | 0x4C => (t.water, 30),
        _ => return Rule::Hidden,
    };
    Rule::Area { fill, order }
}

fn line(t: &Theme, typ: u32) -> Rule {
    use LabelClass as L;
    let l = |color, width, dash, casing, order, label| Rule::Line {
        color,
        width,
        dash,
        casing,
        order,
        label,
    };
    match typ {
        0x20 | 0x23 => l(t.contour, 0.7, None, None, 1, Some(L::Contour)),
        0x21 | 0x24 => l(t.contour, 0.9, None, None, 1, Some(L::Contour)),
        0x22 | 0x25 => l(t.contour_major, 1.3, None, None, 2, Some(L::Contour)),
        0x15 => l(t.water_line, 1.0, None, None, 3, None),
        0x18 | 0x26 => l(t.water_line, 1.2, None, None, 4, Some(L::Water)),
        0x1F => l(t.water_line, 2.5, None, None, 5, Some(L::Water)),
        0x1C..=0x1E => l(t.boundary, 1.5, Some([6.0, 3.0]), None, 6, None),
        0x29 | 0x28 => l(t.power, 0.8, None, None, 7, None),
        0x14 => l(t.rail, 1.6, Some([6.0, 3.0]), None, 20, None),
        0x0A => l(t.track, 1.4, Some([5.0, 2.0]), None, 12, Some(L::Trail)),
        0x16 => l(t.trail, 1.3, Some([4.0, 2.5]), None, 14, Some(L::Trail)),
        0x07 | 0x0E | 0x0B | 0x08 | 0x09 | 0x12 | 0x13 => l(
            t.road_minor,
            2.0,
            None,
            Some(t.road_casing),
            13,
            Some(L::Road),
        ),
        0x05 | 0x06 | 0x0C => l(
            t.road_minor,
            3.0,
            None,
            Some(t.road_casing),
            15,
            Some(L::Road),
        ),
        0x01..=0x04 => l(
            t.road_major,
            4.0,
            None,
            Some(t.road_casing),
            16,
            Some(L::Road),
        ),
        0x11 | 0x1A | 0x1B => l(t.lift, 1.0, Some([2.0, 2.0]), None, 21, None),
        // Extended types are defined by the map's own TYP file, which is not read yet: draw
        // them as a plain thin line so the network stays visible.
        0x10000.. => l(t.other_line, 1.0, None, None, 11, Some(L::Road)),
        _ => Rule::Hidden,
    }
}

fn point(t: &Theme, typ: u32) -> Rule {
    use LabelClass as L;
    let p = |color, radius, peak, label, min_zoom| Rule::Point {
        color,
        radius,
        peak,
        label,
        min_zoom,
    };
    let major = typ >> 8;
    match major {
        0x01..=0x11 => p(t.text, 0.0, false, L::Place, 0),
        0x62..=0x66 if typ == 0x6616 || typ == 0x6617 || typ == 0x661B => {
            p(t.peak, 4.0, true, L::Peak, 11)
        }
        0x64..=0x66 => p(t.poi, 2.0, false, L::Poi, 15),
        0x2B => p(t.poi, 2.5, false, L::Poi, 14),
        0x10000.. => Rule::Hidden,
        0x20..=0x2F => p(t.poi, 2.0, false, L::Poi, 16),
        _ => Rule::Hidden,
    }
}

/// Text to show for a label; contour labels are heights in feet, shown in metres.
pub(crate) fn label_text(class: LabelClass, raw: &str) -> String {
    if class == LabelClass::Contour
        && let Ok(feet) = raw.trim().parse::<f64>()
    {
        return format!("{:.0}", (feet * 0.3048 / 10.0).round() * 10.0);
    }
    raw.to_string()
}
