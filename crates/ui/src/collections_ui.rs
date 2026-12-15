use crate::{Desktop, Theme, browser::Browser, icons, node, search::platform_key, sidebar::Edit};
use eframe::egui::{
    self, Align2, Id, Key, Pos2, Rect, Response, Stroke, StrokeKind, Ui, accesskit::Role, vec2,
};
use library::{FolderId, Item, ItemId, Kind, List, ListId, View};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Collection {
    List(ListId),
    Folder(FolderId),
}

impl Collection {
    pub fn args(self) -> Map<String, Value> {
        let (key, value) = match self {
            Self::List(id) => ("list", json!(id)),
            Self::Folder(id) => ("folder", json!(id)),
        };
        Map::from_iter([(key.into(), value)])
    }

    pub fn name(self, browser: &Browser) -> Option<&str> {
        match self {
            Self::List(id) => browser
                .lists
                .iter()
                .find(|list| list.id == id)
                .map(|l| l.name.as_str()),
            Self::Folder(id) => browser
                .folders
                .iter()
                .find(|folder| folder.id == id)
                .map(|f| f.name.as_str()),
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Self::List(_) => "list",
            Self::Folder(_) => "folder",
        }
    }

    fn parent(self, browser: &Browser) -> Option<FolderId> {
        match self {
            Self::List(id) => browser.lists.iter().find(|l| l.id == id)?.folder,
            Self::Folder(id) => browser.folders.iter().find(|f| f.id == id)?.parent,
        }
    }

    fn can_move_to(self, browser: &Browser, target: Option<FolderId>) -> bool {
        if self.parent(browser) == target {
            return false;
        }
        let Self::Folder(source) = self else {
            return true;
        };
        let mut current = target;
        let mut seen = HashSet::new();
        while let Some(id) = current {
            if id == source || !seen.insert(id) {
                return false;
            }
            current = Self::Folder(id).parent(browser);
        }
        true
    }
}

pub(super) enum Add {
    To(ListId, Vec<ItemId>),
    New(Vec<ItemId>),
}

pub(super) fn add_menu(ui: &mut Ui, lists: &[List], items: &[ItemId], action: &mut Option<Add>) {
    ui.add_enabled_ui(!items.is_empty(), |ui| {
        ui.menu_button("Add to List", |ui| {
            egui::ScrollArea::vertical()
                .max_height(240.)
                .show(ui, |ui| {
                    for list in lists.iter().filter(|l| l.rule.is_none()) {
                        ui.push_id(list.id.0, |ui| {
                            if ui.button(&list.name).clicked() {
                                *action = Some(Add::To(list.id, items.to_vec()));
                                ui.close();
                            }
                        });
                    }
                });
            if ui.button("New List…").clicked() {
                *action = Some(Add::New(items.to_vec()));
                ui.close();
            }
        });
    });
}

enum Pick {
    Add(Vec<ItemId>),
    Move(Collection),
}

struct Picker {
    action: Pick,
    search: String,
    first_frame: bool,
    choice: usize,
}

#[derive(Default)]
pub(super) struct CollectionsUi {
    pub focus: Option<(Id, Collection)>,
    pending: Option<Picker>,
    confirm: Option<(Collection, usize)>,
    /// Items waiting to be deleted for good, while the Empty Trash sheet is open.
    empty_trash: Option<usize>,
    animation: Option<DropAnimation>,
}

impl CollectionsUi {
    pub fn modal(&self) -> bool {
        self.pending.is_some() || self.confirm.is_some() || self.empty_trash.is_some()
    }
}

pub(super) fn tree_context(response: &Response, body: impl FnOnce(&mut Ui, bool)) {
    let toward_menu = response.has_focus()
        && response
            .ctx
            .input(|i| i.modifiers.shift && i.key_pressed(Key::F10));
    let state = if toward_menu || response.secondary_clicked() {
        Some(egui::SetOpenCommand::Bool(true))
    } else if response.clicked() {
        Some(egui::SetOpenCommand::Bool(false))
    } else {
        None
    };
    egui::Popup::menu(response)
        .open_memory(state)
        .show(|ui| body(ui, toward_menu));
}

#[derive(Clone)]
enum DragContent {
    Items(Vec<ItemId>, icons::Icon, bool),
    Collection(Collection),
}

#[derive(Clone)]
pub(super) struct DragCard {
    title: String,
    kind: DragContent,
    source: Rect,
}

