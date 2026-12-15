use crate::{
    Desktop, Theme,
    browser::Sort,
    collections_ui::{Collection, DragCard, Target, tree_context},
    node, pane,
};
use chrono::{DateTime, Days, Utc};
use eframe::egui::{self, Key, Rect, Ui, UiBuilder, accesskit::Role, vec2};
use library::{FolderId, ItemId, Kind, View};
use serde_json::json;
use std::collections::HashSet;

pub(super) enum Edit {
    Rename(ItemId),
    Folder(Option<FolderId>),
    List(Option<FolderId>, Vec<ItemId>),
    RenameCollection(Collection),
}
impl Edit {
    fn title(&self) -> &'static str {
        match self {
            Self::Rename(_) => "Rename item",
            Self::Folder(_) => "New folder",
            Self::List(..) => "New list",
            Self::RenameCollection(Collection::Folder(_)) => "Rename folder",
            Self::RenameCollection(Collection::List(_)) => "Rename list",
        }
    }
}

fn content(ui: &mut Ui, area: Rect, t: &Theme, id: &str) -> Ui {
    let mut bounds = area.shrink(5.);
    bounds.min.y += t.control;
    let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(bounds));
    child.set_clip_rect(bounds);
    child.spacing_mut().item_spacing = vec2(4., 3.);
    child.visuals_mut().selection.bg_fill = t.tint;
    child.visuals_mut().selection.stroke = egui::Stroke::new(t.icon, t.accent);
    child.style_mut().override_font_id = Some(t.body.clone());
    child.visuals_mut().override_text_color = Some(t.text);
    child
}

fn tree_button(
    ui: &mut Ui,
    t: &Theme,
    label: &str,
    depth: usize,
    selected: bool,
    draggable: bool,
) -> egui::Response {
    let sense = if draggable {
        egui::Sense::click_and_drag()
    } else {
        egui::Sense::click()
    };
    let (area, r) = ui.allocate_exact_size(vec2(ui.available_width(), 27.), sense);
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label)
    });
    let paint = ui.painter_at(area);
    if selected || r.hovered() {
        paint.rect_filled(area, t.corner, if selected { t.tint } else { t.canvas });
    }
    if selected {
        paint.vline(
            area.left() + 2.,
            area.shrink(4.).y_range(),
            egui::Stroke::new(t.path_width, t.accent),
        );
    }
    if r.has_focus() {
        paint.rect_stroke(
            area,
            t.corner,
            egui::Stroke::new(t.bold, t.accent),
            egui::StrokeKind::Inside,
        );
    }
    let pos = area.left_center() + vec2(t.gap * (1. + depth.min(6) as f32), 0.);
    paint.text(
        pos,
        egui::Align2::LEFT_CENTER,
        label,
        t.body.clone(),
        if selected { t.accent } else { t.text },
    );
    node(ui, r.id, Role::Button, label);
    ui.ctx()
        .accesskit_node_builder(r.id, |n| n.set_selected(selected));
    r.on_hover_text(label)
}

impl Desktop {
    pub(super) fn sidebar(&mut self, ui: &mut Ui, t: &Theme, tree: Rect, items: Rect) {
        pane(ui, t, tree, "Collections", "", &mut self.layout.collections);
        if self.layout.collections && tree.height() > t.control {
            let mut child = content(ui, tree, t, "tree");
            egui::ScrollArea::vertical().show(&mut child, |ui| self.collections(ui, t));
        }
        pane(ui, t, items, "Items", "", &mut self.layout.items);
        if self.layout.items && items.height() > t.control {
            let mut child = content(ui, items, t, "items");
            self.items(&mut child, t);
        }
    }

