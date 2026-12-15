//! A single worker owns the folder settings, directory cache and product probes.
//! Selecting a product opens an independent source, even if its folder is later removed.
use crate::{
    Camera, Desktop, egui,
    file_picker::{Choice, Picker, starting_directory},
    node,
};
use egui::{Ui, accesskit::Role};
use gmap::{Catalog, InstalledMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

enum Request {
    Refresh,
    Add(PathBuf),
    Remove(PathBuf),
}

#[derive(Default)]
struct Listing {
    maps: Vec<InstalledMap>,
    custom: Vec<PathBuf>,
    error: Option<String>,
}

fn read_folders(path: &Path) -> io::Result<Vec<PathBuf>> {
    match fs::File::open(path) {
        Ok(file) => {
            let folders: Vec<PathBuf> = serde_json::from_reader(file)?;
            Ok(folders.into_iter().filter(|p| p.is_absolute()).collect())
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e),
    }
}

fn edit_folders(
    request: Request,
    folders: &mut Vec<PathBuf>,
    defaults: &[PathBuf],
    settings: Option<&Path>,
) -> io::Result<()> {
    let mut next = folders.clone();
    match request {
        Request::Refresh => return Ok(()),
        Request::Add(dir) => {
            if !dir.is_absolute() || !dir.is_dir() {
                return Err(io::Error::other("Enter the full path of a map folder."));
            }
            if defaults.contains(&dir) || next.contains(&dir) {
                return Err(io::Error::other(
                    "This folder is already in the search list.",
                ));
            }
            next.push(dir);
        }
        Request::Remove(dir) => next.retain(|d| *d != dir),
    }
    if let Some(path) = settings {
        let dir = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing settings directory"))?;
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut file, &next)?;
        file.persist(path)?;
    }
    *folders = next;
    Ok(())
}

