#![forbid(unsafe_code)]
//! Shared immediate-mode map shell for native and headless rendering.
mod browser;
mod camera;
mod collections_ui;
mod devices;
mod duplicates;
mod file_picker;
mod files;
mod icons;
mod inspector;
mod installed;
#[cfg(test)]
#[path = "../../gmap/tests/it/fixture.rs"]
pub mod map_fixture;
mod migration;
mod notifications;
mod overlay;
mod planner;
mod profile;
mod routing;
mod search;
mod sidebar;
mod split;
mod terrain;
mod tools;
mod track_tools;
use engine::{Engine, Tool};
use library::Library;
mod layout;
mod library_files;
mod map;
mod theme;
mod vectors;
pub use camera::Camera;
pub use layout::{Layout, Panel};
pub use terrain::TerrainLayers;
pub use theme::install_fonts;

use eframe::egui::{
    self, Align2, Key, Pos2, Rect, Stroke, StrokeKind, Ui,
    accesskit::{Role, Toggled},
    pos2, vec2,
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
    engine: Engine,
    browser: browser::Browser,
    collection_ui: collections_ui::CollectionsUi,
    files: files::Files,
    reviews: std::collections::VecDeque<duplicates::Review>,
    native_file_dialogs: bool,
    library_files: library_files::LibraryFiles,
    find: Option<search::Find>,
    device: devices::Device,
    track_tools: Option<track_tools::Dialog>,
    split: split::SplitUi,
    edit: Option<(sidebar::Edit, String)>,
    inspector: inspector::Inspector,
    layers: bool,
    credit_open: bool,
    credit_hover: bool,
    vectors: vectors::VectorMaps,
    previous: Option<Tool>,
    draft: Vec<geo::Coord>,
    routing: routing::Routing,
    planner: planner::Planner,
    profile: profile::Dock,
    pub terrain_layers: TerrainLayers,
    terrain: terrain::Cache,
    map_id: Option<egui::Id>,
    last_map_click: Option<Pos2>,
    notices: notifications::Notices,
    migration: migration::Migration,
    drag_start: Option<Pos2>,
}
impl Desktop {
    pub fn new(
        camera: Camera,
        source: Source,
        cache: Option<Cache>,
        settings: Option<PathBuf>,
    ) -> io::Result<Self> {
        let lib = Library::open_in_memory().map_err(io::Error::other)?;
        let engine = Engine::new(lib, Box::new(engine::SystemClock)).map_err(io::Error::other)?;
        Self::with_engine(engine, camera, source, cache, settings)
    }
    pub fn with_engine(
        engine: Engine,
        camera: Camera,
        source: Source,
        cache: Option<Cache>,
        settings: Option<PathBuf>,
    ) -> io::Result<Self> {
        let browser = browser::Browser::new(&engine).map_err(io::Error::other)?;
        let mut layout = settings.as_deref().map(Layout::load).unwrap_or_default();
        if settings.is_some()
            && engine
                .library()
                .setting("view")
                .map_err(io::Error::other)?
                .is_some()
        {
            layout.sidebar = engine.view.panels.sidebar;
            layout.inspector = engine.view.panels.inspector;
            layout.profile = engine.view.panels.profile;
        }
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
            engine,
            browser,
            collection_ui: Default::default(),
            files: Default::default(),
            reviews: Default::default(),
            native_file_dialogs: false,
            library_files: Default::default(),
            find: None,
            device: Default::default(),
            track_tools: None,
            split: Default::default(),
            edit: None,
            inspector: Default::default(),
            layers: false,
            credit_open: false,
            credit_hover: false,
            vectors: Default::default(),
            previous: None,
            draft: Vec::new(),
            routing: Default::default(),
            planner: Default::default(),
            profile: Default::default(),
            terrain_layers: Default::default(),
            terrain: Default::default(),
            map_id: None,
            last_map_click: None,
            notices: Default::default(),
            migration: Default::default(),
            drag_start: None,
        })
    }
    pub fn notify(&mut self, message: String) {
        self.notices.push(message);
    }
    pub fn settled(&self) -> bool {
        self.tiles_settled()
            && !self.routing.pending()
            && !self.profile.pending()
            && !self.terrain.pending()
    }
    fn tiles_settled(&self) -> bool {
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
        self.poll_route();
        self.planner_keys(ctx);
        self.poll_vectors(ctx);
        self.find_keys(ctx);
        if !self.dialog_active() {
            self.file_keys(ctx);
        }
        let split_key = !self.dialog_active() && self.split_keys(ctx);
        if !split_key && !self.dialog_active() && !self.vectors.typing && !self.inspector.typing {
            self.shortcuts(ctx);
        }
        for (task, outcome) in self.engine.poll() {
            match outcome {
                Ok(o) => {
                    self.notify(o.message);
                    self.refresh();
                }
                Err(engine::Error::Duplicates(plan)) => self.review_import(plan, Some(task)),
                Err(e) => self.notify(e.to_string()),
            }
        }
        ctx.input(|i| {
            if !self.dialog_active() && i.modifiers.command && i.modifiers.alt {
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
        });
        let mut map_area = Rect::NOTHING;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(t.surface))
            .show(ctx, |ui| {
                let full = ui.max_rect();
                // Registration order defines both AccessKit traversal and keyboard focus.
                self.toolbar(ui, &t, full);
                let top = full.top() + t.bar;
                let bottom = full.bottom() - t.status;
                let width = t.side.min(full.width() * 0.24);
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
                    self.sidebar(ui, &t, sidebar(top, middle), sidebar(middle, bottom));
                }
                let map = Rect::from_min_max(pos2(left, top), pos2(right, base));
                map_area = map;
                self.map(ui, &t, map);
                if self.layout.profile {
                    self.profile_panel(ui, &t, map, bottom);
                } else {
                    self.profile.close();
                }
                if self.layout.inspector {
                    self.inspector_panel(
                        ui,
                        &t,
                        Rect::from_min_max(pos2(right, top), pos2(full.right(), bottom)),
                    )
                } else {
                    self.inspector.typing = false;
                }
                self.notice_toggle(ui, &t, full, bottom);
                let painter = ui.painter();
                painter.hline(full.x_range(), bottom, Stroke::new(t.hairline, t.line));
                let y = bottom + t.status * 0.5;
                let point = self.cursor.unwrap_or_else(|| self.camera.center());
                let label = if self.cursor.is_some() {
                    "Cursor"
                } else {
                    "Centre"
                };
                let pos = format!("{label} {:.5}°, {:.5}°", point.lat(), point.lon());
                painter.text(
                    pos2(full.left() + t.gap, y),
                    Align2::LEFT_CENTER,
                    &pos,
                    t.small.clone(),
                    t.muted,
                );
                let status = if let Some(e) = &self.error {
                    e.clone()
                } else if !self.tiles_settled() {
                    format!("Loading map · {} tiles", self.loader.pending())
                } else if self.unavailable > 0 {
                    "Some tiles unavailable".into()
                } else if self.loader.source().offline() {
                    "Offline".into()
                } else {
                    "Map loaded".into()
                };
                let estimate = self.routing.estimate();
                let summary = estimate.clone().unwrap_or_else(|| {
                    format!("{}     ·     Zoom {:.1}", status, self.camera.zoom())
                });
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
                    &estimate.map_or_else(
                        || format!("{pos}. {status}. Zoom {:.1}", self.camera.zoom()),
                        |s| format!("{pos}. {s}"),
                    ),
                );
            });
        self.dialogs(ctx, map_area);
        self.collection_dialogs(ctx);
        self.paint_drag(ctx, &t);
        self.file_dialog(ctx);
        self.library_file_dialog(ctx, &t);
        self.planner_sheet(ctx);
        self.device_dialog(ctx, &t);
        self.track_dialog(ctx, &t);
        self.notification_panel(ctx, &t);
        self.migration_sheet(ctx);
        self.find_window(ctx, map_area, &t);
        self.duplicate_sheet(ctx, &t);
        let center = self.camera.center();
        self.engine.view.camera = engine::Camera {
            lat: center.lat(),
            lon: center.lon(),
            zoom: self.camera.zoom(),
        };
        self.engine.view.panels = engine::Panels {
            sidebar: self.layout.sidebar,
            profile: self.layout.profile,
            inspector: self.layout.inspector,
        };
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
        // Measure the installed typeface. Reserve the file menu, map source,
        // scroll control and three panel buttons before showing text or branding.
        let small = t.control + 4.;
        let tool_width = |label: &str| {
            painter
                .layout_no_wrap(label.to_owned(), t.body.clone(), t.text)
                .size()
                .x
                .ceil()
                + t.glyph
                + 20.
        };
        let tools = tools::TOOLS.map(|(key, tool, name)| (key, tool, name, tool_width(name)));
        let layers_width = tool_width("Maps");
        let source_width = if self.loader.source().offline() {
            110.
        } else {
            146.
        };
        let reserved = 2. * t.gap + 3. * 48. + source_width + 42. + 3. * small + 14. * 4.;
        let split_kind = self.split_candidate().map(|item| item.kind());
        let split_width = if split_kind.is_some() { 46. } else { 0. };
        let needed =
            reserved + split_width + layers_width + tools.iter().map(|tool| tool.3).sum::<f32>();
        let compact = full.width() < needed;
        let brand_width = if full.width() >= needed + 118. {
            118.
        } else {
            0.
        };
        if brand_width > 0. {
            let origin = pos2(x, y + t.control / 2.);
            icons::MARK.paint(
                painter,
                origin + vec2(t.symbol / 2., 0.),
                t.symbol,
                t.raster,
            );
            painter.text(
                origin + vec2(t.symbol + 8., 0.),
                Align2::LEFT_CENTER,
                "MapCraft",
                t.title.clone(),
                t.text,
            );
            x += brand_width;
        }
        let mut rect = |w: f32| {
            let r = Rect::from_min_size(pos2(x, y), vec2(w, t.control));
            x += w + 4.;
            r
        };
        let menu_width = if compact { 44. } else { 48. };
        let tool_size = t.control - 2.;
        self.file_menu(ui, rect(menu_width), t);
        self.edit_menu(ui, rect(menu_width), t);
        self.find_menu(ui, rect(menu_width), t);
        let tool_buttons = tools.map(|(key, tool, name, width)| {
            let letter = key.name();
            let label = if compact { "" } else { name };
            let w = if compact { tool_size } else { width };
            let response = icon_button(
                ui,
                t,
                rect(w),
                Some(icons::tool(tool)),
                label,
                &format!("{name} ({letter})"),
                self.tool() == tool,
            );
            if response.clicked() {
                self.activate(tool);
            }
            (response.id, tool)
        });
        // A button later in the row can change the state of earlier buttons.
        for (id, tool) in tool_buttons {
            ui.ctx()
                .accesskit_node_builder(id, |n| n.set_selected(self.tool() == tool));
        }
        let layers = icon_button(
            ui,
            t,
            rect(if compact { tool_size } else { layers_width }),
            Some(icons::LAYERS),
            if compact { "" } else { "Maps" },
            "Maps",
            self.layers,
        );
        if layers.clicked() {
            self.layers = !self.layers;
        }
        ui.ctx()
            .accesskit_node_builder(layers.id, |n| n.set_expanded(self.layers));
        let source = self.loader.source();
        if source.offline() {
            ui.painter().text(
                rect(if compact { 84. } else { 110. }).center(),
                Align2::CENTER_CENTER,
                &source.name,
                t.body.clone(),
                t.muted,
            );
        } else {
            let streets = source.name == "OpenStreetMap";
            let title = if compact {
                "Base map".into()
            } else {
                format!("{}  ⇄", source.name)
            };
            if button(
                ui,
                t,
                rect(if compact { 83. } else { 146. }),
                &title,
                "Switch base map",
                false,
            )
            .clicked()
            {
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
        if let Some(kind) = split_kind {
            let name = if kind == library::Kind::Route {
                "Split Route"
            } else {
                "Split Track"
            };
            if button(ui, t, rect(42.), "✂", name, self.split.active).clicked() {
                self.start_split();
            }
        }
        let scroll = button(
            ui,
            t,
            rect(42.),
            "⇅",
            "Reverse scroll direction",
            self.layout.reverse_scroll,
        );
        if scroll.clicked() {
            self.layout.reverse_scroll = !self.layout.reverse_scroll;
        }
        ui.ctx().accesskit_node_builder(scroll.id, |n| {
            n.set_toggled(toggled(self.layout.reverse_scroll))
        });
        let panel_labels = full.right() - t.gap - x >= 3. * 110. + 8.;
        let w = if panel_labels { 110. } else { small };
        let mut left = full.right() - t.gap - 3. * w - 8.;
        for (panel, icon, label, name, selected) in [
            (
                Panel::Sidebar,
                icons::SIDEBAR,
                "Sidebar",
                "sidebar",
                self.layout.sidebar,
            ),
            (
                Panel::Profile,
                icons::PROFILE,
                "Profile",
                "elevation profile",
                self.layout.profile,
            ),
            (
                Panel::Inspector,
                icons::INSPECTOR,
                "Inspector",
                "inspector",
                self.layout.inspector,
            ),
        ] {
            let r = Rect::from_min_size(pos2(left, y), vec2(w, t.control));
            let label = if panel_labels { label } else { "" };
            let response = icon_button(
                ui,
                t,
                r,
                Some(icon),
                label,
                &format!("Toggle {name}"),
                selected,
            );
            let visible = if response.clicked() {
                self.layout.toggle(panel);
                !selected
            } else {
                selected
            };
            ui.ctx().accesskit_node_builder(response.id, |n| {
                let action = if visible { "Hide" } else { "Show" };
                n.set_label(format!("{action} {name}"));
                n.set_toggled(toggled(visible));
            });
            left += w + 4.;
        }
    }
}

