//! Mapping what was read onto MapCraft's library: items, folders and lists.

use crate::gfi::ListKind;
use crate::{Issue, ItemType, LegacyData, Severity};
use library::{
    Folder, FolderId, Geometry, Item, ItemId, Library, List, ListId, RoutePoint, Segment,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// The provenance source name recorded for every imported item.
pub const SOURCE: &str = "legacy-library";

const UNLISTED: &str = "Unlisted (imported)";
const UNLISTED_NOTE: &str = "Items that were in no list in the BaseCamp library.";
const SMART_NOTE: &str = "A smart list in BaseCamp. It was imported as a plain list of the \
     items it held at import time; its rule was not imported, because MapCraft's smart-list \
     rules work differently.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub waypoints: usize,
    pub routes: usize,
    pub tracks: usize,
}

impl Counts {
    pub fn total(&self) -> usize {
        self.waypoints + self.routes + self.tracks
    }
    fn add(&mut self, ty: ItemType) {
        match ty {
            ItemType::Waypoint => self.waypoints += 1,
            ItemType::Route => self.routes += 1,
            ItemType::Track => self.tracks += 1,
        }
    }
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

impl std::fmt::Display for Counts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}, {}, {}",
            plural(self.waypoints, "waypoint"),
            plural(self.routes, "route"),
            plural(self.tracks, "track")
        )
    }
}

/// An import, ready to write. Holds every id it will create, so applying it again after an
/// undo (redo) recreates exactly the same objects.
#[derive(Clone, Debug, Default)]
pub struct Prepared {
    /// Parents before children; the first one, if any, is the new top folder.
    pub folders: Vec<Folder>,
    pub lists: Vec<List>,
    pub items: Vec<Item>,
    /// Provenance key of each item in `items`.
    pub keys: Vec<String>,
    pub members: Vec<(ListId, Vec<ItemId>)>,
    /// Items this import adds.
    pub new: Counts,
    /// Items an earlier import already brought over; they are not added again.
    pub already: Counts,
    /// Problems found while mapping (e.g. list entries that match no item).
    pub issues: Vec<Issue>,
}

impl Prepared {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Writes everything. Run it inside one transaction (the engine does).
    pub fn apply(&self, lib: &Library, now_ms: i64) -> Result<(), library::Error> {
        for f in &self.folders {
            lib.put_folder(f)?;
        }
        for l in &self.lists {
            lib.put_list(l)?;
        }
        for (item, key) in self.items.iter().zip(&self.keys) {
            lib.put_item(item)?;
            lib.record_import(SOURCE, key, item.id, now_ms)?;
        }
        for (list, ids) in &self.members {
            lib.add_to_list(*list, ids)?;
        }
        Ok(())
    }

    /// Removes everything [`Prepared::apply`] wrote.
    pub fn undo(&self, lib: &Library) -> Result<(), library::Error> {
        for item in &self.items {
            lib.delete_item(item.id)?; // also drops its memberships and provenance
        }
        for l in &self.lists {
            lib.delete_list(l.id)?;
        }
        for f in self.folders.iter().rev() {
            lib.delete_folder(f.id)?;
        }
        Ok(())
    }

    /// One line for the status bar and the CLI.
    pub fn summary(&self) -> String {
        let top = self
            .folders
            .first()
            .map(|f| format!(" into \u{201c}{}\u{201d}", f.name))
            .unwrap_or_default();
        if self.is_empty() {
            format!(
                "Nothing new to import: {} already imported",
                plural(self.already.total(), "item")
            )
        } else {
            format!(
                "Imported {}{top} ({} new, {} already imported)",
                self.new,
                self.new.total(),
                self.already.total()
            )
        }
    }
}

fn ms(secs: Option<i64>, fallback: i64) -> i64 {
    secs.and_then(|s| s.checked_mul(1000)).unwrap_or(fallback)
}

fn legacy_extra(fields: serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "legacy": fields })
}

/// Segment.times is dense. Keep mixed segments in item metadata by
/// zero-based segment index with a null for each missing point time.
fn segment_times(
    seconds: &[Option<i64>],
    index: usize,
    partial_times: &mut serde_json::Map<String, serde_json::Value>,
) -> Vec<i64> {
    let millis = seconds.iter().map(|t| t.and_then(|t| t.checked_mul(1000)));
    if let Some(times) = millis.clone().collect::<Option<Vec<_>>>() {
        return times;
    }
    if millis.clone().any(|time| time.is_some()) {
        partial_times.insert(index.to_string(), millis.collect());
    }
    Vec::new()
}

/// Preview filters earlier imports. The engine needs every candidate, including its geometry.
fn add(
    previous: Option<&Library>,
    out: &mut Prepared,
    ty: ItemType,
    key: &str,
    make: &dyn Fn() -> Item,
) -> Result<ItemId, library::Error> {
    if let Some(lib) = previous
        && let Some(id) = lib.imported_item(SOURCE, key)?
    {
        out.already.add(ty);
        return Ok(id);
    }
    let item = make();
    let id = item.id;
    out.items.push(item);
    out.keys.push(key.to_owned());
    out.new.add(ty);
    Ok(id)
}

