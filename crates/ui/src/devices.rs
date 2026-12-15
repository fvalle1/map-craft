//! Transfer sheet for a user-designated USB storage folder.
use crate::{
    Desktop, Theme,
    file_picker::{Choice, Picker, starting_directory},
    node,
};
use eframe::egui::{self, RichText, Ui, accesskit::Role};
use library::ItemId;
use serde_json::json;
use std::{collections::HashMap, path::Path};

#[derive(Default)]
pub(super) struct Device {
    folder: String,
    settings: HashMap<String, (usize, bool)>,
    sheet: Option<Sheet>,
}

struct Sheet {
    send: bool,
    items: Vec<ItemId>,
    folder: String,
    editing: bool,
    picker: Picker,
    first: bool,
    limit: usize,
    routes: bool,
    files: Vec<String>,
    selected: Option<String>,
    preview: Option<String>,
    error: Option<String>,
}

impl Device {
    pub fn active(&self) -> bool {
        self.sheet.is_some()
    }
    pub fn name(&self) -> Option<&str> {
        Path::new(&self.folder).file_name()?.to_str()
    }
}

impl Sheet {
    fn args(&self) -> serde_json::Value {
        if self.send {
            json!({"folder":self.folder,"items":self.items,"max_points":self.limit,"routes_as_tracks":self.routes})
        } else {
            json!({"folder":self.folder,"file":self.selected})
        }
    }

    fn send_controls(&mut self, ui: &mut Ui) -> bool {
        let mut refresh = false;
        ui.horizontal(|ui| {
            ui.label("Maximum points per track");
            let r = ui.add(egui::DragValue::new(&mut self.limit).range(2..=usize::MAX));
            node(ui, r.id, Role::SpinButton, "Maximum points per track");
            refresh |= r.changed();
        });
        refresh |= ui
            .checkbox(&mut self.routes, "Send routes as tracks")
            .changed();
        if let Some(summary) = &self.preview {
            let r = ui.label(summary);
            node(ui, r.id, Role::Label, summary);
        }
        ui.label("Send one new GPX file. Existing files are kept.");
        refresh
    }

    fn receive_controls(&mut self, ui: &mut Ui, t: &Theme) {
        ui.label("Choose a GPX file, FIT activity or FIT course to import.");
        if self.files.is_empty() && self.error.is_none() {
            ui.label("No GPX or FIT files found.");
        }
        egui::ScrollArea::vertical()
            .max_height(t.dock)
            .show(ui, |ui| {
                for name in &self.files {
                    if ui
                        .selectable_label(self.selected.as_ref() == Some(name), name)
                        .clicked()
                    {
                        self.selected = Some(name.clone());
                    }
                }
            });
    }
}

impl Desktop {
    pub fn set_device_folder(&mut self, path: &Path) -> Result<(), String> {
        engine::device_files(path).map_err(|e| e.to_string())?;
        self.device.folder = path.to_str().ok_or("Unsupported device path")?.to_owned();
        Ok(())
    }

    pub(super) fn open_device(&mut self, send: bool, items: Vec<ItemId>) {
        let folder = self.device.folder.clone();
        let (limit, routes) = self
            .device
            .settings
            .get(&folder)
            .copied()
            .unwrap_or((500, false));
        let mut sheet = Sheet {
            send,
            items,
            picker: Picker::default(),
            editing: folder.is_empty(),
            folder,
            first: true,
            limit,
            routes,
            files: vec![],
            selected: None,
            preview: None,
            error: None,
        };
        if !sheet.editing {
            self.preview_device(&mut sheet);
        }
        self.device.sheet = Some(sheet);
    }

    fn preview_device(&mut self, sheet: &mut Sheet) {
        sheet.error = None;
        sheet.preview = None;
        sheet.selected = None;
        sheet.files.clear();
        if sheet.send {
            match self.engine.run("device.preview", sheet.args()) {
                Ok(out) => sheet.preview = Some(out.message),
                Err(e) => sheet.error = Some(e.to_string()),
            }
        } else {
            match engine::device_files(Path::new(&sheet.folder)) {
                Ok(files) => sheet.files = files,
                Err(e) => sheet.error = Some(e.to_string()),
            }
        }
        if sheet.error.is_none() {
            self.device.folder = sheet.folder.clone();
            self.device
                .settings
                .insert(sheet.folder.clone(), (sheet.limit, sheet.routes));
            sheet.editing = false;
        }
    }

