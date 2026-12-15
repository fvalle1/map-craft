use crate::{Desktop, icons, overlay::Overlay};
use engine::Engine;
use geo::Coord;
use library::{Folder, FolderId, Geometry, Item, ItemId, Kind, List, ListId, View};
use serde_json::json;
use std::collections::{HashMap, HashSet};

pub(super) struct Record {
    pub item: Item,
    pub symbol: Option<&'static icons::Symbol>,
    pub distance: Option<f64>,
    pub ascent: Option<f64>,
}

impl Record {
    fn new(item: Item) -> Self {
        let length = |line: &[Coord]| {
            line.iter()
                .zip(line.iter().skip(1))
                .map(|(a, b)| a.distance(*b))
                .sum::<f64>()
        };
        let (distance, ascent) = match &item.geometry {
            Geometry::Waypoint { .. } => (None, None),
            Geometry::Route { path, .. } => ((!path.is_empty()).then(|| length(path)), None),
            Geometry::Track { segments } => {
                let mut gain = None;
                for line in segments {
                    for (a, b) in line.elevation.iter().zip(line.elevation.iter().skip(1)) {
                        if let (Some(a), Some(b)) = (a, b) {
                            *gain.get_or_insert(0.) += (b - a).max(0.);
                        }
                    }
                }
                (Some(segments.iter().map(|s| length(&s.points)).sum()), gain)
            }
        };
        Self {
            symbol: (item.kind() == Kind::Waypoint).then(|| icons::symbol(item.symbol.as_deref())),
            item,
            distance,
            ascent,
        }
    }

