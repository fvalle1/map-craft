//! `library.import_legacy`: brings a reference-app library over as one undoable step.
//! The parsing lives in the `legacy` crate; this module only wires it into the engine.

use crate::{CancelToken, Progress, Task};
use crate::{Command, Error, Outcome};
use legacy::{LegacyData, Prepared};
use library::Library;
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportLegacy {
    /// The library folder, or the database folder holding `AllData.gdb`.
    pub path: PathBuf,
    #[serde(default = "keep_lists")]
    pub keep_lists: bool,
    /// Already read (by a background task or the CLI); read from `path` otherwise.
    #[serde(skip)]
    data: Option<LegacyData>,
    /// What the first apply wrote, so undo removes it and redo writes it again.
    #[serde(skip)]
    prepared: Option<Prepared>,
    /// Records skipped or only partly imported, for the outcome message.
    #[serde(skip)]
    incomplete: usize,
}

fn keep_lists() -> bool {
    true
}

impl ImportLegacy {
    /// An import of data that has already been read, e.g. to show its report first.
    pub fn from_data(data: LegacyData) -> Self {
        Self {
            path: data.source.clone(),
            keep_lists: true,
            data: Some(data),
            prepared: None,
            incomplete: 0,
        }
    }
}

impl Command for ImportLegacy {
    fn id(&self) -> &'static str {
        "library.import_legacy"
    }

    fn apply(&mut self, lib: &Library, now_ms: i64) -> Result<Outcome, Error> {
        if self.prepared.is_none() {
            let data = match self.data.take() {
                Some(d) => d,
                None => legacy::read_library(&self.path).map_err(|e| Error::Task(e.to_string()))?,
            };
            let mut prepared = legacy::prepare(&data, lib, now_ms)?;
            if !self.keep_lists {
                prepared.members.clear();
                prepared.lists.clear();
                prepared.folders.clear();
            }
            self.incomplete = data
                .issues
                .iter()
                .chain(&prepared.issues)
                .filter(|i| {
                    matches!(
                        i.severity,
                        legacy::Severity::Skipped | legacy::Severity::Partial
                    )
                })
                .count();
            self.prepared = Some(prepared);
        }
        let p = self
            .prepared
            .as_ref()
            .ok_or_else(|| Error::Task("the import was not prepared".into()))?;
        p.apply(lib, now_ms)?;
        Ok(outcome(p, self.incomplete))
    }

    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        if let Some(p) = &self.prepared {
            p.undo(lib)?;
        }
        Ok(())
    }
}

fn outcome(p: &Prepared, incomplete: usize) -> Outcome {
    let mut message = p.summary();
    if incomplete > 0 {
        let what = if incomplete == 1 {
            "1 item was".to_owned()
        } else {
            format!("{incomplete} items were")
        };
        message += &format!(
            ". Not complete: {what} skipped or only partly imported; see the import report"
        );
    }
    let mut created: Vec<String> = p.items.iter().map(|i| i.id.0.to_string()).collect();
    created.extend(p.folders.first().map(|f| f.id.0.to_string()));
    Outcome { message, created }
}

/// Reads a library off the main thread; the engine then applies the import.
pub struct ImportLegacyTask {
    pub path: PathBuf,
}

impl Task for ImportLegacyTask {
    fn label(&self) -> String {
        "Importing BaseCamp library".into()
    }
    fn run(
        self: Box<Self>,
        progress: &Progress,
        cancel: &CancelToken,
    ) -> Result<Box<dyn Command>, Error> {
        let data = legacy::read_library(&self.path).map_err(|e| Error::Task(e.to_string()))?;
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        progress.set(1.0);
        Ok(Box::new(ImportLegacy::from_data(data)))
    }
}

/// Transfer the exact read-only snapshot that the user reviewed to the
/// command queue. Deduplication happens against the current destination.
pub struct ReviewedImport {
    pub data: LegacyData,
    pub keep_lists: bool,
}
impl Task for ReviewedImport {
    fn label(&self) -> String {
        "Importing BaseCamp library".into()
    }
    fn run(
        self: Box<Self>,
        progress: &Progress,
        cancel: &CancelToken,
    ) -> Result<Box<dyn Command>, Error> {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let mut command = ImportLegacy::from_data(self.data);
        command.keep_lists = self.keep_lists;
        progress.set(1.);
        Ok(Box::new(command))
    }
}
