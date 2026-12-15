//! Local library and coordinate search, with a second view over the command catalogue.
use crate::{Camera, Desktop, Theme, files, icons, node, sidebar};
use eframe::egui::{self, Key, Rect, Ui, accesskit::Role};
use engine::{CommandInfo, CommandStatus, Tool};
use geo::Coord;
use library::{Clause, Geometry, ItemId, Kind, Rule, Summary, View};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Scope {
    #[default]
    Library,
    Visible,
    Radius,
    Selection,
}

#[derive(Default)]
pub(super) struct Find {
    query: String,
    focus: bool,
    kind: Option<Kind>,
    scope: Scope,
    radius_km: f64,
    smart: bool,
    name: String,
    summaries: Vec<Summary>,
    palette: Option<Vec<CommandInfo>>,
    command: Option<String>,
    arguments: String,
    error: Option<String>,
}

enum Action {
    Centre(Coord),
    Waypoint(Coord),
    Select(ItemId, Option<Coord>),
    Smart(Rule),
    Command(String),
    Run(String, Value),
}

fn centre(camera: Camera, item: &Summary) -> Option<Coord> {
    let bounds = item.bounds?;
    Some(camera.at((camera.offset(bounds.min()) + camera.offset(bounds.max())) * 0.5))
}

fn entry(ui: &mut Ui, label: &str, value: &mut String) -> egui::Response {
    let response = ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(label)
            .id_salt(label)
            .desired_width(ui.available_width()),
    );
    ui.ctx()
        .accesskit_node_builder(response.id, |n| n.set_label(label));
    response
}

impl Find {
    fn rule(&self) -> Rule {
        let mut rule = Rule::default();
        if let Some(kind) = self.kind {
            rule.all.push(Clause::Kind { any_of: vec![kind] });
        }
        let query = self.query.trim();
        if !query.is_empty() {
            rule.all.push(Clause::Text {
                contains: query.to_owned(),
            });
        }
        rule
    }

