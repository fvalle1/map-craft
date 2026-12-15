//! Inline route planning. The worker owns a Plan for the life of a draft, so a
//! long search cannot stall egui and moving a point keeps unrelated legs intact.
use crate::{Camera, Desktop, Theme, button, node, overlay::clip};
use eframe::egui::{self, Align2, Pos2, Rect, Stroke, Ui, accesskit::Role, vec2};
use geo::Coord;
use library::{Geometry, RoutePoint};
use route::{Activity, Graph, Leg, Mode, NoElevation, Plan, PointKind, Profile, Stats, Status};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};

enum Edit {
    Add(Coord, Mode),
    Replan(Vec<(route::RoutePoint, Mode)>),
    Pop,
    Straight(usize),
    Shape(Handle, Coord),
}

#[derive(Clone, Copy)]
enum Handle {
    Point(usize),
    Leg(usize),
}

#[derive(Default)]
struct Preview {
    activity: Activity,
    points: Vec<RoutePoint>,
    controls: Vec<(route::RoutePoint, Mode)>,
    legs: Vec<Arc<Leg>>,
    stats: Stats,
    source: Option<String>,
    error: Option<&'static str>,
}

impl Preview {
    fn apply(plan: &mut Plan<'_>, edit: Edit) -> Self {
        let direct = plan.profile().activity == Activity::Direct;
        let result = match edit {
            Edit::Replan(stops) => stops
                .into_iter()
                .filter(|(point, _)| !direct || point.kind == PointKind::Via)
                .try_for_each(|(point, mode)| plan.push(point, mode)),
            Edit::Add(at, mode) => plan.push(route::RoutePoint::via(at), mode),
            Edit::Pop => {
                plan.pop();
                Ok(())
            }
            Edit::Straight(i) => plan.set_mode(i, Mode::Straight),
            Edit::Shape(Handle::Point(i), at) => plan.move_point(i, at),
            Edit::Shape(Handle::Leg(i), at) => plan.insert_shaping(i, at),
        };
        Self::from_plan(plan, result.err(), None)
    }

    fn from_plan(plan: &Plan, error: Option<&'static str>, source: Option<String>) -> Self {
        // Keep control points exactly on the snapped path, including where an
        // explicitly straight leg meets a routed one.
        let points = plan
            .points()
            .iter()
            .enumerate()
            .map(|(i, point)| {
                let at = plan
                    .legs()
                    .get(i)
                    .and_then(|leg| leg.geometry.first())
                    .or_else(|| plan.legs().get(i.checked_sub(1)?)?.geometry.last())
                    .copied()
                    .unwrap_or(point.position);
                RoutePoint {
                    at,
                    shaping: point.kind == PointKind::Shaping,
                }
            })
            .collect();
        Self {
            activity: plan.profile().activity,
            points,
            controls: plan
                .points()
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let mode = i
                        .checked_sub(1)
                        .and_then(|j| plan.modes().get(j))
                        .copied()
                        .unwrap_or(Mode::Routed);
                    (*p, mode)
                })
                .collect(),
            legs: plan.legs().to_vec(),
            stats: plan.stats(),
            error,
            source,
        }
    }

    fn failure(&self) -> Option<(usize, String)> {
        self.legs
            .iter()
            .enumerate()
            .find_map(|(i, leg)| match leg.status {
                Status::Failed(reason) => Some((i, self.activity.failure(reason).into())),
                Status::Routed if leg.stats.distance_m == 0. => {
                    Some((i, "both points snap to the same place".into()))
                }
                _ => None,
            })
    }

    fn geometry(&self) -> Option<Geometry> {
        if self.points.len() < 2 || self.failure().is_some() {
            return None;
        }
        let mut path: Vec<_> = self
            .legs
            .iter()
            .flat_map(|leg| leg.geometry.iter().copied())
            .collect();
        path.dedup();
        let mut points = self.points.clone();
        if let Some(last) = points.last_mut() {
            last.shaping = false;
        }
        Some(Geometry::Route { points, path })
    }
}

struct Worker {
    edits: mpsc::Sender<Edit>,
    updates: mpsc::Receiver<Preview>,
    pending: usize,
}

