//! The commands implemented so far. Each one is undoable and can run again after undo.

use crate::{Command, Error, Outcome};
use library::{Folder, FolderId, Item, ItemId, Library, List, ListId, Membership};
use serde::Deserialize;

fn outcome(message: impl Into<String>) -> Outcome {
    Outcome {
        message: message.into(),
        created: Vec::new(),
    }
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

// ---- library.new_list ------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewList {
    pub name: String,
    #[serde(default)]
    pub folder: Option<FolderId>,
    #[serde(default)]
    items: Vec<ItemId>,
    #[serde(skip)]
    created: Option<List>,
}

impl Command for NewList {
    fn id(&self) -> &'static str {
        "library.new_list"
    }
    fn apply(&mut self, lib: &Library, _now: i64) -> Result<Outcome, Error> {
        let list = match &self.created {
            Some(l) => {
                lib.put_list(l)?;
                l.clone()
            }
            None => {
                if self.name.trim().is_empty() {
                    return Err(Error::BadArgs {
                        id: self.id().into(),
                        reason: "a list needs a name".into(),
                    });
                }
                let l = lib.new_list(self.name.trim(), self.folder, None)?;
                self.created = Some(l.clone());
                l
            }
        };
        if !self.items.is_empty() {
            lib.add_to_list(list.id, &self.items)?;
        }
        Ok(Outcome {
            message: format!("Created list \u{201c}{}\u{201d}", list.name),
            created: vec![list.id.0.to_string()],
        })
    }
    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        if let Some(l) = &self.created {
            lib.delete_list(l.id)?;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewSmartList {
    name: String,
    folder: Option<FolderId>,
    rule: library::Rule,
    #[serde(skip)]
    created: Option<List>,
}

impl Command for NewSmartList {
    fn id(&self) -> &'static str {
        "library.new_smart_list"
    }

    fn apply(&mut self, lib: &Library, _now: i64) -> Result<Outcome, Error> {
        let name = self.name.trim();
        if name.is_empty() || self.rule.all.is_empty() {
            return Err(Error::BadArgs {
                id: self.id().into(),
                reason: "Enter a list name and at least one filter".into(),
            });
        }
        let id = if let Some(list) = &self.created {
            lib.put_list(list)?;
            list.id
        } else {
            let list = lib.new_list(name, self.folder, Some(self.rule.clone()))?;
            let id = list.id;
            self.created = Some(list);
            id
        };
        Ok(Outcome {
            message: format!("Created smart list “{name}”"),
            created: vec![id.0.to_string()],
        })
    }

    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        if let Some(list) = &self.created {
            lib.delete_list(list.id)?;
        }
        Ok(())
    }
}

// ---- library.new_folder ----------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewFolder {
    pub name: String,
    #[serde(default)]
    pub parent: Option<FolderId>,
    #[serde(skip)]
    created: Option<Folder>,
}

impl Command for NewFolder {
    fn id(&self) -> &'static str {
        "library.new_folder"
    }
    fn apply(&mut self, lib: &Library, _now: i64) -> Result<Outcome, Error> {
        let folder = match &self.created {
            Some(f) => {
                lib.put_folder(f)?;
                f.clone()
            }
            None => {
                if self.name.trim().is_empty() {
                    return Err(Error::BadArgs {
                        id: self.id().into(),
                        reason: "a folder needs a name".into(),
                    });
                }
                let f = lib.new_folder(self.name.trim(), self.parent)?;
                self.created = Some(f.clone());
                f
            }
        };
        Ok(Outcome {
            message: format!("Created folder \u{201c}{}\u{201d}", folder.name),
            created: vec![folder.id.0.to_string()],
        })
    }
    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        if let Some(f) = &self.created {
            lib.delete_folder(f.id)?;
        }
        Ok(())
    }
}

// ---- library.delete (move to Trash) ----------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delete {
    pub items: Vec<ItemId>,
    /// Only the items that were live when applied, so undo restores exactly those.
    #[serde(skip)]
    moved: Vec<ItemId>,
}

impl Command for Delete {
    fn id(&self) -> &'static str {
        "library.delete"
    }
    fn apply(&mut self, lib: &Library, now: i64) -> Result<Outcome, Error> {
        let mut moved = Vec::new();
        for &id in &self.items {
            if lib.get_item(id)?.trashed_at.is_none() {
                moved.push(id);
            }
        }
        lib.trash(&moved, now)?;
        let n = moved.len();
        self.moved = moved;
        Ok(outcome(format!("Moved {} to the Trash", plural(n, "item"))))
    }
    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        lib.restore(&self.moved)?;
        Ok(())
    }
}

