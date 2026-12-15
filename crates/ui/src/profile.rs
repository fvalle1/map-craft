//! An elevation dock linked to the active map selection.
use crate::{Camera, Desktop, Theme, button, node, pane, toggled};
use dem::Dem;
use eframe::egui::{
    self, Align2, Key, Pos2, Rect, Stroke, StrokeKind, Ui, accesskit::Role, pos2, vec2,
};
use geo::Coord;
use library::{Geometry, Item, ItemId, Segment, View};
use std::{
    io,
    path::Path,
    sync::{Arc, mpsc},
};

#[derive(Clone, Copy)]
struct Point {
    at: Coord,
    z: Option<f64>,
    ms: Option<i64>,
    segment: usize,
    distance: f64,
    up: f64,
    down: f64,
    gaps: usize,
}

#[derive(Default)]
struct Trace {
    points: Vec<Point>,
    heights: Option<(f64, f64)>,
    duration: Option<f64>,
    terrain: bool,
}

impl Trace {
    fn push(&mut self, segment: usize, at: Coord, z: Option<f64>, ms: Option<i64>) {
        let z = z.filter(|h| h.is_finite());
        if let Some(z) = z {
            let (low, high) = self.heights.get_or_insert((z, z));
            *low = low.min(z);
            *high = high.max(z);
        }
        let mut p = Point {
            at,
            z,
            ms,
            segment,
            distance: 0.,
            up: 0.,
            down: 0.,
            gaps: 0,
        };
        if let Some(last) = self.points.last() {
            p.distance = last.distance;
            p.up = last.up;
            p.down = last.down;
            p.gaps = last.gaps;
            if last.segment == segment {
                p.distance += last.at.distance(at);
                if let Some((a, b)) = last.z.zip(z) {
                    p.up += (b - a).max(0.);
                    p.down += (a - b).max(0.);
                } else {
                    p.gaps += 1;
                }
            }
        }
        self.points.push(p);
    }

    fn build(geometry: &Geometry, dem: Option<&Dem>) -> Result<Self, String> {
        let mut trace = Self::default();
        match geometry {
            Geometry::Track { segments } => {
                let recorded = segments
                    .iter()
                    .flat_map(|s| &s.elevation)
                    .any(Option::is_some);
                let terrain = dem.filter(|_| !recorded);
                trace.terrain = terrain.is_some();
                for (i, s) in segments.iter().enumerate() {
                    for (n, &at) in s.points.iter().enumerate() {
                        let z = if let Some(d) = terrain {
                            d.try_elevation_m(at).map_err(|e| e.to_string())?
                        } else {
                            s.elevation.get(n).copied().flatten()
                        };
                        trace.push(i, at, z, s.times.get(n).copied());
                    }
                }
            }
            Geometry::Route { path, .. } => {
                if path.is_empty() {
                    return Err("Route has no calculated path".into());
                }
                if let Some(dem) = dem {
                    trace.terrain = true;
                    for sample in
                        dem::sample_profile(dem, path, 25., &[]).map_err(|e| e.to_string())?
                    {
                        trace.push(0, sample.point, sample.elevation_m, None);
                    }
                } else {
                    for &at in path {
                        trace.push(0, at, None, None);
                    }
                }
            }
            Geometry::Waypoint { .. } => return Err("Select a track or route".into()),
        }
        let first = trace.points.first().ok_or("No track points")?;
        let last = trace.points.last().ok_or("No track points")?;
        if trace.points.len() < 2 {
            return Err("At least two points are required".into());
        }
        if trace
            .points
            .iter()
            .zip(trace.points.iter().skip(1))
            .all(|(a, b)| matches!((a.ms,b.ms),(Some(x),Some(y)) if x<=y))
        {
            trace.duration = first
                .ms
                .zip(last.ms)
                .map(|(a, b)| b.abs_diff(a) as f64)
                .filter(|ms| *ms > 0.);
        }
        Ok(trace)
    }

