//! A non-modal activity panel. History never leaves this process.
use super::{Desktop, Theme, button, toggled};
use eframe::egui::{self, Align2, Rect, Ui, pos2, vec2};
use engine::TaskState;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Notices {
    messages: VecDeque<String>,
    unread: usize,
    open: bool,
    toast: Option<Instant>,
}
impl Notices {
    pub fn push(&mut self, message: String) {
        self.messages.push_front(message);
        self.messages.truncate(100);
        if !self.open {
            self.unread = (self.unread + 1).min(self.messages.len());
            self.toast = Some(Instant::now());
        }
    }
}
impl Desktop {
    pub fn show_notifications(&mut self) {
        self.notices.open = true;
        self.notices.unread = 0;
        self.notices.toast = None;
    }

    pub(super) fn notice_toggle(&mut self, ui: &mut Ui, t: &Theme, full: Rect, bottom: f32) {
        let running = self
            .engine
            .tasks()
            .into_iter()
            .filter(|s| s.state == TaskState::Running)
            .count();
        let label = if running > 0 {
            format!("Notifications · {running} running")
        } else if self.notices.unread > 0 {
            format!("Notifications · {} new", self.notices.unread)
        } else {
            "Notifications".into()
        };
        let rect = Rect::from_center_size(
            pos2(full.center().x, bottom + t.status * 0.5),
            vec2(178., t.status - 4.),
        );
        let r = button(ui, t, rect, &label, "Notifications", self.notices.open);
        if r.clicked() {
            if self.notices.open {
                self.notices.open = false
            } else {
                self.show_notifications()
            }
        }
        ui.ctx().accesskit_node_builder(r.id, |n| {
            n.set_toggled(toggled(self.notices.open));
            n.set_label(if self.notices.open {
                "Notifications · Close panel".to_owned()
            } else {
                label
            });
            n.set_expanded(self.notices.open);
        });
    }

    pub(super) fn notification_panel(&mut self, ctx: &egui::Context, t: &Theme) {
        let tasks: Vec<_> = self
            .engine
            .tasks()
            .into_iter()
            .filter(|s| s.state == TaskState::Running)
            .collect();
        if !tasks.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(75))
        }
        let offset = vec2(-t.gap, -t.status - t.gap);
        if self.notices.open {
            let history = &mut self.notices.messages;
            let mut close = false;
            egui::Window::new("Notifications")
                .title_bar(false)
                .anchor(Align2::RIGHT_TOP, vec2(-t.gap, t.bar + t.gap))
                .resizable(false)
                .frame(egui::Frame::window(&ctx.style()).fill(t.surface))
                .show(ctx, |ui| {
                    ui.set_width(346.);
                    close = crate::title_row(ui, t, "Notifications");
                    ui.spacing_mut().interact_size.y = t.control;
                    ui.style_mut().override_font_id = Some(t.body.clone());
                    ui.visuals_mut().override_text_color = Some(t.text);
                    for task in &tasks {
                        ui.push_id(task.id, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(&task.label);
                                if ui.button("Cancel").clicked() {
                                    self.engine.cancel(task.id);
                                }
                            });
                            ui.add(egui::ProgressBar::new(task.progress as f32).animate(true));
                            ui.separator();
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.strong("This session");
                        if ui
                            .add_enabled(!history.is_empty(), egui::Button::new("Clear history"))
                            .clicked()
                        {
                            history.clear();
                        }
                    });
                    if history.is_empty() {
                        ui.label("No messages yet");
                    }
                    egui::ScrollArea::vertical()
                        .max_height((ctx.screen_rect().height() * 0.5 - 140.).max(60.))
                        .show(ui, |ui| {
                            for (index, message) in history.iter().enumerate() {
                                ui.separator();
                                ui.add_space(t.gap / 3.);
                                let r = ui.label(message);
                                ctx.accesskit_node_builder(r.id, |n| {
                                    if index == 0 {
                                        n.set_role(egui::accesskit::Role::Status);
                                        n.set_live(egui::accesskit::Live::Polite);
                                    } else {
                                        n.set_role(egui::accesskit::Role::Label);
                                    }
                                    n.set_label(message.as_str());
                                });
                                ui.add_space(t.gap / 3.);
                            }
                        });
                });
            if close {
                self.notices.open = false;
            }
        } else if let Some(start) = self.notices.toast {
            let timeout = Duration::from_secs(5);
            if start.elapsed() >= timeout {
                self.notices.toast = None;
                return;
            }
            ctx.request_repaint_after(timeout.saturating_sub(start.elapsed()));
            if self.dialog_active() {
                return;
            }
            if let Some(message) = self.notices.messages.front() {
                egui::Area::new(egui::Id::new("latest-message"))
                    .anchor(Align2::RIGHT_BOTTOM, offset)
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style())
                            .fill(t.surface)
                            .show(ui, |ui| {
                                ui.set_max_width(320.);
                                let r = ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(message)
                                            .color(t.text)
                                            .font(t.body.clone()),
                                    )
                                    .truncate(),
                                );
                                ctx.accesskit_node_builder(r.id, |n| {
                                    n.set_role(egui::accesskit::Role::Status);
                                    n.set_label(message.as_str());
                                    n.set_live(egui::accesskit::Live::Polite);
                                });
                            });
                    });
            }
        }
    }
}
