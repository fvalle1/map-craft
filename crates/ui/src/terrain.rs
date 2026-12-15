//! Cached viewport overlays sampled from the same local HGT tiles as the profile.
use crate::{
    Camera, Desktop, Theme,
    file_picker::{Choice, Picker, starting_directory},
    overlay::clip,
};
use dem::Dem;
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke, Ui, Vec2, pos2, vec2};
use geo::Coord;
use library::{Geometry, ItemId, View};
use std::{
    io,
    sync::{Arc, mpsc},
};

#[derive(Clone, Copy, PartialEq, Default)]
pub struct TerrainLayers {
    pub hillshade: bool,
    pub contours: bool,
    pub grid: bool,
    /// Absolute grade in percent. None hides steep sections.
    pub steep: Option<u8>,
}

type Line = [Pos2; 2];

#[derive(Default)]
struct Layers {
    image: Option<egui::ColorImage>,
    contours: Vec<Line>,
    interval: Option<f64>,
    steep: Vec<Line>,
    has_grades: bool,
    has_terrain: bool,
    partial: bool,
}

#[derive(Clone, PartialEq)]
struct Key {
    camera: Camera,
    area: Rect,
    options: TerrainLayers,
    items: Vec<(ItemId, i64)>,
}

struct Path {
    points: Vec<Coord>,
    heights: Vec<Option<f64>>,
}

#[derive(Default)]
pub(super) struct Cache {
    source: Option<Arc<Dem>>,
    key: Option<Key>,
    work: Option<mpsc::Receiver<io::Result<Layers>>>,
    output: Layers,
    texture: Option<egui::TextureHandle>,
    error: Option<String>,
    grade: Option<u8>,
    path: String,
    picker: Picker,
}

fn step(target: f64) -> f64 {
    let magnitude = 10_f64.powf(target.max(1e-8).log10().floor());
    let scale = target / magnitude;
    magnitude
        * if scale <= 1. {
            1.
        } else if scale <= 2. {
            2.
        } else if scale <= 5. {
            5.
        } else {
            10.
        }
}

// Illuminate the surface normal with a light 45° above the north-west horizon.
// Subtract the value on flat ground so flat tiles leave the base map untouched.
fn light(slope: Vec2, sun: Vec2) -> f32 {
    let flat = std::f32::consts::FRAC_1_SQRT_2;
    (flat - slope.dot(sun)) / (1. + slope.length_sq()).sqrt() - flat
}

// Split a cell into two triangles. Each triangle has at most two crossings
// under the half-open rule, including when a vertex is exactly on the level.
fn crossing(vertices: [(Pos2, f64); 3], level: f64) -> Option<Line> {
    let [a, b, c] = vertices;
    let mut hits = [(a, b), (b, c), (c, a)]
        .into_iter()
        .filter(|&((_, za), (_, zb))| (za < level) != (zb < level))
        .map(|((a, za), (b, zb))| a + (b - a) * ((level - za) / (zb - za)) as f32);
    let a = hits.next()?;
    let b = hits.next()?;
    (a != b).then_some([a, b])
}

