//! Command ids to constructors. The catalogue of ids comes from `docs/spec/menus.md`, so the
//! spec, the palette and `mapcraft-cli command list` can never disagree about what exists.

use crate::collections::{DeleteCollection, MoveToFolder, RenameCollection};
use crate::commands::*;
use crate::{Command, Error};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

const MENUS: &str = include_str!("../../../docs/spec/menus.md");

/// Ids the engine itself handles rather than a registered command.
const BUILTIN: &[&str] = &[
    "edit.undo",
    "edit.redo",
    "device.preview",
    "device.send",
    "library.export",
    "library.export_selection",
    "library.export_list",
    "library.export_all",
];

type Build = fn(&'static str, serde_json::Value) -> Result<Box<dyn Command>, Error>;

fn build<C: Command + DeserializeOwned + 'static>(
    id: &'static str,
    args: serde_json::Value,
) -> Result<Box<dyn Command>, Error> {
    serde_json::from_value::<C>(args)
        .map(|c| Box::new(c) as Box<dyn Command>)
        .map_err(|e| Error::BadArgs {
            id: id.into(),
            reason: e.to_string(),
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandStatus {
    Implemented,
    NotImplemented,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CommandInfo {
    pub id: String,
    pub status: CommandStatus,
    /// Listed in `docs/spec/menus.md` (some commands exist only for drag and drop or imports).
    pub in_menus: bool,
}

pub struct Registry {
    builders: BTreeMap<&'static str, Build>,
}

impl Default for Registry {
    fn default() -> Self {
        let mut builders: BTreeMap<&'static str, Build> = BTreeMap::new();
        builders.insert("library.new_list", build::<NewList>);
        builders.insert("library.new_smart_list", build::<NewSmartList>);
        builders.insert("library.new_folder", build::<NewFolder>);
        builders.insert("library.move_to_folder", build::<MoveToFolder>);
        builders.insert("library.rename_collection", build::<RenameCollection>);
        builders.insert("library.delete_collection", build::<DeleteCollection>);
        builders.insert("library.delete", build::<Delete>);
        builders.insert("library.empty_trash", build::<EmptyTrash>);
        builders.insert("item.route_to_track", build::<RouteToTrack>);
        builders.insert("library.add_to_list", build::<AddToList>);
        builders.insert("library.remove_from_list", build::<RemoveFromList>);
        builders.insert("item.rename", build::<Rename>);
        builders.insert("item.update", build::<crate::inspector::Update>);
        builders.insert("library.import_legacy", build::<crate::ImportLegacy>);
        builders.insert("library.import", build::<crate::ImportGpx>);
        for id in [
            "item.reverse",
            "item.join",
            "item.split",
            "track.trim",
            "track.simplify",
        ] {
            builders.insert(id, crate::tracks::build);
        }
        builders.insert("device.receive", build::<crate::devices::Receive>);
        builders.insert("route.plan", crate::routing::build);
        builders.insert("route.recalculate", crate::routing::build);
        Self { builders }
    }
}

/// Every `area.verb` id in the menu tables of `menus.md`.
pub fn menu_ids() -> Vec<String> {
    let mut ids = Vec::new();
    for line in MENUS.lines().filter(|l| l.starts_with('|')) {
        for (i, part) in line.split('`').enumerate() {
            let is_code = i % 2 == 1;
            let looks_like_id = part.split_once('.').is_some_and(|(a, b)| {
                !a.is_empty()
                    && !b.is_empty()
                    && part
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c == '_' || c == '.')
            });
            if is_code && looks_like_id && !ids.iter().any(|x| x == part) {
                ids.push(part.to_owned());
            }
        }
    }
    ids
}

impl Registry {
    pub fn build(&self, id: &str, args: serde_json::Value) -> Result<Box<dyn Command>, Error> {
        match self.builders.get_key_value(id) {
            Some((&id, b)) => b(id, args),
            None if menu_ids().iter().any(|m| m == id) => Err(Error::NotImplemented(id.into())),
            None => Err(Error::UnknownCommand(id.into())),
        }
    }

    pub fn is_implemented(&self, id: &str) -> bool {
        self.builders.contains_key(id) || BUILTIN.contains(&id)
    }

    /// Every known command: the menu catalogue plus commands that exist outside menus.
    pub fn catalogue(&self) -> Vec<CommandInfo> {
        let menus = menu_ids();
        let mut ids: Vec<String> = menus.clone();
        for id in self.builders.keys().chain(BUILTIN.iter()) {
            if !ids.iter().any(|x| x == id) {
                ids.push((*id).to_owned());
            }
        }
        ids.sort();
        ids.into_iter()
            .map(|id| CommandInfo {
                status: if self.is_implemented(&id) {
                    CommandStatus::Implemented
                } else {
                    CommandStatus::NotImplemented
                },
                in_menus: menus.contains(&id),
                id,
            })
            .collect()
    }
}
