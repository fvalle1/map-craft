use crate::{
    Desktop, Theme,
    browser::Browser,
    file_picker::{Choice, Picker, starting_directory},
    node,
};
use chrono::Utc;
use eframe::egui::{self, Key, accesskit::Role};
use engine::{Engine, SystemClock, TaskState};
use library::Library;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub(super) enum Action {
    Open,
    Backup,
    Restore,
}

impl Action {
    fn title(self) -> &'static str {
        match self {
            Self::Open => "Choose Library Location",
            Self::Backup => "Back Up Library",
            Self::Restore => "Restore Library",
        }
    }

    fn choice(self) -> Choice<'static> {
        match self {
            Self::Open => Choice::Folder,
            Self::Backup => Choice::Save(
                "MapCraft library backup",
                &["mapcraft"],
                "library-backup.mapcraft",
            ),
            Self::Restore => Choice::File("MapCraft library backup", &["mapcraft"]),
        }
    }
}

struct Dialog {
    action: Action,
    picker: Picker,
    path: String,
    focus: bool,
    error: Option<String>,
}

#[derive(Default)]
pub(super) struct LibraryFiles {
    dialog: Option<Dialog>,
    location: Option<PathBuf>,
    preference: Option<PathBuf>,
}

impl LibraryFiles {
    pub fn active(&self) -> bool {
        self.dialog.is_some()
    }
}

fn save_location(preference: &Path, path: &Path) -> Result<(), String> {
    let path = path
        .to_str()
        .ok_or("The library location cannot be saved as text")?;
    let parent = preference
        .parent()
        .ok_or("Invalid library preferences path")?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    use std::io::Write;
    temporary
        .write_all(path.as_bytes())
        .map_err(|error| error.to_string())?;
    temporary
        .persist(preference)
        .map_err(|error| error.error.to_string())?;
    Ok(())
}

fn inspect(path: &Path) -> Result<Library, String> {
    if !path.is_file() {
        return Err("Choose an existing MapCraft library file".into());
    }
    let lib = Library::open_for_preview(path).map_err(|error| error.to_string())?;
    if !lib.is_intact().map_err(|error| error.to_string())? {
        return Err("The library file is damaged".into());
    }
    lib.setting("view").map_err(|error| error.to_string())?;
    Ok(lib)
}

fn backup(library: &Library, path: &Path) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let temporary = tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    library
        .backup_to(temporary.path())
        .map_err(|error| error.to_string())?;
    temporary
        .persist_noclobber(path)
        .map_err(|error| error.error.to_string())?;
    Ok(())
}

impl Desktop {
    pub fn set_library_location(&mut self, current: Option<PathBuf>, preference: Option<PathBuf>) {
        self.library_files.location = current;
        self.library_files.preference = preference;
    }

    pub(super) fn library_file_menu(&mut self, ui: &mut egui::Ui) {
        let busy = self
            .engine
            .tasks()
            .iter()
            .any(|task| task.state == TaskState::Running);
        for action in [Action::Open, Action::Backup, Action::Restore] {
            if ui
                .add_enabled(!busy, egui::Button::new(format!("{}…", action.title())))
                .clicked()
            {
                self.open_library_file(action);
                ui.close();
            }
        }
    }

    pub(super) fn open_library_file(&mut self, action: Action) {
        if self
            .engine
            .tasks()
            .iter()
            .any(|task| task.state == TaskState::Running)
        {
            self.notify("Wait for the library task to finish".into());
            return;
        }
        let location = self
            .library_files
            .location
            .as_deref()
            .and_then(Path::parent);
        let mut picker = Picker::default();
        if self.native_file_dialogs {
            picker.open(action.title(), action.choice(), location);
        }
        self.library_files.dialog = Some(Dialog {
            action,
            picker,
            path: String::new(),
            focus: true,
            error: None,
        });
    }

