//! Inspector drafts are private to the current selection. Save commits all
//! changed fields in one engine transaction. Cancel only discards the draft.
use crate::{Desktop, Theme, icons, pane};
use chrono::{DateTime, Utc};
use eframe::egui::{self, Rect, Ui, Vec2, vec2};
use engine::TrackStats;
use geo::Coord;
use library::{Geometry, Item, ItemId, Kind, View};
use route::Activity;
use serde_json::{Value, json};
use std::sync::mpsc;

#[derive(Clone, Copy)]
enum RouteChoice {
    Keep,
    Calculate(Activity),
}

type RouteResult = Result<Box<dyn engine::Command>, engine::Error>;

#[derive(Default, Clone, PartialEq)]
struct Fields {
    name: String,
    notes: String,
    activity: String,
    symbol: Option<String>,
    color: Option<u32>,
    point: Point,
}

#[derive(Default, Clone, PartialEq)]
struct Point {
    latitude: String,
    longitude: String,
    elevation: String,
}

impl Point {
    fn new(at: Coord, elevation: Option<f64>) -> Self {
        Self {
            latitude: format!("{:.7}", at.lat()),
            longitude: format!("{:.7}", at.lon()),
            elevation: elevation.map(|e| e.to_string()).unwrap_or_default(),
        }
    }

    fn edit(&mut self, ui: &mut Ui, typing: &mut bool) {
        field(ui, typing, "Latitude", &mut self.latitude);
        field(ui, typing, "Longitude", &mut self.longitude);
        field(ui, typing, "Elevation (m)", &mut self.elevation);
    }
}

#[derive(Default)]
pub(super) struct Inspector {
    pub typing: bool,
    selection: Vec<ItemId>,
    kind: Option<Kind>,
    draft: Fields,
    original: Fields,
    search: String,
    sample: Option<[usize; 2]>,
    stats: Option<TrackStats>,
    metadata: Vec<String>,
    error: Option<String>,
    via: Option<(usize, Point)>,
    choice: Option<RouteChoice>,
    /// Set by the inspector's "Convert to Track" button; handled by the shell.
    convert: bool,
    calculating: Option<mpsc::Receiver<RouteResult>>,
}

fn field(ui: &mut Ui, typing: &mut bool, label: &str, value: &mut String) {
    ui.label(label);
    let response = ui.add(
        egui::TextEdit::singleline(value)
            .id_salt(label)
            .desired_width(ui.available_width()),
    );
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(label));
    *typing |= response.has_focus();
}

fn number(value: &str) -> Result<f64, String> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| "Enter a finite decimal value.".into())
}

impl Inspector {
    fn load(app: &Desktop) -> Self {
        let selection = app.engine.view.selection.clone();
        let mut state = Self {
            selection,
            ..Default::default()
        };
        let Some(first) = state.selection.first().and_then(|id| app.browser.row(*id)) else {
            return state;
        };
        let item = &first.item;
        let kind = item.kind();
        if state
            .selection
            .iter()
            .all(|id| app.browser.row(*id).is_some_and(|r| r.item.kind() == kind))
        {
            state.kind = Some(kind);
        }
        if state.selection.len() == 1 {
            state.draft.name.clone_from(&item.name);
            state.draft.notes.clone_from(&item.notes);
            state.draft.activity = item.activity.clone().unwrap_or_default();
            state.draft.symbol.clone_from(&item.symbol);
            state.draft.color = item.color;
            state.stats = TrackStats::from_item(item);
            if let Geometry::Waypoint { at, elevation } = item.geometry {
                state.draft.point = Point::new(at, elevation);
                match engine::waypoint_links(item) {
                    Ok(links) => state.metadata.extend(links),
                    Err(e) => state.metadata.push(format!("Links unavailable. {e}")),
                }
            }
            for (name, time) in [("Created", item.created_at), ("Modified", item.modified_at)] {
                if time != 0
                    && let Some(date) = DateTime::<Utc>::from_timestamp_millis(time)
                {
                    state
                        .metadata
                        .push(format!("{name} {}", date.format("%Y-%m-%d %H:%M UTC")));
                }
            }
            match app.engine.library().memberships(item.id) {
                Ok(lists) => {
                    for membership in lists {
                        if let Some(list) = app
                            .browser
                            .lists
                            .iter()
                            .find(|list| list.id == membership.list)
                        {
                            state.metadata.push(format!("List · {}", list.name));
                        }
                    }
                }
                Err(e) => state.metadata.push(format!("Lists unavailable. {e}")),
            }
        }
        state.original = state.draft.clone();
        state
    }

