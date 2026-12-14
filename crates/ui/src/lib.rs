#![forbid(unsafe_code)]
//! Shared immediate-mode map shell for native and headless rendering.
mod camera;
mod layout;
mod map;
mod theme;
pub use camera::Camera;
pub use layout::{Layout, Panel};
pub use theme::install_fonts;

use eframe::egui::{
    self, Align2, Key, Pos2, Rect, Stroke, StrokeKind, Ui, accesskit::Role, pos2, vec2,
};
use std::{
    collections::HashMap,
    io,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use theme::Theme;
use tiles::{Cache, Loader, Source, Tile};

type Disk = Arc<Mutex<Option<Cache>>>;
pub struct Desktop {
    pub camera: Camera,
    pub layout: Layout,
    settings: Option<PathBuf>,
    loader: Loader,
    disk: Disk,
    textures: HashMap<Tile, egui::TextureHandle>,
    failures: HashMap<Tile, Instant>,
    cursor: Option<geo::Coord>,
    visible: usize,
    unavailable: usize,
    ready: usize,
    error: Option<String>,
    zoom_box: bool,
    drag_start: Option<Pos2>,
}
impl Desktop {
    pub fn new(
        camera: Camera,
        source: Source,
        cache: Option<Cache>,
        settings: Option<PathBuf>,
    ) -> io::Result<Self> {
        let layout = settings.as_deref().map(Layout::load).unwrap_or_default();
        let disk = Arc::new(Mutex::new(cache));
        let loader = Loader::new(source, disk.clone())?;
        let mut camera = camera;
        camera.zoom_at(0., egui::Vec2::ZERO, loader.source().max_zoom);
        Ok(Self {
            camera,
            layout,
            settings,
            loader,
            disk,
            textures: HashMap::new(),
            failures: HashMap::new(),
            cursor: None,
            visible: 0,
            unavailable: 0,
            ready: 0,
            error: None,
            zoom_box: false,
            drag_start: None,
        })
    }
    pub fn settled(&self) -> bool {
        self.visible > 0
            && self.ready + self.unavailable == self.visible
            && self.loader.pending() == 0
    }
    pub fn has_map(&self) -> bool {
        self.ready > 0
    }
    pub fn show(&mut self, ctx: &egui::Context) {
        let t = Theme::new(ctx.style().visuals.dark_mode);
        let before = self.layout;
        ctx.input(|i| {
            if i.modifiers.command && i.modifiers.alt {
                for (key, p) in [
                    (Key::S, Panel::Sidebar),
                    (Key::I, Panel::Inspector),
                    (Key::P, Panel::Profile),
                ] {
                    if i.key_pressed(key) {
                        self.layout.toggle(p)
                    }
                }
            }
            if i.key_pressed(Key::Z) && i.modifiers.is_none() {
                self.zoom_box = true
            }
            if i.key_pressed(Key::H) || i.key_pressed(Key::Escape) {
                self.zoom_box = false;
                self.drag_start = None
            }
        });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(t.surface))
            .show(ctx, |ui| {
                let full = ui.max_rect();
                let top = full.top() + t.bar;
                let bottom = full.bottom() - t.status;
                let width = t.side.min(full.width() * 0.22);
                let left = full.left() + if self.layout.sidebar { width } else { 0. };
                let right = full.right() - if self.layout.inspector { width } else { 0. };
                let base = bottom
                    - if self.layout.profile {
                        t.dock.min(full.height() * 0.23)
                    } else {
                        0.
                    };
                if self.layout.sidebar {
                    let middle = if !self.layout.collections {
                        top + t.control
                    } else if !self.layout.items {
                        bottom - t.control
                    } else {
                        top + (bottom - top) * 0.45
                    };
                    let sidebar =
                        |y1, y2| Rect::from_min_max(pos2(full.left(), y1), pos2(left, y2));
                    pane(
                        ui,
                        &t,
                        sidebar(top, middle),
                        "Collections",
                        "No collections",
                        &mut self.layout.collections,
                    );
                    pane(
                        ui,
                        &t,
                        sidebar(middle, bottom),
                        "Items",
                        "No items",
                        &mut self.layout.items,
                    );
                }
                let map = Rect::from_min_max(pos2(left, top), pos2(right, base));
                self.map(ui, &t, map);
                if self.layout.profile {
                    pane(
                        ui,
                        &t,
                        Rect::from_min_max(map.left_bottom(), pos2(right, bottom)),
                        "Elevation profile",
                        "No elevation data",
                        &mut self.layout.profile,
                    )
                }
                if self.layout.inspector {
                    pane(
                        ui,
                        &t,
                        Rect::from_min_max(pos2(right, top), pos2(full.right(), bottom)),
                        "Inspector",
                        "Nothing selected",
                        &mut self.layout.inspector,
                    )
                }
                self.toolbar(ui, &t, full);
                let painter = ui.painter();
                painter.hline(full.x_range(), bottom, Stroke::new(t.hairline, t.line));
                let y = bottom + t.status * 0.5;
                let point = self.cursor.unwrap_or_else(|| self.camera.center());
                let label = if self.cursor.is_some() {
                    "Cursor"
                } else {
                    "Centre"
                };
                let pos = format!("{label}   {:.5}°,  {:.5}°", point.lat(), point.lon());
                painter.text(
                    pos2(full.left() + t.gap, y),
                    Align2::LEFT_CENTER,
                    &pos,
                    t.small.clone(),
                    t.muted,
                );
                let status = if let Some(e) = &self.error {
                    e.clone()
                } else if !self.settled() {
                    format!("Loading map · {} tiles", self.loader.pending())
                } else if self.unavailable > 0 {
                    "Some tiles unavailable".into()
                } else if self.loader.source().offline() {
                    "Offline".into()
                } else {
                    "Map loaded".into()
                };
                let summary = format!("{}     ·     Zoom {:.1}", status, self.camera.zoom());
                painter.text(
                    pos2(full.right() - t.gap, y),
                    Align2::RIGHT_CENTER,
                    &summary,
                    t.small.clone(),
                    t.muted,
                );
                node(
                    ui,
                    ui.id().with("status"),
                    Role::Status,
                    &format!("{pos}. {summary}"),
                );
            });
        if before != self.layout
            && let Some(path) = &self.settings
            && self.layout.save(path).is_err()
        {
            self.error = Some("Could not save layout".into());
        }
        if !self.settled() {
            ctx.request_repaint_after(Duration::from_millis(32))
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, t: &Theme, full: Rect) {
        let y = full.top() + (t.bar - t.control) / 2.;
        let mut x = full.left() + t.gap;
        let painter = ui.painter();
        painter.hline(
            full.x_range(),
            full.top() + t.bar - 1.,
            Stroke::new(t.hairline, t.line),
        );
        if full.width() > 960. {
            let origin = pos2(x, y + t.control / 2.);
            painter.line(
                vec![
                    origin + vec2(0., 8.),
                    origin + vec2(10., -9.),
                    origin + vec2(15., 0.),
                    origin + vec2(20., -6.),
                    origin + vec2(28., 8.),
                    origin + vec2(0., 8.),
                ],
                Stroke::new(t.bold, t.accent),
            );
            painter.text(
                origin + vec2(38., 0.),
                Align2::LEFT_CENTER,
                "MapCraft",
                t.title.clone(),
                t.text,
            );
            x += 148.;
        }
        let mut rect = |w: f32| {
            let r = Rect::from_min_size(pos2(x, y), vec2(w, t.control));
            x += w + 4.;
            r
        };
        if button(ui, t, rect(54.), "Pan", "Pan map (H)", !self.zoom_box).clicked() {
            self.zoom_box = false
        }
        if button(ui, t, rect(84.), "Zoom box", "Zoom box (Z)", self.zoom_box).clicked() {
            self.zoom_box = true
        }
        let source = self.loader.source();
        if source.offline() {
            ui.painter().text(
                rect(110.).center(),
                Align2::CENTER_CENTER,
                &source.name,
                t.body.clone(),
                t.muted,
            );
        } else {
            let streets = source.name == "OpenStreetMap";
            let title = format!("{}  ⇄", source.name);
            if button(ui, t, rect(158.), &title, "Switch base map", false).clicked() {
                let next = if streets {
                    Source::topo()
                } else {
                    Source::streets()
                };
                match Loader::new(next, self.disk.clone()) {
                    Ok(loader) => {
                        self.loader = loader;
                        self.camera
                            .zoom_at(0., egui::Vec2::ZERO, self.loader.source().max_zoom);
                        self.textures.clear();
                        self.failures.clear();
                        self.error = None;
                    }
                    Err(_) => self.error = Some("Could not switch maps".into()),
                }
            }
        }
        if button(
            ui,
            t,
            rect(42.),
            "⇅",
            "Reverse scroll direction",
            self.layout.reverse_scroll,
        )
        .clicked()
        {
            self.layout.reverse_scroll = !self.layout.reverse_scroll;
        }
        let mut right = full.right() - t.gap;
        for (panel, label, tip, selected) in [
            (
                Panel::Inspector,
                "Inspector",
                "Toggle inspector",
                self.layout.inspector,
            ),
            (
                Panel::Profile,
                "Profile",
                "Toggle elevation profile",
                self.layout.profile,
            ),
            (
                Panel::Sidebar,
                "Sidebar",
                "Toggle sidebar",
                self.layout.sidebar,
            ),
        ] {
            let w = if full.width() > 840. { 92. } else { 78. };
            right -= w;
            let r = Rect::from_min_size(pos2(right, y), vec2(w, t.control));
            if button(ui, t, r, label, tip, selected).clicked() {
                self.layout.toggle(panel)
            }
            right -= 4.;
        }
    }
}

impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.show(ctx)
    }
}

