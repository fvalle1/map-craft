//! Drawing a view or a z/x/y Web Mercator tile: areas, then lines, then points and labels.

use crate::cache::TileCache;
use crate::error::{Error, Result};
use crate::map::{Feature, Features, Limits, MapSource, Rect};
use crate::style::{LabelClass, Rgba, Rule, Theme, label_text, rule};
use crate::text::{Font, Glyph, width};
use geo::Coord;
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform,
};

/// Largest image side we draw, so memory stays bounded.
pub const MAX_SIDE: u32 = 4096;
/// Pixels drawn beyond the view edge, so lines and labels don't stop short of it.
const MARGIN: f64 = 48.0;
/// Most labels drawn in one image.
const MAX_LABELS: usize = 600;

/// A view: centre, Web Mercator zoom level and size in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub lat: f64,
    pub lon: f64,
    pub zoom: u8,
    pub width: u32,
    pub height: u32,
}

/// What a render drew.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RenderStats {
    pub bits: u8,
    pub areas: usize,
    pub lines: usize,
    pub points: usize,
    pub labels: usize,
    pub vertices: usize,
    pub tiles_read: usize,
    pub subdivs_read: usize,
    /// The view touches the map's coverage.
    pub in_coverage: bool,
    /// No tile has data at this scale.
    pub no_level: bool,
    /// A memory limit was hit and some objects were left out.
    pub truncated: bool,
    /// Labels were wanted but no font was available.
    pub labels_skipped_no_font: bool,
    pub errors: Vec<String>,
    /// The tile came from the disk cache.
    pub from_cache: bool,
}

impl RenderStats {
    pub fn drew_anything(&self) -> bool {
        self.areas + self.lines + self.points + self.labels > 0
    }
}

/// A rendered image.
pub struct Rendered {
    pixmap: Pixmap,
    pub stats: RenderStats,
}

impl Rendered {
    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }
    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }
    /// Premultiplied RGBA bytes, row by row.
    pub fn rgba(&self) -> &[u8] {
        self.pixmap.data()
    }
    /// Transfer the premultiplied pixel buffer to a display without a copy.
    pub fn into_rgba(self) -> Vec<u8> {
        self.pixmap.take()
    }
    pub fn encode_png(&self) -> Result<Vec<u8>> {
        self.pixmap
            .encode_png()
            .map_err(|e| Error::Render(e.to_string()))
    }
}

/// The map resolution (TRE bits) used at a zoom level. At `zoom + 8` bits one map unit is
/// one pixel wide; one more bit picks the next finer level, which carries the points of
/// interest a hiker expects at that scale.
pub fn zoom_to_bits(zoom: u8) -> u8 {
    (u32::from(zoom) + 9).clamp(1, 24) as u8
}

fn world() -> f64 {
    Coord::new(0.0, 180.0).map_or(40_075_016.685_578_5, |c| c.mercator().0 * 2.0)
}

/// Web Mercator → pixel transform of a view.
struct Proj {
    left: f64,
    top: f64,
    res: f64,
    world: f64,
    center_lon: f64,
    zoom: u8,
}

impl Proj {
    fn px(&self, lon: f64, lat: f64) -> Option<(f32, f32)> {
        // keep longitudes within half a turn of the view so lines across 180° stay whole
        let mut l = lon;
        while l - self.center_lon > 180.0 {
            l -= 360.0;
        }
        while self.center_lon - l > 180.0 {
            l += 360.0;
        }
        let wrapped = ((l + 180.0).rem_euclid(360.0)) - 180.0;
        let (mx, my) = Coord::new(lat.clamp(-89.9, 89.9), wrapped)?.mercator();
        let mx = mx + (l - wrapped) / 360.0 * self.world;
        Some((
            ((mx - self.left) / self.res) as f32,
            ((self.top - my) / self.res) as f32,
        ))
    }
}