impl DragCard {
    pub fn items(ids: Vec<ItemId>, first: &Item, source: Rect) -> Self {
        let (icon, symbol) = match first.kind() {
            Kind::Waypoint => (icons::symbol(first.symbol.as_deref()).icon, true),
            Kind::Route => (icons::tool(engine::Tool::Route), false),
            Kind::Track => (icons::tool(engine::Tool::Track), false),
        };
        Self {
            title: first.name.clone(),
            kind: DragContent::Items(ids, icon, symbol),
            source,
        }
    }

    pub fn collection(collection: Collection, name: &str, source: Rect) -> Self {
        Self {
            title: name.into(),
            kind: DragContent::Collection(collection),
            source,
        }
    }

    fn paint(&self, ctx: &egui::Context, t: &Theme, at: Pos2, subtitle: Option<&str>, scale: f32) {
        let paint = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            Id::new("collection drag"),
        ));
        let at = at + vec2(t.gap, t.gap) * scale;
        let size = vec2(
            t.side,
            if subtitle.is_some() {
                t.control * 1.65
            } else {
                t.control
            },
        ) * scale;
        let rect = Rect::from_min_size(at, size);
        let shadow = egui::Shadow {
            offset: [0, 3],
            blur: 9,
            color: egui::Color32::from_black_alpha(58),
            ..Default::default()
        };
        paint.add(shadow.as_shape(rect, t.corner));
        paint.rect_filled(rect, t.corner, t.surface);
        paint.rect_stroke(
            rect,
            t.corner,
            Stroke::new(t.hairline, t.line),
            StrokeKind::Inside,
        );
        let clipped = paint.with_clip_rect(rect.shrink(t.corner * scale));
        let mut font = t.body.clone();
        font.size *= scale;
        let top = at + vec2(0., t.control * 0.5) * scale;
        if let DragContent::Items(ids, icon, symbol) = &self.kind {
            icon.paint(
                &paint,
                top + vec2(0.55 * t.control * scale, 0.),
                t.glyph * scale,
                if *symbol { t.raster } else { t.accent },
            );
            if ids.len() > 1 {
                let badge = format!("+{}", ids.len() - 1);
                let origin = rect.right_top() + vec2(-t.gap, t.control * 0.5) * scale;
                let width = t.control * scale;
                let badge_rect = Rect::from_center_size(
                    origin - vec2(width * 0.28, 0.),
                    vec2(width, t.glyph * scale),
                );
                paint.rect_filled(badge_rect, t.corner, t.tint);
                paint.text(
                    badge_rect.center(),
                    Align2::CENTER_CENTER,
                    badge,
                    font.clone(),
                    t.accent,
                );
            }
        }
        let text_width = if matches!(&self.kind, DragContent::Items(ids, _, _) if ids.len() > 1) {
            (t.side - t.control * 2.4) * scale
        } else {
            (t.side - t.control - t.gap) * scale
        };
        let mut job = egui::text::LayoutJob::simple(self.title.clone(), font, t.text, text_width);
        job.wrap.max_rows = 1;
        clipped.galley(
            top + vec2(t.control, -t.body.size * 0.55) * scale,
            clipped.layout_job(job),
            t.text,
        );
        if let Some(subtitle) = subtitle {
            clipped.text(
                at + vec2(t.gap, t.control + t.glyph * 0.15) * scale,
                Align2::LEFT_TOP,
                subtitle,
                t.small.clone(),
                t.accent,
            );
        }
    }
}

pub(super) enum Target {
    Root,
    Folder(FolderId),
    List(ListId),
    Device,
}

enum Drop {
    Add(ListId, Vec<ItemId>),
    MakeList(FolderId, Vec<ItemId>),
    Move(Collection, Option<FolderId>),
    Device(Vec<ItemId>),
}

