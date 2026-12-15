use crate::{Camera, Desktop, Theme, node};
use eframe::egui::{self, Align2, Key, Pos2, Rect, Response, Stroke, Ui, accesskit::Role, vec2};
use geo::Coord;
use library::{Geometry, Item, ItemId, Kind, View};
use serde_json::json;

pub(super) fn count(geometry: &Geometry) -> usize {
    match geometry {
        Geometry::Track { segments } => segments.iter().map(|s| s.points.len()).sum(),
        Geometry::Route { path, points } => {
            if path.is_empty() {
                points.len()
            } else {
                path.len()
            }
        }
        Geometry::Waypoint { .. } => 0,
    }
}

struct Line {
    points: Vec<(Coord, f64)>,
}

impl Line {
    fn new(item: &Item) -> Self {
        let mut points = Vec::new();
        let mut distance = 0.;
        let mut push = |line: &mut dyn Iterator<Item = Coord>| {
            let mut last: Option<Coord> = None;
            for at in line {
                if let Some(from) = last {
                    distance += from.distance(at);
                }
                points.push((at, distance));
                last = Some(at);
            }
        };
        match &item.geometry {
            Geometry::Track { segments } => {
                for segment in segments {
                    push(&mut segment.points.iter().copied());
                }
            }
            Geometry::Route { path, points } if path.is_empty() => {
                push(&mut points.iter().map(|point| point.at));
            }
            Geometry::Route { path, .. } => push(&mut path.iter().copied()),
            Geometry::Waypoint { .. } => {}
        }
        Self { points }
    }

    fn nearest_map(&self, camera: Camera, area: Rect, pointer: Pos2) -> Option<usize> {
        let offset = pointer - area.center();
        self.points
            .iter()
            .enumerate()
            .min_by(|(_, (a, _)), (_, (b, _))| {
                (camera.offset(*a) - offset)
                    .length_sq()
                    .total_cmp(&(camera.offset(*b) - offset).length_sq())
            })
            .map(|(index, _)| index)
    }

    fn nearest_coord(&self, at: Coord) -> Option<usize> {
        self.points
            .iter()
            .enumerate()
            .min_by(|(_, (a, _)), (_, (b, _))| a.distance(at).total_cmp(&b.distance(at)))
            .map(|(index, _)| index)
    }

    fn parts(&self, index: usize) -> Option<(Coord, f64, f64)> {
        let (at, start) = *self.points.get(index)?;
        let (_, total) = *self.points.last()?;
        Some((at, start, total - start))
    }

    fn interior(&self, index: usize) -> bool {
        index > 0 && index < self.points.len().saturating_sub(1)
    }
}

#[derive(Default)]
pub(super) struct SplitUi {
    line: Option<((ItemId, i64), Line)>,
    pub active: bool,
    index: usize,
    pointer: Option<Pos2>,
}

impl SplitUi {
    fn prepare(&mut self, item: &Item) {
        let key = (item.id, item.modified_at);
        if self
            .line
            .as_ref()
            .is_none_or(|(current, _)| *current != key)
        {
            let line = Line::new(item);
            self.index = line.points.len() / 2;
            self.line = Some((key, line));
            self.pointer = None;
        }
    }

    fn line(&self) -> Option<&Line> {
        self.line.as_ref().map(|(_, line)| line)
    }

    pub fn marker(&self, id: ItemId) -> Option<(usize, Coord)> {
        let ((item, _), line) = self.line.as_ref()?;
        if self.active && id == *item {
            let (at, _, _) = line.parts(self.index)?;
            Some((self.index, at))
        } else {
            None
        }
    }
}

impl Desktop {
    pub(super) fn split_candidate(&self) -> Option<&Item> {
        let [id] = self.engine.view.selection.as_slice() else {
            return None;
        };
        let row = self.browser.row(*id)?;
        (self.browser.view != View::Trash && count(&row.item.geometry) >= 3).then_some(&row.item)
    }