fn sample(key: &Key, dem: &Dem, colors: [Color32; 2], out: &mut Layers) -> io::Result<()> {
    let camera = key.camera;
    let area = key.area;
    // Keep a strict bound on terrain reads even on large high-DPI displays.
    let width = (area.width() / 3.).ceil().clamp(2., 400.) as usize;
    let height = (area.height() / 3.).ceil().clamp(2., 320.) as usize;
    let size = area.size() / vec2(width as f32, height as f32);
    let at = |x: usize, y: usize| area.min + size * vec2(x as f32, y as f32);
    let mut grid = Vec::with_capacity((width + 1) * (height + 1));
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for y in 0..=height {
        for x in 0..=width {
            let z = dem.try_elevation_m(camera.at(at(x, y) - area.center()))?;
            if let Some(z) = z {
                lo = lo.min(z);
                hi = hi.max(z);
            } else {
                out.partial = true;
            }
            grid.push(z);
        }
    }
    let stride = width + 1;
    let mut pixels = Vec::with_capacity(width * height);
    let interval = step(((hi - lo) / 25.).max(5.));
    let sun = camera.rotation() * vec2(-0.5, -0.5);
    let metres = vec2(
        camera.center().distance(camera.at(vec2(size.x, 0.))) as f32,
        camera.center().distance(camera.at(vec2(0., size.y))) as f32,
    )
    .max(Vec2::splat(f32::EPSILON));
    let [shadow, highlight] = colors;
    for y in 0..height {
        for x in 0..width {
            let i = y * stride + x;
            let z = |offset| grid.get(i + offset).copied().flatten();
            let (Some(a), Some(b), Some(c), Some(d)) = (z(0), z(1), z(stride + 1), z(stride))
            else {
                pixels.push(Color32::TRANSPARENT);
                continue;
            };
            out.has_terrain = true;
            if key.options.hillshade {
                let slope = vec2((b + c - a - d) as f32, (c + d - a - b) as f32) / (metres * 2.);
                let value = light(slope, sun);
                pixels.push(if value > 0. {
                    highlight.linear_multiply((value * 2.).min(0.55))
                } else {
                    shadow.linear_multiply((-value).min(0.65))
                });
            }
            if key.options.contours {
                let mut level = (a.min(b).min(c).min(d) / interval).floor() * interval + interval;
                let top = a.max(b).max(c).max(d);
                let nw = (at(x, y), a);
                let se = (at(x + 1, y + 1), c);
                while level <= top {
                    for triangle in [[nw, (at(x + 1, y), b), se], [nw, se, (at(x, y + 1), d)]] {
                        if let Some(line) = crossing(triangle, level) {
                            if out.contours.len() >= 250_000 {
                                return Err(io::Error::other("Too many contours. Zoom in."));
                            }
                            out.contours.push(line);
                        }
                    }
                    level += interval;
                }
            }
        }
    }
    if key.options.hillshade && out.has_terrain {
        out.image = Some(egui::ColorImage::new([width, height], pixels));
    }
    if key.options.contours && out.has_terrain {
        out.interval = Some(interval);
    }
    Ok(())
}

fn steep(a: Coord, b: Coord, za: f64, zb: f64, grade: u8) -> bool {
    let metres = a.distance(b);
    metres > 0. && (zb - za).abs() * 100. >= f64::from(grade) * metres
}

fn build(
    key: &Key,
    dem: Option<&Dem>,
    paths: Vec<Path>,
    colors: [Color32; 2],
) -> io::Result<Layers> {
    let mut out = Layers::default();
    if (key.options.hillshade || key.options.contours)
        && let Some(dem) = dem
    {
        sample(key, dem, colors, &mut out)?;
    }
    let Some(grade) = key.options.steep else {
        return Ok(out);
    };
    let mut budget = 1_000_000_usize;
    for path in paths {
        let project = |p| key.area.center() + key.camera.offset(p);
        for (i, (&a, &b)) in path
            .points
            .iter()
            .zip(path.points.iter().skip(1))
            .enumerate()
        {
            let start = project(a);
            let stop = project(b);
            if (key.camera.rotation().inverse() * (stop - start)).x.abs()
                > key.camera.world() as f32 * 0.5
            {
                continue;
            }
            let Some((from, to)) = clip(start, stop, key.area) else {
                continue;
            };
            let count = if path.heights.is_empty() {
                (from.distance(to) / 4.).ceil().clamp(1., 512.) as usize
            } else {
                1
            };
            budget = budget
                .checked_sub(count)
                .ok_or_else(|| io::Error::other("Too many visible segments. Zoom in."))?;
            if !path.heights.is_empty() {
                if let Some((za, zb)) = path
                    .heights
                    .get(i)
                    .copied()
                    .flatten()
                    .zip(path.heights.get(i + 1).copied().flatten())
                {
                    out.has_grades = true;
                    if steep(a, b, za, zb, grade) {
                        out.steep.push([from, to]);
                    }
                }
            } else if let Some(dem) = dem {
                // Sample sparse route legs along the visible path. Never join
                // across either a segment boundary or an HGT void.
                let mut previous = None;
                for n in 0..=count {
                    let p = from + (to - from) * (n as f32 / count as f32);
                    let at = key.camera.at(p - key.area.center());
                    let z = dem.try_elevation_m(at)?;
                    if let (Some((q, prev, za)), Some(zb)) = (previous, z) {
                        out.has_grades = true;
                        if steep(prev, at, za, zb, grade) {
                            out.steep.push([q, p]);
                        }
                    }
                    previous = z.map(|z| (p, at, z));
                }
            }
        }
    }
    Ok(out)
}

