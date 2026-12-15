//! The parsed input survives review. Only the resolved writes enter the undo stack.
use crate::{Command, Error, Outcome, PutItems};
use library::{Item, ItemId, Kind, Library, List, View};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OnDuplicate {
    Skip,
    Copy,
    Replace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DuplicateState {
    Unchanged,
    Edited,
    Changed,
}

impl DuplicateState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unchanged => "unchanged",
            Self::Edited => "edited in MapCraft",
            Self::Changed => "changed in the source",
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Duplicate {
    pub existing: ItemId,
    pub name: String,
    pub kind: Kind,
    pub imported_at: i64,
    pub state: DuplicateState,
    modified_at: i64,
    index: usize,
}

impl fmt::Display for Duplicate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let date = chrono::DateTime::from_timestamp_millis(self.imported_at)
            .map(|t| t.format("%Y-%m-%d %H:%M UTC").to_string())
            .unwrap_or_else(|| "unknown date".into());
        write!(
            f,
            "{} · {} · {} · {}",
            self.name,
            self.kind.as_str(),
            date,
            self.state.label()
        )
    }
}

pub(crate) enum Destination {
    Exchange {
        device: bool,
        course: Option<String>,
        report: String,
    },
    Legacy {
        tree: Box<legacy::Prepared>,
        incomplete: usize,
    },
}

impl Destination {
    fn id(&self) -> &'static str {
        match self {
            Self::Exchange { device: false, .. } => "library.import",
            Self::Exchange { device: true, .. } => "device.receive",
            Self::Legacy { .. } => "library.import_legacy",
        }
    }
}

pub struct ImportPlan {
    incoming: PutItems,
    target: Destination,
    duplicates: Vec<Duplicate>,
}

impl fmt::Debug for ImportPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImportPlan")
            .field("total", &self.total())
            .field("duplicates", &self.duplicates)
            .finish()
    }
}
impl fmt::Display for ImportPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} of {} items are already in your library. Choose --on-duplicate skip|copy|replace",
            self.duplicates.len(),
            self.total()
        )?;
        for m in &self.duplicates {
            write!(f, "\n{m}")?;
        }
        Ok(())
    }
}

impl ImportPlan {
    pub fn total(&self) -> usize {
        self.incoming.items.len()
    }
    pub fn duplicates(&self) -> &[Duplicate] {
        &self.duplicates
    }
    pub fn new_items(&self) -> impl Iterator<Item = &Item> {
        let mut matches = self.duplicates.iter().peekable();
        self.incoming
            .items
            .iter()
            .enumerate()
            .filter_map(move |(i, item)| {
                if matches.next_if(|m| m.index == i).is_some() {
                    None
                } else {
                    Some(item)
                }
            })
    }

    pub(crate) fn inspect(
        lib: &Library,
        incoming: PutItems,
        target: Destination,
    ) -> Result<Self, Error> {
        if let Some(id) = incoming.list
            && lib.list(id)?.rule.is_some()
        {
            return Err(Error::Task("Choose a plain list".into()));
        }
        let mut duplicates = Vec::new();
        for (index, (item, (source, key))) in
            incoming.items.iter().zip(&incoming.provenance).enumerate()
        {
            let Some((existing, imported_at)) = lib.import_record(source, key)? else {
                continue;
            };
            let before = lib.get_item(existing)?;
            // New items inherit both timestamps from the source, which can be
            // ahead of our clock. For a content-addressed file a difference
            // must be local, even if the edit fell in the same millisecond.
            let edited =
                before.modified_at > imported_at && before.modified_at != before.created_at;
            let state = if edited || before.trashed_at.is_some() {
                DuplicateState::Edited
            } else if legacy::same_content(item, &before) {
                DuplicateState::Unchanged
            } else if source == legacy::SOURCE {
                DuplicateState::Changed
            } else {
                DuplicateState::Edited
            };
            duplicates.push(Duplicate {
                index,
                existing,
                name: before.name,
                kind: item.kind(),
                imported_at,
                state,
                modified_at: before.modified_at,
            });
        }
        Ok(Self {
            incoming,
            target,
            duplicates,
        })
    }

