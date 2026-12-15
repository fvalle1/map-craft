use crate::{Desktop, Theme, button, node};
use eframe::egui::{self, Align2, Key, Pos2, Rect, Stroke, Ui, accesskit::Role, vec2};
use engine::{Clock, PutItems, SystemClock, Tool};
use geo::Coord;
use library::{Geometry, Item, Segment, View};
use serde_json::json;

pub(super) const TOOLS: [(Key, Tool, &str); 7] = [
    (Key::V, Tool::Select, "Select"),
    (Key::H, Tool::Pan, "Pan"),
    (Key::Z, Tool::Zoom, "Zoom box"),
    (Key::W, Tool::Waypoint, "Waypoint"),
    (Key::R, Tool::Route, "Route"),
    (Key::T, Tool::Track, "Track"),
    (Key::M, Tool::Measure, "Measure"),
];

impl Desktop {
    pub(super) fn tool(&self) -> Tool {
        self.engine.view.tool
    }

    pub(super) fn activate(&mut self, tool: Tool) {
        self.split.active = false;
        self.previous = None;
        self.drag_start = None;
        self.draft.clear();
        self.routing.clear();
        self.routing.set_map(self.loader.source().network_path());
        self.last_map_click = None;
        self.engine.view.tool = tool;
    }

    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = self.edit.is_some();
        let held = ctx.input(|i| i.key_down(Key::Space));
        if !held && let Some(previous) = self.previous.take() {
            self.engine.view.tool = previous;
        }
        if typing {
            return;
        }
        if ctx.input(|i| {
            i.modifiers.command && !i.modifiers.alt && !i.modifiers.shift && i.key_pressed(Key::L)
        }) {
            self.open_add_picker();
            return;
        }
        if let Some((focus, collection)) = self.collection_ui.focus
            && ctx.memory(|m| m.has_focus(focus))
        {
            if let crate::collections_ui::Collection::Folder(id) = collection {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft)) {
                    self.browser.collapsed.insert(id);
                    return;
                }
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowRight)) {
                    self.browser.collapsed.remove(&id);
                    return;
                }
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)) {
                if self.selected_collection() == Some(collection) {
                    self.rename_collection(collection);
                } else {
                    match collection {
                        crate::collections_ui::Collection::List(id) => {
                            if let Err(error) = self.open_view(View::List(id)) {
                                self.notify(error.to_string());
                            }
                        }
                        crate::collections_ui::Collection::Folder(id) => self.select_folder(id),
                    }
                }
                return;
            }
            if ctx.input(|i| i.modifiers.shift && i.key_pressed(Key::F10)) {
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::Backspace) || i.key_pressed(Key::Delete)) {
                if self.selected_collection() == Some(collection) {
                    self.delete_collection(collection);
                }
                return;
            }
        }
        if ctx.input(|i| i.modifiers.shift && i.key_pressed(Key::F10)) {
            self.open_track_tools(false);
            return;
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::J)) {
            self.open_track_tools(true);
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::F2))
            && self.browser.view != View::Trash
            && let [id] = self.engine.view.selection.as_slice()
            && let Some(row) = self.browser.row(*id)
        {
            self.edit = Some((crate::sidebar::Edit::Rename(*id), row.item.name.clone()));
            return;
        }
        if self.browser.focused_row.is_some()
            && ctx.memory(|m| m.focused()) == self.browser.focused_row
        {
            let (time, text) = ctx.input(|i| {
                (
                    i.time,
                    i.events
                        .iter()
                        .filter_map(|e| match e {
                            egui::Event::Text(s) if !i.modifiers.command => Some(s.as_str()),
                            _ => None,
                        })
                        .collect::<String>(),
                )
            });
            if !text.trim().is_empty() {
                if time - self.browser.last_input > 0.85 {
                    self.browser.prefix.clear();
                }
                self.browser.last_input = time;
                self.browser.prefix.push_str(&text.to_lowercase());
                if let Some(id) = self
                    .browser
                    .rows
                    .iter()
                    .find(|row| {
                        row.item
                            .name
                            .to_lowercase()
                            .starts_with(&self.browser.prefix)
                    })
                    .map(|row| row.item.id)
                {
                    self.select(id, false, false);
                    self.browser.reveal = Some(id);
                }
                return;
            }
        }
        let (m, key, esc, enter, delete) = ctx.input(|i| {
            (
                i.modifiers,
                TOOLS.iter().find(|(k, _, _)| i.key_pressed(*k)).copied(),
                i.key_pressed(Key::Escape),
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
            )
        });
        if esc {
            self.activate(Tool::Select);
            self.layers = false;
            return;
        }
        if (self.tool() == Tool::Route || self.previous == Some(Tool::Route)) && delete {
            self.routing.pop();
            return;
        }
        if self.tool() == Tool::Route
            && ctx.memory(|m| m.focused().is_none() || m.focused() == self.map_id)
        {
            if enter {
                self.finish_route();
                return;
            }
            if !m.command && ctx.input(|i| i.key_pressed(Key::A)) {
                if m.shift {
                    self.routing.shape_last(self.camera.center());
                } else {
                    self.routing.add(self.camera.center(), m.alt);
                }
                return;
            }
        }
        if delete && m.command && m.shift {
            self.request_empty_trash();
        } else if delete {
            self.delete_selection(m.command);
        }
        if m.command && !m.alt && ctx.input(|i| i.key_pressed(Key::Z)) {
            self.run(if m.shift { "edit.redo" } else { "edit.undo" }, json!({}));
        }
        if !m.is_none() {
            return;
        }
        if held && self.previous.is_none() {
            self.previous = Some(self.tool());
            self.engine.view.tool = Tool::Pan;
            self.drag_start = None;
        }
        if !held && let Some((_, tool, _)) = key {
            self.activate(tool);
            if tool == Tool::Route
                && let Some(id) = self.map_id
            {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
        if enter
            && !self.draft.is_empty()
            && self.tool() == Tool::Track
            && ctx.memory(|m| m.focused() == self.map_id)
        {
            self.finish_draft();
        }
    }

    pub(super) fn place(&mut self, p: Coord) {
        match self.tool() {
            Tool::Waypoint => self.add_geometry(
                "Waypoint",
                Geometry::Waypoint {
                    at: p,
                    elevation: None,
                },
            ),
            Tool::Measure | Tool::Track => self.draft.push(p),
            _ => {}
        }
    }

    fn finish_draft(&mut self) {
        if self.draft.len() < 2 {
            self.notify("Add at least two points".into());
            return;
        }
        if self.tool() == Tool::Track {
            self.add_geometry(
                "Track",
                Geometry::Track {
                    segments: vec![Segment {
                        points: self.draft.clone(),
                        ..Default::default()
                    }],
                },
            );
        }
    }

    pub(super) fn add_geometry(&mut self, name: &str, geometry: Geometry) {
        let mut item = Item::new(name, geometry, SystemClock.now_ms());
        if matches!(item.geometry, Geometry::Route { .. }) {
            item.activity = Some(self.routing.profile.activity.label().into());
            item.notes = self
                .routing
                .straight_legs()
                .map(|n| format!("Leg {n} is straight."))
                .chain(self.routing.source_note().map(str::to_owned))
                .collect::<Vec<_>>()
                .join(" ");
        }
        let id = item.id;
        let list = self.browser.plain();
        let cmd = PutItems {
            items: vec![item],
            list,
            provenance: vec![],
        };
        match self.engine.execute(Box::new(cmd)) {
            Ok(_) => {
                self.activate(Tool::Select);
                if let Err(e) = self.open_view(list.map_or(View::All, View::List)) {
                    self.notify(e.to_string());
                    return;
                }
                self.select(id, false, false);
                self.browser.reveal = Some(id);
            }
            Err(e) => self.notify(e.to_string()),
        }
    }

    pub(super) fn draw_draft(&mut self, ui: &Ui, t: &Theme, area: Rect) {
        let tool = self.tool();
        if tool == Tool::Route || self.previous == Some(Tool::Route) {
            self.draw_route(ui, t, area);
            return;
        }
        if !matches!(tool, Tool::Measure | Tool::Track) {
            return;
        }
        let paint = ui.painter_at(area);
        let mut points = self.draft.clone();
        if tool == Tool::Measure
            && !points.is_empty()
            && let Some(at) = self.cursor
        {
            points.push(at);
        }
        let line: Vec<Pos2> = points
            .iter()
            .map(|p| area.center() + self.camera.offset(*p))
            .collect();
        if line.len() > 1 {
            paint.line(line.clone(), Stroke::new(t.path_width + 4., t.raster));
            paint.line(line.clone(), Stroke::new(t.path_width, t.track));
        }
        for p in line {
            paint.circle(p, 5., t.route, Stroke::new(t.bold, t.raster));
        }
        let label = if tool == Tool::Measure {
            let distance = points
                .iter()
                .zip(points.iter().skip(1))
                .map(|(a, b)| a.distance(*b))
                .sum::<f64>();
            if let [.., a, b] = points.as_slice() {
                format!("{distance:.0} m  ·  {:.0}°   Esc to clear", a.bearing(*b))
            } else {
                "Click to measure".into()
            }
        } else {
            "Add track points".into()
        };
        let size = paint
            .layout_no_wrap(label.clone(), t.small.clone(), t.text)
            .size();
        let rect =
            Rect::from_min_size(area.min + vec2(t.gap, t.gap), vec2(size.x + 16., t.control));
        paint.rect_filled(rect, t.corner, t.surface);
        paint.text(
            rect.center(),
            Align2::CENTER_CENTER,
            &label,
            t.small.clone(),
            t.text,
        );
        node(ui, ui.id().with("draft"), Role::Status, &label);
        if tool != Tool::Measure && self.draft.len() >= 2 {
            let finish = Rect::from_min_size(rect.right_top() + vec2(4., 0.), vec2(64., t.control));
            if button(ui, t, finish, "Finish", "Finish drawing", true).clicked() {
                self.finish_draft();
            }
        }
    }
}