    fn axis(&self, p: Point, time: bool) -> f64 {
        if time && let Some((ms, start)) = p.ms.zip(self.points.first().and_then(|first| first.ms))
        {
            return ms.abs_diff(start) as f64;
        }
        p.distance
    }

    fn end(&self, time: bool) -> f64 {
        self.points.last().map_or(0., |p| self.axis(*p, time))
    }

    fn locate(&self, value: f64, time: bool) -> Cursor {
        let i = self.points.partition_point(|p| self.axis(*p, time) < value);
        let Some((a, b)) = i
            .checked_sub(1)
            .and_then(|j| self.points.get(j))
            .zip(self.points.get(i))
        else {
            return Cursor::at(i.min(self.points.len().saturating_sub(1)));
        };
        let left = self.axis(*a, time);
        let right = self.axis(*b, time);
        if left >= right || a.segment != b.segment {
            return Cursor::at(if value - left < right - value {
                i - 1
            } else {
                i
            });
        }
        Cursor {
            index: i - 1,
            fraction: (value - left) / (right - left),
        }
    }

    fn summary(&self, start: usize, end: usize) -> Option<String> {
        let a = self.points.get(start)?;
        let b = self.points.get(end)?;
        let length = b.distance - a.distance;
        let mut text = format!("{:.2} km", length / 1000.);
        if self.heights.is_some() {
            let up = b.up - a.up;
            let down = b.down - a.down;
            text.push_str(&format!("  ·  ↑ {up:.0} m  ↓ {down:.0} m"));
            if a.gaps != b.gaps {
                text.push_str("  ·  gaps");
            } else if length > 0. {
                text.push_str(&format!("  ·  {:+.1}%", (up - down) * 100. / length));
            }
        }
        if self.duration.is_some() {
            text.push_str(&format!(
                "  ·  {}",
                elapsed(self.axis(*b, true) - self.axis(*a, true))
            ));
        }
        Some(text)
    }
}