// ---- item.route_to_track -----------------------------------------------------------------

/// A track made from a route, with the lists it joins.
type Made = Vec<(Item, Vec<ListId>)>;

/// Makes a track from each selected route, following its calculated line, or
/// straight lines between its stops when it has not been calculated. The route
/// stays; the track joins the same lists. With `dem`, points get heights.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteToTrack {
    pub items: Vec<ItemId>,
    #[serde(default)]
    pub dem: Option<std::path::PathBuf>,
    /// What apply created, kept so redo restores the same tracks.
    #[serde(skip)]
    made: Made,
    #[serde(skip)]
    message: String,
}

impl RouteToTrack {
    fn convert(&self, lib: &Library, now: i64) -> Result<(Made, String), Error> {
        let terrain = match &self.dem {
            Some(path) => Some(
                dem::Dem::open(path)
                    .map_err(|e| Error::Task(format!("Elevation data could not be opened: {e}")))?,
            ),
            None => None,
        };
        let (mut made, mut straight, mut skipped) = (Vec::new(), 0, 0);
        for &id in &self.items {
            let route = lib.get_item(id)?;
            let library::Geometry::Route { points, path } = &route.geometry else {
                skipped += 1;
                continue;
            };
            let mut line: Vec<geo::Coord> = if path.len() >= 2 {
                path.clone()
            } else {
                straight += 1;
                points.iter().map(|p| p.at).collect()
            };
            line.dedup();
            if line.len() < 2 {
                skipped += 1;
                continue;
            }
            let mut elevation: Vec<Option<f64>> = match &terrain {
                Some(d) => line
                    .iter()
                    .map(|c| geo::ElevationSource::elevation_m(d, *c))
                    .collect(),
                None => Vec::new(),
            };
            if elevation.iter().all(Option::is_none) {
                elevation.clear();
            }
            let mut track = Item::new(
                route.name.clone(),
                library::Geometry::Track {
                    segments: vec![library::Segment {
                        points: line,
                        elevation,
                        times: Vec::new(),
                    }],
                },
                now,
            );
            track.notes = route.notes.clone();
            track.color = route.color;
            track.activity = route.activity.clone();
            track.extra = serde_json::json!({"converted_from_route": id.0.to_string()});
            let lists = lib.memberships(id)?.into_iter().map(|m| m.list).collect();
            made.push((track, lists));
        }
        let mut message = format!("Made {} from routes", plural(made.len(), "track"));
        if straight > 0 {
            message.push_str(&format!(
                " · {} not calculated, so the track joins its stops with straight lines",
                plural(straight, "route")
            ));
        }
        if terrain.is_some() && made.iter().any(|(t, _)| matches!(&t.geometry,
            library::Geometry::Track { segments } if segments.iter().all(|s| s.elevation.is_empty())))
        {
            message.push_str(" · no elevation data for part of it");
        }
        if skipped > 0 {
            message.push_str(&format!(
                " · {} skipped (not a route, or fewer than two points)",
                plural(skipped, "item")
            ));
        }
        Ok((made, message))
    }
}

impl Command for RouteToTrack {
    fn id(&self) -> &'static str {
        "item.route_to_track"
    }
    fn changed(&self) -> bool {
        !self.made.is_empty()
    }
    fn apply(&mut self, lib: &Library, now: i64) -> Result<Outcome, Error> {
        if self.made.is_empty() {
            let (made, message) = self.convert(lib, now)?;
            if made.is_empty() {
                return Ok(outcome("Select one or more routes to make tracks from"));
            }
            self.made = made;
            self.message = message;
        }
        for (track, lists) in &self.made {
            lib.put_item(track)?;
            for list in lists {
                lib.add_to_list(*list, &[track.id])?;
            }
        }
        Ok(Outcome {
            message: self.message.clone(),
            created: self.made.iter().map(|(t, _)| t.id.0.to_string()).collect(),
        })
    }
    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        for (track, _) in &self.made {
            lib.delete_item(track.id)?;
        }
        Ok(())
    }
}

// ---- library.empty_trash (permanent) ----------------------------------------------------

/// Permanently deletes everything in the Trash. Not undoable: it clears the undo history.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct EmptyTrash {
    #[serde(skip)]
    deleted: usize,
}