/// Renders a view of `map`.
pub fn render_view(
    map: &MapSource,
    view: View,
    theme: &Theme,
    font: Option<&Font>,
) -> Result<Rendered> {
    if view.width == 0 || view.height == 0 || view.width > MAX_SIDE || view.height > MAX_SIDE {
        return Err(Error::Render(format!(
            "image size must be 1-{MAX_SIDE} pixels a side"
        )));
    }
    if view.zoom > 24 {
        return Err(Error::Render("zoom must be 0-24".into()));
    }
    let centre = Coord::new(view.lat, view.lon)
        .ok_or_else(|| Error::Render("invalid centre position".into()))?;
    let world = world();
    let res = world / (256.0 * 2f64.powi(i32::from(view.zoom)));
    let (cx, cy) = centre.mercator();
    let proj = Proj {
        left: cx - f64::from(view.width) / 2.0 * res,
        top: cy + f64::from(view.height) / 2.0 * res,
        res,
        world,
        center_lon: view.lon,
        zoom: view.zoom,
    };
    draw(map, &proj, view.width, view.height, theme, font)
}

/// A Web Mercator tile with the same projection and drawing margin for
/// feature queries, desktop pixels and cached PNGs.
pub struct TileView(Proj);

impl TileView {
    pub fn new(z: u8, x: u32, y: u32) -> Result<Self> {
        if z > 24 || u64::from(x) >= 1u64 << z || u64::from(y) >= 1u64 << z {
            return Err(Error::Render("tile out of range".into()));
        }
        let world = world();
        let res = world / (256.0 * 2f64.powi(i32::from(z)));
        let left = -world / 2.0 + f64::from(x) * 256.0 * res;
        let top = world / 2.0 - f64::from(y) * 256.0 * res;
        let center_lon = (left + 128.0 * res) / world * 360.0;
        Ok(Self(Proj {
            left,
            top,
            res,
            world,
            center_lon,
            zoom: z,
        }))
    }

    pub fn features(&self, map: &MapSource, limits: Limits) -> Result<Features> {
        map.features(
            view_rect(&self.0, 256, 256),
            zoom_to_bits(self.0.zoom),
            limits,
        )
    }

    pub fn render(&self, map: &MapSource, theme: &Theme, font: Option<&Font>) -> Result<Rendered> {
        draw(map, &self.0, 256, 256, theme, font)
    }
}

/// Renders the z/x/y Web Mercator tile (256 px), through `cache` if given.
pub fn render_tile(
    map: &MapSource,
    z: u8,
    x: u32,
    y: u32,
    theme: &Theme,
    font: Option<&Font>,
    cache: Option<&TileCache>,
) -> Result<(Vec<u8>, RenderStats)> {
    let view = TileView::new(z, x, y)?;
    let key = cache.map(|c| c.key(map, z, x, y, theme, font.is_some()));
    if let (Some(c), Some(k)) = (cache, key.as_deref())
        && let Some(png) = c.get(k)
    {
        let stats = RenderStats {
            from_cache: true,
            ..RenderStats::default()
        };
        return Ok((png, stats));
    }
    let rendered = view.render(map, theme, font)?;
    let png = rendered.encode_png()?;
    if let (Some(c), Some(k)) = (cache, key.as_deref()) {
        c.put(k, &png)?;
    }
    Ok((png, rendered.stats))
}

fn color(c: Rgba) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], c[3])
}

fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color(c));
    p.anti_alias = true;
    p
}

