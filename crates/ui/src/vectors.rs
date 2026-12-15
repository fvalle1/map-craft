use super::{Camera, Desktop, Loader, Source, egui};
use crate::file_picker::{Choice, Picker, starting_directory};
use std::{io, path::PathBuf, sync::mpsc, time::Duration};
#[derive(Default)]
pub(super) struct VectorMaps {
    pub path: String,
    picker: Picker,
    pub discovery: super::installed::Discovery,
    pub reading: Option<mpsc::Receiver<io::Result<Source>>>,
    jump: bool,
    previous: Option<Source>,
    pub typing: bool,
}
impl Desktop {
    pub fn set_base(&mut self, source: Source) -> io::Result<()> {
        let loader = Loader::new(source, self.disk.clone())?;
        self.vectors.previous = Some(self.loader.source().clone());
        self.loader = loader;
        self.textures.clear();
        self.failures.clear();
        self.error = None;
        self.visible = 0;
        self.camera
            .zoom_at(0., egui::Vec2::ZERO, self.loader.source().max_zoom);
        Ok(())
    }
    pub(super) fn open_vector(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        name: Option<String>,
        jump: bool,
    ) {
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new()
            .name("map-index".into())
            .spawn(move || {
                let result = Source::vector(&path).map(|mut source| {
                    if let Some(name) = name {
                        source.name = name;
                    }
                    source
                });
                let _ = tx.send(result);
            }) {
            Ok(_) => {
                self.vectors.reading = Some(rx);
                self.vectors.jump = jump;
                ctx.request_repaint();
            }
            Err(e) => self.notify(e.to_string()),
        }
    }

    fn show_coverage(&mut self) {
        if let Some((lat, lon)) = self.loader.source().vector_center()
            && let Some(center) = geo::Coord::new(lat, lon)
            && let Some(camera) = Camera::new(center, 13.)
        {
            self.camera = camera;
        }
    }

    pub(super) fn poll_vectors(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.vectors.reading else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result.and_then(|source| self.set_base(source)),
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
                return;
            }
            Err(_) => Err(io::Error::other("Map worker stopped")),
        };
        self.vectors.reading = None;
        match result {
            Err(e) => self.notify(format!("Could not open map. {e}")),
            Ok(()) if self.vectors.jump => {
                self.show_coverage();
                self.notify(format!("Showing {}", self.loader.source().name));
            }
            Ok(()) => {
                self.notify("Local map loaded. Use Layers → Show coverage to centre it.".into())
            }
        }
    }
    pub(super) fn vector_controls(&mut self, ui: &mut egui::Ui, map_area: egui::Rect) {
        ui.set_width(338.);
        ui.heading("Base map");
        self.installed_maps(ui, map_area);
        ui.separator();
        ui.label("Choose a .gmap folder, .img map or .osm.pbf walking network.");
        ui.label("Maps use built-in styles and markers. Custom TYP styles, NT maps and locked maps are unsupported.");
        if let Some(path) = ui.input(|s| s.raw.dropped_files.first().and_then(|f| f.path.clone())) {
            *self.vectors.discovery.drop_target(&mut self.vectors.path) =
                path.to_string_lossy().into_owned();
        }
        let input = ui.add(
            egui::TextEdit::singleline(&mut self.vectors.path)
                .hint_text("Local map path")
                .desired_width(f32::INFINITY),
        );
        super::node(
            ui,
            input.id,
            egui::accesskit::Role::TextInput,
            "Local map path",
        );
        self.vectors.typing = input.has_focus();
        let busy = self.vectors.reading.is_some();
        let enabled = !busy && !self.vectors.path.trim().is_empty();
        let selected = self.vectors.picker.poll(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            let start = starting_directory(&self.vectors.path);
            self.vectors.picker.button(
                ui,
                "Choose Map File…",
                Choice::File("Offline maps", &["img", "gmap", "pbf"]),
                start,
            );
            self.vectors
                .picker
                .button(ui, "Choose .gmap Folder…", Choice::Folder, start);
            let submit = ui
                .add_enabled(
                    enabled,
                    egui::Button::new(if busy { "Opening…" } else { "Open map" }),
                )
                .clicked()
                || (enabled && input.lost_focus() && ui.input(|s| s.key_pressed(egui::Key::Enter)));
            if !busy
                && let Some(path) =
                    selected.or_else(|| submit.then(|| PathBuf::from(self.vectors.path.trim())))
            {
                self.vectors.path = path.to_string_lossy().into_owned();
                self.open_vector(ui.ctx(), path, None, false);
            }
            if self.loader.source().vector_center().is_some()
                && ui.button("Show coverage").clicked()
            {
                self.show_coverage();
            }
            if let Some(source) = self.vectors.previous.clone()
                && ui
                    .add_enabled(!busy, egui::Button::new(format!("Use {}", source.name)))
                    .clicked()
                && let Err(e) = self.set_base(source)
            {
                self.notify(e.to_string())
            }
        });
        self.map_folders(ui);
    }
}