    pub(super) fn start_split(&mut self) {
        let [id] = self.engine.view.selection.as_slice() else {
            self.notify("Select one track or route to split".into());
            return;
        };
        let Some(row) = self
            .browser
            .row(*id)
            .filter(|r| self.browser.view != View::Trash && count(&r.item.geometry) >= 3)
        else {
            self.notify("Select a track or route with at least three points".into());
            return;
        };
        self.split.prepare(&row.item);
        self.split.active = true;
        self.split.pointer = None;
    }

    pub(super) fn split_keys(&mut self, ctx: &egui::Context) -> bool {
        if !self.split.active {
            return false;
        }
        let Some((id, modified)) = self.split.line.as_ref().map(|(key, _)| *key) else {
            return false;
        };
        if self.engine.view.selection.as_slice() != [id]
            || self
                .browser
                .row(id)
                .is_none_or(|row| row.item.modified_at != modified)
        {
            self.split.active = false;
            return false;
        }
        let (cancel, enter, left, right, shift) = ctx.input_mut(|i| {
            let modifiers = i.modifiers;
            (
                i.consume_key(egui::Modifiers::NONE, Key::Escape),
                !self.inspector.typing && i.consume_key(egui::Modifiers::NONE, Key::Enter),
                !self.inspector.typing && i.consume_key(modifiers, Key::ArrowLeft),
                !self.inspector.typing && i.consume_key(modifiers, Key::ArrowRight),
                modifiers.shift,
            )
        });
        if cancel {
            self.split.active = false;
        } else if let Some(line) = self.split.line() {
            if left || right {
                let step = if shift { 10 } else { 1 };
                self.split.index = if left {
                    self.split.index.saturating_sub(step)
                } else {
                    self.split
                        .index
                        .saturating_add(step)
                        .min(line.points.len().saturating_sub(1))
                };
            } else if enter {
                self.split_at(id, self.split.index);
            }
        }
        cancel || enter || left || right
    }

    pub(super) fn split_at(&mut self, item: ItemId, index: usize) {
        match self.submit_track_change("item.split", json!({"item":item,"point":index})) {
            Ok(()) => self.split.active = false,
            Err(error) => self.notify(error),
        }
    }

    pub(super) fn split_at_profile(&mut self, id: ItemId, index: usize, at: Coord) {
        let Some(row) = self.browser.row(id) else {
            return;
        };
        self.split.prepare(&row.item);
        let point = if row.item.kind() == Kind::Track {
            Some(index)
        } else {
            self.split.line().and_then(|line| line.nearest_coord(at))
        };
        if let Some(point) = point {
            self.split_at(id, point);
        }
    }

    pub(super) fn split_map(&mut self, ui: &Ui, t: &Theme, area: Rect, response: &Response) {
        if !self.split.active || self.dialog_active() {
            return;
        }
        let Some((id, _)) = self.split.line.as_ref().map(|(key, _)| *key) else {
            return;
        };
        let pointer = response
            .interact_pointer_pos()
            .or_else(|| response.hover_pos());
        if let Some(pointer) = pointer
            && (response.clicked() || self.split.pointer != Some(pointer))
            && let Some(index) = self
                .split
                .line()
                .and_then(|line| line.nearest_map(self.camera, area, pointer))
        {
            self.split.index = index;
            self.split.pointer = Some(pointer);
        }
        if response.clicked() {
            self.split_at(id, self.split.index);
            if !self.split.active {
                return;
            }
        }
        let Some((at, leading, trailing)) = self
            .split
            .line()
            .and_then(|line| line.parts(self.split.index))
        else {
            return;
        };
        let painter = ui.painter_at(area);
        let marker = area.center() + self.camera.offset(at);
        painter.circle(
            marker,
            t.glyph / 3.,
            t.surface,
            Stroke::new(t.bold, t.accent),
        );
        let label = format!(
            "Split point {} · {:.2} km from start · {:.2} + {:.2} km",
            self.split.index + 1,
            leading / 1000.,
            leading / 1000.,
            trailing / 1000.,
        );
        let keys = "←/→ move · Shift moves 10 · Enter splits · Esc cancels";
        let label_rect = Rect::from_min_size(
            area.min + vec2(t.gap, t.gap),
            vec2((area.width() - 3. * t.control).min(350.), t.control * 1.5),
        );
        painter.rect_filled(label_rect, t.corner, t.surface);
        painter.text(
            label_rect.min + vec2(t.corner, t.corner),
            Align2::LEFT_TOP,
            &label,
            t.small.clone(),
            t.text,
        );
        painter.text(
            label_rect.min + vec2(t.corner, t.control * 0.8),
            Align2::LEFT_TOP,
            keys,
            t.small.clone(),
            t.muted,
        );
        let id = response.id.with("split-status");
        node(ui, id, Role::Status, &format!("{label}. {keys}"));
        ui.ctx()
            .accesskit_node_builder(id, |n| n.set_live(egui::accesskit::Live::Polite));
        response.ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
    }