/// Maps `data` onto library objects, skipping items an earlier import already added.
/// Reads `lib` but does not change it.
pub fn prepare(data: &LegacyData, lib: &Library, now_ms: i64) -> Result<Prepared, library::Error> {
    map_data(data, lib, now_ms, Some(lib))
}

/// Map all records, including previous imports, without writing to the destination.
/// Memberships refer to the provisional IDs until duplicate choices are resolved.
pub fn candidates(
    data: &LegacyData,
    lib: &Library,
    now_ms: i64,
) -> Result<Prepared, library::Error> {
    map_data(data, lib, now_ms, None)
}

fn map_data(
    data: &LegacyData,
    lib: &Library,
    now_ms: i64,
    previous: Option<&Library>,
) -> Result<Prepared, library::Error> {
    let mut out = Prepared::default();
    // (type, name) → library ids, for list membership. Names are all the file has.
    let mut by_name: HashMap<(ItemType, &str), Vec<ItemId>> = HashMap::new();
    let mut all_ids: Vec<ItemId> = Vec::new();
    for w in &data.waypoints {
        let make = || {
            let mut item = Item::new(
                w.name.clone(),
                Geometry::Waypoint {
                    at: w.at,
                    elevation: w.elevation,
                },
                ms(w.created, now_ms),
            );
            item.notes = w.comment.clone();
            let mut fields = serde_json::json!({ "class": w.class });
            if let Some(details) = w.after_proximity {
                if let Some(words) = details.words {
                    fields["after_proximity"] = serde_json::json!(words);
                }
                fields["symbol_code"] = details.symbol_code.into();
                item.symbol = crate::fields::symbol(details.symbol_code).map(str::to_owned);
            }
            item.extra = legacy_extra(fields);
            item
        };
        let id = add(previous, &mut out, ItemType::Waypoint, &w.key, &make)?;
        let name = w.name.as_str();
        by_name
            .entry((ItemType::Waypoint, name))
            .or_default()
            .push(id);
        all_ids.push(id);
    }
    for r in &data.routes {
        let make = || {
            let mut item = Item::new(
                r.name.clone(),
                Geometry::Route {
                    points: r
                        .points
                        .iter()
                        // Decided with the user: every imported route point is a via point.
                        .map(|p| RoutePoint {
                            at: p.at,
                            shaping: false,
                        })
                        .collect(),
                    path: r.path.clone(),
                },
                now_ms,
            );
            if let Some(code) = r.activity_code {
                item.extra = legacy_extra(serde_json::json!({ "activity_code": code }));
                item.activity = crate::fields::activity(code).map(str::to_owned);
            }
            item
        };
        let id = add(previous, &mut out, ItemType::Route, &r.key, &make)?;
        let name = r.name.as_str();
        by_name.entry((ItemType::Route, name)).or_default().push(id);
        all_ids.push(id);
    }
    for t in &data.tracks {
        let make = || {
            let mut partial_times = serde_json::Map::new();
            let segments = t
                .segments
                .iter()
                .enumerate()
                .map(|(index, s)| Segment {
                    points: s.points.clone(),
                    elevation: s.elevation.clone(),
                    times: segment_times(&s.times, index, &mut partial_times),
                })
                .collect();
            let first_time = t
                .segments
                .iter()
                .flat_map(|s| s.times.iter().flatten())
                .next()
                .copied();
            let mut item = Item::new(
                t.name.clone(),
                Geometry::Track { segments },
                ms(t.created.or(first_time), now_ms),
            );
            if let Some(index) = t.color_index {
                item.extra = legacy_extra(serde_json::json!({ "color_index": index }));
                item.color = crate::fields::color(index);
            }
            if !partial_times.is_empty() {
                item.extra["partial_times"] = partial_times.into();
            }
            item
        };
        let id = add(previous, &mut out, ItemType::Track, &t.key, &make)?;
        let name = t.name.as_str();
        by_name.entry((ItemType::Track, name)).or_default().push(id);
        all_ids.push(id);
    }

    if out.is_empty() {
        return Ok(out);
    }

    // ---- folders ----
    let date = chrono::DateTime::from_timestamp_millis(now_ms)
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default();
    let top_position = lib
        .folders()?
        .iter()
        .filter(|f| f.parent.is_none())
        .map(|f| f.position + 1)
        .max()
        .unwrap_or(0);
    let top = Folder {
        id: FolderId::new(),
        parent: None,
        name: format!("Imported from BaseCamp ({date})"),
        position: top_position,
    };
    let top_id = top.id;
    out.folders.push(top);
    let mut folder_of: HashMap<i32, FolderId> = HashMap::new();
    folder_of.insert(-1, top_id);
    let mut next_pos: HashMap<FolderId, i64> = HashMap::new();
    let mut pending: Vec<&crate::gfi::Folder> =
        data.folders.iter().filter(|f| f.id != -1).collect();
    while !pending.is_empty() {
        let before = pending.len();
        pending.retain(|f| {
            let parent = match f.parent {
                Some(p) => match folder_of.get(&p) {
                    Some(&p) => p,
                    None => return true, // parent not placed yet
                },
                None => top_id,
            };
            if folder_of.contains_key(&f.id) {
                return false; // duplicate id: keep the first
            }
            let pos = next_pos.entry(parent).or_insert(0);
            let folder = Folder {
                id: FolderId::new(),
                parent: Some(parent),
                name: f.name.clone(),
                position: *pos,
            };
            *pos += 1;
            folder_of.insert(f.id, folder.id);
            out.folders.push(folder);
            false
        });
        if pending.len() == before {
            // The rest have missing parents or form a cycle: place them at the top.
            for f in pending.drain(..) {
                out.issues.push(Issue {
                    severity: Severity::Partial,
                    subject: format!("folder \u{201c}{}\u{201d}", f.name),
                    reason: "its parent folder could not be found; it was placed at the top".into(),
                });
                if folder_of.contains_key(&f.id) {
                    continue;
                }
                let pos = next_pos.entry(top_id).or_insert(0);
                let folder = Folder {
                    id: FolderId::new(),
                    parent: Some(top_id),
                    name: f.name.clone(),
                    position: *pos,
                };
                *pos += 1;
                folder_of.insert(f.id, folder.id);
                out.folders.push(folder);
            }
        }
    }

    // ---- lists ----
    let mut list_pos: HashMap<FolderId, i64> = HashMap::new();
    let mut new_list = |out: &mut Prepared, folder: FolderId, name: String, note: &str| {
        let pos = list_pos.entry(folder).or_insert(0);
        let list = List {
            id: ListId::new(),
            folder: Some(folder),
            name,
            position: *pos,
            rule: None,
            note: note.to_owned(),
        };
        *pos += 1;
        let id = list.id;
        out.lists.push(list);
        id
    };
    let mut listed: HashSet<ItemId> = HashSet::new();
    let mut unlisted: Option<(ListId, Vec<ItemId>)> = None;
    for l in &data.lists {
        let folder = match l.folder {
            Some(f) => match folder_of.get(&f) {
                Some(&id) => id,
                None => {
                    out.issues.push(Issue {
                        severity: Severity::Partial,
                        subject: format!("list \u{201c}{}\u{201d}", l.name),
                        reason: "its folder could not be found; it was placed at the top".into(),
                    });
                    top_id
                }
            },
            None => top_id,
        };
        let (name, note) = match l.kind {
            ListKind::Unlisted => (UNLISTED.to_owned(), UNLISTED_NOTE),
            ListKind::Smart => (l.name.clone(), SMART_NOTE),
            ListKind::Plain | ListKind::Other(_) => (l.name.clone(), ""),
        };
        let id = new_list(&mut out, folder, name, note);
        let mut ids: Vec<ItemId> = Vec::new();
        for (ty, member) in &l.members {
            match by_name.get(&(*ty, member.as_str())).map(Vec::as_slice) {
                Some([one]) => {
                    if !ids.contains(one) {
                        ids.push(*one);
                    }
                }
                Some(many) if many.len() > 1 => out.issues.push(Issue {
                    severity: Severity::Partial,
                    subject: format!("list \u{201c}{}\u{201d}", l.name),
                    reason: format!(
                        "{} {}s are named \u{201c}{member}\u{201d}, so which one belongs to \
                         the list is unknown; none was added to it",
                        many.len(),
                        ty.as_str()
                    ),
                }),
                _ => out.issues.push(Issue {
                    severity: Severity::Partial,
                    subject: format!("list \u{201c}{}\u{201d}", l.name),
                    reason: format!(
                        "its {} \u{201c}{member}\u{201d} was not found among the items read",
                        ty.as_str()
                    ),
                }),
            }
        }
        listed.extend(ids.iter().copied());
        if l.kind == ListKind::Unlisted && unlisted.is_none() {
            unlisted = Some((id, ids));
        } else {
            out.members.push((id, ids));
        }
    }
    // Items in no list at all (the app shows them nowhere but "All") join "Unlisted".
    let loose: Vec<ItemId> = all_ids
        .iter()
        .filter(|id| !listed.contains(id))
        .copied()
        .collect();
    if !loose.is_empty() || unlisted.is_some() {
        let (id, mut ids) = match unlisted {
            Some(u) => u,
            None => (
                new_list(&mut out, top_id, UNLISTED.to_owned(), UNLISTED_NOTE),
                Vec::new(),
            ),
        };
        for item in loose {
            if !ids.contains(&item) {
                ids.push(item);
            }
        }
        out.members.push((id, ids));
    }
    Ok(out)
}