impl Worker {
    fn start(
        graph: Arc<Graph>,
        map: Option<PathBuf>,
        profile: Profile,
        terrain: Option<Arc<dem::Dem>>,
    ) -> io::Result<Self> {
        let (edits, requests) = mpsc::channel();
        let (results, updates) = mpsc::channel();
        std::thread::Builder::new()
            .name("route".into())
            .spawn(move || {
                let elevation: &dyn route::ElevationSource = match terrain.as_deref() {
                    Some(dem) => dem,
                    None => &NoElevation,
                };
                let Ok(mut plan) = Plan::new(&graph, &profile, elevation) else {
                    return;
                };
                for edit in requests {
                    // For a map the control point list survives changes in
                    // graph extent. Re-snap it on the worker, never in egui.
                    let mut preview = Preview::apply(&mut plan, edit);
                    if let Some(path) = &map
                        && profile.activity != Activity::Direct
                    {
                        match engine::plan_route(
                            &graph,
                            Some(path),
                            &preview.controls,
                            &profile,
                            elevation,
                            |p, source| {
                                Preview::from_plan(
                                    p,
                                    preview.error,
                                    source.map(|s| s.description.clone()),
                                )
                            },
                        ) {
                            Ok(updated) => preview = updated,
                            Err(e) => preview.source = Some(e.to_string()),
                        }
                    }
                    if results.send(preview).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            edits,
            updates,
            pending: 0,
        })
    }
}

#[derive(Default)]
pub(super) struct Routing {
    pub graph: Arc<Graph>,
    map: Option<PathBuf>,
    pub profile: Profile,
    pub terrain: Option<Arc<dem::Dem>>,
    worker: Option<Worker>,
    preview: Preview,
    drag: Option<Handle>,
    finish: bool,
}

impl Routing {
    pub fn source_note(&self) -> Option<&str> {
        self.preview.source.as_deref()
    }

    pub fn set_map(&mut self, map: Option<&Path>) {
        if self.map.as_deref() != map && !self.pending() {
            self.map = map.map(Path::to_owned);
            if self.edges() == 0 && self.profile.activity != Activity::Direct {
                let controls = std::mem::take(&mut self.preview.controls);
                self.clear();
                if !controls.is_empty() {
                    self.edit(Edit::Replan(controls));
                }
            }
        }
    }
    pub fn edges(&self) -> usize {
        self.graph.edge_count()
    }
    pub fn has_draft(&self) -> bool {
        !self.preview.points.is_empty() || self.pending()
    }
    pub fn configure(
        &mut self,
        graph: Option<Graph>,
        profile: Profile,
        terrain: Option<Arc<dem::Dem>>,
    ) {
        if let Some(graph) = graph {
            self.graph = Arc::new(graph);
        }
        self.profile = profile;
        self.terrain = terrain;
        let controls = std::mem::take(&mut self.preview.controls);
        self.clear();
        if !controls.is_empty() {
            self.edit(Edit::Replan(controls));
        }
    }
    pub fn clear(&mut self) {
        // Dropping the receiver also discards results from a cancelled search.
        self.worker = None;
        self.preview = Preview::default();
        self.drag = None;
        self.finish = false;
    }

    pub fn pending(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| w.pending > 0)
    }

    fn edit(&mut self, edit: Edit) {
        self.finish = false;
        if self.worker.is_none() {
            self.worker = Worker::start(
                self.graph.clone(),
                if self.edges() == 0 {
                    self.map.clone()
                } else {
                    None
                },
                self.profile.clone(),
                self.terrain.clone(),
            )
            .ok();
        }
        if let Some(worker) = &mut self.worker
            && worker.edits.send(edit).is_ok()
        {
            worker.pending += 1;
        } else {
            self.unavailable();
        }
    }

    fn unavailable(&mut self) {
        self.clear();
        self.preview.error = Some("Routing worker unavailable. Try again.");
    }

    pub fn add(&mut self, at: Coord, straight: bool) {
        self.edit(Edit::Add(
            at,
            if straight {
                Mode::Straight
            } else {
                Mode::Routed
            },
        ));
    }

    pub fn pop(&mut self) {
        self.edit(Edit::Pop);
    }

    pub fn shape_last(&mut self, at: Coord) {
        if !self.pending()
            && let Some(i) = self.preview.legs.len().checked_sub(1)
        {
            self.edit(Edit::Shape(Handle::Leg(i), at));
        }
    }