    fn collections(&mut self, ui: &mut Ui, t: &Theme) {
        let since = Utc::now()
            .checked_sub_days(Days::new(7))
            .map_or(0, |d| d.timestamp_millis());
        for (label, view, depth) in [
            ("Library", View::All, 0),
            ("Recently imported · 7 days", View::ImportedSince(since), 1),
            ("Unlisted", View::Unlisted, 1),
            ("Trash", View::Trash, 1),
        ] {
            let selected = self.browser.folder.is_none()
                && (self.browser.view == view
                    || matches!(
                        (view, self.browser.view),
                        (View::ImportedSince(_), View::ImportedSince(_))
                    ));
            let response = tree_button(ui, t, label, depth, selected, false);
            if view == View::All {
                self.drop_on(ui, t, &response, Target::Root);
            }
            if view == View::Trash {
                tree_context(&response, |ui, _| {
                    if ui.button("Empty Trash…").clicked() {
                        self.request_empty_trash();
                        ui.close();
                    }
                });
            }
            if response.clicked()
                && let Err(error) = self.open_view(view)
            {
                self.notify(error.to_string());
            }
        }
        ui.separator();
        let mut stack = vec![(None, 0_usize)];
        let mut seen = HashSet::new();
        while let Some((parent, depth)) = stack.pop() {
            if let Some(id) = parent {
                if !seen.insert(id) {
                    continue;
                }
                let Some(folder) = self.browser.folders.iter().find(|f| f.id == id) else {
                    continue;
                };
                let open = !self.browser.collapsed.contains(&id);
                let name = folder.name.clone();
                let label = format!("{}  {name}", if open { "▾" } else { "▸" });
                let selected = self.browser.folder == Some(id);
                ui.push_id(id.0, |ui| {
                    let response =
                        tree_button(ui, t, &label, depth.saturating_sub(1), selected, true);
                    ui.ctx().accesskit_node_builder(response.id, |n| {
                        n.set_label(name);
                        n.set_expanded(open);
                    });
                    self.collection_row(ui, t, &response, Collection::Folder(id));
                    if response.clicked() {
                        self.select_folder(id);
                        let disclosure = response.interact_pointer_pos().is_some_and(|p| {
                            p.x < response.rect.left()
                                + t.gap * (2. + depth.saturating_sub(1).min(6) as f32)
                        });
                        if response.double_clicked() || disclosure {
                            if open {
                                self.browser.collapsed.insert(id);
                            } else {
                                self.browser.collapsed.remove(&id);
                            }
                        }
                    }
                });
                if self.browser.collapsed.contains(&id) {
                    continue;
                }
            }
            let lists: Vec<_> = self
                .browser
                .lists
                .iter()
                .filter(|l| l.folder == parent)
                .map(|list| (list.id, list.rule.is_some(), list.name.clone()))
                .collect();
            for (id, smart, name) in lists {
                let label = if smart {
                    format!("Smart · {name}")
                } else {
                    name
                };
                let view = View::List(id);
                ui.push_id(id.0, |ui| {
                    let selected = self.browser.folder.is_none() && self.browser.view == view;
                    let response = tree_button(ui, t, &label, depth, selected, true);
                    if !smart {
                        if !self.dialog_active() && response.contains_pointer() {
                            let dropped = ui.input(|i| {
                                i.raw
                                    .dropped_files
                                    .iter()
                                    .filter_map(|f| f.path.clone())
                                    .collect::<Vec<_>>()
                            });
                            if !dropped.is_empty()
                                && let Err(e) = self.start_imports(dropped, Some(id))
                            {
                                self.notify(e);
                            }
                        }
                        let amount = self.browser.list_counts.get(&id).copied().unwrap_or(0);
                        let rect = response.rect;
                        let painter = ui.painter_at(rect);
                        let badge = egui::Rect::from_center_size(
                            rect.right_center() - vec2(t.control * 0.47, 0.),
                            vec2(t.control * 0.75, t.glyph),
                        );
                        painter.rect_filled(
                            badge,
                            t.corner,
                            if selected { t.tint } else { t.panel },
                        );
                        painter.text(
                            badge.center(),
                            egui::Align2::CENTER_CENTER,
                            amount,
                            t.small.clone(),
                            t.muted,
                        );
                        ui.ctx().accesskit_node_builder(response.id, |node| {
                            node.set_description(format!("{amount} items"))
                        });
                    }
                    self.collection_row(ui, t, &response, Collection::List(id));
                    if response.clicked()
                        && let Err(error) = self.open_view(view)
                    {
                        self.notify(error.to_string());
                    }
                });
            }
            stack.extend(
                self.browser
                    .folders
                    .iter()
                    .rev()
                    .filter(|f| f.parent == parent)
                    .map(|f| (Some(f.id), depth + 1)),
            );
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("+ List").clicked() {
                self.edit = Some((Edit::List(self.browser.folder, vec![]), String::new()));
            }
            if ui.button("+ Folder").clicked() {
                self.edit = Some((Edit::Folder(self.browser.folder), String::new()));
            }
        });
        if let Some(name) = self.device.name() {
            ui.separator();
            let response = tree_button(ui, t, &format!("Devices · {name}"), 0, false, false);
            self.drop_on(ui, t, &response, Target::Device);
            if response.clicked() {
                self.open_device(false, vec![]);
            }
        }
    }

    fn collection_row(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        response: &egui::Response,
        collection: Collection,
    ) {
        if response.has_focus() {
            self.collection_ui.focus = Some((response.id, collection));
            if matches!(collection, Collection::Folder(_)) {
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(
                        response.id,
                        egui::EventFilter {
                            horizontal_arrows: true,
                            ..Default::default()
                        },
                    )
                });
            }
        }
        if response.drag_started()
            && let Some(name) = collection.name(&self.browser)
        {
            response.dnd_set_drag_payload(DragCard::collection(collection, name, response.rect));
        }
        let target = match collection {
            Collection::Folder(id) => Target::Folder(id),
            Collection::List(id) => Target::List(id),
        };
        self.drop_on(ui, t, response, target);
        tree_context(response, |ui, keyboard| {
            self.collection_actions(ui, collection, keyboard);
        });
    }

    fn items(&mut self, ui: &mut Ui, t: &Theme) {
        if let Some(folder) = self.browser.folder {
            let hint = "Folders hold lists. Drag a list here, or create one.";
            let label = ui.label(hint);
            node(ui, label.id, Role::Label, hint);
            if ui.button("New List in this folder").clicked() {
                self.edit = Some((Edit::List(Some(folder), vec![]), String::new()));
            }
            return;
        }
        if self.browser.view == View::Trash && self.browser.folder.is_none() {
            ui.horizontal_wrapped(|ui| {
                let hint = "Items here can be restored until you empty the Trash.";
                let label = ui.label(hint);
                node(ui, label.id, Role::Label, hint);
                if ui.button("Empty Trash…").clicked() {
                    self.request_empty_trash();
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            for (sort, label, name) in [
                (Sort::Name, "Name", "Sort by name"),
                (Sort::Kind, "Type", "Sort by type"),
                (Sort::Date, "Date", "Sort by date"),
                (Sort::Distance, "km", "Sort by distance"),
                (Sort::Ascent, "↑", "Sort by ascent"),
            ] {
                let active = self.browser.sort == sort;
                let r = ui.selectable_label(active, label).on_hover_text(name);
                node(ui, r.id, Role::Button, name);
                if r.clicked() {
                    self.browser.descending = active && !self.browser.descending;
                    self.browser.sort = sort;
                    self.browser.order();
                }
            }
        });
        let mut selection = None;
        let mut focus = None;
        let mut rename = None;
        let mut tools = None;
        let mut convert: Option<Vec<ItemId>> = None;
        let mut remove = None;
        let mut add_to_list = None;
        let count = self.browser.rows.len();
        if count == 0 {
            ui.label("No items");
        }
        let height = t.control + 10.;
        let mut scroll = egui::ScrollArea::vertical();
        if let Some(id) = self.browser.reveal.take()
            && let Some(i) = self.browser.rows.iter().position(|r| r.item.id == id)
        {
            scroll =
                scroll.vertical_scroll_offset((height + ui.spacing().item_spacing.y) * i as f32);
        }
        scroll.show_rows(ui, height, count, |ui, range| {
            for row in self.browser.rows.get(range).into_iter().flatten() {
                let id = row.item.id;
                let selected = self.engine.view.selection.contains(&id);
                let date = DateTime::<Utc>::from_timestamp_millis(row.item.created_at)
                    .map(|d| d.format("%d %b %Y").to_string())
                    .unwrap_or_default();
                let mut detail = date.clone();
                if let Some(d) = row.distance {
                    detail.push_str(&format!("   {:.1} km", d / 1000.));
                }
                if let Some(a) = row.ascent {
                    detail.push_str(&format!("   +{a:.0} m"));
                }
                let (rect, r) = ui.allocate_exact_size(
                    vec2(ui.available_width(), height),
                    egui::Sense::click_and_drag(),
                );
                let label = format!("{} · {date}", row.details());
                r.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        true,
                        selected,
                        &label,
                    )
                });
                node(ui, r.id, Role::ListBoxOption, &label);
                ui.ctx()
                    .accesskit_node_builder(r.id, |n| n.set_selected(selected));
                let paint = ui.painter_at(rect);
                if selected || r.hovered() {
                    paint.rect_filled(rect, t.corner, if selected { t.tint } else { t.canvas });
                }
                if selected {
                    paint.vline(
                        rect.left() + 2.,
                        rect.shrink(4.).y_range(),
                        egui::Stroke::new(t.path_width, t.accent),
                    );
                }
                if r.has_focus() {
                    paint.rect_stroke(
                        rect,
                        t.corner,
                        egui::Stroke::new(t.bold, t.accent),
                        egui::StrokeKind::Inside,
                    );
                }
                let (icon, tint) = match row.symbol {
                    Some(symbol) => (symbol.icon, t.raster),
                    None if row.item.kind() == Kind::Route => {
                        (crate::icons::tool(engine::Tool::Route), t.accent)
                    }
                    None => (crate::icons::tool(engine::Tool::Track), t.accent),
                };
                icon.paint(
                    &paint,
                    rect.left_center() + vec2(t.gap + 2., 0.),
                    t.glyph,
                    tint,
                );
                paint.text(
                    rect.min + vec2(27., 4.),
                    egui::Align2::LEFT_TOP,
                    &row.item.name,
                    t.body.clone(),
                    t.text,
                );
                paint.text(
                    rect.min + vec2(27., 24.),
                    egui::Align2::LEFT_TOP,
                    &detail,
                    t.small.clone(),
                    t.muted,
                );
                if r.clicked() {
                    r.request_focus();
                    selection = Some(id);
                    if r.double_clicked() {
                        focus = row.item.geometry.bounds();
                    }
                }
                if r.has_focus() || r.clicked() {
                    self.browser.focused_row = Some(r.id);
                }
                if self.browser.view != View::Trash {
                    let ids = if selected {
                        self.engine.view.selection.clone()
                    } else {
                        vec![id]
                    };
                    if r.drag_started() {
                        let first = ids
                            .first()
                            .and_then(|id| self.browser.row(*id))
                            .unwrap_or(row);
                        r.dnd_set_drag_payload(DragCard::items(ids.clone(), &first.item, r.rect));
                    }
                    r.context_menu(|ui| {
                        let choices = &self.browser.lists;
                        crate::collections_ui::add_menu(ui, choices, &ids, &mut add_to_list);
                        if ui
                            .add_enabled(
                                row.item.kind() == Kind::Track,
                                egui::Button::new("Track tools…").shortcut_text("Shift+F10"),
                            )
                            .on_disabled_hover_text("Choose a track to edit")
                            .clicked()
                        {
                            tools = Some((id, selected));
                            ui.close();
                        }
                        if row.item.kind() == Kind::Route && ui.button("Convert to Track").clicked()
                        {
                            convert = Some(ids.clone());
                            ui.close();
                        }
                        if ui.button("Rename").clicked() {
                            rename = Some((Edit::Rename(id), row.item.name.clone()));
                            ui.close();
                        }
                        if self.browser.plain().is_some() && ui.button("Remove from list").clicked()
                        {
                            remove = Some(false);
                            ui.close();
                        }
                        if ui.button("Move to Trash").clicked() {
                            remove = Some(true);
                            ui.close();
                        }
                        if remove.is_some() && !selected {
                            selection = Some(id);
                        }
                    });
                }
                r.on_hover_text(label);
            }
        });
        if let Some(action) = add_to_list {
            self.add_list_action(action);
        }
        if let Some(id) = selection {
            let m = ui.input(|s| s.modifiers);
            self.select(id, m.command, m.shift);
        }
        if let Some(bounds) = focus {
            self.camera.pan(
                -self.camera.offset(bounds.min()) * 0.5 - self.camera.offset(bounds.max()) * 0.5,
            );
        }
        if let Some(ids) = convert {
            self.route_to_track(ids);
        }
        if let Some((id, selected)) = tools {
            if !selected {
                self.select(id, false, false);
            }
            self.open_track_tools(false);
        }
        if rename.is_some() {
            self.edit = rename;
        }
        if let Some(whole) = remove {
            self.delete_selection(whole);
        }
    }

    pub(super) fn dialogs(&mut self, ctx: &egui::Context, map_area: Rect) {
        let modal_id = egui::Id::new("edit-name");
        let focus_id = modal_id.with("initial-focus");
        if let Some((edit, mut name)) = self.edit.take() {
            let first_frame = ctx.data(|d| d.get_temp::<bool>(focus_id)).is_none();
            ctx.data_mut(|d| d.insert_temp(focus_id, true));
            let mut ok = false;
            let mut cancel = false;
            egui::Modal::new(modal_id).show(ctx, |ui| {
                ui.heading(edit.title());
                let mut field = egui::TextEdit::singleline(&mut name).show(ui);
                let r = field.response;
                node(ui, r.id, Role::TextInput, "Name");
                if first_frame {
                    r.request_focus();
                    let range = egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(name.chars().count()),
                    );
                    field.state.cursor.set_char_range(Some(range));
                    field.state.store(ctx, r.id);
                }
                ok = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.horizontal(|ui| {
                    ok |= ui.button("Save").clicked();
                    cancel =
                        ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape));
                });
            });
            if ok || cancel {
                ctx.data_mut(|d| d.remove::<bool>(focus_id));
            }
            if ok {
                match edit {
                    Edit::Rename(item) => self.run("item.rename", json!({"item":item,"name":name})),
                    Edit::List(folder, items) => {
                        self.create_list(folder, &name, &items);
                    }
                    Edit::Folder(parent) => {
                        self.run("library.new_folder", json!({"parent":parent,"name":name}));
                        if let Some(parent) = parent {
                            self.browser.collapsed.remove(&parent);
                        }
                    }
                    Edit::RenameCollection(collection) => {
                        let mut args = collection.args();
                        args.insert("name".into(), json!(name));
                        self.run("library.rename_collection", args.into());
                    }
                }
            } else if !cancel {
                self.edit = Some((edit, name));
            }
        }
        self.update_map_discovery(ctx);
        if self.layers {
            let mut open = self.layers;
            let t = crate::Theme::new(ctx.style().visuals.dark_mode);
            egui::Window::new("Maps")
                .title_bar(false)
                .max_height(ctx.screen_rect().height() * 0.8)
                .resizable(false)
                .show(ctx, |ui| {
                    if crate::title_row(ui, &t, "Maps") {
                        open = false;
                    }
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        self.vector_controls(ui, map_area);
                        ui.separator();
                        let overlay = &mut self.browser.overlay;
                        ui.checkbox(&mut overlay.waypoints, "Waypoints");
                        ui.checkbox(&mut overlay.routes, "Routes");
                        ui.checkbox(&mut overlay.tracks, "Tracks");
                        ui.checkbox(&mut overlay.labels, "Labels");
                        ui.separator();
                        self.terrain_controls(ui);
                    });
                });
            self.layers = open;
        } else {
            self.vectors.typing = false;
        }
    }
}
