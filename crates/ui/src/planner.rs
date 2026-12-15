//! Offline graph selection and route planning. The draft stays intact while
//! the user prepares a graph, validates stops or adjusts the cost profile.
use super::{
    Desktop, Theme,
    file_picker::{Choice, Picker, starting_directory},
    node,
};
use eframe::egui::{self, Key, Ui, accesskit::Role};
use geo::Coord;
use route::{Activity, Area, Graph, Optimize, Profile, Sac};
use std::{
    fs::File,
    io::{self, BufReader},
    path::Path,
    sync::mpsc,
    time::Duration,
};

fn read_graph(path: &Path, save: &str) -> io::Result<Graph> {
    let pbf = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pbf"));
    let graph = if pbf {
        Graph::build(&osm::read_pbf(BufReader::new(File::open(path)?))?)
    } else {
        Graph::load(&std::fs::read(path)?)?
    };
    if graph.edge_count() == 0 {
        return Err(io::Error::other("No routable ways found"));
    }
    if pbf && !save.is_empty() {
        let dest = Path::new(save);
        let dir = dest
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        graph.save(&mut file)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(dest).map_err(|e| e.error)?;
    }
    Ok(graph)
}
fn coord(text: &str) -> Result<Coord, String> {
    let pair = text
        .split_once(',')
        .and_then(|(a, b)| Coord::new(a.trim().parse().ok()?, b.trim().parse().ok()?));
    pair.ok_or_else(|| "Use WGS84 latitude, longitude in decimal degrees.".into())
}
fn area(text: &str) -> Result<Option<Area>, String> {
    let mut points = text
        .lines()
        .filter(|s| !s.trim().is_empty())
        .map(coord)
        .collect::<Result<Vec<_>, _>>()?;
    if points.is_empty() {
        return Ok(None);
    }
    if points.first() == points.last() {
        points.pop();
    }
    if points.len() > 500 || points.len() < 3 {
        return Err("Use 3 to 500 polygon vertices.".into());
    }
    if let Some(origin) = points.first() {
        let sum: f64 = points
            .iter()
            .zip(points.iter().cycle().skip(1))
            .map(|(a, b)| {
                origin.delta_lon(*a) * (b.lat() - origin.lat())
                    - origin.delta_lon(*b) * (a.lat() - origin.lat())
            })
            .sum();
        if sum.abs() <= f64::EPSILON {
            return Err("The avoidance polygon has no area.".into());
        }
    }
    Area::new(points)
        .map(Some)
        .ok_or_else(|| "Invalid polygon".into())
}