    fn apply_library_file(&mut self, action: Action, path: &Path) -> Result<(), String> {
        if path.as_os_str().is_empty() {
            return Err("Enter a library path".into());
        }
        if matches!(action, Action::Backup) {
            backup(self.engine.library(), path)?;
            self.notify("Saved a library backup".into());
            return Ok(());
        }
        let path = if matches!(action, Action::Restore) {
            let source = inspect(path)?;
            let dir = self
                .library_files
                .location
                .as_deref()
                .and_then(Path::parent)
                .or_else(|| path.parent())
                .ok_or("Choose a backup with a library folder")?;
            let name = format!(
                "library-restored-{}.mapcraft",
                Utc::now().format("%Y%m%d-%H%M%S-%f")
            );
            let copy = dir.join(name);
            backup(&source, &copy)?;
            copy
        } else if path.is_dir() {
            path.join("library.mapcraft")
        } else {
            if !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("mapcraft"))
            {
                return Err("Choose a folder or a .mapcraft library file".into());
            }
            path.to_owned()
        };
        if path.try_exists().map_err(|error| error.to_string())? {
            inspect(&path)?;
        }
        let library = Library::open(&path).map_err(|error| error.to_string())?;
        let engine =
            Engine::new(library, Box::new(SystemClock)).map_err(|error| error.to_string())?;
        let browser = Browser::new(&engine).map_err(|error| error.to_string())?;
        let path = path.canonicalize().map_err(|error| error.to_string())?;
        if let Some(preference) = &self.library_files.preference {
            save_location(preference, &path)?;
        }
        self.engine = engine;
        self.browser = browser;
        self.profile.close();
        self.inspector = Default::default();
        self.split = Default::default();
        self.library_files.location = Some(path);
        self.notify(
            match action {
                Action::Restore => "Opened a restored copy of the library",
                _ => "Opened library",
            }
            .into(),
        );
        Ok(())
    }

    pub(super) fn library_file_dialog(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(mut dialog) = self.library_files.dialog.take() else {
            return;
        };
        let mut selected = dialog.picker.poll(ctx);
        let modal = egui::Modal::new(egui::Id::new("library-file")).show(ctx, |ui| {
            ui.set_width(420.);
            ui.style_mut().override_font_id = Some(t.body.clone());
            ui.heading(dialog.action.title());
            if matches!(dialog.action, Action::Restore) {
                ui.label("Open a new copy of the backup. Your current library stays on disk.");
            }
            if let Some(path) =
                ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
            {
                dialog.path = path.to_string_lossy().into_owned();
            }
            let field = ui.add(
                egui::TextEdit::singleline(&mut dialog.path)
                    .hint_text("Library path")
                    .desired_width(f32::INFINITY),
            );
            node(ui, field.id, Role::TextInput, "Library path");
            if dialog.focus {
                field.request_focus();
                dialog.focus = false;
            }
            if let Some(error) = &dialog.error {
                ui.label(error);
            }
            let mut submit = field.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
            ui.horizontal_wrapped(|ui| {
                let start = starting_directory(&dialog.path).or_else(|| {
                    self.library_files
                        .location
                        .as_deref()
                        .and_then(Path::parent)
                });
                dialog
                    .picker
                    .button(ui, "Browse…", dialog.action.choice(), start);
                if matches!(dialog.action, Action::Open) {
                    dialog.picker.button(
                        ui,
                        "Open Library File…",
                        Choice::File("MapCraft library", &["mapcraft"]),
                        start,
                    );
                }
                submit |= ui
                    .add_enabled(
                        !dialog.path.trim().is_empty(),
                        egui::Button::new(dialog.action.title()),
                    )
                    .clicked();
                if ui.button("Cancel").clicked() {
                    ui.close();
                }
            });
            if submit && selected.is_none() {
                selected = Some(PathBuf::from(dialog.path.trim()));
            }
        });
        if modal.should_close() {
            return;
        }
        if let Some(path) = selected {
            dialog.path = path.to_string_lossy().into_owned();
            match self.apply_library_file(dialog.action, &path) {
                Ok(()) => return,
                Err(error) => dialog.error = Some(error),
            }
        }
        self.library_files.dialog = Some(dialog);
    }
}
