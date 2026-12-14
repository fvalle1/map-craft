//! GPX exchange. Parsing happens before the import is applied. Redo never
//! reopens the input. Export is read-only and leaves both history stacks alone.
pub(crate) mod convert;

use crate::{CancelToken, Command, Error, Outcome, Progress, PutItems, Task};
use library::{ItemId, Library, ListId, View};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportGpx {
    pub path: PathBuf,
    #[serde(default)]
    pub list: Option<ListId>,
    #[serde(skip)]
    prepared: Option<PutItems>,
}

fn failure(e: impl std::fmt::Display) -> Error {
    Error::Task(format!("GPX exchange failed. {e}"))
}

impl ImportGpx {
    pub fn new(path: PathBuf, list: Option<ListId>) -> Self {
        Self {
            path,
            list,
            prepared: None,
        }
    }

    fn prepare(&mut self, progress: &Progress, cancel: &CancelToken) -> Result<(), Error> {
        if self.prepared.is_some() {
            return Ok(());
        }
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let file = File::open(&self.path).map_err(failure)?;
        if !file.metadata().map_err(failure)?.is_file() {
            return Err(failure("Choose a GPX file"));
        }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(failure)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(failure("The file exceeds the 64 MiB import limit"));
        }
        progress.set(0.2);
        let source = format!("gpx:{:x}", Sha256::digest(&bytes));
        let doc = gpx::parse(&bytes).map_err(failure)?;
        progress.set(0.55);
        let items = convert::import(doc, cancel)?;
        if items.is_empty() {
            return Err(failure("No waypoints, routes or tracks found"));
        }
        let provenance = (0..items.len())
            .map(|i| (source.clone(), i.to_string()))
            .collect();
        self.prepared = Some(PutItems {
            items,
            list: self.list,
            provenance,
        });
        progress.set(0.95);
        Ok(())
    }
}

impl Task for ImportGpx {
    fn label(&self) -> String {
        "Import GPX".into()
    }
    fn run(
        mut self: Box<Self>,
        progress: &Progress,
        cancel: &CancelToken,
    ) -> Result<Box<dyn Command>, Error> {
        self.prepare(progress, cancel)?;
        Ok(self)
    }
}

impl Command for ImportGpx {
    fn id(&self) -> &'static str {
        "library.import"
    }
    fn apply(&mut self, lib: &Library, now: i64) -> Result<Outcome, Error> {
        self.prepare(&Progress::default(), &CancelToken::default())?;
        let put = self
            .prepared
            .as_mut()
            .ok_or_else(|| failure("Missing import data"))?;
        if let Some(id) = put.list
            && lib.list(id)?.rule.is_some()
        {
            return Err(failure("Choose a plain list"));
        }

        // The entire command is transactional. Keep just the new items for undo.
        let mut keep = Vec::new();
        for (src, key) in &put.provenance {
            keep.push(lib.imported_item(src, key)?.is_none());
        }
        let mut flags = keep.iter();
        put.items.retain(|_| flags.next() == Some(&true));
        let mut flags = keep.iter();
        put.provenance.retain(|_| flags.next() == Some(&true));
        let skipped = keep.len() - put.items.len();
        let mut outcome = put.apply(lib, now)?;
        outcome.message = format!(
            "Imported {} GPX items. Skipped {skipped} previously imported.",
            outcome.created.len()
        );
        Ok(outcome)
    }
    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        if let Some(put) = &mut self.prepared {
            put.undo(lib)?;
        }
        Ok(())
    }
    fn changed(&self) -> bool {
        self.prepared.as_ref().is_some_and(|p| !p.items.is_empty())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Export {
    path: PathBuf,
    list: Option<ListId>,
    items: Option<Vec<ItemId>>,
}

pub(super) fn export(
    lib: &Library,
    selection: &[ItemId],
    id: &str,
    args: serde_json::Value,
) -> Result<Outcome, Error> {
    let bad = |reason: String| Error::BadArgs {
        id: id.to_string(),
        reason,
    };
    let cmd: Export = serde_json::from_value(args).map_err(|e| bad(e.to_string()))?;
    let ids = match (id, cmd.list, cmd.items) {
        ("library.export_selection", None, items) => items.unwrap_or_else(|| selection.to_vec()),
        ("library.export", None, Some(items)) => items,
        ("library.export" | "library.export_list", Some(list), None) => lib
            .summaries(View::List(list))?
            .into_iter()
            .map(|s| s.id)
            .collect(),
        ("library.export" | "library.export_all", None, None) => lib
            .summaries(View::All)?
            .into_iter()
            .map(|s| s.id)
            .collect(),
        _ => {
            return Err(bad(
                "Specify one export scope matching the requested command".into(),
            ));
        }
    };
    if ids.is_empty() {
        return Err(bad("Nothing to export".into()));
    }
    let mut doc = gpx::Gpx::default();
    let mut seen = HashSet::new();
    for item_id in ids {
        if seen.insert(item_id) {
            let item = lib.get_item(item_id)?;
            if item.trashed_at.is_some() {
                return Err(bad("Cannot export items in Trash".into()));
            }
            convert::append(&mut doc, item)?;
        }
    }
    let xml = gpx::to_string(&doc);
    let parent = cmd
        .path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(failure)?;
    tmp.write_all(xml.as_bytes()).map_err(failure)?;
    tmp.as_file().sync_all().map_err(failure)?;
    tmp.persist_noclobber(cmd.path)
        .map_err(|e| failure(e.error))?;
    Ok(Outcome {
        message: format!("Exported {} GPX items", seen.len()),
        created: Vec::new(),
    })
}