    fn results(
        &mut self,
        ui: &mut Ui,
        camera: Camera,
        map: Rect,
        anchor: Option<Coord>,
        t: &Theme,
        enter: bool,
    ) -> Option<Action> {
        let mut action = None;
        let paint = ui
            .ctx()
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(map);
        let pin = |at: Coord| {
            let pos = map.center() + camera.offset(at);
            if map.contains(pos) {
                icons::symbol(Some("pin-ochre"))
                    .icon
                    .paint(&paint, pos, t.symbol, t.raster);
            }
        };
        if let Some(at) = Coord::parse_position(&self.query) {
            pin(at);
            ui.strong("Coordinates");
            ui.label(format!("{:.7}°, {:.7}°", at.lat(), at.lon()));
            ui.horizontal(|ui| {
                if ui.button("Show on map").clicked() || enter {
                    action = Some(Action::Centre(at));
                }
                if ui.button("Save waypoint").clicked() {
                    action = Some(Action::Waypoint(at));
                }
            });
            ui.separator();
        }
        ui.strong("Your library");
        ui.horizontal_wrapped(|ui| {
            for (label, kind) in [
                ("All", None),
                ("Waypoints", Some(Kind::Waypoint)),
                ("Routes", Some(Kind::Route)),
                ("Tracks", Some(Kind::Track)),
            ] {
                ui.radio_value(&mut self.kind, kind, label);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (label, scope) in [
                ("Anywhere", Scope::Library),
                ("On map", Scope::Visible),
                ("Near centre", Scope::Radius),
                ("Near selection", Scope::Selection),
            ] {
                ui.radio_value(&mut self.scope, scope, label);
            }
        });
        if matches!(self.scope, Scope::Radius | Scope::Selection) {
            ui.horizontal(|ui| {
                ui.label("Radius");
                let r = ui.add(
                    egui::DragValue::new(&mut self.radius_km)
                        .range(0.1..=20100.)
                        .suffix(" km"),
                );
                node(ui, r.id, Role::SpinButton, "Radius (km)");
            });
            if self.scope == Scope::Selection && anchor.is_none() {
                ui.label("Select an item on the map first.");
            }
        }
        let rule = self.rule();
        let mut count = 0;
        egui::ScrollArea::vertical()
            .id_salt("library results")
            .max_height(t.side)
            .show(ui, |ui| {
                for item in &self.summaries {
                    if !rule.matches(item) {
                        continue;
                    }
                    let location = centre(camera, item);
                    let in_scope = match self.scope {
                        Scope::Library => true,
                        Scope::Visible => location
                            .is_some_and(|at| map.contains(map.center() + camera.offset(at))),
                        Scope::Radius => location.is_some_and(|at| {
                            at.distance(camera.center()) <= self.radius_km * 1000.
                        }),
                        Scope::Selection => location
                            .zip(anchor)
                            .is_some_and(|(at, a)| a.distance(at) <= self.radius_km * 1000.),
                    };
                    if !in_scope {
                        continue;
                    }
                    count += 1;
                    if count > 100 {
                        break;
                    }
                    if let Some(at) = location
                        && !rule.all.is_empty()
                    {
                        pin(at);
                    }
                    let label = format!("{} · {}", item.name, item.kind.as_str());
                    let response = ui.add(egui::Button::new(label).frame(false).truncate());
                    if response.clicked() || (enter && action.is_none() && count == 1) {
                        action = Some(Action::Select(item.id, location));
                    }
                }
                if count == 0 {
                    ui.label("No matching library items");
                }
                if count > 100 {
                    ui.label("Showing the first 100 matches. Refine the filters to see more.");
                }
            });
        ui.separator();
        ui.checkbox(&mut self.smart, "Save filters as a smart list");
        if self.smart {
            if self.scope != Scope::Library {
                ui.label("Choose Anywhere to save text and type filters.");
            }
            entry(ui, "Smart list name", &mut self.name);
            if ui
                .add_enabled(
                    self.scope == Scope::Library
                        && !rule.all.is_empty()
                        && !self.name.trim().is_empty(),
                    egui::Button::new("Create smart list"),
                )
                .clicked()
            {
                action = Some(Action::Smart(rule));
            }
        }
        action
    }

    fn commands(&mut self, ui: &mut Ui, enter: bool, t: &Theme) -> Option<Action> {
        let commands = self.palette.as_ref()?;
        let mut action = None;
        let query = self.query.trim().to_ascii_lowercase();
        let mut results: Vec<_> = commands
            .iter()
            .filter_map(|command| score(&command.id, &query).map(|rank| (rank, command)))
            .collect();
        results.sort_by_key(|(rank, _)| *rank);
        if results.is_empty() {
            ui.label("No matching commands");
        }
        egui::ScrollArea::vertical()
            .id_salt("commands")
            .max_height(t.side * 1.5)
            .show(ui, |ui| {
                for (index, (_, command)) in results.into_iter().enumerate() {
                    let (available, key) = shortcut(&command.id);
                    let enabled = available || command.status == CommandStatus::Implemented;
                    let suffix = if !enabled { "Not implemented yet" } else { key };
                    let mut label = command.id.clone();
                    if !suffix.is_empty() {
                        label.push_str("   ");
                        label.push_str(&platform_key(suffix));
                    }
                    if ui
                        .add_enabled(enabled, egui::Button::new(label).frame(false))
                        .clicked()
                        || (enabled && index == 0 && enter)
                    {
                        action = Some(Action::Command(command.id.clone()));
                    }
                }
            });
        action
    }

    fn contents(&mut self, ui: &mut Ui, desktop: &Desktop, map: Rect, t: &Theme) -> Option<Action> {
        ui.set_min_width(t.side * 1.8);
        ui.style_mut().override_font_id = Some(t.body.clone());
        ui.visuals_mut().override_text_color = Some(t.text);
        ui.visuals_mut().selection.bg_fill = t.tint;
        ui.visuals_mut().selection.stroke = egui::Stroke::new(t.icon, t.accent);
        ui.spacing_mut().interact_size.y = t.control - t.gap / 2.;
        ui.spacing_mut().item_spacing.y = t.gap / 2.;
        if let Some(command) = &self.command {
            ui.strong(command);
            ui.label("Arguments (JSON)");
            entry(ui, "Command arguments", &mut self.arguments);
            if ui.button("Run command").clicked() {
                match serde_json::from_str(&self.arguments) {
                    Ok(args) => return Some(Action::Run(command.clone(), args)),
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
            if ui.button("Back to commands").clicked() {
                self.command = None;
                self.focus = true;
            }
            return None;
        }
        let label = if self.palette.is_some() {
            "Search commands"
        } else {
            "Name, notes or coordinates"
        };
        let input = entry(ui, label, &mut self.query);
        if std::mem::take(&mut self.focus) {
            input.request_focus();
        }
        let enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if self.palette.is_some() {
            self.commands(ui, enter, t)
        } else {
            let anchor = desktop
                .engine
                .view
                .selection
                .first()
                .and_then(|id| self.summaries.iter().find(|s| &s.id == id))
                .and_then(|s| centre(desktop.camera, s));
            self.results(ui, desktop.camera, map, anchor, t, enter)
        }
    }
}

/// Prefer direct substrings over fuzzy matches, then earlier matches.
fn score(id: &str, query: &str) -> Option<(bool, usize)> {
    if let Some(i) = id.find(query) {
        return Some((false, i));
    }
    let mut chars = id.char_indices();
    let mut end = 0;
    for target in query.chars().filter(|c| !c.is_whitespace()) {
        end = chars.find(|(_, c)| *c == target)?.0;
    }
    Some((true, end))
}

pub(crate) fn platform_key(key: &str) -> String {
    if cfg!(target_os = "macos") {
        key.to_owned()
    } else {
        key.replace('⌘', "Ctrl+")
            .replace('⌥', "Alt+")
            .replace('⇧', "Shift+")
    }
}

/// Whether the shell supplies its own action, plus any keyboard shortcut.
fn shortcut(id: &str) -> (bool, &'static str) {
    match id {
        "search.focus" => (true, "⌘F"),
        "app.palette" => (true, "⌘K"),
        "create.waypoint_at" => (true, "⌘L"),
        "library.add_to_list" => (true, "⌘L"),
        "view.sidebar" => (true, "⌘⌥S"),
        "view.inspector" => (true, "⌘⌥I"),
        "view.profile" => (true, "⌘⌥P"),
        "map.layers" | "map.toggle_overlay" | "map.toggle_labels" => (true, ""),
        "map.north_up" => (true, "N"),
        "tool.select" => (true, "V"),
        "tool.pan" => (true, "H"),
        "tool.zoom" => (true, "Z"),
        "tool.waypoint" => (true, "W"),
        "route.plan" => (true, "⇧⌘R"),
        "route.recalculate" => (true, ""),
        "device.send" => (true, "⇧⌘E"),
        "device.receive" => (true, ""),
        "tool.route" => (true, "R"),
        "tool.track" => (true, "T"),
        "tool.measure" => (true, "M"),
        "library.import" => (false, "⌘O"),
        "library.export_selection" => (false, "⇧⌘S"),
        "library.new_smart_list" => (false, "⌥⌘N"),
        "edit.undo" => (false, "⌘Z"),
        "edit.redo" => (false, "⇧⌘Z"),
        "item.join" => (false, "⌘J"),
        "library.delete" => (false, "⌘Delete"),
        "library.empty_trash" => (true, "⇧⌘Delete"),
        "item.route_to_track" => (true, ""),
        "library.remove_from_list" => (false, "Delete"),
        _ => (false, ""),
    }
}

impl Desktop {
    /// The File menu's *New smart list* and *Command palette* entries.
    pub(super) fn find_file_menu(&mut self, ui: &mut Ui) {
        for (title, key, palette, smart) in [
            ("New smart list", "⌥⌘N", false, true),
            ("Command palette", "⌘K", true, false),
        ] {
            let r = ui.add(egui::Button::new(format!("{title}…")).shortcut_text(platform_key(key)));
            node(ui, r.id, Role::MenuItem, title);
            if r.clicked() {
                self.start_find(palette, smart);
                ui.close();
            }
        }
    }

    fn start_find(&mut self, palette: bool, smart: bool) {
        let mut find = Find {
            focus: true,
            smart,
            radius_km: 10.,
            ..Default::default()
        };
        if palette {
            find.palette = Some(self.engine.registry().catalogue());
        } else {
            match self.engine.library().summaries(View::All) {
                Ok(items) => find.summaries = items,
                Err(e) => find.error = Some(e.to_string()),
            }
        }
        self.find = Some(find);
    }

    pub(super) fn find_keys(&mut self, ctx: &egui::Context) {
        if self.edit.is_some() || (self.find.is_none() && self.dialog_active()) {
            return;
        }
        let key = ctx.input(|i| {
            let m = i.modifiers;
            if !m.command || m.shift {
                return None;
            }
            let coordinates = i.key_pressed(Key::L)
                && (self.find.is_some()
                    || self.browser.view == View::Trash
                    || self.engine.view.selection.is_empty());
            if !m.alt && (i.key_pressed(Key::F) || coordinates) {
                Some((false, false))
            } else if !m.alt && i.key_pressed(Key::K) {
                Some((true, false))
            } else if m.alt && i.key_pressed(Key::N) {
                Some((false, true))
            } else {
                None
            }
        });
        if let Some((palette, smart)) = key {
            self.start_find(palette, smart);
        }
    }

    pub(super) fn find_menu(&mut self, ui: &mut Ui, area: Rect, t: &Theme) {
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.spacing_mut().interact_size.y = t.control;
            ui.style_mut().override_font_id = Some(t.body.clone());
            // Find only searches. New smart list and the command palette live in File
            // (docs/spec/menus.md).
            let response = ui
                .button("Find")
                .on_hover_text(format!("Library or coordinates   {}", platform_key("⌘F")));
            if response.clicked() {
                self.start_find(false, false);
            }
            node(ui, response.id, Role::Button, "Find");
        });
    }

    pub(super) fn find_window(&mut self, ctx: &egui::Context, map: Rect, t: &Theme) {
        let Some(mut find) = self.find.take() else {
            return;
        };
        let mut action = None;
        let mut open = true;
        let title = if find.palette.is_some() {
            "Command palette"
        } else {
            "Find"
        };
        let scroll = map.height() < t.side * 2.;
        egui::Window::new(title)
            .title_bar(false)
            .resizable(false)
            .default_pos(egui::pos2(t.gap, t.bar + t.gap))
            .show(ctx, |ui| {
                if crate::title_row(ui, t, title) {
                    open = false;
                }
                let mut body = |ui: &mut Ui| {
                    action = find.contents(ui, self, map, t);
                    if let Some(error) = &find.error {
                        ui.label(error);
                    }
                };
                if scroll {
                    egui::ScrollArea::vertical().show(ui, body);
                } else {
                    body(ui);
                }
            });
        if !open || ctx.input(|i| i.key_pressed(Key::Escape)) {
            return;
        }
        match action {
            Some(Action::Select(id, location)) => {
                if let Err(e) = self.open_view(View::All) {
                    self.notify(e.to_string());
                    return;
                }
                if self.browser.row(id).is_none() {
                    self.notify("That item is no longer available.".into());
                    return;
                }
                self.select(id, false, false);
                self.browser.reveal = Some(id);
                if let Some(at) = location {
                    self.camera.pan(-self.camera.offset(at));
                }
            }
            Some(Action::Centre(at)) => self.camera.pan(-self.camera.offset(at)),
            Some(Action::Waypoint(at)) => {
                self.camera.pan(-self.camera.offset(at));
                self.add_geometry(
                    "Waypoint",
                    Geometry::Waypoint {
                        at,
                        elevation: None,
                    },
                );
            }
            Some(Action::Smart(rule)) => {
                let args = json!({"name":find.name,"rule":rule});
                self.run("library.new_smart_list", args);
            }
            Some(Action::Run(id, args)) => match self.engine.run(&id, args) {
                Ok(outcome) => {
                    self.notify(outcome.message);
                    self.refresh();
                }
                Err(e) => {
                    find.error = Some(e.to_string());
                    self.find = Some(find);
                }
            },
            Some(Action::Command(id)) => self.launch(&id, find),
            None => self.find = Some(find),
        }
    }

    fn launch(&mut self, id: &str, mut find: Find) {
        match id {
            "search.focus" | "create.waypoint_at" => self.start_find(false, false),
            "app.palette" => self.start_find(true, false),
            "library.new_smart_list" => self.start_find(false, true),
            "library.new_list" => {
                self.edit = Some((
                    sidebar::Edit::List(self.browser.folder, vec![]),
                    String::new(),
                ))
            }
            "library.new_folder" => {
                self.edit = Some((sidebar::Edit::Folder(self.browser.folder), String::new()))
            }
            "library.import" => self.open_file(files::Action::Import),
            "library.import_legacy" => self.open_migration(),
            "library.export_selection" => self.open_file(files::Action::Selection),
            "library.export_list" => self.open_file(files::Action::List),
            "library.export_all" => self.open_file(files::Action::All),
            "edit.undo" | "edit.redo" => self.run(id, json!({})),
            "view.sidebar" => self.layout.sidebar = !self.layout.sidebar,
            "view.inspector" => self.layout.inspector = !self.layout.inspector,
            "view.profile" => self.layout.profile = !self.layout.profile,
            "map.layers" | "map.toggle_overlay" => self.layers = true,
            "map.north_up" => self.camera.north_up(),
            "map.toggle_labels" => self.browser.overlay.labels = !self.browser.overlay.labels,
            "tool.select" => self.activate(Tool::Select),
            "tool.pan" => self.activate(Tool::Pan),
            "tool.zoom" => self.activate(Tool::Zoom),
            "tool.waypoint" => self.activate(Tool::Waypoint),
            "route.plan" => self.open_planner(),
            "route.recalculate" => {
                if let [id] = self.engine.view.selection.as_slice()
                    && self
                        .browser
                        .row(*id)
                        .is_some_and(|r| matches!(r.item.geometry, library::Geometry::Route { .. }))
                {
                    self.layout.inspector = true;
                    self.notify("Choose a routing profile in the inspector.".into());
                } else {
                    self.notify("Select one route to recalculate.".into());
                }
            }
            "device.send" => self.open_device(true, self.engine.view.selection.clone()),
            "device.receive" => self.open_device(false, vec![]),
            "tool.route" => self.activate(Tool::Route),
            "tool.track" => self.activate(Tool::Track),
            "tool.measure" => self.activate(Tool::Measure),
            "library.backup" => self.open_library_file(crate::library_files::Action::Backup),
            "library.restore" => self.open_library_file(crate::library_files::Action::Restore),
            "library.add_to_list" => self.open_add_picker(),
            "library.move_to_folder" => {
                if let Some(collection) = self.selected_collection() {
                    self.open_move_picker(collection);
                }
            }
            "library.rename_collection" => {
                if let Some(collection) = self.selected_collection() {
                    self.rename_collection(collection);
                }
            }
            "library.delete_collection" => {
                if let Some(collection) = self.selected_collection() {
                    self.delete_collection(collection);
                }
            }
            "library.empty_trash" => self.request_empty_trash(),
            "item.route_to_track" => self.route_to_track(self.engine.view.selection.clone()),
            "item.split" => self.start_split(),
            "track.trim" | "item.reverse" | "track.simplify" => self.open_track_tools(false),
            "item.join" => self.open_track_tools(true),
            _ => {
                find.command = Some(id.to_owned());
                let mut args = json!({"items":self.engine.view.selection});
                if id == "item.rename"
                    && let [item] = self.engine.view.selection.as_slice()
                {
                    args = json!({"item":item,"name":""});
                }
                find.arguments = args.to_string();
                self.find = Some(find);
            }
        }
    }
}
