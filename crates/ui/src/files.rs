//! File menu for the desktop and headless renderer. Keep the scope explicit so
//! a missing selection can never turn into an export of the entire library.
use crate::{Desktop, Theme, node};
use eframe::egui::{self, Key, Rect, Ui, accesskit::Role};
use engine::{ImportGpx, TaskId, TaskState};
use library::View;
use serde_json::json;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Import,
    Selection,
    List,
    All,
}
impl Action {
    fn title(self) -> &'static str {
        match self {
            Self::Import => "Import GPX",
            Self::Selection => "Export Selection",
            Self::List => "Export List",
            Self::All => "Export Library",
        }
    }
}

pub(super) struct Dialog {
    action: Action,
    path: String,
    first_frame: bool,
    browse: Option<Folder>,
    error: Option<String>,
}

pub(super) struct Folder {
    pub path: PathBuf,
    pub entries: Vec<(String, bool)>,
}
impl Folder {
    pub fn read(path: PathBuf) -> std::io::Result<Self> {
        let mut entries = Vec::new();
        for entry in path.read_dir()? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let dir = entry.file_type()?.is_dir();
            if dir || name.to_ascii_lowercase().ends_with(".gpx") {
                entries.push((name, dir));
            }
        }
        entries.sort_by(|(a, ad), (b, bd)| bd.cmp(ad).then(a.cmp(b)));
        Ok(Self { path, entries })
    }
}

impl Dialog {
    fn browse_to(&mut self, dir: PathBuf) {
        match Folder::read(dir) {
            Ok(folder) => {
                self.browse = Some(folder);
                self.error = None;
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn picker(&mut self, ui: &mut Ui) {
        let Some(folder) = &self.browse else {
            return;
        };
        let mut next = None;
        ui.horizontal(|ui| {
            if let Some(parent) = folder.path.parent()
                && ui.button("Up").clicked()
            {
                next = Some(parent.to_owned());
            }
            ui.add(egui::Label::new(folder.path.to_string_lossy()).truncate());
        });
        let mut choice = None;
        egui::ScrollArea::vertical()
            .max_height(160.)
            .show(ui, |ui| {
                for (name, dir) in &folder.entries {
                    let label = if *dir {
                        format!("{name}/")
                    } else {
                        name.clone()
                    };
                    if ui
                        .add(egui::Button::new(label).frame(false).truncate())
                        .clicked()
                    {
                        if *dir {
                            next = Some(folder.path.join(name));
                        } else {
                            choice = Some(folder.path.join(name));
                        }
                    }
                }
            });
        if self.action != Action::Import
            && ui.button("Save in this folder").clicked()
            && let Some(file) = std::path::Path::new(&self.path).file_name()
        {
            choice = Some(folder.path.join(file));
        }
        if let Some(p) = next {
            self.browse_to(p);
        }
        if let Some(p) = choice {
            self.path = p.to_string_lossy().into_owned();
            self.browse = None;
        }
    }
}

#[derive(Default)]
pub(super) struct Files {
    dialog: Option<Dialog>,
    pending: Option<TaskId>,
}

impl Files {
    pub fn editing(&self) -> bool {
        self.dialog.is_some()
    }
}

impl Desktop {
    fn file_available(&self, action: Action) -> bool {
        match action {
            Action::Import => self.files.pending.is_none(),
            Action::List => matches!(self.browser.view, View::List(_)),
            Action::Selection => {
                !self.engine.view.selection.is_empty() && self.browser.view != View::Trash
            }
            Action::All => true,
        }
    }

    pub(super) fn open_file(&mut self, action: Action) {
        if !self.file_available(action) {
            self.notify(
                match action {
                    Action::Selection => "Select one or more live items first",
                    Action::List => "Choose a list to export",
                    _ => "An import is already running",
                }
                .into(),
            );
            return;
        }
        let name = match action {
            Action::List => self
                .browser
                .lists
                .iter()
                .find(|l| View::List(l.id) == self.browser.view)
                .map(|l| l.name.as_str()),
            Action::Selection => Some("Selection"),
            Action::All => Some("Library"),
            Action::Import => None,
        };
        let path = name
            .map(|n| format!("{}.gpx", n.replace(['/', '\\', ':'], "-")))
            .unwrap_or_default();
        self.files.dialog = Some(Dialog {
            action,
            path,
            first_frame: true,
            browse: None,
            error: None,
        });
    }

    pub(super) fn file_menu(&mut self, ui: &mut Ui, area: Rect, t: &Theme) {
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.spacing_mut().interact_size.y = t.control;
            ui.style_mut().override_font_id = Some(t.body.clone());
            let response = ui
                .menu_button("File", |ui| {
                    if ui
                        .add(egui::Button::new("Plan route…").shortcut_text("⇧⌘R"))
                        .clicked()
                    {
                        self.open_planner();
                        ui.close();
                    }
                    ui.menu_button("Import", |ui| {
                        if ui
                            .add_enabled(
                                self.file_available(Action::Import),
                                egui::Button::new("GPX…"),
                            )
                            .clicked()
                        {
                            self.open_file(Action::Import);
                            ui.close();
                        }
                        if ui.button("From Garmin BaseCamp library…").clicked() {
                            self.open_migration();
                            ui.close();
                        }
                    });
                    for action in [Action::Selection, Action::List, Action::All] {
                        if action == Action::Selection {
                            ui.separator();
                        }
                        let r = ui.add_enabled(
                            self.file_available(action),
                            egui::Button::new(format!("{}…", action.title())),
                        );
                        node(ui, r.id, Role::MenuItem, action.title());
                        if r.clicked() {
                            self.open_file(action);
                            ui.close();
                        }
                    }
                    ui.separator();
                    let send = ui.add_enabled(
                        self.file_available(Action::Selection),
                        egui::Button::new("Send to device…").shortcut_text("⇧⌘E"),
                    );
                    if send
                        .on_disabled_hover_text("Select library items first")
                        .clicked()
                    {
                        self.open_device(true, self.engine.view.selection.clone());
                        ui.close();
                    }
                    if ui.button("Receive from device…").clicked() {
                        self.open_device(false, vec![]);
                        ui.close();
                    }
                })
                .response;
            node(ui, response.id, Role::Button, "File");
        });
    }

    pub(super) fn file_keys(&mut self, ctx: &egui::Context) {
        if self.files.editing() || self.edit.is_some() {
            return;
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::E)) {
            if ctx.input(|i| i.modifiers.shift) {
                self.open_device(true, self.engine.view.selection.clone());
            } else {
                self.notify("Eject is unavailable. Use your operating system.".into());
            }
            return;
        }
        let action = ctx.input(|i| {
            let m = i.modifiers;
            if !m.command {
                return None;
            }
            match (i.key_pressed(Key::O), i.key_pressed(Key::S), m.shift, m.alt) {
                (true, false, false, false) => Some(Action::Import),
                (false, true, true, false) => Some(Action::Selection),
                _ => None,
            }
        });
        if let Some(action) = action {
            self.open_file(action);
        }
    }

