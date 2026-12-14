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

pub use model::{
    Folder, FolderId, Geometry, Item, ItemId, Kind, List, ListId, RoutePoint, Segment, Summary,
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
