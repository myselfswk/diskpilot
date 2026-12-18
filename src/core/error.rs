use std::path::PathBuf;
use thiserror::Error;

/// Crate-wide result alias for DiskPilot operations.
pub type Result<T> = std::result::Result<T, DiskPilotError>;

/// Top-level error type for DiskPilot foundation and runtime operations.
#[derive(Debug, Error)]
pub enum DiskPilotError {
    /// Failed to read or write the configuration file.
    #[error("configuration I/O error at {path}: {source}")]
    ConfigIo {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// Failed to parse the configuration file as JSON.
    #[error("malformed configuration file at {path}: {source}")]
    ConfigParse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },

    /// Failed to serialize configuration data.
    #[error("failed to serialize configuration: {0}")]
    ConfigSerialize(#[from] serde_json::Error),

    /// OS-specific application directories could not be resolved.
    #[error("platform directory unavailable: {0}")]
    PlatformUnavailable(String),

    /// Domain invariant validation failure.
    #[error("validation error: {0}")]
    Validation(String),

    /// Local SQLite database error.
    #[error("database error: {0}")]
    Database(#[from] crate::db::error::DbError),

    /// Desktop UI failed to start or encountered a rendering error.
    #[error("application UI error: {0}")]
    Ui(String),
}
