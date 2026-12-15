//! Track tools use human-facing point numbers, starting at one. The engine
//! and profile both use zero-based indices across all segments.
use crate::{Desktop, Theme, node};
use eframe::egui::{self, RichText, Ui, accesskit::Role};
use library::{Geometry, ItemId, View};
use serde_json::json;

pub(super) struct Dialog {
    ids: Vec<ItemId>,
    name: String,
    count: usize,
    minimum: usize,
    first: usize,
    last: usize,
    limit: usize,
    error: Option<String>,
    focus: bool,
}

fn number(ui: &mut Ui, label: &str, value: &mut usize, first: usize, last: usize) {
    ui.label(label);
    let response = ui.add(egui::DragValue::new(value).range(first..=last));
    node(ui, response.id, Role::SpinButton, label);
}

impl Desktop {
    pub(super) fn open_track_tools(&mut self, join: bool) {
        let ids = self.engine.view.selection.clone();
        let Some(&id) = ids.first() else {
            self.notify("Select a track to edit".into());
            return;
        };
        if self.browser.view == View::Trash
            || ids.iter().any(|&id| {
                self.browser
                    .row(id)
                    .is_none_or(|r| !matches!(r.item.geometry, Geometry::Track { .. }))
            })
        {
            self.notify("Select only tracks outside Trash".into());
            return;
        }
        if join {
            if ids.len() < 2 {
                self.notify("Select at least two tracks to join".into());
            } else if let Err(message) = self.submit_track_change("item.join", json!({"items":ids}))
            {
                self.notify(message);
            }
            return;
        }
        let Some(row) = self.browser.row(id) else {
            return;
        };
        let Geometry::Track { segments } = &row.item.geometry else {
            return;
        };
        let count = segments.iter().map(|s| s.points.len()).sum::<usize>();
        if count < 2 {
            self.notify("The track needs at least two points".into());
            return;
        }
        let minimum = segments
            .iter()
            .map(|s| s.points.len().min(2))
            .sum::<usize>();
        let range = self
            .profile_range()
            .filter(|(track, start, end)| *track == id && start <= end && *end < count);
        let (first, last) = range
            .filter(|(_, a, b)| a < b)
            .map_or((1, count), |(_, a, b)| (a + 1, b + 1));
        self.track_tools = Some(Dialog {
            name: row.item.name.clone(),
            ids,
            count,
            minimum,
            first,
            last,
            limit: 500.min(count - 1).max(minimum),
            error: None,
            focus: true,
        });
    }

    pub(super) fn submit_track_change(
        &mut self,
        id: &str,
        args: serde_json::Value,
    ) -> Result<(), String> {
        let original = if id == "item.split" {
            args.get("item")
                .cloned()
                .and_then(|id| serde_json::from_value::<ItemId>(id).ok())
        } else {
            None
        };
        let outcome = self.engine.run(id, args).map_err(|e| e.to_string())?;
        self.refresh();
        let created =
            outcome.created.into_iter().next().and_then(|new| {
                serde_json::from_value::<ItemId>(serde_json::Value::String(new)).ok()
            });
        if let Some(created) = created {
            if let Some(original) = original {
                if self.browser.row(original).is_none() || self.browser.row(created).is_none() {
                    self.open_view(View::All)
                        .map_err(|error| error.to_string())?;
                }
                self.engine.view.selection = vec![original, created];
            } else if self.browser.row(created).is_some() {
                self.select(created, false, false);
            }
            self.browser.reveal = Some(created);
        }
        self.notify(outcome.message);
        Ok(())
    }