    pub fn straight_legs(&self) -> impl Iterator<Item = usize> + '_ {
        self.preview
            .legs
            .iter()
            .enumerate()
            .filter_map(|(i, leg)| (leg.status == Status::Straight).then_some(i + 1))
    }

    fn message(&self) -> String {
        let activity = self.profile.activity.label();
        if self.pending() {
            return format!("Calculating route · {activity}…");
        }
        if let Some(error) = self.preview.error {
            return error.into();
        }
        let missing =
            self.profile.activity != Activity::Direct && self.edges() == 0 && self.map.is_none();
        let source = self
            .source_note()
            .map_or_else(String::new, |s| format!(" · {s}"));
        if let Some((i, reason)) = self.preview.failure() {
            let why = if missing {
                "no graph loaded. File → Plan route or --graph"
            } else {
                &reason
            };
            return format!("Leg {} failed · {why}{source}", i + 1);
        }
        if self.preview.legs.is_empty() {
            return if missing {
                "Choose a routable .gmap in Layers, a local OSM extract or Direct in Plan route."
                    .into()
            } else {
                format!("{activity} · Click or press A at centre · Alt for straight")
            };
        }
        let straight = self.straight_legs().count();
        let summary = if straight > 0 {
            format!(" · {straight} straight")
        } else {
            String::new()
        };
        format!(
            "{activity} · {} points{summary} · Drag the line to shape{source}",
            self.preview.points.len()
        )
    }

    pub fn estimate(&self) -> Option<String> {
        let stats = self.preview.stats;
        if self.pending() || self.preview.failure().is_some() || self.preview.legs.is_empty() {
            return None;
        }
        let terrain = if self.terrain.is_none() || stats.flat_fallback_m >= stats.distance_m {
            "no elevation".into()
        } else {
            format!(
                "+{:.0} / −{:.0} m{}",
                stats.ascent_m,
                stats.descent_m,
                if stats.flat_fallback_m > 0. {
                    " partial"
                } else {
                    ""
                }
            )
        };
        Some(format!(
            "{:.2} km · est. {:.0} min · {} {:.1} · {terrain}",
            stats.distance_m / 1000.,
            (stats.seconds / 60.).ceil(),
            self.profile.activity.model(),
            self.profile.pace
        ))
    }
}

impl Desktop {
    pub fn load_graph(&mut self, path: &Path) -> io::Result<()> {
        let graph = Graph::load(&std::fs::read(path)?)?;
        if graph.edge_count() == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "empty routing graph",
            ));
        }
        self.routing.clear();
        self.routing.graph = Arc::new(graph);
        Ok(())
    }

    pub(super) fn finish_route(&mut self) {
        if self.routing.pending() {
            self.routing.finish = true;
        } else if let Some(geometry) = self.routing.preview.geometry() {
            self.add_geometry("Route", geometry);
        } else if self.routing.preview.points.len() < 2 {
            self.routing.preview.error = Some("Add at least two points to finish");
        }
    }

    pub(super) fn poll_route(&mut self) {
        if let Some(worker) = &mut self.routing.worker {
            while worker.pending > 0 {
                match worker.updates.try_recv() {
                    Ok(preview) => {
                        worker.pending -= 1;
                        self.routing.preview = preview;
                    }
                    Err(mpsc::TryRecvError::Empty) => return,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.routing.unavailable();
                        return;
                    }
                }
            }
        }
        self.routing.set_map(self.loader.source().network_path());
        if std::mem::take(&mut self.routing.finish) {
            self.finish_route();
        }
    }
}

impl Preview {
    // Use the same projected segments for picking and painting. Clip before
    // dashing failed legs so a zoomed-in world never generates huge meshes.
    fn segments(
        &self,
        camera: Camera,
        area: Rect,
        mut visit: impl FnMut(usize, Status, [Pos2; 2]),
    ) {
        for (i, leg) in self.legs.iter().enumerate() {
            let mut segment = |a, b| {
                let a = area.center() + camera.offset(a);
                let b = area.center() + camera.offset(b);
                if (camera.rotation().inverse() * (b - a)).x.abs() <= camera.world() as f32 * 0.5
                    && let Some((a, b)) = clip(a, b, area)
                    && a.distance_sq(b) > 0.
                {
                    visit(i, leg.status, [a, b]);
                }
            };
            if matches!(leg.status, Status::Failed(_)) {
                if let Some((a, b)) = self.points.get(i).zip(self.points.get(i + 1)) {
                    segment(a.at, b.at);
                }
            } else {
                for (&a, &b) in leg.geometry.iter().zip(leg.geometry.iter().skip(1)) {
                    segment(a, b);
                }
            }
        }
    }

    fn pick(&self, camera: Camera, area: Rect, at: Pos2, radius: f32) -> Option<Handle> {
        if let Some(i) = self
            .points
            .iter()
            .position(|p| (area.center() + camera.offset(p.at)).distance(at) <= radius)
        {
            return Some(Handle::Point(i));
        }
        let mut closest = radius;
        let mut handle = None;
        self.segments(camera, area, |i, _, [a, b]| {
            let d = b - a;
            let fraction = ((at - a).dot(d) / d.length_sq()).clamp(0., 1.);
            let distance = (a + d * fraction).distance(at);
            if distance <= closest {
                closest = distance;
                handle = Some(Handle::Leg(i));
            }
        });
        handle
    }
}

