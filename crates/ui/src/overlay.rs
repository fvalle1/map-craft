use crate::{Camera, Desktop, Theme, browser::Record};
use eframe::egui::{self, Align2, Pos2, Rect, Stroke, Ui, vec2};
use engine::Tool;
use geo::Coord;
use library::{Geometry, ItemId, Kind, View};
use rstar::{AABB, RTree, RTreeObject};

struct Feature {
    row: usize,
    line: Vec<Pos2>,
    bounds: AABB<[f32; 2]>,
}

// Clip before making dashes. A long route can span hundreds of millions of
// projected pixels at street zoom, even if only a few pixels are visible.
pub(super) fn clip(a: Pos2, b: Pos2, rect: Rect) -> Option<(Pos2, Pos2)> {
    let delta = b - a;
    let (mut start, mut end) = (0.0_f64, 1.0_f64);
    for (p, d, low, high) in [
        (a.x, delta.x, rect.left(), rect.right()),
        (a.y, delta.y, rect.top(), rect.bottom()),
    ] {
        if d == 0. {
            if p < low || p > high {
                return None;
            }
        } else {
            let time = |edge: f32| (f64::from(edge) - f64::from(p)) / f64::from(d);
            let (u, v) = (time(low), time(high));
            start = start.max(u.min(v));
            end = end.min(u.max(v));
        }
    }
    let at = |t: f64| {
        egui::pos2(
            (f64::from(a.x) + t * f64::from(delta.x)) as f32,
            (f64::from(a.y) + t * f64::from(delta.y)) as f32,
        )
    };
    (start <= end).then(|| (at(start), at(end)))
}

impl Feature {
    fn distance(&self, point: Pos2) -> f32 {
        let mut best = f32::INFINITY;
        if let Some(first) = self.line.first() {
            best = first.distance(point);
        }
        for (a, b) in self.line.iter().zip(self.line.iter().skip(1)) {
            let delta = *b - *a;
            if delta.length_sq() > 0. {
                let t = ((point - *a).dot(delta) / delta.length_sq()).clamp(0., 1.);
                best = best.min((*a + t * delta).distance(point));
            }
        }
        best
    }
}

pub(super) struct Overlay {
    key: Option<(Camera, Rect)>,
    features: Vec<Feature>,
    index: RTree<IndexedBox>,
    pub waypoints: bool,
    pub tracks: bool,
    pub routes: bool,
    pub labels: bool,
}

struct IndexedBox(usize, AABB<[f32; 2]>);
impl RTreeObject for IndexedBox {
    type Envelope = AABB<[f32; 2]>;
    fn envelope(&self) -> Self::Envelope {
        self.1
    }
}

impl Default for Overlay {
    fn default() -> Self {
        Self {
            key: None,
            features: vec![],
            index: RTree::new(),
            waypoints: true,
            tracks: true,
            routes: true,
            labels: true,
        }
    }
}