impl Command for EmptyTrash {
    fn id(&self) -> &'static str {
        "library.empty_trash"
    }
    fn changed(&self) -> bool {
        self.deleted > 0
    }
    fn irreversible(&self) -> bool {
        true
    }
    fn apply(&mut self, lib: &Library, _now: i64) -> Result<Outcome, Error> {
        self.deleted = lib.empty_trash()?;
        Ok(outcome(if self.deleted == 0 {
            "The Trash was already empty".into()
        } else {
            format!("Permanently deleted {}", plural(self.deleted, "item"))
        }))
    }
    fn undo(&mut self, _lib: &Library) -> Result<(), Error> {
        // Never reached: irreversible commands are not kept on the undo stack.
        Ok(())
    }
}

// ---- library.add_to_list / library.remove_from_list --------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddToList {
    pub list: ListId,
    pub items: Vec<ItemId>,
    #[serde(skip)]
    added: Vec<ItemId>,
}

impl Command for AddToList {
    fn id(&self) -> &'static str {
        "library.add_to_list"
    }
    fn apply(&mut self, lib: &Library, _now: i64) -> Result<Outcome, Error> {
        let mut added = Vec::new();
        for &id in &self.items {
            lib.get_item(id)?;
            if !lib.memberships(id)?.iter().any(|m| m.list == self.list) {
                added.push(id);
            }
        }
        lib.add_to_list(self.list, &added)?;
        let n = added.len();
        self.added = added;
        Ok(outcome(format!("Added {} to the list", plural(n, "item"))))
    }
    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        lib.remove_from_list(self.list, &self.added)?;
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoveFromList {
    pub list: ListId,
    pub items: Vec<ItemId>,
    #[serde(skip)]
    removed: Vec<(ItemId, Membership)>,
}

impl Command for RemoveFromList {
    fn id(&self) -> &'static str {
        "library.remove_from_list"
    }
    fn apply(&mut self, lib: &Library, _now: i64) -> Result<Outcome, Error> {
        let mut removed = Vec::new();
        for &id in &self.items {
            if let Some(m) = lib
                .memberships(id)?
                .into_iter()
                .find(|m| m.list == self.list)
            {
                removed.push((id, m));
            }
        }
        let ids: Vec<ItemId> = removed.iter().map(|(id, _)| *id).collect();
        lib.remove_from_list(self.list, &ids)?;
        self.removed = removed;
        Ok(outcome(format!(
            "Removed {} from the list",
            plural(ids.len(), "item")
        )))
    }
    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        for (id, m) in &self.removed {
            lib.set_membership(*id, *m)?;
        }
        Ok(())
    }
}

// ---- item.rename -----------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rename {
    pub item: ItemId,
    pub name: String,
    #[serde(skip)]
    before: Option<Item>,
}

impl Command for Rename {
    fn id(&self) -> &'static str {
        "item.rename"
    }
    fn apply(&mut self, lib: &Library, now: i64) -> Result<Outcome, Error> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(Error::BadArgs {
                id: self.id().into(),
                reason: "the name cannot be empty".into(),
            });
        }
        let mut item = lib.get_item(self.item)?;
        if self.before.is_none() {
            self.before = Some(item.clone());
        }
        item.name = name.to_owned();
        item.modified_at = now;
        lib.put_item(&item)?;
        Ok(outcome(format!("Renamed to \u{201c}{name}\u{201d}")))
    }
    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        if let Some(before) = &self.before {
            lib.put_item(before)?;
        }
        Ok(())
    }
}

// ---- library.put_items (used by imports and background tasks) --------------------------

/// Adds new items, optionally into a list, recording where each came from.
/// This is what an import produces, applied as one undoable step.
pub struct PutItems {
    pub items: Vec<Item>,
    pub list: Option<ListId>,
    /// (source, key) per item, for idempotent re-imports; empty if not an import.
    pub provenance: Vec<(String, String)>,
}

impl Command for PutItems {
    fn id(&self) -> &'static str {
        "library.put_items"
    }
    fn apply(&mut self, lib: &Library, now: i64) -> Result<Outcome, Error> {
        for (i, item) in self.items.iter().enumerate() {
            lib.put_item(item)?;
            if let Some((source, key)) = self.provenance.get(i) {
                lib.record_import(source, key, item.id, now)?;
            }
        }
        if let Some(list) = self.list {
            let ids: Vec<ItemId> = self.items.iter().map(|i| i.id).collect();
            lib.add_to_list(list, &ids)?;
        }
        Ok(Outcome {
            message: format!("Added {}", plural(self.items.len(), "item")),
            created: self.items.iter().map(|i| i.id.0.to_string()).collect(),
        })
    }
    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        for item in &self.items {
            lib.delete_item(item.id)?; // cascades to geometry, memberships and provenance
        }
        Ok(())
    }
}