#[derive(Default)]
pub(super) struct Planner {
    pub open: bool,
    start: String,
    end: String,
    back: bool,
    source: String,
    save: String,
    terrain: String,
    graph_picker: Picker,
    save_picker: Picker,
    terrain_picker: Picker,
    polygon: String,
    saved_polygon: String,
    profile: Profile,
    loading: Option<mpsc::Receiver<io::Result<Graph>>>,
    ready: Option<Graph>,
    error: Option<String>,
}
fn text(ui: &mut Ui, label: &str, value: &mut String) -> egui::Response {
    let response = ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(label)
            .desired_width(f32::INFINITY),
    );
    node(ui, response.id, Role::TextInput, label);
    response
}
fn stop(ui: &mut Ui, label: &str, value: &mut String, choices: &[(String, Coord)], center: Coord) {
    ui.horizontal(|ui| {
        ui.label(label);
        let menu = ui.menu_button("Use waypoint", |ui| {
            if choices.is_empty() {
                ui.label("No waypoints in this list");
            }
            egui::ScrollArea::vertical()
                .max_height(148.)
                .show(ui, |ui| {
                    for (name, p) in choices {
                        if ui.button(name).clicked() {
                            *value = format!("{}, {}", p.lat(), p.lon());
                            ui.close();
                        }
                    }
                });
        });
        node(
            ui,
            menu.response.id,
            Role::Button,
            &format!("{label} from waypoint"),
        );
        let centre = ui.button("Map centre");
        node(
            ui,
            centre.id,
            Role::Button,
            &format!("{label} at map centre"),
        );
        if centre.clicked() {
            *value = format!("{}, {}", center.lat(), center.lon())
        }
    });
    text(ui, &format!("{label} latitude, longitude"), value);
}
impl Planner {
    fn graph_controls(&mut self, ui: &mut Ui, current: usize, has_map: bool) {
        let edges = self.ready.as_ref().map_or(current, Graph::edge_count);
        if edges == 0 && has_map {
            ui.label("Using the selected .gmap where it has routable lines. Trail grades come from labels. One-way and access rules are unknown.");
        } else if edges == 0 {
            ui.label("Choose a .gmap with network data in Layers, load a local graph or OSM extract, or use Direct.");
        } else {
            ui.label(format!(
                "{edges} routing edges · © OpenStreetMap contributors"
            ));
            if has_map && ui.button("Use selected .gmap instead").clicked() {
                self.ready = Some(Graph::default());
            }
        }
        let busy = self.loading.is_some();
        if let Some(path) = self.graph_picker.poll(ui.ctx()) {
            self.source = path.to_string_lossy().into_owned();
        }
        if let Some(path) = self.save_picker.poll(ui.ctx()) {
            self.save = path.to_string_lossy().into_owned();
        }
        ui.add_enabled_ui(!busy, |ui| {
            if let Some(path) =
                ui.input(|s| s.raw.dropped_files.first().and_then(|f| f.path.clone()))
            {
                self.source = path.to_string_lossy().into_owned();
            }
            text(ui, "Graph or .osm.pbf path", &mut self.source);
            self.graph_picker.button(
                ui,
                "Choose Routing File…",
                Choice::File("Routing graph or OSM PBF", &["graph", "pbf"]),
                starting_directory(&self.source),
            );
            let pbf = self.source.trim().to_ascii_lowercase().ends_with(".pbf");
            if pbf {
                text(ui, "Optional new graph file to save", &mut self.save);
                self.save_picker.button(
                    ui,
                    "Choose Graph Output…",
                    Choice::Save("Routing graph", &["graph"], "network.graph"),
                    starting_directory(&self.save),
                );
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.source.trim().is_empty(),
                        egui::Button::new(if pbf { "Build graph" } else { "Open graph" }),
                    )
                    .clicked()
                {
                    let path = self.source.trim().to_owned();
                    let save = self.save.trim().to_owned();
                    let (tx, rx) = mpsc::channel();
                    self.ready = None;
                    self.error = None;
                    match std::thread::Builder::new()
                        .name("graph-loader".into())
                        .spawn(move || {
                            let _ = tx.send(read_graph(Path::new(&path), &save));
                        }) {
                        Ok(_) => {
                            self.loading = Some(rx);
                            ui.ctx().request_repaint();
                        }
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
                if busy {
                    ui.spinner();
                    ui.label("Preparing local graph…");
                }
            });
        });
    }
    fn activity(&mut self, ui: &mut Ui) {
        let old = self.profile.activity;
        let mut selected = old;
        ui.strong("Activity");
        ui.horizontal_wrapped(|ui| {
            for activity in Activity::ALL {
                ui.selectable_value(&mut selected, activity, activity.label());
            }
        });
        if selected != old {
            self.profile.activity = selected;
            self.profile.max_sac = selected.profile().max_sac;
        }
    }

