//! File menu for the desktop and headless renderer. Keep the scope explicit so
//! a missing selection can never turn into an export of the entire library.
use crate::{
    Desktop, Theme,
    file_picker::{Choice, Picker, starting_directory},
    node,
};
use eframe::egui::{self, Key, Rect, Ui, accesskit::Role};
use engine::{ImportFile, TaskId, TaskState};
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
            Self::Import => "Import GPX or FIT",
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
    additional: Vec<PathBuf>,
    picker: Picker,
    error: Option<String>,
}

impl Dialog {
    fn browse(&mut self) {
        let choice = if self.action == Action::Import {
            Choice::Imports
        } else {
            let filename = std::path::Path::new(&self.path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("MapCraft.gpx");
            Choice::Save("GPX tracks, routes and waypoints", &["gpx"], filename)
        };
        self.picker
            .open(self.action.title(), choice, starting_directory(&self.path));
    }
}

#[derive(Default)]
pub(super) struct Files {
    dialog: Option<Dialog>,
    pending: Option<TaskId>,
    queue: std::collections::VecDeque<(PathBuf, Option<library::ListId>)>,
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
                .map(|l| l.name.clone()),
            Action::Selection => {
                let names: Vec<String> = self
                    .engine
                    .view
                    .selection
                    .iter()
                    .filter_map(|id| self.engine.library().get_item(*id).ok())
                    .map(|item| item.name)
                    .collect();
                Some(selection_name(&names))
            }
            Action::All => Some(format!(
                "MapCraft library {}",
                chrono::Local::now().format("%Y-%m-%d")
            )),
            Action::Import => None,
        };
        let path = name
            .map(|n| format!("{}.gpx", file_stem(&n)))
            .unwrap_or_default();
        let mut dialog = Dialog {
            action,
            path,
            first_frame: true,
            additional: Vec::new(),
            picker: Picker::default(),
            error: None,
        };
        if self.native_file_dialogs {
            dialog.browse();
        }
        self.files.dialog = Some(dialog);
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
                                egui::Button::new("GPX or FIT…"),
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
                    ui.separator();
                    self.library_file_menu(ui);
                    ui.separator();
                    self.find_file_menu(ui);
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

    pub(super) fn start_imports(
        &mut self,
        paths: Vec<PathBuf>,
        list: Option<library::ListId>,
    ) -> Result<(), String> {
        if self.files.pending.is_some() || !self.files.queue.is_empty() {
            return Err("An import is already running".into());
        }
        self.files
            .queue
            .extend(paths.into_iter().map(|p| (p, list)));
        self.next_file()
    }

    fn next_file(&mut self) -> Result<(), String> {
        let Some((path, list)) = self.files.queue.pop_front() else {
            return Ok(());
        };
        let import = ImportFile::new(path, list);
        self.files.pending = Some(
            self.engine
                .spawn(Box::new(import))
                .map_err(|e| e.to_string())?,
        );
        Ok(())
    }

    fn exchange_files(&mut self, action: Action, paths: Vec<PathBuf>) -> Result<(), String> {
        let path = paths.first().ok_or("Choose a file")?;
        if path.as_os_str().is_empty() {
            return Err("Enter a GPX file path".into());
        }
        let (id, args) = match action {
            Action::Import => return self.start_imports(paths, self.browser.plain()),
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
        // Parse one file at a time. Review completes before the next import checks for duplicates.
        if self.files.pending.is_none()
            && self.reviews.is_empty()
            && !self.files.queue.is_empty()
            && let Err(error) = self.next_file()
        {
            self.notify(error);
        }
        let Some(mut dialog) = self.files.dialog.take() else {
            return;
        };
        let importing = dialog.action == Action::Import;
        let selected = dialog.picker.poll_files(ctx);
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
                ui.label("Enter a path or drop GPX or FIT files here.");
                let paths = ctx.input(|i| {
                    i.raw
                        .dropped_files
                        .iter()
                        .filter_map(|f| f.path.clone())
                        .collect::<Vec<_>>()
                });
                if let Some((first, others)) = paths.split_first() {
                    dialog.path = first.to_string_lossy().into_owned();
                    dialog.additional = others.to_vec();
                }
                if !dialog.additional.is_empty() {
                    ui.label(format!("{} files selected", dialog.additional.len() + 1));
                }
            } else {
                ui.label("Save a new GPX 1.1 file. Existing files are kept.");
            }
            let r = ui.add(
                egui::TextEdit::singleline(&mut dialog.path)
                    .desired_width(f32::INFINITY)
                    .hint_text(if importing {
                        "GPX or FIT file path"
                    } else {
                        "GPX file path"
                    }),
            );
            let fit_path = importing
                && std::path::Path::new(&dialog.path)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("fit"));
            node(
                ui,
                r.id,
                Role::TextInput,
                if fit_path {
                    "FIT file path"
                } else {
                    "GPX file path"
                },
            );
            if importing {
                ui.ctx().accesskit_node_builder(r.id, |node| {
                    node.set_description("Accepts GPX and FIT files")
                });
            }
            if r.changed() {
                dialog.additional.clear();
            }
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
                if ui
                    .add_enabled(!dialog.picker.pending(), egui::Button::new("Browse…"))
                    .clicked()
                {
                    dialog.browse();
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
        if let Some(paths) = selected.or_else(|| {
            submit.then(|| {
                let mut paths = vec![PathBuf::from(&dialog.path)];
                paths.append(&mut dialog.additional);
                paths
            })
        }) {
            if let Some(path) = paths.first() {
                dialog.path = path.to_string_lossy().into_owned();
            }
            match self.exchange_files(dialog.action, paths) {
                Ok(()) => return,
                Err(e) => dialog.error = Some(e),
            }
        }
        self.files.dialog = Some(dialog);
    }
}

/// The proposed export name for a selection: the item's own name, or the first
/// name and how many more. Never a generic word such as "Selection".
fn selection_name(names: &[String]) -> String {
    let mut named = names.iter().map(|n| n.trim()).filter(|n| !n.is_empty());
    match (named.next(), names.len()) {
        (None, _) => "MapCraft export".into(),
        (Some(first), 1) => first.into(),
        (Some(first), 2) => format!("{first} and 1 more"),
        (Some(first), n) => format!("{first} and {} more", n - 1),
    }
}

/// A file stem that is safe on macOS, Windows and Linux.
fn file_stem(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim();
    let stem: String = cleaned.chars().take(80).collect();
    if stem.trim().is_empty() {
        "MapCraft export".into()
    } else {
        stem.trim_end().into()
    }
}

#[cfg(test)]
mod tests {
    use super::{file_stem, selection_name};

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_selection_is_named_after_its_items() {
        assert_eq!(
            selection_name(&names(&["Ridge traverse"])),
            "Ridge traverse"
        );
        assert_eq!(
            selection_name(&names(&["Ridge traverse", "Birch spring", "Valley walk"])),
            "Ridge traverse and 2 more"
        );
        assert_ne!(selection_name(&names(&["", "Birch spring"])), "Selection");
    }

    #[test]
    fn file_names_are_safe_everywhere() {
        let stem = file_stem("../Col: Lys / Gnifetti?");
        assert!(!stem.contains(['/', '\\', ':', '?']));
        assert!(!stem.starts_with('.'));
        assert_eq!(file_stem("   "), "MapCraft export");
        assert!(file_stem(&"x".repeat(200)).chars().count() <= 80);
    }
}