fn elapsed(ms: f64) -> String {
    let seconds = (ms / 1000.).round() as u64;
    format!(
        "{}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

#[derive(Clone, Copy, Default)]
struct Cursor {
    index: usize,
    fraction: f64,
}
impl Cursor {
    fn at(index: usize) -> Self {
        Self {
            index,
            fraction: 0.,
        }
    }
    fn nearest(self) -> usize {
        self.index + usize::from(self.fraction >= 0.5)
    }
    fn mix(self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.fraction
    }
    fn point(self, trace: &Trace) -> Option<Point> {
        let mut a = *trace.points.get(self.index)?;
        if self.fraction > 0.
            && let Some(b) = trace.points.get(self.index + 1)
        {
            a.at = a.at.at_distance(
                a.at.bearing(b.at),
                (b.distance - a.distance) * self.fraction,
            )?;
            a.z = if self.fraction == 1. {
                b.z
            } else {
                a.z.zip(b.z).map(|(x, y)| self.mix(x, y))
            };
            a.distance = self.mix(a.distance, b.distance);
            a.ms =
                a.ms.zip(b.ms)
                    .map(|(x, y)| self.mix(x as f64, y as f64).round() as i64);
        }
        Some(a)
    }
}

#[derive(Default)]
struct Controls {
    cursor: Cursor,
    anchor: Option<usize>,
    time: bool,
    grades: bool,
    replay_ms: Option<f64>,
    speed: usize,
}

impl Controls {
    fn range(&self) -> Option<(usize, usize)> {
        let a = self.anchor?;
        let b = self.cursor.nearest();
        (a != b).then_some((a.min(b), a.max(b)))
    }
}

#[derive(Default)]
pub(super) struct Dock {
    dem: Option<Arc<Dem>>,
    /// Where `dem` was opened from, so engine commands can read heights too.
    dem_path: Option<std::path::PathBuf>,
    key: Option<(ItemId, i64)>,
    result: Option<Result<Trace, String>>,
    worker: Option<mpsc::Receiver<Result<Trace, String>>>,
    controls: Controls,
}

impl Dock {
    pub fn pending(&self) -> bool {
        self.worker.is_some()
    }
    pub fn close(&mut self) {
        self.controls.replay_ms = None;
        self.worker = None;
        self.key = None;
        self.result = None;
    }

    fn update(&mut self, item: &Item) {
        let key = Some((item.id, item.modified_at));
        if self.key != key {
            self.close();
            self.controls = Controls::default();
            self.key = key;
            let (tx, rx) = mpsc::channel();
            let geometry = item.geometry.clone();
            let dem = self.dem.clone();
            match std::thread::Builder::new()
                .name("profile".into())
                .spawn(move || {
                    let _ = tx.send(Trace::build(&geometry, dem.as_deref()));
                }) {
                Ok(_) => self.worker = Some(rx),
                Err(e) => self.result = Some(Err(e.to_string())),
            }
        }
        if let Some(rx) = &self.worker {
            match rx.try_recv() {
                Ok(result) => self.result = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.result = Some(Err("Profile worker unavailable".into()))
                }
                Err(mpsc::TryRecvError::Empty) => return,
            }
            self.worker = None;
        }
    }
}

impl Desktop {
    pub fn dem(&self) -> Option<Arc<Dem>> {
        self.profile.dem.clone()
    }

    /// Makes tracks from the given routes (engine `item.route_to_track`), with
    /// heights when elevation data is loaded, and selects the new tracks.
    pub(super) fn route_to_track(&mut self, items: Vec<ItemId>) {
        let mut args = serde_json::json!({ "items": items });
        if let Some(path) = &self.profile.dem_path {
            args["dem"] = serde_json::json!(path);
        }
        match self.engine.run("item.route_to_track", args) {
            Ok(outcome) => {
                self.notify(outcome.message);
                self.refresh();
                let made: Vec<ItemId> = outcome
                    .created
                    .iter()
                    .filter_map(|id| id.parse().ok().map(ItemId))
                    .collect();
                if let Some(first) = made.first() {
                    self.select(*first, false, false);
                    self.browser.reveal = Some(*first);
                }
            }
            Err(e) => self.notify(e.to_string()),
        }
    }

    pub fn load_dem(&mut self, path: &Path) -> io::Result<()> {
        self.profile.dem = Some(Arc::new(Dem::open(path)?));
        self.profile.dem_path = Some(path.to_owned());
        self.routing.terrain = self.profile.dem.clone();
        self.profile.close();
        Ok(())
    }

    /// Inclusive track indices, flattened across segments. A cursor alone is
    /// represented by equal endpoints for split-at-cursor actions.
    pub fn profile_range(&self) -> Option<(ItemId, usize, usize)> {
        let (id, modified) = self.profile.key?;
        if !self.layout.profile || self.engine.view.selection.as_slice() != [id] {
            return None;
        }
        let item = &self.browser.row(id)?.item;
        if item.modified_at != modified || !matches!(item.geometry, Geometry::Track { .. }) {
            return None;
        }
        self.profile.result.as_ref()?.as_ref().ok()?;
        let c = &self.profile.controls;
        let i = c.cursor.nearest();
        let (start, end) = c.range().unwrap_or((i, i));
        Some((id, start, end))
    }
}

struct Chart<'a> {
    trace: &'a Trace,
    theme: &'a Theme,
    camera: Camera,
    map: Rect,
    rect: Rect,
}