    fn exchange_file(&mut self, action: Action, path: PathBuf) -> Result<(), String> {
        if path.as_os_str().is_empty() {
            return Err("Enter a GPX file path".into());
        }
        let (id, args) = match action {
            Action::Import => {
                if self.files.pending.is_some() {
                    return Err("An import is already running".into());
                }
                let import = ImportGpx::new(path, self.browser.plain());
                self.files.pending = Some(
                    self.engine
                        .spawn(Box::new(import))
                        .map_err(|e| e.to_string())?,
                );
                return Ok(());
            }
            Action::Selection => ("library.export_selection", json!({"path":path})),
            Action::List => {
                let View::List(list) = self.browser.view else {
                    return Err("Choose a list".into());
                };
                ("library.export_list", json!({"path":path,"list":list}))
            }
            Action::All => ("library.export_all", json!({"path":path})),
        };
        let outcome = self.engine.run(id, args).map_err(|e| e.to_string())?;
        self.notify(outcome.message);
        Ok(())
    }

    pub(super) fn file_dialog(&mut self, ctx: &egui::Context) {
        if let Some(task) = self.files.pending
            && !self
                .engine
                .tasks()
                .iter()
                .any(|s| s.id == task && s.state == TaskState::Running)
        {
            self.files.pending = None;
        }
        let Some(mut dialog) = self.files.dialog.take() else {
            return;
        };
        let importing = dialog.action == Action::Import;
        let mut submit = false;
        let response = egui::Modal::new(egui::Id::new("gpx-file")).show(ctx, |ui| {
            let t = Theme::new(ui.visuals().dark_mode);
            ui.set_width(420.);
            ui.style_mut().override_font_id = Some(t.body.clone());
            ui.visuals_mut().override_text_color = Some(t.text);
            ui.spacing_mut().interact_size.y = t.control;
            ui.spacing_mut().item_spacing = egui::vec2(t.gap, t.gap * 0.75);
            ui.heading(dialog.action.title());
            if importing {
                let list = self
                    .browser
                    .plain()
                    .and_then(|id| self.browser.lists.iter().find(|l| l.id == id));
                if let Some(l) = list {
                    ui.label(format!("Add to {}", l.name));
                } else {
                    ui.label("Add to Library");
                }
                ui.label("Enter a path or drop a GPX file here.");
                if let Some(path) =
                    ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
                {
                    dialog.path = path.to_string_lossy().into_owned();
                }
            } else {
                ui.label("Save a new GPX 1.1 file. Existing files are kept.");
            }
            let r = ui.add(
                egui::TextEdit::singleline(&mut dialog.path)
                    .desired_width(f32::INFINITY)
                    .hint_text("GPX file path"),
            );
            node(ui, r.id, Role::TextInput, "GPX file path");
            dialog.picker(ui);
            if dialog.first_frame {
                r.request_focus();
                dialog.first_frame = false;
            }
            if r.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }
            if let Some(message) = &dialog.error {
                ui.label(message);
            }
            ui.horizontal(|ui| {
                if ui.button("Browse…").clicked() {
                    let home = std::env::var_os("HOME")
                        .or_else(|| std::env::var_os("USERPROFILE"))
                        .map(PathBuf::from);
                    dialog.browse_to(home.unwrap_or_else(|| PathBuf::from(".")));
                }
                if ui.button("Cancel").clicked() {
                    ui.close();
                }
                submit |= ui
                    .add_enabled(
                        !dialog.path.is_empty(),
                        egui::Button::new(
                            egui::RichText::new(if importing { "Import" } else { "Export" })
                                .color(t.surface),
                        )
                        .fill(t.accent),
                    )
                    .clicked();
            });
        });
        if response.should_close() {
            return;
        }
        if submit {
            match self.exchange_file(dialog.action, PathBuf::from(&dialog.path)) {
                Ok(()) => return,
                Err(e) => dialog.error = Some(e),
            }
        }
        self.files.dialog = Some(dialog);
    }
}