impl Drop {
    fn choose(target: Target, card: &DragCard, browser: &Browser) -> Option<(Self, String)> {
        let items = |ids: &[ItemId]| {
            if ids.len() == 1 {
                "1 item".into()
            } else {
                format!("{} items", ids.len())
            }
        };
        match (&card.kind, target) {
            (DragContent::Items(ids, ..), Target::List(id)) => {
                let list = browser
                    .lists
                    .iter()
                    .find(|l| l.id == id && l.rule.is_none())?;
                Some((
                    Self::Add(id, ids.clone()),
                    format!("Add {} to {}", items(ids), list.name),
                ))
            }
            (DragContent::Items(ids, ..), Target::Folder(id)) => {
                let name = Collection::Folder(id).name(browser)?;
                Some((
                    Self::MakeList(id, ids.clone()),
                    format!("Create a list in {name} with {}", items(ids)),
                ))
            }
            (DragContent::Items(ids, ..), Target::Device) => Some((
                Self::Device(ids.clone()),
                format!("Send {} to device", items(ids)),
            )),
            (DragContent::Collection(source), Target::Folder(id))
                if source.can_move_to(browser, Some(id)) =>
            {
                let name = Collection::Folder(id).name(browser)?;
                Some((
                    Self::Move(*source, Some(id)),
                    format!("Move {} into {name}", source.kind()),
                ))
            }
            (DragContent::Collection(source), Target::Root)
                if source.can_move_to(browser, None) =>
            {
                Some((
                    Self::Move(*source, None),
                    format!("Move {} to Library", source.kind()),
                ))
            }
            _ => None,
        }
    }
}

struct DropAnimation {
    card: DragCard,
    from: Pos2,
    target: Rect,
    accepted: bool,
    started: f64,
}

fn reduce_motion(ctx: &egui::Context) -> bool {
    let disabled = ctx.style().animation_time == 0.;
    #[cfg(target_os = "macos")]
    let disabled = disabled
        || objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
    disabled
}

impl Desktop {
    pub(super) fn select_folder(&mut self, folder: FolderId) {
        if let Err(error) = self.open_view(View::All) {
            self.notify(error.to_string());
            return;
        }
        self.browser.folder = Some(folder);
        self.engine.view.selection.clear();
    }

    pub(super) fn create_list(&mut self, folder: Option<FolderId>, name: &str, items: &[ItemId]) {
        match self.engine.run(
            "library.new_list",
            json!({"folder":folder,"name":name,"items":items}),
        ) {
            Ok(outcome) => {
                if let Some(parent) = folder {
                    self.browser.collapsed.remove(&parent);
                }
                if let Some(id) = outcome
                    .created
                    .into_iter()
                    .next()
                    .and_then(|id| serde_json::from_value::<ListId>(Value::String(id)).ok())
                {
                    if let Err(error) = self.open_view(View::List(id)) {
                        self.notify(error.to_string());
                    }
                    self.engine.view.selection = items.to_vec();
                }
                self.notify(outcome.message);
            }
            Err(error) => self.notify(error.to_string()),
        }
    }

    fn move_collection(&mut self, source: Collection, destination: Option<FolderId>) {
        let mut args = source.args();
        let key = if matches!(source, Collection::Folder(_)) {
            "parent"
        } else {
            "folder"
        };
        args.insert(key.into(), json!(destination));
        self.run("library.move_to_folder", args.into());
        if let Some(id) = destination {
            self.browser.collapsed.remove(&id);
        }
    }

    pub(super) fn open_add_picker(&mut self) {
        let items = self.engine.view.selection.clone();
        if self.browser.view != View::Trash && !items.is_empty() {
            self.collection_ui.pending = Some(Picker {
                action: Pick::Add(items),
                search: String::new(),
                first_frame: true,
                choice: 0,
            });
        }
    }

    pub(super) fn add_list_action(&mut self, action: Add) {
        match action {
            Add::To(list, items) => {
                self.run("library.add_to_list", json!({"list":list,"items":items}))
            }
            Add::New(items) => {
                self.edit = Some((Edit::List(self.browser.folder, items), String::new()))
            }
        }
    }

    pub(super) fn selected_collection(&self) -> Option<Collection> {
        self.browser.folder.map(Collection::Folder).or({
            if let View::List(id) = self.browser.view {
                Some(Collection::List(id))
            } else {
                None
            }
        })
    }

    pub(super) fn open_move_picker(&mut self, collection: Collection) {
        self.collection_ui.pending = Some(Picker {
            action: Pick::Move(collection),
            search: String::new(),
            first_frame: true,
            choice: 0,
        });
    }

    pub(super) fn rename_collection(&mut self, collection: Collection) {
        if let Some(name) = collection.name(&self.browser) {
            self.edit = Some((Edit::RenameCollection(collection), name.into()));
        }
    }