    fn args(&self) -> Result<Value, String> {
        let mut args = json!({"items": self.selection});
        let (old, new) = (&self.original, &self.draft);
        if old.name != new.name {
            args["name"] = json!(new.name);
        }
        if old.notes != new.notes {
            args["notes"] = json!(new.notes);
        }
        if old.activity != new.activity {
            args["activity"] = json!(new.activity);
        }
        if old.symbol != new.symbol {
            args["symbol"] = json!(new.symbol);
        }
        if old.color != new.color {
            args["color"] = json!(new.color);
        }
        if old.point != new.point {
            if let Some(sample) = self.sample {
                args["sample"] = json!(sample);
            }
            if old.point.latitude != new.point.latitude
                || old.point.longitude != new.point.longitude
            {
                args["location"] =
                    json!([number(&new.point.latitude)?, number(&new.point.longitude)?]);
            }
            if old.point.elevation != new.point.elevation {
                if new.point.elevation.trim().is_empty() {
                    args["clear_elevation"] = json!(true);
                } else {
                    args["elevation"] = json!(number(&new.point.elevation)?);
                }
            }
        }
        Ok(args)
    }

    fn symbol_picker(&mut self, ui: &mut Ui, t: &Theme) {
        let current = self.draft.symbol.as_deref().map_or(
            if self.selection.len() > 1 {
                "Choose"
            } else {
                "Default"
            },
            |value| icons::symbol(Some(value)).name,
        );
        egui::CollapsingHeader::new(format!("Symbol · {current}"))
            .id_salt("symbol")
            .show(ui, |ui| {
                field(ui, &mut self.typing, "Search symbols", &mut self.search);
                let search = self.search.trim().to_lowercase();
                let mut found = false;
                for entry in icons::SYMBOLS.iter().filter(|s| s.search.contains(&search)) {
                    found = true;
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::splat(t.glyph), egui::Sense::hover());
                        entry
                            .icon
                            .paint(ui.painter(), rect.center(), t.glyph, t.raster);
                        if ui
                            .selectable_label(
                                self.draft.symbol.as_deref() == Some(entry.id),
                                entry.name,
                            )
                            .clicked()
                        {
                            self.draft.symbol = Some(entry.id.to_owned());
                        }
                    });
                }
                if !found {
                    ui.label("No matching symbols");
                }
            });
    }

    fn palette(&mut self, ui: &mut Ui, t: &Theme) {
        ui.label("Track colour");
        egui::Grid::new("track colours")
            .num_columns(2)
            .show(ui, |ui| {
                for (i, &(name, rgb)) in engine::TRACK_COLORS.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::splat(t.gap), egui::Sense::hover());
                        ui.painter().circle(
                            rect.center(),
                            t.gap / 2.,
                            t.track_color(Some(rgb)),
                            egui::Stroke::new(t.hairline, t.raster),
                        );
                        if ui
                            .selectable_label(self.draft.color == Some(rgb), name)
                            .clicked()
                        {
                            self.draft.color = Some(rgb);
                        }
                    });
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
    }

    fn track(&mut self, ui: &mut Ui, item: &Item, t: &Theme) {
        let Geometry::Track { segments } = &item.geometry else {
            return;
        };
        if let Some(stats) = &self.stats {
            ui.strong("Statistics");
            ui.label(format!("{:.2} km", stats.distance / 1000.));
            if let (Some(low), Some(high), Some(mean)) =
                (stats.min_height, stats.max_height, stats.mean_height)
            {
                ui.label(format!(
                    "Ascent {:.0} m · Descent {:.0} m",
                    stats.ascent, stats.descent
                ));
                ui.label(format!(
                    "Min {low:.0} m · Max {high:.0} m\nAverage {mean:.0} m"
                ));
            } else {
                ui.label("No recorded elevation");
            }
            if let (Some(average), Some(max)) = (stats.average_speed(), stats.max_speed) {
                ui.label(format!(
                    "Elapsed {:.1} min\nMoving {:.1} min",
                    stats.elapsed / 60.,
                    stats.moving / 60.
                ));
                ui.label(format!(
                    "Average {:.1} km/h\nMaximum {:.1} km/h",
                    average * 3.6,
                    max * 3.6
                ));
                if let Some(moving) = stats.moving_speed() {
                    ui.label(format!("Moving average {:.1} km/h", moving * 3.6));
                }
                ui.small("Times exclude gaps. Movement counts recorded changes in position.");
            } else {
                ui.label("No timed intervals");
            }
        }
        for (part, seg) in segments.iter().enumerate() {
            egui::CollapsingHeader::new(format!(
                "Segment {} · {} points",
                part + 1,
                seg.points.len()
            ))
            .id_salt(part)
            .show(ui, |ui| {
                ui.small("Point · latitude, longitude");
                egui::ScrollArea::vertical()
                    .id_salt(("points", part))
                    .max_height(t.dock)
                    .show_rows(ui, t.control, seg.points.len(), |ui, range| {
                        for i in range {
                            let Some(at) = seg.points.get(i) else {
                                continue;
                            };
                            let selected = self.sample == Some([part, i]);
                            let label = format!("{} · {:.5}, {:.5}", i + 1, at.lat(), at.lon());
                            let response = ui.add_sized(
                                [ui.available_width(), t.control],
                                egui::Button::selectable(selected, label),
                            );
                            if response.clicked() && !selected {
                                if self.draft.point != self.original.point {
                                    self.error =
                                        Some("Save or cancel the current point first.".into());
                                    continue;
                                }
                                self.sample = Some([part, i]);
                                self.draft.point =
                                    Point::new(*at, seg.elevation.get(i).copied().flatten());
                                self.original.point = self.draft.point.clone();
                            }
                        }
                    });
            });
        }
        if let Some([part, i]) = self.sample {
            ui.strong(format!("Segment {} · Point {}", part + 1, i + 1));
            self.draft.point.edit(ui, &mut self.typing);
        }
    }

    fn route_fields(&mut self, ui: &mut Ui, item: &Item, points: &[library::RoutePoint]) {
        let activity = item.activity.as_deref().and_then(Activity::from_activity);
        if activity.is_none() {
            ui.label("MapCraft cannot route this activity. Keep the line with straight joins, switch to Direct or choose a routing profile.");
        }
        if self.draft != self.original {
            ui.small("Save or cancel property changes before editing the route.");
            return;
        }
        let r = ui.button("Convert to Track");
        let r = r.on_hover_text("Make a new track from this route. The route stays.");
        if r.clicked() {
            self.convert = true;
        }
        ui.strong("Via points");
        ui.small("Straight leg · cumulative");
        let mut previous: Option<Coord> = None;
        let mut total = 0.;
        for (i, (index, p)) in points
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.shaping)
            .enumerate()
        {
            let leg = previous.map_or(0., |a| a.distance(p.at));
            total += leg;
            ui.horizontal_wrapped(|ui| {
                if ui.button(format!("Edit via {}", i + 1)).clicked() {
                    self.via = Some((index, Point::new(p.at, None)));
                    self.error = None;
                }
                ui.label(format!("{:.2} km · {:.2} km", leg / 1000., total / 1000.));
            });
            previous = Some(p.at);
        }
        if let Some((index, p)) = &mut self.via {
            ui.strong(format!("Move route point {}", *index + 1));
            field(ui, &mut self.typing, "Latitude", &mut p.latitude);
            field(ui, &mut self.typing, "Longitude", &mut p.longitude);
            if ui.button("Keep line with straight joins").clicked() {
                self.choice = Some(RouteChoice::Keep);
            }
        }
        ui.strong("Recalculate route");
        if let Some(a) = activity {
            ui.label(format!("Current profile · {}", a.label()));
        }
        ui.small(
            "Choose a profile. Routing uses a loaded graph or the selected routable .gmap. Direct works anywhere.",
        );
        ui.horizontal_wrapped(|ui| {
            for a in Activity::ALL {
                if ui.button(a.label()).clicked() {
                    self.choice = Some(RouteChoice::Calculate(a));
                }
            }
        });
    }

    fn movement(&self) -> Result<Option<(usize, Coord)>, String> {
        let Some((index, point)) = &self.via else {
            return Ok(None);
        };
        let at = Coord::new(number(&point.latitude)?, number(&point.longitude)?)
            .ok_or("Invalid latitude or longitude.")?;
        Ok(Some((*index, at)))
    }

    fn fields(&mut self, ui: &mut Ui, item: &Item, t: &Theme, dem: Option<&dem::Dem>) {
        let one = self.selection.len() == 1;
        if one {
            ui.strong(match item.kind() {
                Kind::Waypoint => "Waypoint",
                Kind::Route => "Route",
                Kind::Track => "Track",
            });
            field(ui, &mut self.typing, "Name", &mut self.draft.name);
        } else {
            ui.strong(format!("{} selected", self.selection.len()));
        }
        match self.kind {
            Some(Kind::Waypoint) => {
                self.symbol_picker(ui, t);
                if one {
                    self.draft.point.edit(ui, &mut self.typing);
                    if ui.button("Elevation from DEM").clicked() {
                        let point = &mut self.draft.point;
                        let result = (|| {
                            let dem = dem.ok_or("Open MapCraft with --dem and an HGT folder.")?;
                            let at =
                                Coord::new(number(&point.latitude)?, number(&point.longitude)?)
                                    .ok_or("Invalid latitude or longitude.")?;
                            dem.try_elevation_m(at)
                                .map_err(|e| e.to_string())?
                                .ok_or_else(|| "No elevation at this position.".to_owned())
                        })();
                        match result {
                            Ok(height) => {
                                point.elevation = format!("{height:.1}");
                                self.error = None;
                            }
                            Err(message) => self.error = Some(message),
                        }
                    }
                }
            }
            Some(Kind::Track) => self.palette(ui, t),
            _ => {}
        }
        if self.kind != Some(Kind::Waypoint) {
            field(ui, &mut self.typing, "Activity", &mut self.draft.activity);
        }
        if one {
            ui.label("Notes");
            let r = ui.add(
                egui::TextEdit::multiline(&mut self.draft.notes)
                    .desired_rows(2)
                    .desired_width(ui.available_width()),
            );
            ui.ctx()
                .accesskit_node_builder(r.id, |n| n.set_label("Notes"));
            self.typing |= r.has_focus();
            ui.separator();
            if let Geometry::Route { points, .. } = &item.geometry {
                self.route_fields(ui, item, points);
            }
            self.track(ui, item, t);
            for line in &self.metadata {
                ui.small(line);
            }
        }
    }
}