    pub(super) fn track_dialog(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(mut d) = self.track_tools.take() else {
            return;
        };
        let Some(&item) = d.ids.first() else {
            return;
        };
        let mut action = None;
        let modal = egui::Modal::new(egui::Id::new("track-tools")).show(ctx, |ui| {
            egui::Frame::NONE.inner_margin(t.gap).show(ui, |ui| {
                ui.set_width(t.side * 1.65);
                ui.style_mut().override_font_id = Some(t.body.clone());
                ui.visuals_mut().override_text_color = Some(t.text);
                ui.spacing_mut().interact_size.y = t.control;
                ui.spacing_mut().button_padding.x = t.gap;
                ui.spacing_mut().item_spacing = egui::vec2(t.gap, t.gap * 0.75);
                let heading = ui.heading(RichText::new("Track tools").font(t.title.clone()));
                node(ui, heading.id, Role::Heading, "Track tools");
                if d.ids.len() > 1 {
                    ui.label(format!("{} tracks selected", d.ids.len()));
                    ui.label("Join in selection order. Keep the originals and all segment breaks.");
                    egui::ScrollArea::vertical()
                        .max_height(t.dock)
                        .show(ui, |ui| {
                            for &id in &d.ids {
                                if let Some(row) = self.browser.row(id) {
                                    ui.label(row.item.name.as_str());
                                }
                            }
                        });
                    ui.horizontal(|ui| {
                        let join = ui.button("Join tracks");
                        if d.focus {
                            join.request_focus();
                        }
                        if join.clicked() {
                            action = Some(("item.join", json!({"items":d.ids})));
                        }
                        if ui.button("Cancel").clicked() {
                            ui.close();
                        }
                    });
                } else {
                    action = d.edit_one(ui, t, item);
                }
                if let Some(error) = &d.error {
                    ui.label(error);
                }
                d.focus = false;
            });
        });
        if modal.should_close() {
            return;
        }
        if let Some((id, args)) = action {
            if id == "split.map" {
                self.start_split();
                return;
            }
            match self.submit_track_change(id, args) {
                Ok(()) => return,
                Err(error) => d.error = Some(error),
            }
        }
        self.track_tools = Some(d);
    }
}

impl Dialog {
    fn edit_one(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        item: ItemId,
    ) -> Option<(&'static str, serde_json::Value)> {
        let mut action = None;
        let summary = format!("{}  ·  {} points", self.name, self.count);
        let info = ui.label(RichText::new(&summary).color(t.muted));
        node(ui, info.id, Role::Label, &summary);
        ui.separator();
        ui.label(RichText::new("Point range").strong());
        ui.horizontal(|ui| {
            number(ui, "First point", &mut self.first, 1, self.count);
            number(ui, "Last point", &mut self.last, 1, self.count);
        });
        ui.horizontal(|ui| {
            for (copy, label) in [(true, "New track from range"), (false, "Trim to range")] {
                let enabled = self.first > 0
                    && self.first < self.last
                    && (copy || self.first > 1 || self.last < self.count);
                let button = ui
                    .add_enabled(enabled, egui::Button::new(label))
                    .on_disabled_hover_text(
                        "Choose an increasing range shorter than the full track",
                    );
                if self.focus && copy {
                    button.request_focus();
                }
                if button.clicked() {
                    let start = self.first.saturating_sub(1);
                    let end = self.last.saturating_sub(1);
                    let args = json!({"item":item,"start":start,"end":end,"copy":copy});
                    action = Some(("track.trim", args));
                }
            }
        });
        ui.separator();
        egui::Grid::new("track-fields")
            .spacing(egui::vec2(t.gap, t.gap))
            .show(ui, |ui| {
                if ui
                    .add_enabled(self.count >= 3, egui::Button::new("Split Track on Map"))
                    .clicked()
                {
                    action = Some(("split.map", serde_json::Value::Null));
                }
                ui.end_row();
                number(
                    ui,
                    "Maximum points",
                    &mut self.limit,
                    self.minimum,
                    self.count,
                );
                if ui
                    .add_enabled(self.limit < self.count, egui::Button::new("Simplify"))
                    .on_disabled_hover_text("Keep the endpoints of every segment")
                    .clicked()
                {
                    action = Some((
                        "track.simplify",
                        json!({"item":item,"max_points":self.limit}),
                    ));
                }
                ui.end_row();
            });
        ui.label(RichText::new("Simplifying keeps the endpoints of every segment.").color(t.muted));
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Reverse track").clicked() {
                action = Some(("item.reverse", json!({"item":item})));
            }
            if ui.button("Cancel").clicked() {
                ui.close();
            }
        });
        action
    }
}