struct Worker {
    requests: mpsc::Sender<Request>,
    updates: mpsc::Receiver<Listing>,
}
impl Worker {
    fn start(defaults: Vec<PathBuf>, settings: Option<PathBuf>) -> io::Result<Self> {
        let (requests, rx) = mpsc::channel();
        let (tx, updates) = mpsc::channel();
        std::thread::Builder::new()
            .name("installed-maps".into())
            .spawn(move || {
                let mut catalog = Catalog::default();
                let (mut custom, load_error) =
                    match settings.as_deref().map(read_folders).transpose() {
                        Ok(paths) => (paths.unwrap_or_default(), None),
                        Err(e) => (vec![], Some(format!("Could not read map folders. {e}"))),
                    };
                for request in rx {
                    // Preserve unreadable settings until they can be recovered.
                    let error = load_error.clone().or_else(|| {
                        edit_folders(request, &mut custom, &defaults, settings.as_deref())
                            .err()
                            .map(|e| e.to_string())
                    });
                    let dirs: Vec<_> = defaults.iter().chain(&custom).cloned().collect();
                    let maps = catalog.scan(&dirs);
                    if tx
                        .send(Listing {
                            maps,
                            custom: custom.clone(),
                            error,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok(Self { requests, updates })
    }
}

#[derive(Default)]
pub(super) struct Discovery {
    worker: Option<Worker>,
    listing: Listing,
    pending: usize,
    was_open: bool,
    folder: Option<String>,
    picker: Picker,
    focus: bool,
}

impl Discovery {
    pub(super) fn drop_target<'a>(&'a mut self, map_path: &'a mut String) -> &'a mut String {
        self.folder.as_mut().unwrap_or(map_path)
    }

    fn start(&mut self, defaults: Vec<PathBuf>, settings: Option<PathBuf>) {
        if self.worker.is_some() {
            return;
        }
        match Worker::start(defaults, settings) {
            Ok(worker) => {
                self.worker = Some(worker);
                self.send(Request::Refresh);
            }
            Err(e) => self.listing.error = Some(format!("Could not start map discovery. {e}")),
        }
    }
    fn send(&mut self, request: Request) {
        if let Some(worker) = &self.worker {
            if worker.requests.send(request).is_ok() {
                self.pending += 1;
            } else {
                self.stopped();
            }
        }
    }
    fn stopped(&mut self) {
        self.worker = None;
        self.pending = 0;
        self.listing.error = Some("Map discovery stopped. Reopen the app to scan again.".into());
    }
    fn poll(&mut self, ctx: &egui::Context, open: bool) {
        if open && !self.was_open && self.pending < 2 {
            self.send(Request::Refresh);
        }
        self.was_open = open;
        while self.pending > 0 {
            let Some(worker) = &self.worker else { break };
            match worker.updates.try_recv() {
                Ok(listing) => {
                    self.pending -= 1;
                    if listing.error.is_none() && listing.custom.len() > self.listing.custom.len() {
                        self.folder = None;
                    }
                    self.listing = listing;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                    break;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.stopped(),
            }
        }
    }
}

// Use the map rectangle, excluding the sidebar and inspector. Keep longitude
// unwrapped around the camera so dateline views work at every zoom.
fn viewport(camera: Camera, size: egui::Vec2) -> gmap::Rect {
    let half = size * 0.5;
    let inverse = camera.rotation().inverse();
    let extent =
        (inverse * egui::vec2(half.x, 0.)).abs() + (inverse * egui::vec2(0., half.y)).abs();
    let delta = f64::from(extent.x) * 360. / camera.world();
    let dy = camera.rotation() * egui::vec2(0., extent.y);
    gmap::Rect {
        west: camera.center().lon() - delta,
        east: camera.center().lon() + delta,
        south: camera.at(dy).lat(),
        north: camera.at(-dy).lat(),
    }
}

fn degrees(value: f64, positive: char, negative: char) -> String {
    format!(
        "{:.3}°{}",
        value.abs(),
        if value < 0. { negative } else { positive }
    )
}

fn coverage(rect: gmap::Rect) -> String {
    let latitude = |v| degrees(v, 'N', 'S');
    let longitude = |v: f64| degrees((v + 180.).rem_euclid(360.) - 180., 'E', 'W');
    format!(
        "{}–{} · {}–{}",
        latitude(rect.south),
        latitude(rect.north),
        longitude(rect.west),
        longitude(rect.east)
    )
}

impl Desktop {
    /// Called only by interactive startup. Headless snapshots never scan personal folders.
    pub fn start_map_discovery(&mut self) {
        let mut defaults = gmap::default_map_dirs();
        if let Ok(path) = library::default_path()
            && let Some(parent) = path.parent()
        {
            defaults.push(parent.join("Maps"));
        }
        let settings = self
            .settings
            .as_ref()
            .map(|p| p.with_file_name("map-folders.json"));
        self.vectors.discovery.start(defaults, settings);
    }

    pub(super) fn update_map_discovery(&mut self, ctx: &egui::Context) {
        self.vectors.discovery.poll(ctx, self.layers);
    }

    pub(super) fn installed_maps(&mut self, ui: &mut Ui, area: egui::Rect) {
        let view = viewport(self.camera, area.size());
        let discovery = &self.vectors.discovery;
        if let Some(error) = &discovery.listing.error {
            ui.label(error);
        }
        if discovery.worker.is_none() {
            return;
        }
        if discovery.pending > 0 {
            ui.label("Checking map folders…");
        } else if discovery.listing.maps.is_empty() {
            ui.label("No installed maps found.");
        }
        let mut selected = None;
        for map in &discovery.listing.maps {
            ui.push_id(&map.path, |ui| {
                let enabled = self.vectors.reading.is_none() && map.coverage.is_ok();
                let button = ui.add_enabled(enabled, egui::Button::new(&map.name).wrap());
                if button
                    .on_hover_text(map.path.display().to_string())
                    .clicked()
                {
                    selected = Some((map, false));
                }
                match &map.coverage {
                    Ok(bounds) => {
                        ui.small(coverage(*bounds));
                        if !bounds.intersects(view) {
                            ui.horizontal(|ui| {
                                ui.label("Not here");
                                let jump = ui.add_enabled(enabled, egui::Button::new("Go to map"));
                                node(
                                    ui,
                                    jump.id,
                                    Role::Button,
                                    &format!("Go to map · {}", map.name),
                                );
                                if jump.clicked() {
                                    selected = Some((map, true));
                                }
                            });
                        }
                    }
                    Err(reason) => {
                        ui.small(format!("Unavailable · {reason}"));
                    }
                }
            });
        }
        if let Some((map, jump)) = selected {
            self.open_vector(ui.ctx(), map.path.clone(), Some(map.name.clone()), jump);
        }
    }

    pub(super) fn map_folders(&mut self, ui: &mut Ui) {
        let discovery = &mut self.vectors.discovery;
        if discovery.worker.is_none() {
            return;
        }
        if self.settings.is_none() {
            ui.small("Map folders are available for this session only.");
        }
        let mut request = discovery.picker.poll(ui.ctx()).map(Request::Add);
        ui.add_enabled_ui(discovery.pending == 0, |ui| {
            for path in &discovery.listing.custom {
                ui.push_id(path, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let remove = ui.button("Remove");
                        node(
                            ui,
                            remove.id,
                            Role::Button,
                            &format!("Remove map folder {}", path.display()),
                        );
                        if remove.clicked() {
                            request = Some(Request::Remove(path.clone()));
                        }
                        ui.small(path.display().to_string());
                    });
                });
            }
            if let Some(folder) = &mut discovery.folder {
                let input = ui.add(
                    egui::TextEdit::singleline(folder)
                        .hint_text("Map folder path")
                        .desired_width(f32::INFINITY),
                );
                node(ui, input.id, Role::TextInput, "Map folder path");
                if std::mem::take(&mut discovery.focus) {
                    input.request_focus();
                }
                self.vectors.typing |= input.has_focus();
                let mut cancel = false;
                ui.horizontal_wrapped(|ui| {
                    discovery.picker.button(
                        ui,
                        "Browse…",
                        Choice::Folder,
                        starting_directory(folder),
                    );
                    if ui.button("Add folder").clicked()
                        || (input.lost_focus() && ui.input(|s| s.key_pressed(egui::Key::Enter)))
                    {
                        request = Some(Request::Add(PathBuf::from(folder.trim())));
                    }
                    cancel = ui.button("Cancel").clicked();
                });
                if cancel {
                    discovery.folder = None;
                }
            } else if ui.button("Add map folder…").clicked() {
                let path = Path::new(self.vectors.path.trim());
                discovery.folder = Some(
                    path.parent()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                );
                discovery.focus = true;
                if self.native_file_dialogs {
                    discovery.picker.open(
                        "Add Map Folder",
                        Choice::Folder,
                        starting_directory(&self.vectors.path),
                    );
                }
            }
        });
        if let Some(action) = request {
            discovery.send(action);
            ui.ctx().request_repaint();
        }
    }
}
#[cfg(test)]
mod tests;
