use crate::{Command, Error, Outcome};
use library::{Folder, FolderId, ItemId, Library, List, ListId, Membership};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CollectionId {
    Folder(FolderId),
    List(ListId),
}

impl CollectionId {
    fn get(self, lib: &Library) -> Result<Collection, Error> {
        Ok(match self {
            Self::Folder(id) => Collection::Folder(lib.folder(id)?),
            Self::List(id) => Collection::List(lib.list(id)?),
        })
    }

    fn kind(self) -> &'static str {
        match self {
            Self::Folder(_) => "Folder",
            Self::List(_) => "List",
        }
    }
}

enum Collection {
    Folder(Folder),
    List(List),
}

impl Collection {
    fn put(&self, lib: &Library) -> Result<(), library::Error> {
        match self {
            Self::Folder(folder) => lib.put_folder(folder),
            Self::List(list) => lib.put_list(list),
        }
    }

    fn name(&mut self) -> &mut String {
        match self {
            Self::Folder(folder) => &mut folder.name,
            Self::List(list) => &mut list.name,
        }
    }
}

fn message(message: String) -> Outcome {
    Outcome {
        message,
        created: Vec::new(),
    }
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum MoveArgs {
    List {
        list: ListId,
        folder: Option<FolderId>,
    },
    // The folder being moved already uses the "folder" key.
    Folder {
        folder: FolderId,
        parent: Option<FolderId>,
    },
}

#[derive(Deserialize)]
pub struct MoveToFolder {
    #[serde(flatten)]
    args: MoveArgs,
    #[serde(skip)]
    before: Option<Collection>,
}

impl Command for MoveToFolder {
    fn id(&self) -> &'static str {
        "library.move_to_folder"
    }

    fn changed(&self) -> bool {
        self.before.is_some()
    }

    fn apply(&mut self, lib: &Library, _now: i64) -> Result<Outcome, Error> {
        let (source, target) = match self.args {
            MoveArgs::List { list, folder } => (CollectionId::List(list), folder),
            MoveArgs::Folder { folder, parent } => (CollectionId::Folder(folder), parent),
        };
        let destination = target
            .map(|id| lib.folder(id))
            .transpose()?
            .map_or_else(|| "Library".into(), |folder| folder.name);
        self.before = match source {
            CollectionId::Folder(id) => lib.move_folder(id, target)?.map(Collection::Folder),
            CollectionId::List(id) => lib.move_list(id, target)?.map(Collection::List),
        };
        let mut after = source.get(lib)?;
        let name = after.name();
        Ok(message(if self.changed() {
            format!("Moved “{name}” to {destination}")
        } else {
            format!("“{name}” is already in {destination}")
        }))
    }

    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        if let Some(before) = &self.before {
            before.put(lib)?;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
pub struct RenameCollection {
    #[serde(flatten)]
    collection: CollectionId,
    name: String,
    #[serde(skip)]
    before: Option<Collection>,
}

impl Command for RenameCollection {
    fn id(&self) -> &'static str {
        "library.rename_collection"
    }

    fn changed(&self) -> bool {
        self.before.is_some()
    }

    fn apply(&mut self, lib: &Library, _now: i64) -> Result<Outcome, Error> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(Error::BadArgs {
                id: self.id().into(),
                reason: "the name cannot be empty".into(),
            });
        }
        let mut collection = self.collection.get(lib)?;
        if collection.name() == name {
            self.before = None;
            return Ok(message(format!("Name is already “{name}”")));
        }
        let previous = std::mem::replace(collection.name(), name.into());
        collection.put(lib)?;
        *collection.name() = previous;
        self.before = Some(collection);
        Ok(message(format!("Renamed to “{name}”")))
    }

    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        if let Some(before) = &self.before {
            before.put(lib)?;
        }
        Ok(())
    }
}

#[derive(Default)]
struct DeletedCollections {
    /// Parents precede children so undo can satisfy the foreign keys.
    folders: Vec<Folder>,
    lists: Vec<List>,
    members: Vec<(ItemId, Membership)>,
}

impl DeletedCollections {
    fn under_folder(lib: &Library, root: FolderId) -> Result<Self, Error> {
        let mut children = HashMap::<_, Vec<Folder>>::new();
        let mut start = None;
        for folder in lib.folders()? {
            if folder.id == root {
                start = Some(folder);
            } else if let Some(parent) = folder.parent {
                children.entry(parent).or_default().push(folder);
            }
        }
        let mut deleted = Self::default();
        let mut stack = vec![start.ok_or(library::Error::NotFound)?];
        let mut included = HashSet::new();
        while let Some(folder) = stack.pop() {
            included.insert(folder.id);
            if let Some(nested) = children.remove(&folder.id) {
                stack.extend(nested);
            }
            deleted.folders.push(folder);
        }
        deleted.lists = lib
            .lists()?
            .into_iter()
            .filter(|list| list.folder.is_some_and(|id| included.contains(&id)))
            .collect();
        Ok(deleted)
    }
}

#[derive(Deserialize)]
pub struct DeleteCollection {
    #[serde(flatten)]
    collection: CollectionId,
    #[serde(skip)]
    deleted: DeletedCollections,
}

impl Command for DeleteCollection {
    fn id(&self) -> &'static str {
        "library.delete_collection"
    }

    fn apply(&mut self, lib: &Library, _now: i64) -> Result<Outcome, Error> {
        let mut deleted = match self.collection {
            CollectionId::Folder(id) => DeletedCollections::under_folder(lib, id)?,
            CollectionId::List(id) => DeletedCollections {
                lists: vec![lib.list(id)?],
                ..DeletedCollections::default()
            },
        };
        for list in &deleted.lists {
            deleted.members.extend(lib.list_members(list.id)?);
        }
        match self.collection {
            CollectionId::Folder(id) => lib.delete_folder(id)?,
            CollectionId::List(id) => lib.delete_list(id)?,
        }
        self.deleted = deleted;
        Ok(message(format!(
            "{} deleted. Undo is available.",
            self.collection.kind()
        )))
    }

    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        for folder in &self.deleted.folders {
            lib.put_folder(folder)?;
        }
        for list in &self.deleted.lists {
            lib.put_list(list)?;
        }
        for &(item, membership) in &self.deleted.members {
            lib.set_membership(item, membership)?;
        }
        Ok(())
    }
}
