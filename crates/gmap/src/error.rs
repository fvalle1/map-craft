use std::io;

/// Errors from reading a map. Hostile or damaged input gives an error, never a panic.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io {
        path: String,
        #[source]
        source: io::Error,
    },
    #[error("bad map data: {0}")]
    Format(String),
    #[error("unsupported map: {0}")]
    Unsupported(String),
    #[error("render failed: {0}")]
    Render(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn format(msg: impl Into<String>) -> Error {
    Error::Format(msg.into())
}

pub(crate) fn io_err(path: &std::path::Path, source: io::Error) -> Error {
    Error::Io {
        path: path.display().to_string(),
        source,
    }
}