impl Chart<'_> {
    fn map_point(&self, point: Point) -> Pos2 {
        self.map.center() + self.camera.offset(point.at)
    }

    fn on_map(&self, p: Pos2) -> Option<Cursor> {
        let mut closest = self.theme.hit_radius;
        let mut result = None;
        for (i, (a, b)) in self
            .trace
            .points
            .iter()
            .zip(self.trace.points.iter().skip(1))
            .enumerate()
        {
            if a.segment != b.segment {
                continue;
            }
            let origin = self.map_point(*a);
            let d = self.map_point(*b) - origin;
            if d.length_sq() == 0.
                || (self.camera.rotation().inverse() * d).x.abs() > self.camera.world() as f32 * 0.5
            {
                continue;
            }
            let t = ((p - origin).dot(d) / d.length_sq()).clamp(0., 1.);
            let distance = (origin + d * t).distance(p);
            if distance <= closest {
                closest = distance;
                result = Some(Cursor {
                    index: i,
                    fraction: f64::from(t),
                });
            }
        }
        result
    }

    fn x(&self, p: Point, time: bool) -> f32 {
        self.rect.left()
            + self.rect.width()
                * (self.trace.axis(p, time) / self.trace.end(time).max(f64::EPSILON)) as f32
    }

    fn y(&self, z: f64) -> f32 {
        let Some((lo, hi)) = self.trace.heights else {
            return self.rect.center().y;
        };
        self.rect.center().y
            - self.rect.height() * ((z - (hi + lo) * 0.5) / (hi - lo).max(1.)) as f32
    }

    fn input(&self, ui: &Ui, state: &mut Controls) -> egui::Response {
        let r = ui.interact(
            self.rect,
            ui.id().with("profile-plot"),
            egui::Sense::click_and_drag(),
        );
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                r.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            )
        });
        let locate = |p: Pos2| {
            let frac = ((p.x - self.rect.left()) / self.rect.width()).clamp(0., 1.);
            self.trace
                .locate(f64::from(frac) * self.trace.end(state.time), state.time)
        };
        if r.drag_started() {
            state.anchor = ui
                .input(|s| s.pointer.press_origin())
                .map(|p| locate(p).nearest());
            r.request_focus();
        }
        if r.clicked() {
            state.anchor = None;
            r.request_focus();
        }
        if (r.dragged() || r.drag_stopped() || r.clicked())
            && let Some(p) = r.interact_pointer_pos()
        {
            state.replay_ms = None;
            state.cursor = locate(p);
            if r.drag_stopped() {
                state.cursor = Cursor::at(state.cursor.nearest());
            }
        } else if state.replay_ms.is_none()
            && state.range().is_none()
            && ui.input(|s| s.pointer.delta() != egui::Vec2::ZERO)
        {
            if let Some(p) = r.hover_pos() {
                state.cursor = locate(p);
            } else if let Some(p) = ui
                .input(|s| s.pointer.hover_pos())
                .filter(|p| self.map.contains(*p))
                && let Some(cursor) = self.on_map(p)
            {
                state.cursor = cursor;
            }
        }
        if r.has_focus() {
            let (left, right, extend) = ui.input(|s| {
                (
                    s.key_pressed(Key::ArrowLeft),
                    s.key_pressed(Key::ArrowRight),
                    s.modifiers.shift,
                )
            });
            if left || right {
                state.replay_ms = None;
                let old = state.cursor.nearest();
                if extend {
                    state.anchor.get_or_insert(old);
                } else {
                    state.anchor = None;
                }
                let last = self.trace.points.len().saturating_sub(1);
                state.cursor = Cursor::at(if left {
                    old.saturating_sub(1)
                } else {
                    (old + 1).min(last)
                });
            }
        }
        r.on_hover_cursor(egui::CursorIcon::Crosshair)
    }

    fn draw(&self, ui: &Ui, state: &Controls, r: &egui::Response) {
        let t = self.theme;
        let paint = ui.painter();
        let map = ui.painter_at(self.map);
        let trace = self.trace;
        let range = state.range();
        let plot = self.rect;
        let label = |p, align, text: String| paint.text(p, align, text, t.small.clone(), t.muted);
        for y in [plot.top(), plot.center().y, plot.bottom()] {
            paint.hline(plot.x_range(), y, Stroke::new(t.hairline, t.line));
        }
        if let Some((lo, hi)) = trace.heights {
            label(
                plot.left_top() - vec2(t.corner, 0.),
                Align2::RIGHT_CENTER,
                format!("{hi:.0} m"),
            );
            label(
                plot.left_bottom() - vec2(t.corner, 0.),
                Align2::RIGHT_CENTER,
                format!("{lo:.0} m"),
            );
        } else {
            let hint = if trace.terrain {
                "No terrain coverage"
            } else {
                "No recorded heights · Use --dem for terrain"
            };
            paint.text(
                plot.center(),
                Align2::CENTER_CENTER,
                hint,
                t.small.clone(),
                t.muted,
            );
        }
        let end = trace.end(state.time);
        for n in 0..=4 {
            let f = f64::from(n) / 4.;
            let text = if state.time {
                elapsed(f * end)
            } else {
                format!("{:.2} km", f * end / 1000.)
            };
            let align = match n {
                0 => Align2::LEFT_TOP,
                4 => Align2::RIGHT_TOP,
                _ => Align2::CENTER_TOP,
            };
            label(
                pos2(
                    plot.left() + plot.width() * f as f32,
                    plot.bottom() + t.bold,
                ),
                align,
                text,
            );
        }
        if let Some((first, last)) = range
            && let Some((a, b)) = trace.points.get(first).zip(trace.points.get(last))
        {
            let band = Rect::from_min_max(
                pos2(self.x(*a, state.time), plot.top()),
                pos2(self.x(*b, state.time), plot.bottom()),
            );
            paint.rect_filled(band, 0., t.accent.linear_multiply(0.18));
            for x in [band.left(), band.right()] {
                paint.vline(x, plot.y_range(), Stroke::new(t.bold, t.accent));
            }
        }
        for (i, (a, b)) in trace
            .points
            .iter()
            .zip(trace.points.iter().skip(1))
            .enumerate()
        {
            if a.segment != b.segment {
                continue;
            }
            let selected = range.is_some_and(|(first, last)| i >= first && i < last);
            if selected {
                let edge = [self.map_point(*a), self.map_point(*b)];
                map.line_segment(edge, Stroke::new(t.hit_radius, t.raster));
                map.line_segment(edge, Stroke::new(t.path_width + t.bold, t.pin));
            }
            let Some((za, zb)) = a.z.zip(b.z) else {
                continue;
            };
            let from = pos2(self.x(*a, state.time), self.y(za));
            let to = pos2(self.x(*b, state.time), self.y(zb));
            let color = if state.grades
                && (zb - za).abs() >= 0.1 * (b.distance - a.distance)
                && b.distance > a.distance
            {
                if zb > za { t.needle } else { t.route }
            } else {
                t.accent
            };
            paint.add(egui::Shape::convex_polygon(
                vec![
                    from,
                    to,
                    pos2(to.x, plot.bottom()),
                    pos2(from.x, plot.bottom()),
                ],
                color.linear_multiply(0.16),
                Stroke::NONE,
            ));
            paint.line_segment(
                [from, to],
                Stroke::new(if selected { t.path_width } else { t.bold }, color),
            );
        }
        if let Some(p) = state.cursor.point(trace) {
            let x = self.x(p, state.time);
            paint.vline(x, plot.y_range(), Stroke::new(t.icon, t.text));
            if let Some(z) = p.z {
                paint.circle(
                    pos2(x, self.y(z)),
                    t.corner,
                    t.pin,
                    Stroke::new(t.bold, t.raster),
                );
            }
            map.circle(
                self.map_point(p),
                t.hit_radius,
                t.pin,
                Stroke::new(t.bold, t.raster),
            );
        }
        if r.has_focus() {
            paint.rect_stroke(
                plot.expand(t.bold),
                0.,
                Stroke::new(t.bold, t.accent),
                StrokeKind::Inside,
            );
        }
    }
}