impl Cache {
    pub fn pending(&self) -> bool {
        self.work.is_some()
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.work else { return };
        match rx.try_recv() {
            Ok(Ok(mut layers)) => {
                self.texture = layers.image.take().map(|pixels| {
                    ctx.load_texture("local hillshade", pixels, egui::TextureOptions::LINEAR)
                });
                self.output = layers;
            }
            Ok(Err(e)) => self.error = Some(e.to_string()),
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("Terrain worker unavailable".into())
            }
            Err(mpsc::TryRecvError::Empty) => return,
        }
        self.work = None;
    }

    fn matches(&self, key: &Key, source: Option<&Arc<Dem>>) -> bool {
        self.key.as_ref() == Some(key)
            && match (self.source.as_ref(), source) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }

    fn refresh(&mut self, key: Key, source: Option<Arc<Dem>>, paths: Vec<Path>, t: &Theme) {
        self.source = source.clone();
        self.key = Some(key.clone());
        self.texture = None;
        self.output = Layers::default();
        self.error = None;
        let (tx, rx) = mpsc::channel();
        let colors = [t.terrain_shadow, t.raster];
        match std::thread::Builder::new()
            .name("terrain".into())
            .spawn(move || {
                let _ = tx.send(build(&key, source.as_deref(), paths, colors));
            }) {
            Ok(_) => self.work = Some(rx),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub fn paint_steep(&self, paint: &Painter, t: &Theme) {
        for line in &self.output.steep {
            paint.line_segment(*line, Stroke::new(t.path_width + t.bold * 2., t.raster));
        }
        for line in &self.output.steep {
            paint.line_segment(*line, Stroke::new(t.path_width + t.hairline, t.pin));
        }
    }

    pub fn credit(&self, options: TerrainLayers) -> Option<String> {
        let mut text = Vec::new();
        if options.grid {
            text.push("WGS84".into());
        }
        if self.pending() {
            text.push("Loading terrain…".into());
        } else if let Some(message) = &self.error {
            text.push(format!("Terrain unavailable · {message}"));
        } else {
            if options.hillshade || options.contours {
                text.push(if !self.output.has_terrain {
                    "No HGT coverage".into()
                } else if self.output.partial {
                    "Local HGT · partial coverage".into()
                } else {
                    "Local HGT".into()
                });
                if let Some(interval) = self.output.interval {
                    text.push(format!("{interval:.0} m contours"));
                }
            }
            if let Some(grade) = options.steep {
                if self.output.has_grades {
                    text.push(format!("Steep ≥{grade}%"));
                } else {
                    text.push("No visible line heights".into());
                }
            }
        }
        (!text.is_empty()).then(|| text.join(" · "))
    }
}

impl Desktop {
    pub(super) fn terrain_controls(&mut self, ui: &mut Ui) {
        let picked = self.terrain.picker.poll(ui.ctx());
        let field = ui.add(
            egui::TextEdit::singleline(&mut self.terrain.path)
                .hint_text("DEM folder path")
                .desired_width(f32::INFINITY),
        );
        crate::node(
            ui,
            field.id,
            egui::accesskit::Role::TextInput,
            "DEM folder path",
        );
        self.vectors.typing |= field.has_focus();
        let mut submit = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.horizontal_wrapped(|ui| {
            self.terrain.picker.button(
                ui,
                "Choose DEM Folder…",
                Choice::Folder,
                starting_directory(&self.terrain.path),
            );
            submit |= ui
                .add_enabled(
                    !self.terrain.path.trim().is_empty(),
                    egui::Button::new("Open DEM"),
                )
                .clicked();
        });
        if let Some(path) =
            picked.or_else(|| submit.then(|| std::path::PathBuf::from(self.terrain.path.trim())))
        {
            self.terrain.path = path.to_string_lossy().into_owned();
            if let Err(error) = self.load_dem(&path) {
                self.notify(format!("Could not open DEM folder. {error}"));
            }
        }
        let has_dem = self.dem().is_some();
        let options = &mut self.terrain_layers;
        ui.heading("Terrain and grid");
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(has_dem, |ui| {
                ui.checkbox(&mut options.hillshade, "Hillshade");
                ui.checkbox(&mut options.contours, "Contours");
            });
            ui.checkbox(&mut options.grid, "WGS84 grid");
        });
        if !has_dem {
            ui.label("Choose a folder of HGT elevation tiles to enable hillshade and contours.");
        }
        let mut enabled = options.steep.is_some();
        ui.checkbox(&mut enabled, "Steep sections");
        let value = self
            .terrain
            .grade
            .get_or_insert(options.steep.unwrap_or(10));
        if enabled {
            ui.add(
                egui::Slider::new(value, 1..=100)
                    .suffix("%")
                    .text("Minimum grade"),
            );
        }
        options.steep = enabled.then_some(*value);
    }

    pub(super) fn paint_terrain(&mut self, ui: &Ui, area: Rect, t: &Theme) {
        let opts = self.terrain_layers;
        let painter = ui.painter_at(area);
        self.terrain.poll(ui.ctx());
        if opts.hillshade || opts.contours || opts.steep.is_some() {
            let dem = self.dem();
            let overlay = &self.browser.overlay;
            let visible = || {
                self.browser.rows.iter().filter(|row| {
                    opts.steep.is_some()
                        && self.browser.view != View::Trash
                        && match row.item.geometry {
                            Geometry::Track { .. } => overlay.tracks,
                            Geometry::Route { .. } => overlay.routes,
                            _ => false,
                        }
                })
            };
            let key = Key {
                camera: self.camera,
                area,
                options: opts,
                items: visible().map(|r| (r.item.id, r.item.modified_at)).collect(),
            };
            // A single outstanding job bounds memory during a fast pan. A stale
            // result never reaches the map, even if the data layer was hidden.
            if !self.terrain.matches(&key, dem.as_ref()) && !self.terrain.pending() {
                let mut paths = Vec::new();
                for r in visible() {
                    match &r.item.geometry {
                        Geometry::Track { segments } => {
                            paths.extend(segments.iter().map(|s| Path {
                                points: s.points.clone(),
                                heights: if s.elevation.iter().any(Option::is_some) {
                                    s.elevation.clone()
                                } else {
                                    vec![]
                                },
                            }))
                        }
                        Geometry::Route { path, .. } => paths.push(Path {
                            points: path.clone(),
                            heights: vec![],
                        }),
                        _ => {}
                    }
                }
                self.terrain.refresh(key, dem, paths, t);
            }
            if let Some(tex) = &self.terrain.texture {
                painter.image(
                    tex.id(),
                    area,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    t.raster,
                );
            }
            let stroke = Stroke::new(t.hairline, t.contour.linear_multiply(0.65));
            for &line in &self.terrain.output.contours {
                painter.line_segment(line, stroke);
            }
        } else if !self.terrain.pending() && self.terrain.key.is_some() {
            self.terrain = Cache {
                grade: self.terrain.grade,
                ..Default::default()
            };
        }
        if opts.grid {
            grid(&painter, t, self.camera, area);
        }
    }
}

