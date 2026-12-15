#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Read-only importer for the reference app's library folder.
//!
//! The format is described in `docs/spec/formats/legacy-library.md`, and the import
//! behaviour in `docs/spec/ux.md` §13. Reading happens in three steps:
//!
//! 1. [`read_library`] copies the source files to a temporary folder (the source is
//!    never opened for writing) and parses them into plain Rust types ([`LegacyData`]).
//!    [`preview_library`] instead works on in-memory file copies for dry runs.
//! 2. [`prepare`] maps them onto library items, folders and lists, skipping items that an
//!    earlier import already brought over.
//! 3. [`Prepared::apply`] writes them; [`Prepared::undo`] removes them again. The engine
//!    wraps both in one undoable command.
//!
//! Every record that cannot be decoded is reported as an [`Issue`]; nothing is dropped
//! silently and nothing undecoded is presented as imported.

mod bytes;
mod compare;
mod container;
pub use compare::same_content;
mod fields;
pub mod gdb;
pub mod gfi;
mod import;
pub mod segments;
mod source;

pub use import::{Counts, Prepared, SOURCE, candidates, prepare};
pub use source::{
    LegacyData, Track, TrackSegment, default_library_dir, locate, preview_library, read_database,
    read_library,
};

use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{file}: {reason}")]
    Format { file: &'static str, reason: String },
    #[error(
        "no library found at {}: expected AllData.gdb there, or in a Database/<version> folder below it",
        .0.display()
    )]
    NotFound(PathBuf),
    #[error(transparent)]
    Library(#[from] library::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemType {
    Waypoint,
    Route,
    Track,
}

impl ItemType {
    pub fn as_str(self) -> &'static str {
        match self {
            ItemType::Waypoint => "waypoint",
            ItemType::Route => "route",
            ItemType::Track => "track",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// The item or record was not imported at all.
    Skipped,
    /// The item was imported, but some of its data was not.
    Partial,
    /// A kind of data the importer does not handle yet.
    NotImportedYet,
    /// Worth knowing; nothing was lost.
    Note,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Severity::Skipped => "skipped",
            Severity::Partial => "partly imported",
            Severity::NotImportedYet => "not imported yet",
            Severity::Note => "note",
        }
    }
}

/// One thing the user should know about the import, with the reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub severity: Severity,
    /// What it is about, e.g. `route “Ridge loop”` or `AllData.gdb`.
    pub subject: String,
    pub reason: String,
}