    pub(super) fn delete_collection(&mut self, collection: Collection) {
        let mut count = 0;
        if let Collection::Folder(root) = collection {
            let mut visit = vec![root];
            let mut seen = HashSet::new();
            while let Some(parent) = visit.pop() {
                if !seen.insert(parent) {
                    continue;
                }
                count += self
                    .browser
                    .lists
                    .iter()
                    .filter(|l| l.folder == Some(parent))
                    .count();
                visit.extend(
                    self.browser
                        .folders
                        .iter()
                        .filter_map(|f| (f.parent == Some(parent)).then_some(f.id)),
                );
            }
        }
        if count > 0 {
            self.collection_ui.confirm = Some((collection, count));
        } else {
            self.run("library.delete_collection", collection.args().into());
        }
    }

    fn move_targets(&self, source: Collection) -> impl Iterator<Item = (Option<FolderId>, &str)> {
        std::iter::once((None, "Library"))
            .chain(
                self.browser
                    .folders
                    .iter()
                    .map(|folder| (Some(folder.id), folder.name.as_str())),
            )
            .filter(move |(target, _)| source.can_move_to(&self.browser, *target))
    }

    pub(super) fn collection_actions(
        &mut self,
        ui: &mut Ui,
        collection: Collection,
        focus_move: bool,
    ) {
        let mut destination = None;
        let mut search = false;
        let move_menu = ui.menu_button("Move to Folder", |ui| {
            egui::ScrollArea::vertical()
                .max_height(240.)
                .show(ui, |ui| {
                    for (id, name) in self.move_targets(collection) {
                        ui.push_id(id, |ui| {
                            if ui.button(name).clicked() {
                                destination = Some(id);
                                ui.close();
                            }
                        });
                    }
                });
            if ui.button("Choose Folder…").clicked() {
                search = true;
                ui.close();
            }
        });
        node(ui, move_menu.response.id, Role::Button, "Move to Folder");
        if focus_move {
            move_menu.response.request_focus();
        }
        if let Some(destination) = destination {
            self.move_collection(collection, destination);
            ui.close();
        } else if search {
            self.open_move_picker(collection);
            ui.close();
        }
        if ui.button("Rename").clicked() {
            self.rename_collection(collection);
            ui.close();
        }
        let label = match collection {
            Collection::List(_) => "Delete List",
            Collection::Folder(_) => "Delete Folder",
        };
        if ui.button(label).clicked() {
            self.delete_collection(collection);
            ui.close();
        }
        if let Collection::Folder(id) = collection {
            if ui.button("New List in this folder").clicked() {
                self.edit = Some((Edit::List(Some(id), vec![]), String::new()));
                ui.close();
            }
            if ui.button("New Subfolder").clicked() {
                self.edit = Some((Edit::Folder(Some(id)), String::new()));
                ui.close();
            }
        }
    }

