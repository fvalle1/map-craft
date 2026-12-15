#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The MapCraft engine: every change to the library goes through a registered command,
//! so the UI, `mapcraft-cli`, the command palette and MCP behave identically.

mod collections;
mod commands;
mod devices;
pub use devices::device_files;
mod engine;
mod exchange;
pub use exchange::{ImportFile, ImportFile as ImportGpx};
mod import_legacy;
mod imports;
pub use imports::{Duplicate, DuplicateState, ImportPlan, OnDuplicate};
mod inspector;
pub use inspector::{TrackStats, waypoint_links};
pub use library::track_colors::PALETTE as TRACK_COLORS;
mod registry;
mod routing;
pub use routing::{MapSourceInfo, plan_route, recalculate_route};
mod state;
mod tasks;
mod tracks;

pub use commands::PutItems;
pub use engine::{Clock, Engine, SystemClock};
pub use import_legacy::{ImportLegacy, ImportLegacyTask, ReviewedImport};
pub use registry::{CommandInfo, CommandStatus, Registry};
pub use state::{Camera, Panels, Tool, ViewState};
pub use tasks::{CancelToken, Progress, Task, TaskId, TaskState, TaskStatus};

use library::Library;

/// One undoable change.
///
/// `apply` may run again after `undo` (redo), so anything it generates, such as new ids,
/// is created once and kept in the command.
pub trait Command: Send {
    /// An idempotent no-op must not consume an undo step or invalidate redo.
    fn changed(&self) -> bool {
        true
    }
    /// A command that cannot be undone (permanent deletion). Running it clears the
    /// undo and redo history, because earlier steps may refer to what it removed.
    fn irreversible(&self) -> bool {
        false
    }
    fn id(&self) -> &'static str;
    fn apply(&mut self, lib: &Library, now_ms: i64) -> Result<Outcome, Error>;
    fn undo(&mut self, lib: &Library) -> Result<(), Error>;
}

/// What a command did, in a form the UI and CLI can show.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Outcome {
    /// Short past-tense description, e.g. "Renamed 1 item" (English; a translation key).
    pub message: String,
    /// Ids of anything created, for selection and for CLI output.
    pub created: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Library(#[from] library::Error),
    #[error("unknown command \"{0}\"")]
    UnknownCommand(String),
    #[error("\"{0}\" is not implemented yet")]
    NotImplemented(String),
    #[error("invalid arguments for \"{id}\": {reason}")]
    BadArgs { id: String, reason: String },
    #[error("nothing to undo")]
    NothingToUndo,
    #[error("nothing to redo")]
    NothingToRedo,
    #[error("{0}")]
    Duplicates(Box<ImportPlan>),
    #[error("the task was cancelled")]
    Cancelled,
    #[error("{0}")]
    Task(String),
}
