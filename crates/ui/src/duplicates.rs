//! All entry points review the same engine snapshot. Several workers can
//! finish in one frame, so keep their decisions in completion order.
use super::{Desktop, Theme};
use eframe::egui;
use engine::{DuplicateState, ImportPlan, OnDuplicate, TaskId};
use library::ItemId;
use std::collections::BTreeMap;

pub(super) struct Review {
    plan: Box<ImportPlan>,
    task: Option<TaskId>,
    overrides: BTreeMap<ItemId, OnDuplicate>,
    first: bool,
    page: usize,
}

impl Desktop {
    pub(super) fn review_import(&mut self, plan: Box<ImportPlan>, task: Option<TaskId>) {
        self.reviews.push_back(Review {
            plan,
            task,
            overrides: BTreeMap::new(),
            first: true,
            page: 0,
        });
    }

    pub(super) fn duplicate_sheet(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(review) = self.reviews.front_mut() else {
            return;
        };
        let unchanged = review
            .plan
            .duplicates()
            .iter()
            .all(|d| d.state == DuplicateState::Unchanged);
        let mut action = None;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::new("import-duplicates")).show(ctx, |ui| {
            let duplicates = review.plan.duplicates();
            ui.set_width((ctx.screen_rect().width() - 60.).clamp(240., 680.));
            ui.style_mut().override_font_id = Some(t.body.clone());
            ui.spacing_mut().interact_size.y = t.control;
            ui.heading(format!(
                "{} of {} items are already in your library",
                duplicates.len(),
                review.plan.total()
            ));
            ui.label("Choose an action for all matches. Individual choices below take priority.");
            if duplicates.iter().any(|d| d.state == DuplicateState::Edited) {
                ui.strong("Replace will overwrite edits made in MapCraft.");
            }
            ui.horizontal_wrapped(|ui| {
                let skip = ui.button("Skip");
                if skip.clicked() {
                    action = Some(OnDuplicate::Skip);
                }
                if ui.button("Import as copies").clicked() {
                    action = Some(OnDuplicate::Copy);
                }
                if ui.button("Replace").clicked() {
                    action = Some(OnDuplicate::Replace);
                }
                let close = ui.button("Cancel");
                cancel = close.clicked();
                if review.first {
                    if unchanged {
                        skip.request_focus();
                    } else {
                        close.request_focus();
                    }
                    review.first = false;
                }
            });
            review.show_matches(ui, ctx.screen_rect().height());
        });
        if modal.should_close() {
            cancel = true;
        }
        if !cancel && action.is_none() {
            return;
        }
        let Some(review) = self.reviews.pop_front() else {
            return;
        };
        let result = if let Some(choice) = action.filter(|_| !cancel) {
            self.engine
                .execute(review.plan.resolve(choice, review.overrides))
        } else {
            Err(engine::Error::Cancelled)
        };
        if let Some(task) = review.task {
            self.engine.finish_review(task, &result);
        }
        match result {
            Ok(outcome) => {
                self.notify(outcome.message);
                self.refresh();
            }
            Err(engine::Error::Cancelled) => self.notify("Import cancelled".into()),
            Err(error) => self.notify(error.to_string()),
        }
    }
}

impl Review {
    // Limit the number of widgets without taking off-screen controls out
    // of the current page's tab order or accessibility tree.
    fn show_matches(&mut self, ui: &mut egui::Ui, height: f32) {
        const PAGE_SIZE: usize = 25;
        let duplicates = self.plan.duplicates();
        let pages = duplicates.len().div_ceil(PAGE_SIZE);
        if pages > 1 {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(self.page > 0, egui::Button::new("Previous page"))
                    .clicked()
                {
                    self.page -= 1;
                }
                if ui
                    .add_enabled(self.page + 1 < pages, egui::Button::new("Next page"))
                    .clicked()
                {
                    self.page += 1;
                }
                ui.label(format!("Page {} of {pages}", self.page + 1));
                ui.label(format!(
                    "{} individual choices across all pages",
                    self.overrides.len()
                ));
            });
        }
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt(self.page)
            .max_height((height * 0.55).min(435.))
            .show(ui, |ui| {
                for duplicate in duplicates
                    .iter()
                    .skip(self.page * PAGE_SIZE)
                    .take(PAGE_SIZE)
                {
                    let id = duplicate.existing;
                    ui.push_id(id.0, |ui| {
                        let label = ui.label(duplicate.to_string());
                        let mut choice = self.overrides.get(&id).copied();
                        ui.horizontal_wrapped(|ui| {
                            for (name, value) in [
                                ("Use group action", None),
                                ("Skip", Some(OnDuplicate::Skip)),
                                ("Copy", Some(OnDuplicate::Copy)),
                                ("Replace", Some(OnDuplicate::Replace)),
                            ] {
                                let button = ui.radio_value(&mut choice, value, name);
                                let button = button.labelled_by(label.id);
                                ui.ctx().accesskit_node_builder(button.id, |node| {
                                    node.set_label(format!("{name} · {}", duplicate.name))
                                });
                            }
                        });
                        if let Some(value) = choice {
                            self.overrides.insert(id, value);
                        } else {
                            self.overrides.remove(&id);
                        }
                        ui.separator();
                    });
                }
            });
    }
}