impl Desktop {
    fn start_recalculation(&mut self, item: Item, choice: RouteChoice) -> Result<(), String> {
        let movement = self.inspector.movement()?;
        let graph = self.routing.graph.clone();
        let map = self
            .loader
            .source()
            .network_path()
            .map(std::path::Path::to_owned);
        let dem = self.dem();
        let profile = match choice {
            RouteChoice::Keep => None,
            RouteChoice::Calculate(a) if self.routing.profile.activity == a => {
                Some(self.routing.profile.clone())
            }
            RouteChoice::Calculate(a) => Some(a.profile()),
        };
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("recalculate".into())
            .spawn(move || {
                let elevation: &dyn route::ElevationSource = match dem.as_deref() {
                    Some(d) => d,
                    None => &route::NoElevation,
                };
                let _ = tx.send(engine::recalculate_route(
                    item,
                    movement,
                    profile.as_ref(),
                    &graph,
                    map.as_deref(),
                    elevation,
                ));
            })
            .map_err(|e| e.to_string())?;
        self.inspector.calculating = Some(rx);
        self.inspector.error = None;
        Ok(())
    }

    fn poll_recalculation(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.inspector.calculating else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result.and_then(|cmd| self.engine.execute(cmd)),
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(engine::Error::Task("Route worker stopped".into()))
            }
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(75));
                return;
            }
        };
        self.inspector.calculating = None;
        match result {
            Ok(outcome) => {
                self.notify(outcome.message);
                self.refresh();
            }
            Err(e) => self.inspector.error = Some(e.to_string()),
        }
    }

    pub(super) fn inspector_panel(&mut self, ui: &mut Ui, t: &Theme, area: Rect) {
        let empty = self.engine.view.selection.is_empty();
        pane(
            ui,
            t,
            area,
            "Inspector",
            if empty { "Nothing selected" } else { "" },
            &mut self.layout.inspector,
        );
        self.inspector.typing = false;
        if self.inspector.selection != self.engine.view.selection {
            self.inspector = Inspector::load(self);
        }
        self.poll_recalculation(ui.ctx());
        if empty || !self.layout.inspector {
            return;
        }
        let mut body = area.shrink(t.gap);
        body.min.y += t.control;
        let key = self.inspector.selection.first().copied();
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("inspector", key))
                .max_rect(body),
        );
        child.set_clip_rect(body);
        child.style_mut().override_font_id = Some(t.body.clone());
        child.visuals_mut().override_text_color = Some(t.text);
        child.spacing_mut().interact_size.y = t.control - t.gap / 2.;
        let mut save = false;
        let mut split = None;
        let dem = self.dem();
        let mut cancel = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .show(&mut child, |ui| {
                if self.browser.view == View::Trash {
                    ui.label("Restore this selection before editing.");
                    return;
                }
                ui.spacing_mut().item_spacing = vec2(t.gap / 2., t.gap / 2.);
                if self.inspector.calculating.is_some() {
                    ui.label("Calculating route…");
                    cancel = ui.button("Cancel").clicked();
                    return;
                }
                let Some(row) = self
                    .inspector
                    .selection
                    .first()
                    .and_then(|id| self.browser.row(*id))
                else {
                    return;
                };
                self.inspector.fields(ui, &row.item, t, dem.as_deref());
                split = self.split_inspector(ui);
                if let Some(message) = &self.inspector.error {
                    ui.label(message);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    save = ui
                        .add_enabled(
                            self.inspector.draft != self.inspector.original,
                            egui::Button::new("Save"),
                        )
                        .clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        if let Some((id, point)) = split {
            self.split_at(id, point);
            return;
        }
        if std::mem::take(&mut self.inspector.convert) {
            let routes = self.inspector.selection.clone();
            self.route_to_track(routes);
        }
        if let Some(choice) = self.inspector.choice.take()
            && let Some(source) = self
                .inspector
                .selection
                .first()
                .and_then(|id| self.browser.row(*id))
                .map(|row| row.item.clone())
        {
            if let Err(message) = self.start_recalculation(source, choice) {
                self.inspector.error = Some(message);
            }
            ui.ctx().request_repaint();
        }
        if cancel {
            self.inspector = Inspector::load(self);
        }
        if save {
            let result = self.inspector.args().and_then(|args| {
                self.engine
                    .run("item.update", args)
                    .map_err(|e| e.to_string())
            });
            match result {
                Ok(_) => self.refresh(),
                Err(message) => self.inspector.error = Some(message),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn motor_route_worker_commits_one_undoable_change() {
        let a = Coord::new(0., 0.).unwrap();
        let b = Coord::new(0., 0.002).unwrap();
        let camera = crate::Camera::new(a, 13.).unwrap();
        let mut app = Desktop::new(
            camera,
            tiles::Source::local("unavailable".into()),
            None,
            None,
        )
        .unwrap();
        let mut original = Item::new(
            "Visit",
            Geometry::Route {
                points: [a, b]
                    .into_iter()
                    .map(|at| library::RoutePoint { at, shaping: false })
                    .collect(),
                path: vec![a, Coord::new(0.001, 0.001).unwrap(), b],
            },
            1,
        );
        original.activity = Some("Motorcycling".into());
        app.engine.library().put_item(&original).unwrap();
        let ctx = egui::Context::default();
        for choice in [RouteChoice::Keep, RouteChoice::Calculate(Activity::Direct)] {
            let new = Coord::new(0., 0.003).unwrap();
            app.inspector.via = Some((1, Point::new(new, None)));
            app.start_recalculation(original.clone(), choice).unwrap();
            let start = Instant::now();
            while app.inspector.calculating.is_some() {
                app.poll_recalculation(&ctx);
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::yield_now();
            }
            let updated = app.engine.library().get_item(original.id).unwrap();
            let Geometry::Route { path, .. } = updated.geometry else {
                panic!()
            };
            assert_eq!(path.last(), Some(&new));
            assert_eq!(
                path.len(),
                if matches!(choice, RouteChoice::Keep) {
                    4
                } else {
                    2
                }
            );
            app.engine.undo().unwrap();
            assert_eq!(
                app.engine.library().get_item(original.id).unwrap(),
                original
            );
        }
    }
}