impl Routing {
    pub fn handle_drag(
        &mut self,
        r: &egui::Response,
        camera: Camera,
        area: Rect,
        t: &Theme,
    ) -> bool {
        if r.drag_started() && !self.pending() {
            self.drag = r
                .ctx
                .input(|s| s.pointer.press_origin())
                .and_then(|at| self.preview.pick(camera, area, at, t.hit_radius));
        }
        let Some(handle) = self.drag else {
            return false;
        };
        if r.drag_stopped() {
            self.drag = None;
            if let Some(at) = r.interact_pointer_pos().filter(|p| area.contains(*p)) {
                self.edit(Edit::Shape(handle, camera.at(at - area.center())));
            }
        }
        true
    }
}

impl Desktop {
    pub(super) fn draw_route(&mut self, ui: &Ui, t: &Theme, area: Rect) {
        let paint = ui.painter_at(area);
        let preview = &self.routing.preview;
        for outline in [true, false] {
            preview.segments(self.camera, area, |_, status, line| {
                if outline {
                    paint.line_segment(line, Stroke::new(t.path_width + t.bold * 2., t.raster));
                } else if matches!(status, Status::Failed(_)) {
                    paint.extend(egui::Shape::dashed_line(
                        &line,
                        Stroke::new(t.path_width, t.pin),
                        t.gap,
                        t.corner,
                    ));
                } else {
                    paint.line_segment(line, Stroke::new(t.path_width, t.route));
                    if status == Status::Straight {
                        let label = Rect::from_points(&line).center();
                        paint.text(
                            label - vec2(0., t.gap),
                            Align2::CENTER_CENTER,
                            "Straight",
                            t.small.clone(),
                            t.text,
                        );
                    }
                }
            });
        }
        let border = Stroke::new(t.bold, t.raster);
        for p in &preview.points {
            let at = area.center() + self.camera.offset(p.at);
            if p.shaping {
                let rect = Rect::from_center_size(at, egui::Vec2::splat(t.gap));
                paint.rect(rect, t.hairline, t.route, border, egui::StrokeKind::Inside);
            } else {
                paint.circle(at, t.corner, t.route, border);
            }
        }
        if self.routing.drag.is_some()
            && let Some(p) = self.cursor
        {
            paint.circle(
                area.center() + self.camera.offset(p),
                t.hit_radius,
                t.route,
                border,
            );
        }
        let c = area.center();
        for d in [vec2(t.corner, 0.), vec2(0., t.corner)] {
            paint.line_segment([c - d, c + d], Stroke::new(t.icon, t.text));
        }

        let failure = preview.failure();
        let action = if self.routing.pending() || preview.legs.is_empty() {
            None
        } else if failure.is_some() {
            Some(("Keep straight", "Keep this failed leg straight"))
        } else {
            Some(("Finish", "Finish route"))
        };
        let label = self.routing.message();
        let max_width = (area.width() - t.control - 3. * t.gap).max(t.control);
        let galley = paint.layout(
            label.clone(),
            t.body.clone(),
            t.text,
            max_width - 2. * t.gap,
        );
        let size = galley.size();
        let rect = Rect::from_min_size(
            area.min + vec2(t.gap, t.gap),
            vec2(size.x + 2. * t.gap, (size.y + t.gap).max(t.control)),
        );
        paint.rect_filled(rect, t.corner, t.surface);
        paint.galley(rect.center() - size * 0.5, galley, t.text);
        let id = ui.id().with("route-status");
        node(ui, id, Role::Status, &label);
        ui.ctx()
            .accesskit_node_builder(id, |n| n.set_live(egui::accesskit::Live::Polite));
        if let Some((caption, name)) = action {
            let width = paint
                .layout_no_wrap(caption.into(), t.body.clone(), t.text)
                .size()
                .x
                + t.gap * 2.;
            let start = if rect.width() + width + t.corner > max_width {
                rect.left_bottom() + vec2(0., t.corner)
            } else {
                rect.right_top() + vec2(t.corner, 0.)
            };
            if button(
                ui,
                t,
                Rect::from_min_size(start, vec2(width, t.control)),
                caption,
                name,
                true,
            )
            .clicked()
            {
                if let Some((i, _)) = failure {
                    self.routing.edit(Edit::Straight(i));
                    if let Some(id) = self.map_id {
                        ui.memory_mut(|m| m.request_focus(id));
                    }
                } else {
                    self.finish_route();
                }
            }
        }
    }
}