const SPEEDS: [u32; 5] = [1, 5, 10, 50, 100];

impl Desktop {
    pub(super) fn profile_panel(&mut self, ui: &Ui, t: &Theme, map: Rect, bottom: f32) {
        let area = Rect::from_min_max(map.left_bottom(), pos2(map.right(), bottom));
        let row = match self.engine.view.selection.as_slice() {
            [id] if self.browser.view != View::Trash => self.browser.row(*id),
            _ => None,
        };
        let empty =
            |open: &mut bool, label: &str| pane(ui, t, area, "Elevation profile", label, open);
        let Some(row) = row.filter(|r| !matches!(r.item.geometry, Geometry::Waypoint { .. }))
        else {
            self.profile.close();
            empty(&mut self.layout.profile, "No elevation data");
            return;
        };
        self.profile.update(&row.item);
        let trace = match &self.profile.result {
            Some(Ok(trace)) => trace,
            Some(Err(message)) => {
                empty(&mut self.layout.profile, message);
                return;
            }
            None => {
                empty(&mut self.layout.profile, "Preparing elevation profile…");
                return;
            }
        };
        let controls = &mut self.profile.controls;
        let compact = area.width() < t.side * 3.;
        let mut x = area.left() + t.corner;
        let mut control = |caption: &str, name: &str, selected: bool| {
            let width = ui
                .painter()
                .layout_no_wrap(caption.into(), t.body.clone(), t.text)
                .size()
                .x
                + t.gap;
            let rect = Rect::from_min_size(
                pos2(x, area.top() + t.bold),
                vec2(width, t.control - 2. * t.bold),
            );
            x += width + t.corner;
            button(ui, t, rect, caption, name, selected)
        };
        ui.painter().rect_filled(area, 0., t.panel);
        let title = if compact {
            "Profile"
        } else if trace.terrain {
            "Terrain profile"
        } else {
            "Elevation profile"
        };
        let close = control(title, "Collapse Elevation profile", false);
        ui.ctx()
            .accesskit_node_builder(close.id, |n| n.set_expanded(true));
        if close.clicked() {
            self.layout.profile = false;
            return;
        }
        if let Some(duration) = trace.duration {
            let axis = control(
                if controls.time { "Time" } else { "Distance" },
                "Switch profile between distance and time",
                false,
            );
            if axis.clicked() {
                controls.time = !controls.time;
            }
            ui.ctx()
                .accesskit_node_builder(axis.id, |n| n.set_toggled(toggled(controls.time)));
            let play = control(
                if controls.replay_ms.is_some() {
                    "Pause"
                } else {
                    "Play"
                },
                "Play or pause track",
                false,
            );
            if play.clicked() {
                controls.anchor = None;
                if controls.replay_ms.take().is_none() {
                    let start = controls
                        .cursor
                        .point(trace)
                        .map_or(0., |p| trace.axis(p, true));
                    controls.replay_ms = Some(if start >= duration { 0. } else { start });
                }
            }
            ui.ctx().accesskit_node_builder(play.id, |n| {
                n.set_toggled(toggled(controls.replay_ms.is_some()))
            });
            let speed = SPEEDS.get(controls.speed).copied().unwrap_or(1);
            let speed_button = control(&format!("{speed}×"), "Change replay speed", false);
            ui.ctx()
                .accesskit_node_builder(speed_button.id, |n| n.set_value(format!("{speed}×")));
            if speed_button.clicked() {
                controls.speed = (controls.speed + 1) % SPEEDS.len();
            }
            if let Some(ms) = controls.replay_ms {
                let next = ms + ui.input(|s| f64::from(s.stable_dt)) * 1000. * f64::from(speed);
                controls.cursor = trace.locate(next, true);
                controls.replay_ms = (next < duration).then_some(next);
                ui.ctx().request_repaint();
            }
        }
        let grade = control(
            if compact { "%" } else { "Grade" },
            "Show steep grade bands",
            controls.grades,
        );
        if grade.clicked() {
            controls.grades = !controls.grades;
        }
        ui.ctx()
            .accesskit_node_builder(grade.id, |n| n.set_toggled(toggled(controls.grades)));
        let copy = controls.range().is_some()
            && control(
                if compact { "Copy" } else { "New track" },
                "New track from profile range",
                false,
            )
            .clicked();
        let plot = Rect::from_min_max(
            area.min + vec2(t.control + t.gap * 2., t.control + t.gap),
            area.max - vec2(t.gap, t.control + t.gap),
        );
        let chart = Chart {
            trace,
            theme: t,
            camera: self.camera,
            map,
            rect: plot,
        };
        let response = chart.input(ui, controls);
        let id = row.item.id;
        let track = matches!(row.item.geometry, Geometry::Track { .. });
        if let Some((index, at)) = self.split.marker(id) {
            let index = if track {
                Some(index)
            } else {
                trace
                    .points
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| a.at.distance(at).total_cmp(&b.at.distance(at)))
                    .map(|(i, _)| i)
            };
            if let Some(index) = index {
                controls.replay_ms = None;
                controls.anchor = None;
                controls.cursor = Cursor::at(index);
            }
        }
        chart.draw(ui, controls, &response);
        let at = controls.cursor.point(trace);
        let index = controls.cursor.nearest();
        let split_enabled = crate::split::count(&row.item.geometry) >= 3 && at.is_some();
        let mut split =
            split_enabled && control("Split here", "Split Here at Profile Cursor", false).clicked();
        response.context_menu(|ui| {
            if ui
                .add_enabled(split_enabled, egui::Button::new("Split Here"))
                .clicked()
            {
                split = true;
                ui.close();
            }
        });
        let (start, end) = controls
            .range()
            .unwrap_or((0, trace.points.len().saturating_sub(1)));
        let summary = trace.summary(start, end).unwrap_or_default();
        let prefix = if controls.range().is_some() {
            "Range"
        } else {
            "Total"
        };
        let reading = controls.cursor.point(trace).map_or_else(String::new, |p| {
            let h =
                p.z.map_or_else(|| "height unavailable".into(), |z| format!("{z:.0} m"));
            format!("{:.2} km · {h}", p.distance / 1000.)
        });
        let value = format!("{prefix} · {summary}");
        let mut description = format!(
            "Elevation profile. {reading}. {value}. Arrow keys move. Shift and arrows select a range."
        );
        let legend = "Steep grades · up ≥10% · down ≤−10%";
        if controls.grades {
            description.push(' ');
            description.push_str(legend);
        }
        if trace.duration.is_none() {
            description.push_str(" No complete increasing timestamps for time view or replay.");
        }
        if trace.heights.is_none() {
            description.push_str(" No elevation data.");
        }
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, &description));
        node(ui, response.id, Role::Slider, &description);
        ui.ctx().accesskit_node_builder(response.id, |n| {
            n.set_numeric_value(controls.cursor.nearest() as f64);
            n.set_min_numeric_value(0.);
            n.set_max_numeric_value(trace.points.len().saturating_sub(1) as f64);
            n.set_value(reading.clone());
        });
        let y = area.bottom() - t.gap;
        ui.painter().text(
            pos2(area.left() + t.gap, y),
            Align2::LEFT_CENTER,
            value,
            t.small.clone(),
            t.text,
        );
        if !compact {
            ui.painter().text(
                pos2(area.right() - t.gap, y),
                Align2::RIGHT_CENTER,
                if controls.grades { legend } else { &reading },
                t.small.clone(),
                t.muted,
            );
        }
        if split && let Some(at) = at {
            self.split_at_profile(id, index, at.at);
        } else if copy && let Some(points) = trace.points.get(start..=end) {
            if matches!(row.item.geometry, Geometry::Track { .. }) {
                let args =
                    serde_json::json!({"item":row.item.id,"start":start,"end":end,"copy":true});
                if let Err(message) = self.submit_track_change("track.trim", args) {
                    self.notify(message);
                }
            } else {
                let geometry = copy_track(points);
                self.add_geometry("Profile range", geometry);
            }
        }
    }
}

