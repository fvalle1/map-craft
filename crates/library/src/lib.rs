#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The MapCraft library: waypoints, routes and tracks in folders and lists, stored in SQLite.
//!
//! Persistence only. Undo, selection and commands live in the engine, which is the only writer.

mod codec;
mod model;
mod rule;
mod schema;
mod store;
pub mod track_colors;

pub use model::{
    Folder, FolderId, Geometry, Item, ItemId, Kind, List, ListId, RoutePoint, Segment,
    SensorSample, Summary,
};
pub use rule::{Clause, Rule};
pub use store::{Library, Membership, View};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("library data is damaged: {0}")]
    Corrupt(&'static str),
    #[error(
        "this library was written by a newer MapCraft (schema {found}, this app knows {known})"
    )]
    NewerSchema { found: i64, known: i64 },
    #[error("not found")]
    NotFound,
    #[error("invalid smart-list rule: {0}")]
    Rule(#[from] serde_json::Error),
    #[error("{0}")]
    Invalid(&'static str),
}

/// Resolve the per-user library shared by desktop and command-line clients.
/// Relative or empty environment values must never redirect user data to
/// the current working directory. This lookup creates no files.
pub fn default_path() -> std::io::Result<std::path::PathBuf> {
    let dir = |key| {
        std::env::var_os(key)
            .map(std::path::PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    #[cfg(target_os = "macos")]
    let data = dir("HOME").map(|home| home.join("Library/Application Support"));
    #[cfg(windows)]
    let data =
        dir("LOCALAPPDATA").or_else(|| dir("USERPROFILE").map(|home| home.join("AppData/Local")));
    #[cfg(not(any(target_os = "macos", windows)))]
    let data = dir("XDG_DATA_HOME").or_else(|| dir("HOME").map(|home| home.join(".local/share")));
    Ok(data
        .ok_or_else(|| std::io::Error::other("no user data directory, pass --library <file>"))?
        .join("MapCraft/library.mapcraft"))
}