impl Overlay {
    pub fn invalidate(&mut self) {
        self.key = None;
    }
    fn enabled(&self, k: Kind) -> bool {
        match k {
            Kind::Route => self.routes,
            Kind::Track => self.tracks,
            Kind::Waypoint => self.waypoints,
        }
    }
    fn project(&mut self, camera: Camera, area: Rect, rows: &[Record]) {
        if self.key == Some((camera, area)) {
            return;
        }
        self.key = Some((camera, area));
        self.features.clear();
        for (row, data) in rows.iter().enumerate() {
            let mut add = |points: &[Coord]| {
                let mut line: Vec<Pos2> = Vec::new();
                let mut finish = |line: &mut Vec<Pos2>| {
                    if line.is_empty() {
                        return;
                    }
                    let rect = Rect::from_points(line);
                    if area.expand(16.).intersects(rect) {
                        self.features.push(Feature {
                            row,
                            line: std::mem::take(line),
                            bounds: AABB::from_corners(rect.min.into(), rect.max.into()),
                        });
                    }
                    line.clear();
                };
                let region = area.expand(16.);
                if let [point] = points {
                    line.push(area.center() + camera.offset(*point));
                }
                for (a, b) in points.iter().zip(points.iter().skip(1)) {
                    let a = area.center() + camera.offset(*a);
                    let b = area.center() + camera.offset(*b);
                    let delta = a.distance(b);
                    if (camera.rotation().inverse() * (b - a)).x.abs() > camera.world() as f32 * 0.5
                    {
                        finish(&mut line);
                        continue;
                    }
                    let Some((start, end)) = clip(a, b, region) else {
                        finish(&mut line);
                        continue;
                    };
                    if line.last().is_some_and(|p| p.distance(start) > 1.) {
                        finish(&mut line);
                    }
                    if line.is_empty() {
                        line.push(start);
                    }
                    if delta > 0. && line.last().is_some_and(|p| p.distance_sq(end) > 0.5) {
                        line.push(end);
                    }
                }
                finish(&mut line);
            };
            match &data.item.geometry {
                Geometry::Waypoint { at, .. } => add(&[*at]),
                Geometry::Route { points, path } if path.is_empty() => {
                    for point in points {
                        add(&[point.at]);
                    }
                }
                Geometry::Route { path, .. } => add(path),
                Geometry::Track { segments } => {
                    for segment in segments {
                        add(&segment.points);
                    }
                }
            }
        }
        self.features.sort_by_key(|f| {
            rows.get(f.row)
                .is_some_and(|r| r.item.kind() == Kind::Waypoint)
        });
        self.index = RTree::bulk_load(
            self.features
                .iter()
                .enumerate()
                .map(|(i, f)| IndexedBox(i, f.bounds))
                .collect(),
        );
    }

    fn hit(&self, rows: &[Record], point: Pos2, t: &Theme, lines_only: bool) -> Option<ItemId> {
        let radius = t.hit_radius.max(t.symbol / 2.);
        let b = Rect::from_center_size(point, vec2(radius, radius) * 2.);
        self.index
            .locate_in_envelope_intersecting(&AABB::from_corners(b.min.into(), b.max.into()))
            .filter_map(|entry| {
                let f = self.features.get(entry.0)?;
                let item = &rows.get(f.row)?.item;
                if !self.enabled(item.kind()) || (lines_only && item.kind() == Kind::Waypoint) {
                    return None;
                }
                let d = f.distance(point);
                let radius = if item.kind() == Kind::Waypoint {
                    t.symbol / 2.
                } else {
                    t.hit_radius
                };
                (d <= radius).then_some((item.kind() != Kind::Waypoint, d, entry.0, item.id))
            })
            .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(b.2.cmp(&a.2)))
            .map(|x| x.3)
    }

    fn paint(
        &self,
        paint: &egui::Painter,
        t: &Theme,
        rows: &[Record],
        selection: &[ItemId],
        terrain: &crate::terrain::Cache,
    ) {
        let mut labels = std::collections::HashSet::new();
        let mut occupied: Vec<Rect> = self
            .features
            .iter()
            .filter_map(|f| {
                let item = &rows.get(f.row)?.item;
                (item.kind() == Kind::Waypoint && self.waypoints).then(|| {
                    f.line
                        .first()
                        .map(|p| Rect::from_center_size(*p, egui::Vec2::splat(t.symbol)))
                })?
            })
            .collect();
        // Features are ordered with waypoints last. Preserve the symbols above steep lines.
        let mut steep = Some(terrain);
        for f in &self.features {
            let Some(r) = rows.get(f.row) else { continue };
            let kind = r.item.kind();
            if kind == Kind::Waypoint
                && let Some(cache) = steep.take()
            {
                cache.paint_steep(paint, t);
            }
            if !self.enabled(kind) {
                continue;
            }
            let Some(&start) = f.line.first() else {
                continue;
            };
            let color = match kind {
                Kind::Track => t.track_color(r.item.color),
                Kind::Route => t.route,
                Kind::Waypoint => t.pin,
            };
            let selected = selection.contains(&r.item.id);
            let width = t.path_width + if selected { 2. } else { 0. };
            if let Some(symbol) = r.symbol {
                if selected {
                    paint.circle_stroke(start, t.symbol / 2. + t.bold, Stroke::new(t.bold, color));
                }
                symbol.icon.paint(paint, start, t.symbol, t.raster);
            } else if f.line.len() == 1 {
                if selected {
                    paint.circle_stroke(start, t.hit_radius + 2., Stroke::new(t.bold, color));
                }
                paint.circle(
                    start,
                    t.hit_radius - 2.,
                    color,
                    Stroke::new(t.bold, t.raster),
                );
                paint.circle_filled(start, t.bold, t.raster);
            } else {
                if selected {
                    paint.line(f.line.clone(), Stroke::new(width + 7., color));
                }
                paint.line(f.line.clone(), Stroke::new(width + 4., t.raster));
                let stroke = Stroke::new(width, color);
                if kind == Kind::Route {
                    paint.extend(egui::Shape::dashed_line(&f.line, stroke, 10., 5.));
                } else {
                    paint.line(f.line.clone(), stroke);
                }
            }
            if self.labels
                && !labels.contains(&r.item.id)
                && let Some(p) = f.line.iter().find(|p| paint.clip_rect().contains(**p))
            {
                let name: String = r.item.name.chars().take(36).collect();
                let text = paint.layout_no_wrap(name, t.small.clone(), t.text);
                let gap = if r.symbol.is_some() {
                    t.symbol / 2. + t.gap
                } else {
                    t.gap
                };
                let candidates = [
                    (Align2::LEFT_CENTER, vec2(gap, 0.)),
                    (Align2::RIGHT_CENTER, vec2(-gap, 0.)),
                    (Align2::CENTER_BOTTOM, vec2(0., -gap)),
                    (Align2::CENTER_TOP, vec2(0., gap)),
                ];
                if let Some(rect) = candidates
                    .into_iter()
                    .map(|(align, offset)| align.anchor_size(*p + offset, text.size()).expand(4.))
                    .find(|rect| {
                        paint.clip_rect().contains_rect(*rect)
                            && !occupied.iter().any(|a| a.intersects(*rect))
                    })
                {
                    paint.rect_filled(rect, t.corner, t.surface);
                    paint.galley(rect.min + vec2(4., 4.), text, t.text);
                    occupied.push(rect);
                    labels.insert(r.item.id);
                }
            }
        }
        if let Some(cache) = steep {
            cache.paint_steep(paint, t);
        }
    }
}