    /// Overrides are keyed by destination item ID so sorting the review cannot
    /// change which item a choice applies to.
    pub fn resolve(
        self,
        default: OnDuplicate,
        overrides: BTreeMap<ItemId, OnDuplicate>,
    ) -> Box<dyn Command> {
        Box::new(Reviewed {
            id: self.target.id(),
            plan: Some(self),
            default,
            overrides,
            changes: None,
        })
    }

    pub(crate) fn decide(
        self,
        lib: &Library,
        default: Option<OnDuplicate>,
        overrides: &BTreeMap<ItemId, OnDuplicate>,
    ) -> Result<Changes, Error> {
        if default.is_none() && !self.duplicates.is_empty() {
            return Err(Error::Duplicates(Box::new(self)));
        }
        if !overrides.is_empty() {
            let matches: HashSet<_> = self.duplicates.iter().map(|m| m.existing).collect();
            if overrides.keys().any(|id| !matches.contains(id)) {
                return Err(Error::Task(
                    "An individual choice no longer matches an imported item.".into(),
                ));
            }
        }
        let mut pending = self.duplicates.into_iter().peekable();
        let mut inserted = PutItems {
            items: Vec::new(),
            list: self.incoming.list,
            provenance: Vec::new(),
        };
        let mut replaced = Vec::new();
        let mut skipped = 0;
        let mut copied = 0;
        let mut names = HashSet::new();
        let mut next = BTreeMap::new();
        if default == Some(OnDuplicate::Copy) || overrides.values().any(|v| *v == OnDuplicate::Copy)
        {
            for view in [View::All, View::Trash] {
                names.extend(lib.summaries(view)?.into_iter().map(|s| s.name));
            }
            names.extend(self.incoming.items.iter().map(|item| item.name.clone()));
        }
        for (i, (mut item, (source, mut key))) in self
            .incoming
            .items
            .into_iter()
            .zip(self.incoming.provenance)
            .enumerate()
        {
            if let Some(m) = pending.next_if(|m| m.index == i) {
                match overrides.get(&m.existing).copied().or(default) {
                    Some(OnDuplicate::Copy) => {
                        let n = next.entry(item.name.clone()).or_insert(2usize);
                        loop {
                            let name = format!("{} ({n})", item.name);
                            *n += 1;
                            if names.insert(name.clone()) {
                                item.name = name;
                                break;
                            }
                        }
                        // A copy is a recent import, but must never take ownership of the original key.
                        key = format!("copy:{}", item.id.0);
                        copied += 1;
                    }
                    Some(OnDuplicate::Replace)
                        if source != legacy::SOURCE || m.state != DuplicateState::Unchanged =>
                    {
                        let old = lib.get_item(m.existing)?;
                        item.id = m.existing;
                        item.trashed_at = old.trashed_at;
                        replaced.push(Replacement {
                            old,
                            item,
                            source,
                            key,
                            imported_at: m.imported_at,
                        });
                        continue;
                    }
                    _ => {
                        skipped += 1;
                        continue;
                    }
                }
            }
            inserted.items.push(item);
            inserted.provenance.push((source, key));
        }
        let mut target = self.target;
        if let Destination::Legacy { tree, .. } = &mut target {
            let ids: HashSet<_> = inserted.items.iter().map(|item| item.id).collect();
            for (_, members) in &mut tree.members {
                members.retain(|id| ids.contains(id));
            }
            if ids.is_empty() {
                tree.members.clear();
                tree.lists.clear();
                tree.folders.clear();
            }
        }
        Ok(Changes {
            inserted,
            replaced,
            target,
            created_list: None,
            skipped,
            copied,
        })
    }
}