fn node(ui: &Ui, id: egui::Id, role: Role, name: &str) {
    ui.ctx().accesskit_node_builder(id, |n| {
        n.set_role(role);
        n.set_label(name);
    });
}

fn button(
    ui: &Ui,
    t: &Theme,
    rect: Rect,
    label: &str,
    name: &str,
    selected: bool,
) -> egui::Response {
    let response = ui.interact(rect, ui.id().with(name), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    node(ui, response.id, Role::Button, name);
    let bg = if selected {
        t.tint
    } else if response.hovered() {
        t.canvas
    } else {
        t.surface
    };
    let fg = if selected { t.accent } else { t.text };
    let stroke = if response.has_focus() {
        Stroke::new(t.bold, t.accent)
    } else {
        Stroke::new(t.hairline, if selected { t.accent } else { t.line })
    };
    ui.painter()
        .rect(rect, t.corner, bg, stroke, StrokeKind::Inside);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        t.body.clone(),
        fg,
    );
    if selected {
        ui.painter().hline(
            rect.shrink(t.gap).x_range(),
            rect.bottom() - 3.,
            Stroke::new(t.bold, fg),
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(name)
}

fn pane(ui: &Ui, t: &Theme, rect: Rect, name: &str, empty: &str, open: &mut bool) {
    let paint = ui.painter_at(rect);
    paint.rect_filled(rect, 0., t.panel);
    paint.rect_stroke(
        rect,
        0.,
        Stroke::new(t.hairline, t.line),
        StrokeKind::Inside,
    );
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), t.control));
    let r = ui.interact(head, ui.id().with(name), egui::Sense::click());
    let action = if *open { "Collapse" } else { "Expand" };
    let title = format!("{action} {name}");
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &title));
    ui.ctx().accesskit_node_builder(r.id, |n| {
        n.set_role(Role::Button);
        n.set_label(title);
        n.set_expanded(*open);
    });
    if r.hovered() {
        paint.rect_filled(head.shrink(1.), 0., t.canvas);
    }
    if r.has_focus() {
        paint.rect_stroke(
            head,
            t.corner,
            Stroke::new(t.bold, t.accent),
            StrokeKind::Inside,
        );
    }
    let start = head.left_center() + vec2(t.gap, 0.);
    paint.text(start, Align2::LEFT_CENTER, name, t.body.clone(), t.text);
    let pivot = head.right_center() - vec2(t.gap + 4., 0.);
    let path = if *open {
        [vec2(-4., -2.), vec2(0., 2.), vec2(4., -2.)]
    } else {
        [vec2(-2., -4.), vec2(2., 0.), vec2(-2., 4.)]
    };
    paint.line(
        path.map(|p| pivot + p).to_vec(),
        Stroke::new(t.icon, t.muted),
    );
    if *open && rect.height() > t.control {
        paint.hline(
            rect.x_range(),
            head.bottom(),
            Stroke::new(t.hairline, t.line),
        );
        let center = rect.center() + vec2(0., t.control * 0.5);
        paint.text(
            center,
            Align2::CENTER_CENTER,
            empty,
            t.body.clone(),
            t.muted,
        );
        node(ui, r.id.with("empty"), Role::Label, empty);
    }
    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        *open = !*open
    }
}
