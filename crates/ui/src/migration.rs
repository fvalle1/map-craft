//! Preview on a worker, then import the snapshot only on confirmation.
use crate::{Desktop, Theme, node};
use eframe::egui::{self, Key, accesskit::Role};
use legacy::LegacyData;
use std::{path::PathBuf, sync::mpsc, time::Duration};

#[derive(Default)]
pub(super) struct Migration {
    pub open: bool,
    banner: bool,
    focus: bool,
    path: String,
    reading: Option<mpsc::Receiver<Result<LegacyData, String>>>,
    data: Option<LegacyData>,
    error: Option<String>,
    keep_lists: bool,
    browse: Option<crate::files::Folder>,
}
impl Migration {
    fn preview(&mut self) {
        self.data = None;
        self.error = None;
        self.browse = None;
        let path = PathBuf::from(self.path.trim());
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new()
            .name("library-preview".into())
            .spawn(move || {
                let _ = tx.send(legacy::read_library(&path).map_err(|e| e.to_string()));
            }) {
            Ok(_) => self.reading = Some(rx),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn choose(&mut self, dir: PathBuf) {
        match crate::files::Folder::read(dir) {
            Ok(folder) => self.browse = Some(folder),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn folders(&mut self, ui: &mut egui::Ui) {
        let Some(folder) = &self.browse else { return };
        let mut next = None;
        ui.horizontal(|ui| {
            if let Some(parent) = folder.path.parent()
                && ui.button("Up").clicked()
            {
                next = Some(parent.to_owned());
            }
            ui.add(egui::Label::new(folder.path.to_string_lossy()).truncate());
        });
        egui::ScrollArea::vertical()
            .max_height(130.)
            .show(ui, |ui| {
                for (name, dir) in &folder.entries {
                    if *dir
                        && ui
                            .add(egui::Button::new(name).frame(false).truncate())
                            .clicked()
                    {
                        next = Some(folder.path.join(name));
                    }
                }
            });
        if ui.button("Preview this folder").clicked() {
            self.path = folder.path.to_string_lossy().into_owned();
            self.preview();
        } else if let Some(dir) = next {
            self.choose(dir)
        }
    }

    fn counts(&self) -> Option<String> {
        self.data.as_ref().map(|d| {
            format!(
                "{} lists · {} waypoints · {} routes · {} tracks",
                d.lists.len(),
                d.waypoints.len(),
                d.routes.len(),
                d.tracks.len()
            )
        })
    }
}

impl Desktop {
    pub(super) fn dialog_active(&self) -> bool {
        self.files.editing()
            || self.migration.open
            || self.planner.open
            || self.track_tools.is_some()
            || self.find.is_some()
            || self.device.active()
    }
    /// Only run discovery for an interactive launch. A dismissed offer is
    /// remembered in app preferences, independently of undoable library data.
    pub fn offer_migration(&mut self) {
        if let Some(settings) = &self.settings
            && !settings.with_file_name("migration-offered").exists()
            && let Some(path) = legacy::default_library_dir()
            && legacy::locate(&path).is_ok()
        {
            self.preview_migration(path);
            self.migration.banner = true;
            self.migration.open = false;
        }
    }
    fn finish_offer(&mut self) {
        if !self.migration.banner {
            return;
        }
        self.migration.banner = false;
        if let Some(settings) = &self.settings
            && let Some(dir) = settings.parent()
            && let Err(e) = std::fs::create_dir_all(dir)
                .and_then(|_| std::fs::write(dir.join("migration-offered"), b"1"))
        {
            self.notify(format!("Could not remember the import offer. {e}"));
        }
    }
    pub fn preview_migration(&mut self, path: PathBuf) {
        self.migration = Migration {
            open: true,
            keep_lists: true,
            path: path.to_string_lossy().into_owned(),
            ..Default::default()
        };
        self.migration.preview();
    }
    pub fn open_migration(&mut self) {
        self.finish_offer();
        if self.migration.data.is_some() || self.migration.reading.is_some() {
            self.migration.open = true;
            return;
        }
        let mut state = Migration {
            open: true,
            keep_lists: true,
            focus: true,
            ..Default::default()
        };
        if let Some(dir) = legacy::default_library_dir()
            && dir.exists()
        {
            state.path = dir.to_string_lossy().into_owned();
            state.preview();
        }
        self.migration = state;
    }

    pub(super) fn migration_sheet(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.migration.reading {
            match rx.try_recv() {
                Ok(Ok(data)) => self.migration.data = Some(data),
                Ok(Err(e)) => self.migration.error = Some(e),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.migration.error = Some("The preview stopped".into())
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(50))
                }
            }
            if self.migration.data.is_some() || self.migration.error.is_some() {
                self.migration.reading = None;
            }
        }
        if self.migration.banner && !self.dialog_active() {
            let Some(counts) = self.migration.counts() else {
                if let Some(e) = self.migration.error.take() {
                    self.notify(e);
                    self.migration.banner = false
                }
                return;
            };
            egui::Window::new("Library found")
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0., 68.))
                .resizable(false)
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.heading("Import from Garmin BaseCamp?");
                    ui.label(counts);
                    ui.horizontal(|ui| {
                        if ui.button("Review import…").clicked() {
                            self.open_migration()
                        }
                        if ui.button("Dismiss").clicked() {
                            self.finish_offer();
                            self.migration = Migration::default();
                        }
                    });
                });
        }
        if !self.migration.open {
            return;
        }
        let state = &mut self.migration;
        let mut submit = false;
        let response=egui::Modal::new(egui::Id::new("import-legacy")).show(ctx,|ui|{
            let theme=Theme::new(ui.visuals().dark_mode);
            ui.set_width(480.);
            ui.style_mut().override_font_id=Some(theme.body);
            ui.spacing_mut().interact_size.y=theme.control;
            ui.visuals_mut().override_text_color=Some(theme.text);
            ui.heading("Import from Garmin BaseCamp");
            ui.label("Choose or drop a library folder. The source stays unchanged.");
            let text=ui.add(egui::TextEdit::singleline(&mut state.path).hint_text("Library folder").desired_width(f32::INFINITY));
            node(ui,text.id,Role::TextInput,"Library folder");
            if state.focus{text.request_focus();state.focus=false;}
            if text.changed(){state.reading=None;state.data=None;state.error=None;}
            if let Some(path)=ctx.input(|i|i.raw.dropped_files.first().and_then(|f|f.path.clone())){
                state.path=path.to_string_lossy().into_owned();
                state.preview();
            }
            ui.horizontal(|ui|{
                if ui.button("Choose…").clicked(){
                    let home=std::env::var_os("HOME").or_else(||std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_else(||PathBuf::from("."));
                    state.choose(home);
                }
                let enabled=state.reading.is_none()&&!state.path.trim().is_empty();
                if ui.add_enabled(enabled,egui::Button::new("Preview")).clicked() || (enabled && text.lost_focus() && ctx.input(|i|i.key_pressed(Key::Enter))){
                    state.preview();ctx.request_repaint();
                }
                if state.reading.is_some(){ui.spinner();ui.label("Reading a copy…");}
            });
            state.folders(ui);
            if let Some(error)=&state.error{ui.label(error);}
            if let Some(counts)=state.counts(){
                ui.separator();
                ui.strong(counts);
                ui.checkbox(&mut state.keep_lists,"Keep list structure");
                if let Some(data)=&state.data && !data.issues.is_empty(){
                    ui.collapsing(format!("Import report · {} notices",data.issues.len()),|ui|{
                        egui::ScrollArea::vertical().max_height(106.).show(ui,|ui|{
                            for issue in &data.issues{ui.label(format!("{} — {} ({})",issue.subject,issue.reason,issue.severity.label()));}
                        });
                    });
                }
            }
            ui.label("MapCraft matches known waypoint symbols, route activities and track colours. Photos, custom icons and routing settings stay in the source library.");
            ui.horizontal(|ui|{
                if ui.button("Cancel").clicked(){ui.close()}
                submit=ui.add_enabled(state.data.is_some() && state.browse.is_none(),egui::Button::new("Import library")).clicked();
            });
        });
        if response.should_close() {
            self.migration = Migration::default();
        } else if submit && let Some(data) = state.data.take() {
            let task = engine::ReviewedImport {
                data,
                keep_lists: state.keep_lists,
            };
            match self.engine.spawn(Box::new(task)) {
                Ok(_) => {
                    self.migration = Migration::default();
                    self.show_notifications();
                    ctx.request_repaint();
                }
                Err(e) => state.error = Some(e.to_string()),
            }
        }
    }
}