    pub fn details(&self) -> String {
        let mut text = format!("{} · {}", self.item.name, self.item.kind().as_str());
        if let Some(symbol) = self.symbol {
            text.push_str(" · ");
            text.push_str(symbol.name);
        }
        if let Some(d) = self.distance {
            text.push_str(&format!(" · {:.2} km", d / 1000.));
        }
        if let Some(a) = self.ascent {
            text.push_str(&format!(" · +{a:.0} m"));
        }
        if self.item.kind() == Kind::Route && self.distance.is_none() {
            text.push_str(" · Unrouted");
        }
        text
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sort {
    Position,
    Name,
    Kind,
    Date,
    Distance,
    Ascent,
}

pub(super) struct Browser {
    pub view: View,
    pub folder: Option<FolderId>,
    pub folders: Vec<Folder>,
    pub lists: Vec<List>,
    pub list_counts: HashMap<ListId, i64>,
    pub collapsed: HashSet<FolderId>,
    pub rows: Vec<Record>,
    pub sort: Sort,
    pub descending: bool,
    pub anchor: Option<ItemId>,
    pub reveal: Option<ItemId>,
    pub overlay: Overlay,
    pub focused_row: Option<eframe::egui::Id>,
    pub prefix: String,
    pub last_input: f64,
}

impl Browser {
    pub fn new(engine: &Engine) -> Result<Self, library::Error> {
        let mut browser = Self {
            view: View::All,
            folder: None,
            folders: vec![],
            lists: vec![],
            list_counts: HashMap::new(),
            collapsed: HashSet::new(),
            rows: vec![],
            sort: Sort::Position,
            descending: false,
            anchor: None,
            reveal: None,
            overlay: Overlay::default(),
            focused_row: None,
            prefix: String::new(),
            last_input: 0.,
        };
        browser.load(engine, View::All)?;
        Ok(browser)
    }

    fn load(&mut self, engine: &Engine, mut view: View) -> Result<(), library::Error> {
        let db = engine.library();
        let folders = db.folders()?;
        let lists = db.lists()?;
        if let View::List(id) = view
            && !lists.iter().any(|l| l.id == id)
        {
            view = View::All;
        }
        let rows = db
            .summaries(view)?
            .into_iter()
            .map(|s| db.get_item(s.id).map(Record::new))
            .collect::<Result<Vec<_>, _>>()?;
        self.list_counts = db.list_member_counts()?.into_iter().collect();
        self.view = view;
        self.folders = folders;
        self.lists = lists;
        self.rows = rows;
        self.order();
        Ok(())
    }

    pub fn order(&mut self) {
        self.rows.sort_by(|a, b| {
            let cmp = match self.sort {
                Sort::Position => std::cmp::Ordering::Equal,
                Sort::Name => a.item.name.to_lowercase().cmp(&b.item.name.to_lowercase()),
                Sort::Date => a.item.created_at.cmp(&b.item.created_at),
                Sort::Kind => a.item.kind().as_str().cmp(b.item.kind().as_str()),
                Sort::Distance => a
                    .distance
                    .partial_cmp(&b.distance)
                    .unwrap_or(std::cmp::Ordering::Equal),
                Sort::Ascent => a
                    .ascent
                    .partial_cmp(&b.ascent)
                    .unwrap_or(std::cmp::Ordering::Equal),
            };
            if self.descending { cmp.reverse() } else { cmp }
        });
        self.overlay.invalidate();
    }

    pub fn plain(&self) -> Option<ListId> {
        if let View::List(id) = self.view
            && self.lists.iter().any(|l| l.id == id && l.rule.is_none())
        {
            Some(id)
        } else {
            None
        }
    }

    pub fn row(&self, id: ItemId) -> Option<&Record> {
        self.rows.iter().find(|r| r.item.id == id)
    }
}

impl Desktop {
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn open_view(&mut self, view: View) -> Result<(), library::Error> {
        self.browser.load(&self.engine, view)?;
        self.browser.folder = None;
        self.inspector = Default::default();
        self.engine
            .view
            .selection
            .retain(|id| self.browser.row(*id).is_some());
        if self
            .browser
            .anchor
            .is_some_and(|id| self.browser.row(id).is_none())
        {
            self.browser.anchor = None;
        }
        Ok(())
    }

    pub(super) fn select(&mut self, id: ItemId, add: bool, range: bool) {
        let selected = &mut self.engine.view.selection;
        let index = |i| self.browser.rows.iter().position(|r| r.item.id == i);
        if range
            && let Some(a) = self.browser.anchor.and_then(index)
            && let Some(b) = index(id)
        {
            if !add {
                selected.clear();
            }
            for row in self
                .browser
                .rows
                .iter()
                .skip(a.min(b))
                .take(a.abs_diff(b) + 1)
            {
                if !selected.contains(&row.item.id) {
                    selected.push(row.item.id);
                }
            }
        } else {
            if !add {
                selected.clear();
            }
            if selected.contains(&id) {
                selected.retain(|i| *i != id)
            } else {
                selected.push(id)
            }
            self.browser.anchor = Some(id);
        }
    }

    pub(super) fn refresh(&mut self) {
        let folder = self.browser.folder;
        if let Err(e) = self.open_view(self.browser.view) {
            self.browser.rows.clear();
            self.browser.overlay.invalidate();
            self.engine.view.selection.clear();
            self.notify(format!("Could not refresh library. {e}"));
        } else {
            self.browser.folder =
                folder.filter(|id| self.browser.folders.iter().any(|f| f.id == *id));
        }
    }

    pub(super) fn run(&mut self, id: &str, args: serde_json::Value) {
        match self.engine.run(id, args) {
            Ok(outcome) => {
                self.notify(outcome.message);
                self.refresh();
            }
            Err(e) => self.notify(e.to_string()),
        }
    }

    pub(super) fn delete_selection(&mut self, whole: bool) {
        if self.engine.view.selection.is_empty() || self.browser.view == View::Trash {
            return;
        }
        if !whole && let Some(list) = self.browser.plain() {
            self.run(
                "library.remove_from_list",
                json!({"list":list,"items":self.engine.view.selection}),
            );
        } else {
            self.run(
                "library.delete",
                json!({"items":self.engine.view.selection}),
            );
        }
    }
}