    pub(super) fn edit_menu(&mut self, ui: &mut Ui, area: Rect, t: &Theme) {
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.spacing_mut().interact_size.y = t.control;
            ui.style_mut().override_font_id = Some(t.body.clone());
            ui.menu_button("Edit", |ui| {
                let mut action = None;
                if self.browser.view != View::Trash {
                    add_menu(
                        ui,
                        &self.browser.lists,
                        &self.engine.view.selection,
                        &mut action,
                    );
                    if let Some(action) = action {
                        self.add_list_action(action);
                        ui.close();
                    }
                }
                if let Some(collection) = self.selected_collection() {
                    self.collection_actions(ui, collection, false);
                }
                ui.separator();
                let r =
                    ui.add(egui::Button::new("Empty Trash…").shortcut_text(platform_key("⇧⌘⌫")));
                node(ui, r.id, Role::MenuItem, "Empty Trash");
                if r.clicked() {
                    self.request_empty_trash();
                    ui.close();
                }
            });
        });
    }

    /// Opens the Empty Trash confirmation, or says the Trash is already empty.
    pub(super) fn request_empty_trash(&mut self) {
        match self.engine.library().summaries(View::Trash) {
            Ok(items) if items.is_empty() => self.notify("The Trash is empty.".into()),
            Ok(items) => self.collection_ui.empty_trash = Some(items.len()),
            Err(e) => self.notify(e.to_string()),
        }
    }

    pub(super) fn collection_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(count) = self.collection_ui.empty_trash.take() {
            let mut confirm = false;
            let mut cancel = false;
            let modal = egui::Modal::new(Id::new("empty-trash")).show(ctx, |ui| {
                ui.heading("Empty the Trash?");
                let items = if count == 1 {
                    "1 item".to_owned()
                } else {
                    format!("{count} items")
                };
                ui.label(format!(
                    "This permanently deletes {items}. It can't be undone, and the undo history is cleared."
                ));
                ui.horizontal(|ui| {
                    let keep = ui.button("Cancel");
                    if keep.clicked() {
                        cancel = true;
                    }
                    if ui.memory(|m| m.focused().is_none()) {
                        keep.request_focus();
                    }
                    confirm = ui.button("Empty Trash").clicked();
                });
            });
            if confirm {
                self.run("library.empty_trash", serde_json::json!({}));
            } else if !cancel && !modal.should_close() {
                self.collection_ui.empty_trash = Some(count);
            }
        }
        if let Some((collection, count)) = self.collection_ui.confirm.take() {
            let mut confirm = false;
            let modal = egui::Modal::new(Id::new("delete-folder")).show(ctx, |ui| {
                let name = collection.name(&self.browser).unwrap_or_default();
                ui.heading(format!("Delete “{name}”?"));
                let lists = if count == 1 {
                    "1 list".into()
                } else {
                    format!("{count} lists")
                };
                ui.label(format!(
                    "This removes {lists} and all subfolders. The items stay in your library."
                ));
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        ui.close();
                    }
                    confirm = ui.button("Delete Folder").clicked();
                });
            });
            if confirm {
                self.run("library.delete_collection", collection.args().into());
            } else if !modal.should_close() {
                self.collection_ui.confirm = Some((collection, count));
            }
        }
        if let Some(mut picker) = self.collection_ui.pending.take() {
            let mut chosen = None;
            let mut new_list = false;
            let modal = egui::Modal::new(Id::new("collection-picker")).show(ctx, |ui| {
                let (title, placeholder) = match &picker.action {
                    Pick::Add(_) => ("Add to List", "Search lists"),
                    Pick::Move(_) => ("Move to Folder", "Search folders"),
                };
                ui.set_width(300.);
                ui.heading(title);
                let field =
                    ui.add(egui::TextEdit::singleline(&mut picker.search).hint_text(placeholder));
                node(ui, field.id, Role::TextInput, placeholder);
                if picker.first_frame {
                    field.request_focus();
                    picker.first_frame = false;
                }
                if field.changed() {
                    picker.choice = 0;
                }
                let matches =
                    |name: &str| name.to_lowercase().contains(&picker.search.to_lowercase());
                let choices: Vec<(Option<Collection>, String)> = match &picker.action {
                    Pick::Add(_) => self
                        .browser
                        .lists
                        .iter()
                        .filter(|l| l.rule.is_none() && matches(&l.name))
                        .map(|l| (Some(Collection::List(l.id)), l.name.clone()))
                        .collect(),
                    Pick::Move(source) => self
                        .move_targets(*source)
                        .filter(|(_, name)| matches(name))
                        .map(|(target, name)| (target.map(Collection::Folder), name.into()))
                        .collect(),
                };
                if field.has_focus() {
                    ui.memory_mut(|m| {
                        m.set_focus_lock_filter(
                            field.id,
                            egui::EventFilter {
                                vertical_arrows: true,
                                ..Default::default()
                            },
                        )
                    });
                    let arrow = ui.input(|i| {
                        i32::from(i.key_pressed(Key::ArrowDown))
                            - i32::from(i.key_pressed(Key::ArrowUp))
                    });
                    picker.choice = picker
                        .choice
                        .saturating_add_signed(arrow as isize)
                        .min(choices.len().saturating_sub(1));
                }
                if field.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) {
                    chosen = choices.get(picker.choice).map(|(choice, _)| *choice);
                }
                egui::ScrollArea::vertical()
                    .max_height(240.)
                    .show(ui, |ui| {
                        for (index, (choice, name)) in choices.iter().enumerate() {
                            let row = ui.selectable_label(index == picker.choice, name);
                            if row.clicked() {
                                chosen = Some(*choice);
                            }
                            if index == picker.choice && field.has_focus() {
                                row.scroll_to_me(None);
                            }
                        }
                    });
                ui.horizontal(|ui| {
                    if matches!(picker.action, Pick::Add(_)) {
                        new_list = ui.button("New List…").clicked();
                    }
                    if ui.button("Cancel").clicked() {
                        ui.close();
                    }
                });
            });
            match (picker.action, chosen, new_list) {
                (Pick::Add(ids), Some(Some(Collection::List(list))), _) => {
                    self.add_list_action(Add::To(list, ids))
                }
                (Pick::Add(ids), _, true) => self.add_list_action(Add::New(ids)),
                (Pick::Move(source), Some(target), _) => {
                    let target = target.and_then(|c| match c {
                        Collection::Folder(id) => Some(id),
                        _ => None,
                    });
                    self.move_collection(source, target);
                }
                (action, _, _) if !modal.should_close() => {
                    self.collection_ui.pending = Some(Picker { action, ..picker })
                }
                _ => {}
            }
        }
    }

    pub(super) fn drop_on(&mut self, ui: &mut Ui, t: &Theme, row: &Response, target: Target) {
        if let Some(animation) = &self.collection_ui.animation
            && animation.accepted
            && animation.target == row.rect
        {
            let age = ui.input(|i| i.time) - animation.started;
            let pulse = (1. - ((age - 0.15) / 0.15).abs()).clamp(0., 1.);
            ui.painter().rect_filled(
                row.rect,
                t.corner,
                t.accent.linear_multiply(pulse as f32 * 0.2),
            );
        }
        let Some(card) = row.dnd_hover_payload::<DragCard>() else {
            return;
        };
        let Some((action, label)) = Drop::choose(target, &card, &self.browser) else {
            return;
        };
        ui.painter().rect_stroke(
            row.rect,
            t.corner,
            Stroke::new(t.bold, t.accent),
            StrokeKind::Inside,
        );
        if row.dnd_release_payload::<DragCard>().is_none() {
            if let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) {
                if reduce_motion(ui.ctx()) {
                    row.clone().on_hover_text(label);
                } else {
                    card.paint(ui.ctx(), t, pointer, Some(&label), 1.);
                }
                ui.ctx()
                    .data_mut(|d| d.insert_temp(Id::new("drag target label"), true));
            }
            return;
        }
        self.animate_drag(ui.ctx(), card.as_ref(), row.rect, true);
        match action {
            Drop::Add(list, ids) => self.add_list_action(Add::To(list, ids)),
            Drop::MakeList(folder, ids) => {
                self.edit = Some((Edit::List(Some(folder), ids), "New List".into()))
            }
            Drop::Move(source, destination) => self.move_collection(source, destination),
            Drop::Device(ids) => self.open_device(true, ids),
        }
    }

    fn animate_drag(&mut self, ctx: &egui::Context, card: &DragCard, target: Rect, accepted: bool) {
        if !reduce_motion(ctx)
            && let Some(from) = ctx.input(|i| i.pointer.interact_pos())
        {
            self.collection_ui.animation = Some(DropAnimation {
                card: card.clone(),
                from,
                target,
                accepted,
                started: ctx.input(|i| i.time),
            });
        }
    }

    pub(super) fn paint_drag(&mut self, ctx: &egui::Context, t: &Theme) {
        if let Some(card) = egui::DragAndDrop::payload::<DragCard>(ctx) {
            let had_target = ctx
                .data_mut(|d| d.remove_temp::<bool>(Id::new("drag target label")))
                .unwrap_or_default();
            if ctx.input(|i| i.pointer.any_released()) {
                self.animate_drag(ctx, &card, card.source, false);
            } else if !had_target && let Some(pointer) = ctx.input(|i| i.pointer.interact_pos()) {
                card.paint(ctx, t, pointer, None, 1.);
            }
        }
        let Some(animation) = &self.collection_ui.animation else {
            return;
        };
        let age = ctx.input(|i| i.time) - animation.started;
        if age >= 0.3 {
            self.collection_ui.animation = None;
            return;
        }
        if age < 0.15 {
            let fraction = 1. - (1. - (age / 0.15) as f32).powi(3);
            let end = if animation.accepted {
                animation.target.center()
            } else {
                animation.target.min
            };
            let pos = animation.from.lerp(end, fraction);
            let scale = if animation.accepted {
                (1. - fraction).max(0.05)
            } else {
                1.
            };
            animation.card.paint(ctx, t, pos, None, scale);
        }
        ctx.request_repaint();
    }
}