fn draw(
    map: &MapSource,
    proj: &Proj,
    w: u32,
    h: u32,
    theme: &Theme,
    font: Option<&Font>,
) -> Result<Rendered> {
    let mut pixmap =
        Pixmap::new(w, h).ok_or_else(|| Error::Render("cannot allocate the image".into()))?;
    pixmap.fill(color(theme.background));
    let bits = zoom_to_bits(proj.zoom);
    let view = view_rect(proj, w, h);
    let features: Features = map.features(view, bits, Limits::default())?;
    let mut stats = RenderStats {
        bits,
        vertices: features.vertices,
        tiles_read: features.tiles_read,
        subdivs_read: features.subdivs_read,
        in_coverage: features.in_coverage,
        no_level: features.no_level,
        truncated: features.truncated,
        errors: features.errors.clone(),
        ..RenderStats::default()
    };
    let clip = (
        -MARGIN as f32,
        -MARGIN as f32,
        w as f32 + MARGIN as f32,
        h as f32 + MARGIN as f32,
    );
    // line width grows with zoom
    let scale = (f32::from(proj.zoom) - 9.0).clamp(1.0, 7.0) / 6.0 + 0.2;

    let mut areas: Vec<(u8, &Feature, Rgba)> = Vec::new();
    let mut lines: Vec<(u8, &Feature, Rule)> = Vec::new();
    let mut points: Vec<(&Feature, Rule)> = Vec::new();
    for f in &features.items {
        match rule(theme, f.kind, f.typ) {
            Rule::Area { fill, order } => areas.push((order, f, fill)),
            r @ Rule::Line { order, .. } => lines.push((order, f, r)),
            r @ Rule::Point { .. } => points.push((f, r)),
            Rule::Hidden => {}
        }
    }
    // stable sorts keep map order within one draw order
    areas.sort_by_key(|a| a.0);
    lines.sort_by_key(|l| l.0);

    for (_, f, fill) in &areas {
        let ring: Vec<(f32, f32)> = f.lon_lat().filter_map(|(x, y)| proj.px(x, y)).collect();
        let ring = clip_polygon(&ring, clip);
        if let Some(path) = polyline_path(&ring, true) {
            pixmap.fill_path(
                &path,
                &paint(*fill),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            stats.areas += 1;
        }
    }

    let mut line_paths = Vec::with_capacity(lines.len());
    for (_, f, r) in &lines {
        let pts: Vec<(f32, f32)> = f.lon_lat().filter_map(|(x, y)| proj.px(x, y)).collect();
        let pieces = clip_polyline(&pts, clip);
        line_paths.push((f, r, pieces));
    }
    // casings first, so crossings of roads join cleanly
    for (_, r, pieces) in &line_paths {
        if let Rule::Line {
            width,
            casing: Some(c),
            ..
        } = r
        {
            stroke_all(&mut pixmap, pieces, *c, width * scale + 1.5, None);
        }
    }
    for (_, r, pieces) in &line_paths {
        if let Rule::Line {
            color, width, dash, ..
        } = r
            && stroke_all(&mut pixmap, pieces, *color, width * scale, *dash)
        {
            stats.lines += 1;
        }
    }

    let mut labels: Vec<Candidate> = Vec::new();
    for (f, r) in &points {
        let Rule::Point {
            color,
            radius,
            peak,
            label,
            min_zoom,
        } = r
        else {
            continue;
        };
        if proj.zoom < *min_zoom {
            continue;
        }
        let Some((x, y)) = f.lon_lat().next().and_then(|(x, y)| proj.px(x, y)) else {
            continue;
        };
        if x < 0.0 || y < 0.0 || x > w as f32 || y > h as f32 {
            continue;
        }
        if *radius > 0.0 {
            marker(&mut pixmap, x, y, *radius, *color, *peak, theme);
            stats.points += 1;
        }
        if let Some(text) = &f.label {
            labels.push(Candidate {
                class: *label,
                text: label_text(*label, text),
                at: Anchor::Point(x, y, *radius),
                rank: f.typ,
            });
        }
    }
    for (f, r, pieces) in &line_paths {
        if let (
            Rule::Line {
                label: Some(class), ..
            },
            Some(text),
        ) = (r, &f.label)
            && let Some(longest) = pieces.iter().max_by(|a, b| {
                path_len(a)
                    .partial_cmp(&path_len(b))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        {
            labels.push(Candidate {
                class: *class,
                text: label_text(*class, text),
                at: Anchor::Line(longest.clone()),
                rank: f.typ,
            });
        }
    }
    if !labels.is_empty() {
        match font {
            Some(font) => stats.labels = place_labels(&mut pixmap, labels, font, theme, proj.zoom),
            None => stats.labels_skipped_no_font = true,
        }
    }
    Ok(Rendered { pixmap, stats })
}

fn view_rect(proj: &Proj, w: u32, h: u32) -> Rect {
    let m = MARGIN * proj.res;
    let x0 = proj.left - m;
    let x1 = proj.left + f64::from(w) * proj.res + m;
    let y0 = proj.top - f64::from(h) * proj.res - m;
    let y1 = proj.top + m;
    let lat = |y: f64| {
        Coord::from_mercator(0.0, y.clamp(-proj.world / 2.0, proj.world / 2.0))
            .map_or(0.0, |c| c.lat())
    };
    Rect {
        west: x0 / proj.world * 360.0,
        east: x1 / proj.world * 360.0,
        south: lat(y0),
        north: lat(y1),
    }
}

fn stroke_all(
    pixmap: &mut Pixmap,
    pieces: &[Vec<(f32, f32)>],
    c: Rgba,
    width: f32,
    dash: Option<[f32; 2]>,
) -> bool {
    let mut stroke = Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    if let Some([on, off]) = dash {
        stroke.dash = StrokeDash::new(vec![on * width.max(1.0), off * width.max(1.0)], 0.0);
        stroke.line_cap = LineCap::Butt;
    }
    let mut drew = false;
    for piece in pieces {
        if let Some(path) = polyline_path(piece, false) {
            pixmap.stroke_path(&path, &paint(c), &stroke, Transform::identity(), None);
            drew = true;
        }
    }
    drew
}

fn marker(pixmap: &mut Pixmap, x: f32, y: f32, r: f32, c: Rgba, peak: bool, theme: &Theme) {
    let mut pb = PathBuilder::new();
    if peak {
        pb.move_to(x, y - r * 1.2);
        pb.line_to(x + r, y + r * 0.8);
        pb.line_to(x - r, y + r * 0.8);
        pb.close();
    } else {
        pb.push_circle(x, y, r);
    }
    if let Some(path) = pb.finish() {
        let stroke = Stroke {
            width: 1.5,
            ..Stroke::default()
        };
        pixmap.stroke_path(
            &path,
            &paint(theme.text_halo),
            &stroke,
            Transform::identity(),
            None,
        );
        pixmap.fill_path(
            &path,
            &paint(c),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn polyline_path(pts: &[(f32, f32)], close: bool) -> Option<tiny_skia::Path> {
    let mut it = pts.iter();
    let &(x, y) = it.next()?;
    let mut pb = PathBuilder::new();
    pb.move_to(x, y);
    let mut last = (x, y);
    for &(x, y) in it {
        // skip sub-pixel steps
        if (x - last.0).abs() + (y - last.1).abs() < 0.4 {
            continue;
        }
        pb.line_to(x, y);
        last = (x, y);
    }
    if close {
        pb.close();
    }
    pb.finish()
}

/// Sutherland–Hodgman clipping of a ring to a rectangle.
fn clip_polygon(ring: &[(f32, f32)], (x0, y0, x1, y1): (f32, f32, f32, f32)) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = ring.to_vec();
    for edge in 0..4 {
        let inside = |p: (f32, f32)| match edge {
            0 => p.0 >= x0,
            1 => p.0 <= x1,
            2 => p.1 >= y0,
            _ => p.1 <= y1,
        };
        let cut = |a, b| match edge {
            0 => cut_x(a, b, x0),
            1 => cut_x(a, b, x1),
            2 => cut_y(a, b, y0),
            _ => cut_y(a, b, y1),
        };
        let input = std::mem::take(&mut out);
        let Some(&last) = input.last() else { break };
        let mut prev = last;
        for &cur in &input {
            match (inside(prev), inside(cur)) {
                (true, true) => out.push(cur),
                (true, false) => out.push(cut(prev, cur)),
                (false, true) => {
                    out.push(cut(prev, cur));
                    out.push(cur);
                }
                (false, false) => {}
            }
            prev = cur;
        }
    }
    out
}

fn cut_x(a: (f32, f32), b: (f32, f32), x: f32) -> (f32, f32) {
    let t = if b.0 == a.0 {
        0.0
    } else {
        (x - a.0) / (b.0 - a.0)
    };
    (x, a.1 + t * (b.1 - a.1))
}

fn cut_y(a: (f32, f32), b: (f32, f32), y: f32) -> (f32, f32) {
    let t = if b.1 == a.1 {
        0.0
    } else {
        (y - a.1) / (b.1 - a.1)
    };
    (a.0 + t * (b.0 - a.0), y)
}

/// Clips a polyline to a rectangle (Liang–Barsky per segment); returns the visible pieces.
fn clip_polyline(pts: &[(f32, f32)], r: (f32, f32, f32, f32)) -> Vec<Vec<(f32, f32)>> {
    let mut pieces: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut cur: Vec<(f32, f32)> = Vec::new();
    for pair in pts.windows(2) {
        let [a, b] = pair else { continue };
        match clip_segment(*a, *b, r) {
            Some((p, q)) => {
                if cur.last() != Some(&p) {
                    if cur.len() > 1 {
                        pieces.push(std::mem::take(&mut cur));
                    }
                    cur.clear();
                    cur.push(p);
                }
                cur.push(q);
                if q != *b {
                    pieces.push(std::mem::take(&mut cur));
                }
            }
            None => {
                if cur.len() > 1 {
                    pieces.push(std::mem::take(&mut cur));
                }
                cur.clear();
            }
        }
    }
    if cur.len() > 1 {
        pieces.push(cur);
    }
    pieces
}

fn clip_segment(
    a: (f32, f32),
    b: (f32, f32),
    (x0, y0, x1, y1): (f32, f32, f32, f32),
) -> Option<((f32, f32), (f32, f32))> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [
        (-dx, a.0 - x0),
        (dx, x1 - a.0),
        (-dy, a.1 - y0),
        (dy, y1 - a.1),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    if t0 > t1 {
        return None;
    }
    let at = |t: f32| (a.0 + t * dx, a.1 + t * dy);
    Some((at(t0), at(t1)))
}

fn path_len(p: &[(f32, f32)]) -> f32 {
    p.windows(2)
        .map(|w| match w {
            [a, b] => ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt(),
            _ => 0.0,
        })
        .sum()
}

enum Anchor {
    Point(f32, f32, f32),
    Line(Vec<(f32, f32)>),
}

struct Candidate {
    class: LabelClass,
    text: String,
    at: Anchor,
    rank: u32,
}

type Box2 = (f32, f32, f32, f32);

fn overlaps(a: Box2, b: Box2) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

fn place_labels(
    pixmap: &mut Pixmap,
    mut labels: Vec<Candidate>,
    font: &Font,
    theme: &Theme,
    zoom: u8,
) -> usize {
    labels.sort_by(|a, b| a.class.cmp(&b.class).then(a.rank.cmp(&b.rank)));
    let (w, h) = (pixmap.width() as f32, pixmap.height() as f32);
    let mut taken: Vec<Box2> = Vec::new();
    let mut placed = 0;
    let mut seen_lines: Vec<(LabelClass, String, (f32, f32))> = Vec::new();
    for c in labels {
        if placed >= MAX_LABELS {
            break;
        }
        let (size, fill) = match c.class {
            LabelClass::Place => (theme.text_size_place, theme.text),
            LabelClass::Water => (theme.text_size, theme.text_water),
            LabelClass::Contour => (theme.text_size * 0.85, theme.contour_major),
            _ => (theme.text_size, theme.text),
        };
        if c.class == LabelClass::Contour && zoom < 13 {
            continue;
        }
        let glyphs = font.glyphs(&c.text, size);
        let tw = width(&glyphs);
        if tw <= 0.0 {
            continue;
        }
        match &c.at {
            Anchor::Point(x, y, r) => {
                let x0 = x + r + 2.0;
                let y0 = y + size * 0.35;
                let b = (x0 - 1.0, y0 - size, x0 + tw + 1.0, y0 + size * 0.3);
                if b.0 < 0.0
                    || b.2 > w
                    || b.1 < 0.0
                    || b.3 > h
                    || taken.iter().any(|t| overlaps(*t, b))
                {
                    continue;
                }
                for g in &glyphs {
                    draw_glyph(
                        pixmap,
                        g,
                        Transform::from_translate(x0 + g.x, y0),
                        fill,
                        theme,
                    );
                }
                taken.push(b);
                placed += 1;
            }
            Anchor::Line(pts) => {
                // one label per name and class nearby
                let mid = pts.get(pts.len() / 2).copied().unwrap_or((0.0, 0.0));
                if seen_lines.iter().any(|(k, t, p)| {
                    let near = (p.0 - mid.0).abs() + (p.1 - mid.1).abs();
                    *k == c.class
                        && ((*t == c.text && near < 200.0)
                            || (c.class == LabelClass::Contour && near < 140.0))
                }) {
                    continue;
                }
                let text = Text {
                    glyphs: &glyphs,
                    width: tw,
                    size,
                    fill,
                };
                if let Some(boxes) = along_line(pixmap, pts, &text, theme, &taken, (w, h)) {
                    taken.extend(boxes);
                    seen_lines.push((c.class, c.text.clone(), mid));
                    placed += 1;
                }
            }
        }
    }
    placed
}

fn draw_glyph(pixmap: &mut Pixmap, g: &Glyph, t: Transform, fill: Rgba, theme: &Theme) {
    let Some(path) = &g.path else { return };
    let halo = Stroke {
        width: theme.halo,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(path, &paint(theme.text_halo), &halo, t, None);
    pixmap.fill_path(path, &paint(fill), FillRule::Winding, t, None);
}

/// Point and direction at distance `d` along `pts`.
fn at_distance(pts: &[(f32, f32)], d: f32) -> Option<(f32, f32, f32)> {
    let mut left = d;
    for w in pts.windows(2) {
        let [a, b] = w else { continue };
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        if len > 0.0 && left <= len {
            let t = left / len;
            return Some((
                a.0 + t * (b.0 - a.0),
                a.1 + t * (b.1 - a.1),
                (b.1 - a.1).atan2(b.0 - a.0),
            ));
        }
        left -= len;
    }
    None
}

/// A label's glyphs and look.
struct Text<'a> {
    glyphs: &'a [Glyph],
    width: f32,
    size: f32,
    fill: Rgba,
}

/// Places a label along a line if it fits there without bending too much or overlapping.
fn along_line(
    pixmap: &mut Pixmap,
    pts: &[(f32, f32)],
    text: &Text,
    theme: &Theme,
    taken: &[Box2],
    (w, h): (f32, f32),
) -> Option<Vec<Box2>> {
    let Text {
        glyphs,
        width: tw,
        size,
        fill,
    } = *text;
    let len = path_len(pts);
    if len < tw + 2.0 * size {
        return None;
    }
    let mut pts = pts.to_vec();
    // read left to right: turn the line round if it runs leftwards where the label sits
    if at_distance(&pts, len / 2.0).is_some_and(|(_, _, a)| a.cos() < 0.0) {
        pts.reverse();
    }
    let start = (len - tw) / 2.0;
    let mut placements = Vec::with_capacity(glyphs.len());
    let mut boxes = Vec::with_capacity(glyphs.len());
    let mut prev_angle: Option<f32> = None;
    for g in glyphs {
        let (x, y, angle) = at_distance(&pts, start + g.x + g.advance / 2.0)?;
        if let Some(p) = prev_angle {
            let mut d = (angle - p).abs();
            if d > std::f32::consts::PI {
                d = 2.0 * std::f32::consts::PI - d;
            }
            if d > 0.6 {
                return None;
            }
        }
        prev_angle = Some(angle);
        let r = size * 0.6;
        let b = (x - r, y - r, x + r, y + r);
        if b.0 < 0.0 || b.1 < 0.0 || b.2 > w || b.3 > h || taken.iter().any(|t| overlaps(*t, b)) {
            return None;
        }
        boxes.push(b);
        let t = Transform::from_translate(x, y)
            .pre_rotate(angle.to_degrees())
            .pre_translate(-g.advance / 2.0, size * 0.35);
        placements.push((g, t));
    }
    for (g, t) in placements {
        draw_glyph(pixmap, g, t, fill, theme);
    }
    Some(boxes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_crossing_the_view_is_cut_at_its_edges() {
        let pieces = clip_polyline(&[(-100.0, 50.0), (300.0, 50.0)], (0.0, 0.0, 200.0, 100.0));
        assert_eq!(pieces, vec![vec![(0.0, 50.0), (200.0, 50.0)]]);
    }

    #[test]
    fn a_ring_outside_the_view_vanishes() {
        let ring = [(300.0, 300.0), (400.0, 300.0), (400.0, 400.0)];
        assert!(clip_polygon(&ring, (0.0, 0.0, 200.0, 200.0)).is_empty());
    }
}
