//! GPX and FIT exchange. Parsing happens before the import is applied. Redo never
//! reopens the input. Export is read-only and leaves both history stacks alone.
pub(crate) mod convert;
mod fit_import;

use crate::{CancelToken, Command, Error, Outcome, Progress, PutItems, Task};
use crate::{
    ImportPlan, OnDuplicate,
    imports::{Changes, Destination},
};
use library::{ItemId, Library, ListId, View};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::{
    collections::HashSet,
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportFile {
    pub path: PathBuf,
    #[serde(default)]
    pub list: Option<ListId>,
    #[serde(skip)]
    prepared: Option<(PutItems, fit_import::Details)>,
    pub on_duplicate: Option<OnDuplicate>,
    #[serde(default)]
    pub overrides: BTreeMap<ItemId, OnDuplicate>,
    #[serde(skip)]
    pub(crate) device: bool,
    #[serde(skip)]
    changes: Option<Changes>,
}

fn failure(e: impl std::fmt::Display) -> Error {
    Error::Task(format!("GPX exchange failed. {e}"))
}

impl ImportFile {
    pub fn new(path: PathBuf, list: Option<ListId>) -> Self {
        Self {
            path,
            list,
            prepared: None,
            on_duplicate: None,
            overrides: BTreeMap::new(),
            device: false,
            changes: None,
        }
    }

    fn is_fit(&self) -> bool {
        self.path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("fit"))
    }

    fn prepare(&mut self, progress: &Progress, cancel: &CancelToken) -> Result<(), Error> {
        if self.prepared.is_some() {
            return Ok(());
        }
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let file_error = |e: std::io::Error| Error::Task(format!("Cannot read import file. {e}"));
        let file = File::open(&self.path).map_err(file_error)?;
        if !file.metadata().map_err(file_error)?.is_file() {
            return Err(Error::Task("Choose a GPX or FIT file".into()));
        }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(file_error)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(Error::Task(
                "The file exceeds the 64 MiB import limit".into(),
            ));
        }
        progress.set(0.2);
        let hash = Sha256::digest(&bytes);
        let (source, items, details) = if self.is_fit() {
            let fit = fit::read(&bytes).map_err(|e| Error::Task(e.to_string()))?;
            let source = format!("fit:{hash:x}:{}:{:?}", fit.serial, fit.created);
            progress.set(0.55);
            let (items, details) = fit_import::map(fit, cancel)?;
            (source, items, details)
        } else {
            let doc = gpx::parse(&bytes).map_err(failure)?;
            progress.set(0.55);
            let items = convert::import(doc, cancel)?;
            if items.is_empty() {
                return Err(failure("No waypoints, routes or tracks found"));
            }
            (
                format!("gpx:{hash:x}"),
                items,
                fit_import::Details::default(),
            )
        };
        let provenance = (0..items.len())
            .map(|i| (source.clone(), i.to_string()))
            .collect();
        self.prepared = Some((
            PutItems {
                items,
                list: self.list,
                provenance,
            },
            details,
        ));
        progress.set(0.95);
        Ok(())
    }
}

impl Task for ImportFile {
    fn label(&self) -> String {
        if self.is_fit() {
            "Import FIT".into()
        } else {
            "Import GPX".into()
        }
    }
    fn run(
        mut self: Box<Self>,
        progress: &Progress,
        cancel: &CancelToken,
    ) -> Result<Box<dyn Command>, Error> {
        let name = self
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.prepare(progress, cancel).map_err(|e| match e {
            Error::Cancelled => e,
            _ => Error::Task(format!("{name} · {e}")),
        })?;
        if let Some((_, details)) = &mut self.prepared {
            details.report = format!("{name} · {}", details.report);
        }
        Ok(self)
    }
}

impl Command for ImportFile {
    fn id(&self) -> &'static str {
        "library.import"
    }
    fn apply(&mut self, lib: &Library, now: i64) -> Result<Outcome, Error> {
        if self.changes.is_none() {
            self.changes = Some(
                self.plan(lib)?
                    .decide(lib, self.on_duplicate, &self.overrides)?,
            );
        }
        self.changes
            .as_mut()
            .ok_or_else(|| failure("Missing applied import"))?
            .apply(lib, now)
    }
    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        if let Some(changes) = &mut self.changes {
            changes.undo(lib)?;
        }
        Ok(())
    }
    fn changed(&self) -> bool {
        self.changes.as_ref().is_some_and(Changes::changed)
    }
}

impl ImportFile {
    pub fn plan(&mut self, lib: &Library) -> Result<ImportPlan, Error> {
        self.prepare(&Progress::default(), &CancelToken::default())?;
        let (put, details) = self
            .prepared
            .take()
            .ok_or_else(|| failure("Missing import data"))?;
        ImportPlan::inspect(
            lib,
            put,
            Destination::Exchange {
                device: self.device,
                course: details.course,
                report: details.report,
            },
        )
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