impl Desktop {
    pub(super) fn data_layer(
        &mut self,
        ui: &Ui,
        t: &Theme,
        area: Rect,
        response: &egui::Response,
        double: bool,
    ) {
        let hovered = response.hover_pos();
        let mut hit = None;
        if self.browser.view != View::Trash {
            let overlay = &mut self.browser.overlay;
            overlay.project(self.camera, area, &self.browser.rows);
            hit = hovered.and_then(|p| overlay.hit(&self.browser.rows, p, t, false));
        }
        if let Some(id) = hit
            && let Some(row) = self.browser.row(id)
        {
            response.clone().on_hover_text(row.details());
        }
        let line_hit = response
            .secondary_clicked()
            .then(|| {
                let at = response
                    .interact_pointer_pos()
                    .or_else(|| response.hover_pos())?;
                self.browser.overlay.hit(&self.browser.rows, at, t, true)
            })
            .flatten();
        if self.browser.view != View::Trash {
            self.split_context(ui, response, area, line_hit);
        }
        if double && self.tool() == Tool::Route {
            self.finish_route();
        } else if !self.split.active
            && response.clicked()
            && !double
            && let Some(p) = response.interact_pointer_pos()
        {
            if self.tool() == Tool::Select {
                let m = ui.input(|s| s.modifiers);
                if let Some(id) = hit {
                    self.select(id, m.command, m.shift);
                    self.browser.reveal = Some(id);
                } else if !(m.command || m.shift) {
                    self.engine.view.selection.clear();
                    self.browser.anchor = None;
                }
            } else if self.tool() == Tool::Route {
                self.routing.add(
                    self.camera.at(p - area.center()),
                    ui.input(|i| i.modifiers.alt),
                );
            } else {
                self.place(self.camera.at(p - area.center()));
            }
        }
        if self.browser.view != View::Trash {
            let overlay = &mut self.browser.overlay;
            overlay.project(self.camera, area, &self.browser.rows);
            overlay.paint(
                &ui.painter_at(area),
                t,
                &self.browser.rows,
                &self.engine.view.selection,
                &self.terrain,
            );
        }
        self.draw_draft(ui, t, area);
    }
}