    pub(super) fn split_context(
        &mut self,
        ui: &Ui,
        response: &Response,
        area: Rect,
        line_hit: Option<ItemId>,
    ) {
        let mut action = None;
        let mut mode = None;
        if response.secondary_clicked() {
            let at = response
                .interact_pointer_pos()
                .or_else(|| response.hover_pos());
            let choice = line_hit.and_then(|id| {
                let row = self.browser.row(id)?;
                if count(&row.item.geometry) < 3 {
                    return None;
                }
                self.split.prepare(&row.item);
                let index = self.split.line()?.nearest_map(self.camera, area, at?)?;
                Some((id, index))
            });
            ui.ctx()
                .data_mut(|d| d.insert_temp(response.id.with("split-menu-index"), choice));
        }
        let choice = ui
            .ctx()
            .data(|d| d.get_temp::<Option<(ItemId, usize)>>(response.id.with("split-menu-index")))
            .flatten();
        if choice.is_none() && !response.secondary_clicked() {
            return;
        }
        response.context_menu(|ui| {
            if let Some((id, index)) = choice {
                let enabled = self
                    .browser
                    .row(id)
                    .is_some_and(|row| index > 0 && index + 1 < count(&row.item.geometry));
                if ui
                    .add_enabled(enabled, egui::Button::new("Split Here"))
                    .clicked()
                {
                    action = Some((id, index));
                    ui.close();
                }
                if ui.button("Split on Map…").clicked() {
                    mode = Some(id);
                    ui.close();
                }
            }
        });
        if let Some((id, index)) = action {
            self.split_at(id, index);
        } else if let Some(id) = mode {
            self.select(id, false, false);
            self.start_split();
        }
    }

    pub(super) fn split_inspector(&mut self, ui: &mut Ui) -> Option<(ItemId, usize)> {
        let [id] = self.engine.view.selection.as_slice() else {
            return None;
        };
        let row = self.browser.row(*id)?;
        if count(&row.item.geometry) < 3 {
            return None;
        }
        let id = *id;
        self.split.prepare(&row.item);
        let title = if row.item.kind() == Kind::Route {
            "Split Route on Map"
        } else {
            "Split Track on Map"
        };
        if ui.button(title).clicked() {
            self.start_split();
        }
        let mut point = self.split.index + 1;
        let line = self.split.line()?;
        let (_, offset, _) = line.parts(self.split.index)?;
        let count = line.points.len();
        let label = format!("Split point · {:.2} km", offset / 1000.);
        ui.label(&label);
        let field = ui.add(egui::DragValue::new(&mut point).range(1..=count));
        node(ui, field.id, Role::SpinButton, &label);
        self.inspector.typing |= field.has_focus();
        let inside = line.interior(point.saturating_sub(1));
        if field.changed() {
            self.split.index = point.saturating_sub(1);
        }
        ui.add_enabled(inside, egui::Button::new("Split at Point"))
            .clicked()
            .then_some((id, point.saturating_sub(1)))
    }
}