fn copy_track(points: &[Point]) -> Geometry {
    let segments = points
        .chunk_by(|a, b| a.segment == b.segment)
        .map(|part| Segment {
            points: part.iter().map(|p| p.at).collect(),
            elevation: part.iter().map(|p| p.z).collect(),
            times: part
                .iter()
                .map(|p| p.ms)
                .collect::<Option<Vec<_>>>()
                .unwrap_or_default(),
        })
        .collect();
    Geometry::Track { segments }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_totals_partition_the_walk_and_ignore_gaps() -> Result<(), String> {
        let mut data = Trace::default();
        for (i, (segment, z)) in [
            (0, Some(300.)),
            (0, Some(350.)),
            (0, None),
            (0, Some(450.)),
            (1, Some(600.)),
            (1, Some(630.)),
            (1, Some(610.)),
        ]
        .into_iter()
        .enumerate()
        {
            data.push(
                segment,
                Coord::new(0., i as f64 / 100.).ok_or("bad position")?,
                z,
                None,
            );
        }
        let Some(last) = data.points.last() else {
            return Err("no trace".into());
        };
        assert_eq!((last.up, last.down), (80., 20.));
        assert_eq!(last.gaps, 2);
        let mut total = 0.;
        let mut distance = 0.;
        for (a, b) in [(0, 1), (1, 4), (4, 6)] {
            let line = copy_track(&data.points[a..=b]);
            let part = Trace::build(&line, None)?;
            let end = part.points.last().ok_or("missing range")?;
            total += end.up;
            distance += end.distance;
        }
        assert_eq!(total, last.up);
        assert!((distance - last.distance).abs() < 0.001);
        assert!(
            data.summary(0, 6)
                .is_some_and(|s| s.contains("gaps") && !s.contains('%'))
        );
        Ok(())
    }

    #[test]
    fn time_axis_requires_complete_ordered_samples() -> Result<(), String> {
        let points = (0..3)
            .filter_map(|i| Coord::new(0., i as f64 / 100.))
            .collect::<Vec<_>>();
        let build = |times| {
            Trace::build(
                &Geometry::Track {
                    segments: vec![Segment {
                        points: points.clone(),
                        times,
                        ..Default::default()
                    }],
                },
                None,
            )
        };
        for times in [vec![], vec![0, 20], vec![100, 100, 100], vec![0, 200, 100]] {
            assert!(build(times)?.duration.is_none());
        }
        let trace = build(vec![0, 10_000, 100_000])?;
        assert_eq!(trace.locate(trace.end(true) * 0.1, true).nearest(), 1);
        assert_eq!(trace.locate(trace.end(false) * 0.1, false).nearest(), 0);
        let mid = trace
            .locate(55_000., true)
            .point(&trace)
            .ok_or("no cursor")?;
        assert!((mid.distance / trace.end(false) - 0.75).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn hgt_samples_a_route_interior_without_mutating_the_route()
    -> Result<(), Box<dyn std::error::Error>> {
        let out = std::env::temp_dir().join(format!("mc-profile-hgt-{}", std::process::id()));
        std::fs::create_dir(&out)?;
        let grid = (0..1201_i16)
            .flat_map(i16::to_be_bytes)
            .collect::<Vec<_>>()
            .repeat(1201);
        std::fs::write(out.join("N00E000.hgt"), grid)?;
        let dem = Dem::open(&out)?;
        let a = Coord::new(0.5, 0.5).ok_or("missing A")?;
        let b = Coord::new(0.5, 0.51).ok_or("missing B")?;
        let line = Geometry::Route {
            path: vec![a, b],
            points: vec![],
        };
        let distance_only = Trace::build(&line, None)?;
        assert_eq!(
            distance_only
                .points
                .iter()
                .map(|point| point.at)
                .collect::<Vec<_>>(),
            vec![a, b]
        );
        assert!(distance_only.heights.is_none() && !distance_only.terrain);
        let trace = Trace::build(&line, Some(&dem))?;
        assert!(trace.points.len() > 2 && trace.terrain);
        assert!(
            trace
                .points
                .last()
                .is_some_and(|p| p.up > 0. && p.down == 0.)
        );
        std::fs::remove_dir_all(out)?;
        Ok(())
    }
}