struct Reviewed {
    id: &'static str,
    plan: Option<ImportPlan>,
    default: OnDuplicate,
    overrides: BTreeMap<ItemId, OnDuplicate>,
    changes: Option<Changes>,
}
impl Command for Reviewed {
    fn id(&self) -> &'static str {
        self.id
    }
    fn changed(&self) -> bool {
        self.changes.as_ref().is_some_and(Changes::changed)
    }
    fn apply(&mut self, lib: &Library, now: i64) -> Result<Outcome, Error> {
        if let Some(plan) = self.plan.take() {
            // Another task may have committed between showing the sheet and confirming.
            let current = ImportPlan::inspect(lib, plan.incoming, plan.target)?;
            if current.duplicates != plan.duplicates {
                return Err(Error::Task("The library changed during review. Import again to review the current matches.".into()));
            }
            self.changes = Some(current.decide(lib, Some(self.default), &self.overrides)?);
        }
        self.changes
            .as_mut()
            .ok_or_else(|| Error::Task("Missing import plan".into()))?
            .apply(lib, now)
    }
    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        if let Some(c) = &mut self.changes {
            c.undo(lib)?;
        }
        Ok(())
    }
}

struct Replacement {
    old: Item,
    item: Item,
    source: String,
    key: String,
    imported_at: i64,
}

pub(crate) struct Changes {
    inserted: PutItems,
    replaced: Vec<Replacement>,
    target: Destination,
    created_list: Option<List>,
    skipped: usize,
    copied: usize,
}
impl Changes {
    pub fn changed(&self) -> bool {
        !self.inserted.items.is_empty() || !self.replaced.is_empty()
    }

    pub fn apply(&mut self, lib: &Library, now: i64) -> Result<Outcome, Error> {
        if let Destination::Exchange { device, course, .. } = &self.target
            && !self.inserted.items.is_empty()
            && (*device || course.is_some())
        {
            if let Some(list) = &self.created_list {
                lib.put_list(list)?;
            } else if self.inserted.list.is_none() {
                let name = course.as_deref().unwrap_or("From device");
                let previous = if course.is_none() {
                    lib.lists()?
                        .into_iter()
                        .find(|l| l.name == name && l.folder.is_none() && l.rule.is_none())
                } else {
                    None
                };
                self.inserted.list = Some(if let Some(list) = previous {
                    list.id
                } else {
                    let list = lib.new_list(name, None, None)?;
                    let id = list.id;
                    self.created_list = Some(list);
                    id
                });
            }
        }
        let mut out = self.inserted.apply(lib, now)?;
        for r in &self.replaced {
            lib.put_item(&r.item)?;
            lib.record_import(&r.source, &r.key, r.item.id, now)?;
        }
        out.message = format!(
            "Imported {} new, {} skipped, {} copied, {} replaced",
            out.created.len() - self.copied,
            self.skipped,
            self.copied,
            self.replaced.len()
        );
        if let Destination::Legacy { tree, incomplete } = &self.target {
            tree.apply(lib, now)?;
            out.created
                .extend(tree.folders.first().map(|f| f.id.0.to_string()));
            if *incomplete > 0 {
                out.message += &format!(
                    ". {incomplete} skipped or partially imported. See the import report."
                );
            }
        }
        if let Destination::Exchange {
            device,
            course,
            report,
        } = &self.target
        {
            if *device && course.is_none() && !out.created.is_empty() {
                out.message.push_str(". Added to From device.");
            }
            if !report.is_empty() {
                out.message = format!("{report} {}", out.message);
            }
        }
        Ok(out)
    }
    pub fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        if let Destination::Legacy { tree, .. } = &self.target {
            tree.undo(lib)?;
        }
        self.inserted.undo(lib)?;
        for r in &self.replaced {
            lib.put_item(&r.old)?;
            lib.record_import(&r.source, &r.key, r.old.id, r.imported_at)?;
        }
        if let Some(list) = &self.created_list {
            lib.delete_list(list.id)?;
        }
        Ok(())
    }
}