impl eframe::App for Desktop {
    fn on_exit(&mut self) {
        if let Err(e) = self.engine.save_view() {
            eprintln!("Could not save view. {e}");
        }
    }
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.native_file_dialogs = true;
        self.show(ctx)
    }
}

fn toggled(active: bool) -> Toggled {
    if active {
        Toggled::True
    } else {
        Toggled::False
    }
}

/// The title row of a floating window: the close button sits on the left,
/// as on macOS, followed by the title. Returns true when close was clicked.
/// Windows using it set `.title_bar(false)`.
fn title_row(ui: &mut Ui, t: &Theme, title: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        let r = ui
            .add(
                egui::Button::new(egui::RichText::new("×").font(t.body.clone()))
                    .frame(false)
                    .min_size(egui::Vec2::splat(t.control * 0.75)),
            )
            .on_hover_text("Close");
        node(ui, r.id, Role::Button, &format!("Close {title}"));
        close = r.clicked();
        ui.label(
            egui::RichText::new(title)
                .font(t.body.clone())
                .strong()
                .color(t.text),
        );
    });
    ui.separator();
    close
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
    icon_button(ui, t, rect, None, label, name, selected)
}

fn icon_button(
    ui: &Ui,
    t: &Theme,
    rect: Rect,
    icon: Option<icons::Icon>,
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
    let text = ui
        .painter()
        .layout_no_wrap(label.to_owned(), t.body.clone(), fg);
    let gap = if label.is_empty() { 0. } else { t.gap / 3. };
    let mut centre = rect.center();
    if let Some(icon) = icon {
        icon.paint(
            ui.painter(),
            centre - vec2((text.size().x + gap) / 2., 0.),
            t.glyph,
            fg,
        );
        centre.x += (t.glyph + gap) / 2.;
    }
    if !label.is_empty() {
        ui.painter().galley(centre - text.size() / 2., text, fg);
    }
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
        if !empty.is_empty() {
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
    }
    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        *open = !*open
    }
}