fn grid(paint: &Painter, t: &Theme, camera: Camera, area: Rect) {
    let mut occupied = vec![
        Rect::from_min_max(
            area.right_top() - vec2(t.control + 2. * t.gap, 0.),
            area.right_top() + vec2(0., 4. * t.control),
        ),
        Rect::from_min_max(
            area.left_bottom() - vec2(0., t.control + 3. * t.gap),
            area.right_bottom(),
        ),
    ];
    for (line, label) in grid_lines(t, camera, area) {
        paint.line_segment(line, Stroke::new(t.hairline, t.text.linear_multiply(0.4)));
        let text = paint.layout_no_wrap(label, t.small.clone(), t.text);
        let region = area.shrink2(text.size() * 0.5 + Vec2::splat(t.corner));
        if !region.is_positive() {
            continue;
        }
        let [a, _] = line;
        let anchor = region.clamp(a);
        let rect = Rect::from_center_size(anchor, text.size() + Vec2::splat(t.corner));
        if occupied.iter().any(|other| rect.intersects(*other)) {
            continue;
        }
        occupied.push(rect.expand(t.bold));
        paint.rect_filled(rect, t.corner, t.surface);
        paint.galley(anchor - text.size() * 0.5, text, t.text);
    }
}

fn grid_lines(t: &Theme, camera: Camera, area: Rect) -> Vec<(Line, String)> {
    let center = camera.center();
    let spacing = 360. * f64::from(t.gap * 9.) / camera.world();
    let diameter = area.size().length();
    let angle = camera.rotation();
    let mut lines = Vec::new();
    for longitude in [false, true] {
        let (axis, origin, scale, unit) = if longitude {
            (angle * Vec2::Y, center.lon(), 1., ["W", "E"])
        } else {
            (
                angle * Vec2::X,
                center.lat(),
                center.lat().to_radians().cos(),
                ["S", "N"],
            )
        };
        let interval = step(spacing * scale).min(90.);
        let precision = (1. - interval.log10().ceil()).clamp(0., 6.) as usize;
        let count = (diameter / (t.gap * 9.)).ceil().min(64.) as i32;
        for i in -count..=count {
            let value = ((origin / interval).round() + f64::from(i)) * interval;
            let point = if longitude {
                if (value - origin).abs() > 180. {
                    continue;
                }
                Coord::new(center.lat(), (value + 180.).rem_euclid(360.) - 180.)
            } else if value.abs() < 85.05 {
                Coord::new(value, center.lon())
            } else {
                None
            };
            let Some(point) = point else { continue };
            let pos = area.center() + camera.offset(point);
            let d = axis * diameter;
            let Some((a, b)) = clip(pos - d, pos + d, area) else {
                continue;
            };
            let value = if longitude { point.lon() } else { point.lat() };
            let [negative, positive] = unit;
            let direction = if value < 0. { negative } else { positive };
            let label = format!("{:.precision$}°{direction}", value.abs());
            lines.push(([a, b], label));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_tracks_camera_across_the_date_line() -> Result<(), &'static str> {
        let center = Coord::new(0., 179.999).ok_or("missing point")?;
        let mut camera = Camera::new(center, 13.).ok_or("invalid camera")?;
        let area = Rect::from_center_size(Pos2::ZERO, vec2(800., 500.));
        let theme = Theme::new(false);
        for turn in [0., 0.6] {
            camera.turn(turn);
            let lines = grid_lines(&theme, camera, area);
            assert!(lines.iter().any(|(_, s)| s.ends_with('W')));
            assert!(lines.iter().any(|(_, s)| s.ends_with('E')));
            for ([a, b], label) in lines {
                let delta = camera.rotation().inverse() * (a - b);
                let error = if label.ends_with(['W', 'E']) {
                    delta.x
                } else {
                    delta.y
                };
                assert!(error.abs() < 0.01);
            }
            camera.zoom_at(1., Vec2::ZERO, 19);
            camera.pan(vec2(-16., 12.));
        }
        Ok(())
    }

    #[test]
    fn slope_lighting_and_contours_follow_surface_orientation() {
        let sun = vec2(-0.5, -0.5);
        let rise = vec2(0.35, 0.);
        assert!(light(rise, sun) > light(Vec2::ZERO, sun));
        assert!(light(-rise, sun) < light(Vec2::ZERO, sun));
        let rotation = eframe::emath::Rot2::from_angle(1.7);
        assert!((light(rotation * rise, rotation * sun) - light(rise, sun)).abs() < 1e-5);
        let cell = [
            (pos2(0., 0.), 0.),
            (pos2(10., 0.), 100.),
            (pos2(10., 20.), 100.),
        ];
        assert!(
            matches!(crossing(cell,50.),Some([a,b]) if (a.x-5.).abs()<1e-5 && (b.x-5.).abs()<1e-5 && a.y!=b.y)
        );
        assert!(crossing(cell, 120.).is_none());
    }

    #[test]
    fn grades_respect_threshold_gaps_and_viewport() -> Result<(), Box<dyn std::error::Error>> {
        let a = Coord::new(0., 0.).ok_or("missing point")?;
        let camera = Camera::new(a, 15.).ok_or("invalid camera")?;
        let area = Rect::from_center_size(Pos2::ZERO, vec2(800., 500.));
        let t = Theme::new(false);
        let highlights = |grade| -> Result<_, Box<dyn std::error::Error>> {
            let key = Key {
                camera,
                area,
                options: TerrainLayers {
                    steep: Some(grade),
                    ..Default::default()
                },
                items: vec![],
            };
            let points = (0..=4)
                .map(|i| a.at_distance(90., 100. * f64::from(i)))
                .collect::<Option<Vec<_>>>()
                .ok_or("bad sample")?;
            let path = Path {
                points,
                heights: vec![Some(120.), Some(100.), Some(108.), None, Some(300.)],
            };
            Ok(build(&key, None, vec![path], [t.terrain_shadow, t.raster])?.steep)
        };
        let low = highlights(5)?;
        let high = highlights(15)?;
        assert_eq!(low.len(), 2);
        assert_eq!(high.len(), 1);
        assert!(high.iter().all(|l| low.contains(l)));
        assert!(highlights(25)?.is_empty());
        Ok(())
    }

    #[test]
    fn missing_terrain_leaves_no_flat_surface_or_contours() -> Result<(), Box<dyn std::error::Error>>
    {
        let folder = std::env::temp_dir().join(format!("mc-empty-hgt-{}", std::process::id()));
        std::fs::create_dir(&folder)?;
        let dem = Dem::open(&folder)?;
        let camera = Camera::new(Coord::new(0., 0.).ok_or("missing position")?, 13.)
            .ok_or("invalid camera")?;
        let area = Rect::from_center_size(Pos2::ZERO, vec2(70., 50.));
        let key = Key {
            camera,
            area,
            options: TerrainLayers {
                hillshade: true,
                contours: true,
                ..Default::default()
            },
            items: vec![],
        };
        let theme = Theme::new(false);
        let layers = build(
            &key,
            Some(&dem),
            vec![],
            [theme.terrain_shadow, theme.raster],
        )?;
        assert!(!layers.has_terrain && layers.image.is_none() && layers.contours.is_empty());
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }
}