    fn options(&mut self, ui: &mut Ui) {
        let profile = &mut self.profile;
        if profile.activity == Activity::Direct {
            ui.label(
                "Straight lines between stops. No graph required. Time uses Tobler walking speed.",
            );
            text(ui, "Optional HGT directory", &mut self.terrain);
            ui.add(egui::Slider::new(&mut profile.pace, 0.2..=3.).text("Pace factor"));
            return;
        }
        match profile.activity {
            Activity::Cycling => {
                ui.add(
                    egui::Slider::new(&mut profile.unpaved_tolerance, 0.0..=1.)
                        .text("Unpaved tolerance"),
                );
            }
            Activity::Mtb => {
                ui.add(egui::Slider::new(&mut profile.max_mtb, 0..=6).text("Maximum MTB scale"));
            }
            _ => {}
        }
        ui.horizontal(|ui| {
            ui.label("Optimise");
            ui.selectable_value(&mut profile.optimize, Optimize::Time, "Time");
            ui.selectable_value(&mut profile.optimize, Optimize::Distance, "Distance");
            if profile.activity.cycling() {
                return;
            }
            ui.label("Max SAC");
            let grade = egui::ComboBox::from_id_salt("SAC")
                .selected_text(format!("{:?}", profile.max_sac))
                .show_ui(ui, |ui| {
                    for grade in [Sac::T1, Sac::T2, Sac::T3, Sac::T4, Sac::T5, Sac::T6] {
                        ui.selectable_value(&mut profile.max_sac, grade, format!("{grade:?}"));
                    }
                });
            node(
                ui,
                grade.response.id,
                Role::ComboBox,
                &format!("Maximum SAC grade {:?}", profile.max_sac),
            );
        });
        ui.add(egui::Slider::new(&mut profile.pace, 0.2..=3.).text("Pace factor"));
        if let Some(path) = self.terrain_picker.poll(ui.ctx()) {
            self.terrain = path.to_string_lossy().into_owned();
        }
        ui.collapsing("Terrain and avoidances", |ui| {
            text(ui, "Optional HGT directory", &mut self.terrain);
            self.terrain_picker.button(
                ui,
                "Choose DEM Folder…",
                Choice::Folder,
                starting_directory(&self.terrain),
            );
            ui.checkbox(&mut profile.minimize_ascent, "Minimise ascent with terrain");
            let a = &mut profile.avoid;
            ui.horizontal_wrapped(|ui| {
                for (flag, name) in [
                    (&mut a.climbing, "Climbing paths"),
                    (&mut a.glaciers, "Glaciers"),
                    (&mut a.lifts, "Lifts"),
                    (&mut a.ferries, "Ferries"),
                    (&mut a.faint, "Faint trails"),
                    (&mut a.seasonal, "Seasonal closures"),
                ] {
                    ui.checkbox(flag, name);
                }
                if !profile.activity.cycling() {
                    ui.checkbox(&mut a.private, "Private access");
                }
            });
            ui.add(egui::Slider::new(&mut a.traffic, 0.0..=1.).text("Avoid motor traffic"));
            ui.label("Avoid area · one latitude, longitude per line");
            let r = ui.add(egui::TextEdit::multiline(&mut self.polygon).desired_rows(3));
            node(ui, r.id, Role::TextInput, "Avoid area vertices");
        });
    }
}
impl Desktop {
    pub fn open_planner(&mut self) {
        if self.dialog_active() || self.edit.is_some() {
            return;
        }
        self.planner.open = true;
        self.planner.error = None;
        self.planner.profile = self.routing.profile.clone();
        self.planner.polygon = self.planner.saved_polygon.clone();
        self.planner.terrain.clear();
    }
    pub(super) fn planner_keys(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| {
            i.modifiers.command && i.modifiers.shift && !i.modifiers.alt && i.key_pressed(Key::R)
        }) {
            self.open_planner();
        }
        if let Some(rx) = &self.planner.loading {
            match rx.try_recv() {
                Ok(Ok(graph)) => {
                    self.planner.ready = Some(graph);
                    self.planner.error = None;
                    if !self.planner.open {
                        self.notify("Graph ready. Open Plan route to use it.".into());
                    }
                }
                Ok(Err(e)) => {
                    self.planner.error = Some(e.to_string());
                    if !self.planner.open {
                        self.notify(format!("Could not prepare graph. {e}"))
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.planner.error = Some("Graph worker stopped".into())
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(75));
                    return;
                }
            }
            self.planner.loading = None;
        }
    }
    fn use_plan(&mut self, from_fields: bool) -> Result<(), String> {
        if self.routing.pending() || self.planner.loading.is_some() {
            return Err("Wait for the current calculation.".into());
        }
        let mut profile = self.planner.profile.clone();
        if profile.activity == Activity::Direct {
            profile.areas.clear();
            profile.minimize_ascent = false;
        } else {
            profile.areas = area(&self.planner.polygon)?.into_iter().collect();
        }
        let endpoints = if from_fields {
            if self.routing.has_draft() || !self.draft.is_empty() {
                return Err("Finish the current draft first.".into());
            }
            if profile.activity != Activity::Direct
                && self.planner.ready.is_none()
                && self.routing.edges() == 0
                && self.loader.source().network_path().is_none()
            {
                return Err("Choose a routable .gmap, a local graph or Direct.".into());
            }
            let start = coord(&self.planner.start)?;
            let end = coord(&self.planner.end)?;
            if start == end {
                return Err("Choose two different points.".into());
            }
            Some((start, end))
        } else {
            None
        };
        if !self.planner.terrain.trim().is_empty() {
            let path = std::path::PathBuf::from(self.planner.terrain.trim());
            self.load_dem(&path).map_err(|e| e.to_string())?;
        }
        if profile.minimize_ascent && self.dem().is_none() {
            return Err("Choose an HGT folder to minimise ascent.".into());
        }
        self.planner.saved_polygon = self.planner.polygon.clone();
        self.routing
            .configure(self.planner.ready.take(), profile, self.dem());
        if let Some((start, end)) = endpoints {
            self.activate(engine::Tool::Route);
            self.routing.add(start, false);
            self.routing.add(end, false);
            if self.planner.back {
                self.routing.add(start, false);
            }
            if let Some(mut camera) = crate::Camera::new(start, 13.) {
                let offset = camera.offset(end);
                if offset.length() > 260. {
                    camera.zoom_at(
                        f64::from((260. / offset.length()).log2()),
                        egui::Vec2::ZERO,
                        22,
                    );
                }
                camera.pan(-camera.offset(end) / 2.);
                self.camera = camera;
            }
        } else if self.routing.edges() == 0
            && self.routing.profile.activity != Activity::Direct
            && self.loader.source().network_path().is_some()
        {
            self.notify("Routing will use the selected .gmap where it has routable lines.".into());
        } else {
            self.notify(format!(
                "{} settings updated · {} graph edges",
                self.routing.profile.activity.label(),
                self.routing.edges()
            ));
        }
        self.planner.open = false;
        Ok(())
    }
    pub(super) fn planner_sheet(&mut self, ctx: &egui::Context) {
        if !self.planner.open {
            return;
        }
        let mut submit = None;
        let draft = self.routing.has_draft() || !self.draft.is_empty();
        let edges = self.routing.edges();
        let has_map = self.loader.source().network_path().is_some();
        let state = &mut self.planner;
        let modal = egui::Modal::new(egui::Id::new("route-plan"))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(16));
        let response = modal.show(ctx, |ui| {
            let t = Theme::new(ui.visuals().dark_mode);
            ui.set_width((ctx.screen_rect().width() - 60.).clamp(280., 492.));
            ui.style_mut().override_font_id = Some(t.body);
            ui.visuals_mut().override_text_color = Some(t.text);
            ui.spacing_mut().interact_size.y = t.control;
            let heading = ui.label(egui::RichText::new("Plan route").font(t.title));
            node(ui, heading.id, Role::Heading, "Plan route");
            let scroll = egui::ScrollArea::vertical()
                .max_height((ctx.screen_rect().height() - 190.).max(200.));
            scroll.show(ui, |ui| {
                state.activity(ui);
                if state.profile.activity != Activity::Direct {
                    ui.strong("Routing graph");
                    state.graph_controls(ui, edges, has_map);
                }
                ui.separator();
                state.options(ui);
                ui.separator();
                if draft {
                    ui.label(
                        "Apply changes to recalculate your draft. Finish it to start a new route.",
                    );
                } else {
                    let choices: Vec<_> = self
                        .browser
                        .rows
                        .iter()
                        .filter_map(|row| {
                            if let library::Geometry::Waypoint { at, .. } = row.item.geometry {
                                Some((row.item.name.clone(), at))
                            } else {
                                None
                            }
                        })
                        .collect();
                    let center = self.camera.center();
                    ui.push_id("start", |ui| {
                        stop(ui, "Start", &mut state.start, &choices, center)
                    });
                    ui.push_id("end", |ui| {
                        stop(ui, "Destination", &mut state.end, &choices, center)
                    });
                    ui.checkbox(&mut state.back, "Return to start");
                }
            });
            if let Some(e) = &state.error {
                ui.label(e);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Close").clicked() {
                    ui.close()
                }
                let enabled = state.loading.is_none() && !self.routing.pending();
                if ui
                    .add_enabled(enabled, egui::Button::new("Apply to map"))
                    .clicked()
                {
                    submit = Some(false)
                }
                if !draft {
                    let available = enabled
                        && (state.profile.activity == Activity::Direct
                            || edges > 0
                            || has_map
                            || state.ready.is_some());
                    let preview =
                        egui::Button::new(egui::RichText::new("Preview route").color(t.surface))
                            .fill(t.accent);
                    let button = ui.add_enabled(available, preview);
                    if button
                        .on_disabled_hover_text("Choose a routable .gmap, a local graph or Direct.")
                        .clicked()
                    {
                        submit = Some(true)
                    }
                }
            });
        });
        if response.should_close() {
            self.planner.open = false;
        } else if let Some(fields) = submit {
            if let Err(e) = self.use_plan(fields) {
                self.planner.error = Some(e)
            } else if let Some(map) = self.map_id {
                ctx.memory_mut(|m| m.request_focus(map));
            }
        }
    }
}
#[cfg(test)]
#[path = "../../osm/tests/it/fixture.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::Instant};

    fn desktop() -> Desktop {
        let camera = crate::Camera::new(coord("0,0").unwrap(), 13.).unwrap();
        Desktop::new(
            camera,
            tiles::Source::local("unavailable".into()),
            None,
            None,
        )
        .unwrap()
    }
    fn settle(app: &mut Desktop) {
        let start = Instant::now();
        while app.routing.pending() {
            app.poll_route();
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::yield_now();
        }
    }

    #[test]
    fn selected_map_supplies_the_draft_and_saved_route_without_an_extract() {
        let root = tempfile::tempdir().unwrap();
        let mut app = desktop();
        let map = crate::map_fixture::network(root.path());
        app.set_base(tiles::Source::vector(&map).unwrap()).unwrap();
        app.open_planner();
        app.planner.start = "46,6.992".into();
        app.planner.end = "46,7.008".into();
        app.use_plan(true).unwrap();
        settle(&mut app);
        assert!(app.routing.estimate().is_some());
        assert!(app.routing.source_note().unwrap().contains("Local Trails"));
        app.finish_route();
        let item = app
            .engine
            .library()
            .get_item(app.engine.view.selection[0])
            .unwrap();
        assert!(item.notes.contains("one-way and access unknown"));
        let library::Geometry::Route { path, .. } = item.geometry else {
            panic!()
        };
        assert!(path.len() > 2);
    }

    #[test]
    fn direct_without_graph_and_switching_to_bikes_preserve_endpoints() {
        for activity in [Activity::Direct, Activity::Cycling, Activity::Mtb] {
            let mut app = desktop();
            app.open_planner();
            app.planner.profile = Activity::Direct.profile();
            app.planner.start = "0,0".into();
            app.planner.end = "0,0.002".into();
            app.use_plan(true).unwrap();
            settle(&mut app);
            assert_eq!(app.routing.edges(), 0);
            assert_eq!(app.routing.straight_legs().count(), 1);
            if activity != Activity::Direct {
                app.open_planner();
                app.planner.profile = activity.profile();
                let data = osm::read_pbf(std::io::Cursor::new(fixture::snapshot(true))).unwrap();
                app.planner.ready = Some(Graph::build(&data));
                app.use_plan(false).unwrap();
                settle(&mut app);
                assert_eq!(app.routing.straight_legs().count(), 0);
            }
            assert!(app.routing.estimate().unwrap().contains(activity.model()));
            app.finish_route();
            let item = app
                .engine
                .library()
                .get_item(app.engine.view.selection[0])
                .unwrap();
            assert_eq!(item.activity.as_deref(), Some(activity.label()));
            let library::Geometry::Route { points, path } = item.geometry else {
                panic!()
            };
            assert_eq!(points.len(), 2);
            assert_eq!(path.len(), if activity == Activity::Direct { 2 } else { 3 });
            assert_eq!(path.first(), Some(&points[0].at));
            assert_eq!(path.last(), Some(&points[1].at));
        }
    }

    #[test]
    fn build_reopen_adjust_and_save_loop() {
        let dir = tempfile::tempdir().unwrap();
        let pbf = dir.path().join("sample.osm.pbf");
        let cache = dir.path().join("local.graph");
        fs::write(&pbf, fixture::snapshot(true)).unwrap();
        let dest = cache.to_str().unwrap();
        read_graph(&pbf, dest).unwrap();
        let original = fs::read(&cache).unwrap();
        assert_eq!(
            read_graph(&pbf, dest).err().unwrap().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&cache).unwrap(), original);
        let mut app = desktop();
        app.open_planner();
        app.planner.ready = Some(read_graph(&cache, "").unwrap());
        app.planner.start = "0,0".into();
        app.planner.end = "0,0.002".into();
        app.planner.back = true;
        app.use_plan(true).unwrap();
        settle(&mut app);
        let initial = app.routing.estimate().unwrap();
        app.open_planner();
        app.planner.profile.pace = 0.5;
        app.planner.profile.max_sac = Sac::T1;
        app.planner.polygon = "0,0\n0,1".into();
        assert!(app.use_plan(false).is_err());
        assert_eq!(app.routing.estimate().unwrap(), initial);
        app.planner.polygon = "0.0007,0.0007\n0.0015,0.001\n0.0007,0.0013".into();
        app.use_plan(false).unwrap();
        settle(&mut app);
        assert!(app.routing.estimate().is_none());
        app.finish_route();
        assert!(app.engine.view.selection.is_empty());
        app.open_planner();
        app.planner.polygon.clear();
        app.use_plan(false).unwrap();
        settle(&mut app);
        assert_ne!(app.routing.estimate().unwrap(), initial);
        app.finish_route();
        let id = *app.engine.view.selection.first().unwrap();
        let library::Geometry::Route { points, path } =
            app.engine.library().get_item(id).unwrap().geometry
        else {
            panic!("missing loop")
        };
        assert_eq!(path.first(), path.last());
        assert!(path.len() > points.len());
        assert!(path.iter().any(|p| p.lat() > 0.));
    }

    #[test]
    fn invalid_stops_and_broken_files_keep_the_map_unchanged() {
        let mut app = desktop();
        app.open_planner();
        app.planner.start = "0,0".into();
        app.planner.end = "0,0.002".into();
        assert!(app.use_plan(true).is_err());
        let dir = tempfile::tempdir().unwrap();
        let pbf = dir.path().join("bad.osm.pbf");
        fs::write(&pbf, b"bad").unwrap();
        assert!(read_graph(&pbf, "").is_err());
        fs::write(&pbf, fixture::snapshot(false)).unwrap();
        app.planner.ready = Some(read_graph(&pbf, "").unwrap());
        for invalid in ["", "0,0", "nan,6", "91,0", "0,181"] {
            app.planner.end = invalid.into();
            assert!(app.use_plan(true).is_err());
            assert!(!app.routing.has_draft());
            assert_eq!(app.routing.edges(), 0);
        }
        assert!(area("0,0\n1,0\n2,0").is_err());
    }
}