    pub(super) fn device_dialog(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(mut sheet) = self.device.sheet.take() else {
            return;
        };
        let selected = sheet.picker.poll(ctx).or_else(|| {
            ctx.input(|i| {
                i.raw
                    .dropped_files
                    .first()
                    .and_then(|file| file.path.clone())
            })
        });
        let mut refresh = false;
        let mut submit = false;
        let modal = egui::Modal::new(egui::Id::new("device-transfer")).show(ctx, |ui| {
            egui::Frame::NONE.inner_margin(t.gap).show(ui, |ui| {
                ui.set_width(t.side * 1.9);
                ui.style_mut().override_font_id = Some(t.body.clone());
                ui.visuals_mut().override_text_color = Some(t.text);
                ui.spacing_mut().interact_size.y = t.control;
                ui.spacing_mut().button_padding.x = t.gap;
                ui.spacing_mut().item_spacing = egui::vec2(t.gap, t.gap * 0.75);
                let title = if sheet.send {
                    "Send to device"
                } else {
                    "Receive from device"
                };
                let header = ui.heading(RichText::new(title).font(t.title.clone()));
                node(ui, header.id, Role::Heading, title);
                if sheet.editing {
                    ui.label("Enter the mounted folder containing GPX or Garmin.");
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut sheet.folder).desired_width(f32::INFINITY),
                    );
                    node(ui, field.id, Role::TextInput, "Mounted device folder");
                    if sheet.first {
                        field.request_focus();
                    }
                    sheet.picker.button(
                        ui,
                        "Choose Device Folder…",
                        Choice::Folder,
                        starting_directory(&sheet.folder),
                    );
                    refresh = ui.button("Open folder").clicked()
                        || (field.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter)));
                    if let Some(path) = selected {
                        if let Some(path) = path.to_str() {
                            sheet.folder = path.into();
                            refresh = true;
                        } else {
                            sheet.error = Some("Unsupported device path".into());
                        }
                    }
                    if refresh {
                        (sheet.limit, sheet.routes) = self
                            .device
                            .settings
                            .get(&sheet.folder)
                            .copied()
                            .unwrap_or((500, false));
                    }
                } else {
                    ui.horizontal(|ui| {
                        let name = self.device.name().unwrap_or("USB storage");
                        ui.label(name).on_hover_text(&sheet.folder);
                        let change = ui.button("Change folder");
                        if sheet.first {
                            change.request_focus();
                        }
                        if change.clicked() {
                            sheet.editing = true;
                        }
                    });
                    ui.separator();
                    if sheet.send {
                        refresh = sheet.send_controls(ui);
                    } else {
                        sheet.receive_controls(ui, t);
                    }
                }
                if let Some(error) = &sheet.error {
                    ui.label(error);
                }
                ui.separator();
                let limits =
                    "Receive GPX and FIT. Send GPX only. MTP is unsupported. Eject using your operating system.";
                let note = ui.label(RichText::new(limits).color(t.muted));
                node(ui, note.id, Role::Label, limits);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        ui.close();
                    }
                    let ready = if sheet.send {
                        sheet.preview.is_some()
                    } else {
                        sheet.selected.is_some()
                    };
                    let label = if sheet.send { "Send GPX" } else if sheet.selected.as_deref().is_some_and(|p|p.contains('/')) { "Import FIT" } else { "Import GPX" };
                    submit = ui
                        .add_enabled(
                            !sheet.editing && !refresh && ready,
                            egui::Button::new(RichText::new(label).color(t.surface)).fill(t.accent),
                        )
                        .clicked();
                });
                sheet.first = false;
            });
        });
        if modal.should_close() {
            return;
        }
        if refresh {
            self.preview_device(&mut sheet);
        }
        if submit {
            let id = if sheet.send {
                "device.send"
            } else {
                "device.receive"
            };
            match self.engine.run(id, sheet.args()) {
                Ok(out) => {
                    self.notify(out.message);
                    if !sheet.send {
                        self.refresh();
                    }
                    return;
                }
                Err(engine::Error::Duplicates(plan)) => {
                    self.review_import(plan, None);
                    return;
                }
                Err(error) => sheet.error = Some(error.to_string()),
            }
        }
        self.device.sheet = Some(sheet);
    }
}
