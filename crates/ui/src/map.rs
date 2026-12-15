use super::{Desktop, Theme, button, node};
use eframe::egui::{
    self, Align2, Key, Rect, Stroke, StrokeKind, Ui, Vec2, accesskit::Role, pos2, vec2,
};
use std::time::{Duration, Instant};

impl Desktop {
    pub(super) fn map(&mut self, ui: &mut Ui, t: &Theme, area: Rect) {
        let r = ui.interact(area, ui.id().with("map"), egui::Sense::click_and_drag());
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                r.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            )
        });
        let max = self.loader.source().max_zoom;
        self.map_id = Some(r.id);
        let zoom_box = !self.split.active && self.tool() == engine::Tool::Zoom;
        let hovered = r.hovered();
        let pointer = r.interact_pointer_pos().or_else(|| r.hover_pos());
        // A fast click on a different item isn't a double-click on the map.
        let double = !self.split.active
            && r.double_clicked()
            && pointer
                .zip(self.last_map_click)
                .is_some_and(|(a, b)| a.distance(b) < t.hit_radius);
        if r.clicked() {
            self.last_map_click = pointer;
        }
        if r.clicked() || r.drag_started() {
            r.request_focus()
        }
        if !self.dialog_active()
            && !self.vectors.typing
            && !self.split.active
            && self.edit.is_none()
            && (r.has_focus() || ui.memory(|m| m.focused().is_none()))
        {
            let movement = ui.input(|s| {
                let pressed = |k| i32::from(s.key_pressed(k));
                vec2(
                    (pressed(Key::ArrowLeft) - pressed(Key::ArrowRight)) as f32,
                    (pressed(Key::ArrowUp) - pressed(Key::ArrowDown)) as f32,
                )
            });
            if movement != Vec2::ZERO {
                self.camera.pan(movement * 80.)
            }
        }
        if !self.dialog_active()
            && !self.vectors.typing
            && !self.inspector.typing
            && self.edit.is_none()
        {
            let zoom = ui.input(|s| {
                i32::from(s.key_pressed(Key::Plus) || s.key_pressed(Key::Equals))
                    - i32::from(s.key_pressed(Key::Minus))
            });
            self.camera.zoom_at(zoom as f64, Vec2::ZERO, max);
            let turn = ui.input(|s| {
                let keys = i32::from(s.key_pressed(Key::CloseBracket))
                    - i32::from(s.key_pressed(Key::OpenBracket));
                let twist = if hovered {
                    s.multi_touch().map_or(0., |m| m.rotation_delta)
                } else {
                    0.
                };
                keys as f32 * std::f32::consts::FRAC_PI_8 + twist
            });
            self.camera.turn(turn);
            if ui.input(|s| s.key_pressed(Key::N)) {
                self.camera.north_up()
            }
        }
        if hovered {
            let (scroll, pinch, alt) =
                ui.input(|i| (i.raw_scroll_delta.y, i.zoom_delta(), i.modifiers.alt));
            let direction = if self.layout.reverse_scroll { -1. } else { 1. };
            let dz = if double && self.tool() != engine::Tool::Route {
                if alt { -1. } else { 1. }
            } else if pinch != 1. {
                pinch.log2()
            } else {
                direction * scroll / 120.
            };
            if let Some(p) = pointer {
                self.camera.zoom_at(dz as f64, p - area.center(), max)
            }
        }
        if r.drag_started() && zoom_box {
            self.drag_start = ui.input(|s| s.pointer.press_origin())
        }
        let shaping = !self.split.active
            && self.tool() == engine::Tool::Route
            && self.routing.handle_drag(&r, self.camera, area, t);
        if r.dragged() && !zoom_box && !shaping {
            self.camera.pan(r.drag_delta());
            self.drag_start = None
        }
        let selection = self
            .drag_start
            .zip(pointer)
            .map(|(a, b)| Rect::from_two_pos(a, b).intersect(area));
        if r.drag_stopped() {
            if let Some(rect) = selection
                && rect.width().min(rect.height()) > 4.
            {
                let scale = (area.width() / rect.width()).min(area.height() / rect.height());
                self.camera.pan(area.center() - rect.center());
                self.camera
                    .zoom_at(f64::from(scale.log2()), Vec2::ZERO, max);
                self.activate(engine::Tool::Select);
            }
            self.drag_start = None;
        }
        self.cursor = r.hover_pos().map(|p| self.camera.at(p - area.center()));
        let painter = ui.painter_at(area);
        painter.rect_filled(area, 0., t.canvas);
        self.draw_tiles(ui, area, t);
        self.paint_terrain(ui, area, t);
        self.data_layer(ui, t, area, &r, double);
        self.split_map(ui, t, area, &r);
        let center = self.camera.center();
        let summary = format!(
            "Map, {}. Centre {:.5}, {:.5}. Zoom {:.1}. North at {:.0} degrees. {} items selected.",
            self.loader.source().name,
            center.lat(),
            center.lon(),
            self.camera.zoom(),
            self.camera.rotation().angle().to_degrees().rem_euclid(360.),
            self.engine.view.selection.len()
        );
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, &summary));
        node(ui, r.id, Role::Image, &summary);
        if r.has_focus() {
            painter.rect_stroke(area, 0., Stroke::new(t.bold, t.accent), StrokeKind::Inside);
        }
        if let Some(rect) = selection {
            painter.rect(
                rect,
                0.,
                t.accent.linear_multiply(0.15),
                Stroke::new(t.bold, t.accent),
                StrokeKind::Inside,
            );
        }
        if hovered {
            ui.ctx().set_cursor_icon(
                if self.split.active
                    || !matches!(self.tool(), engine::Tool::Pan | engine::Tool::Select)
                {
                    egui::CursorIcon::Crosshair
                } else if r.dragged() {
                    egui::CursorIcon::Grabbing
                } else {
                    if self.tool() == engine::Tool::Pan {
                        egui::CursorIcon::Grab
                    } else {
                        egui::CursorIcon::Default
                    }
                },
            )
        }
        let size = Vec2::splat(t.control);
        let top = area.right_top() + vec2(-t.gap - t.control, t.gap);
        let compass = Rect::from_min_size(top, size);
        if button(ui, t, compass, "", "Reset north up", false).clicked() {
            self.camera.north_up();
            r.request_focus()
        }
        let rot = self.camera.rotation();
        let pivot = compass.center();
        for (side, color) in [(-1., t.needle), (1., t.muted)] {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pivot + rot * vec2(0., side * 12.),
                    pivot + rot * vec2(5., 0.),
                    pivot + rot * vec2(-5., 0.),
                ],
                color,
                Stroke::NONE,
            ));
        }
        for (index, label, name, dz) in [(1., "+", "Zoom in", 1.), (2., "−", "Zoom out", -1.)] {
            let pos = top + vec2(0., index * (t.control + 3.) + t.gap);
            if button(ui, t, Rect::from_min_size(pos, size), label, name, false).clicked() {
                self.camera.zoom_at(dz, Vec2::ZERO, max);
            }
        }
        let (width, scale) = self.camera.scale();
        let bottom = area.left_bottom() + vec2(t.gap, -t.gap);
        let bar = Rect::from_min_size(bottom - vec2(0., 36.), vec2(width + 20., 36.));
        painter.rect_filled(bar, t.corner, t.surface);
        painter.text(
            bar.center() - vec2(0., 5.),
            Align2::CENTER_CENTER,
            &scale,
            t.small.clone(),
            t.text,
        );
        let a = bottom + vec2(10., -7.);
        let b = a + vec2(width, 0.);
        painter.line(
            vec![a - vec2(0., 5.), a, b, b - vec2(0., 5.)],
            Stroke::new(t.icon, t.text),
        );
        let mut credit = self.loader.source().attribution.clone();
        if let Some(text) = self.terrain.credit(self.terrain_layers) {
            credit.push('\n');
            credit.push_str(&text);
        }
        // Map credits can run to a paragraph. Show one line until the pointer
        // rests on it; a click (or Enter/Space when focused) keeps it open.
        let expanded = self.credit_open || self.credit_hover;
        let mut job = egui::text::LayoutJob::simple(
            credit.clone(),
            t.small.clone(),
            t.text,
            (area.width() - bar.width() - 3. * t.gap - 16.).max(100.),
        );
        if !expanded {
            job.wrap.max_rows = 1;
            job.wrap.overflow_character = Some('…');
        }
        let galley = painter.layout_job(job);
        let rect = Rect::from_min_size(
            area.right_bottom() - galley.size() - vec2(t.gap + 16., t.gap + 10.),
            galley.size() + vec2(16., 10.),
        );
        let credit_id = r.id.with("credit");
        let credit_r = ui.interact(rect, credit_id, egui::Sense::click());
        if credit_r.clicked() {
            self.credit_open = !self.credit_open;
        }
        let hover = credit_r.hovered();
        if hover != self.credit_hover {
            self.credit_hover = hover;
            ui.ctx().request_repaint();
        }
        painter.rect_filled(rect, t.corner, t.surface);
        if credit_r.has_focus() {
            painter.rect_stroke(
                rect,
                t.corner,
                Stroke::new(t.icon, t.accent),
                StrokeKind::Outside,
            );
        }
        painter.galley(rect.min + vec2(8., 5.), galley, t.text);
        node(ui, r.id.with("scale"), Role::Label, &scale);
        node(ui, credit_id, Role::Button, &credit);
        ui.ctx()
            .accesskit_node_builder(credit_id, |n| n.set_expanded(self.credit_open));
        if self.tiles_settled() && !self.has_map() {
            painter.text(
                area.center(),
                Align2::CENTER_CENTER,
                "No tiles available here",
                t.title.clone(),
                t.muted,
            );
        }
    }
    fn draw_tiles(&mut self, ui: &Ui, area: Rect, t: &Theme) {
        let visible = self.camera.visible(area);
        let painter = ui.painter_at(area);
        self.textures
            .retain(|id, _| visible.iter().any(|(t, _)| id == t));
        self.failures.retain(|id, time| {
            time.elapsed() < Duration::from_secs(60) && visible.iter().any(|(t, _)| id == t)
        });
        while let Some((id, result)) = self.loader.poll() {
            if !visible.iter().any(|(t, _)| id == *t) {
                continue;
            }
            match result {
                Ok(img) => {
                    let color = egui::ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        img.as_raw(),
                    );
                    self.textures.insert(
                        id,
                        ui.ctx().load_texture(
                            format!("{id:?}"),
                            color,
                            egui::TextureOptions::LINEAR,
                        ),
                    );
                }
                Err(_) => {
                    self.failures.insert(id, Instant::now());
                }
            }
        }
        self.visible = visible.len();
        self.ready = 0;
        self.unavailable = 0;
        for (id, rect) in visible {
            if let Some(tex) = self.textures.get(&id) {
                self.ready += 1;
                let mut mesh = egui::Mesh::with_texture(tex.id());
                mesh.add_rect_with_uv(
                    rect,
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    t.raster,
                );
                mesh.rotate(self.camera.rotation(), area.center());
                painter.add(mesh);
            } else if self.failures.contains_key(&id) {
                self.unavailable += 1;
            } else {
                self.loader.request(id);
            }
        }
    }
}
