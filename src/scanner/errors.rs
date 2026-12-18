use std::path::PathBuf;
use thiserror::Error;

use crate::db::DbError;

/// Errors produced by the filesystem scanning subsystem.
#[derive(Debug, Error)]
pub enum ScanError {
    /// Scan configuration or root path is invalid before traversal begins.
    #[error("invalid scan options: {0}")]
    InvalidOptions(String),

    /// Permission denied when accessing a path (recoverable at entry level).
    #[error("permission denied accessing {path}")]
    PermissionDenied { path: PathBuf },

    /// Entry disappeared or was not found during traversal (recoverable at entry level).
    #[error("path not found during scan: {path}")]
    NotFound { path: PathBuf },

    /// General filesystem I/O error at a specific path (recoverable at entry level).
    #[error("filesystem I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// Traversal error reported by `walkdir` (recoverable at entry level).
    #[error("directory traversal error: {0}")]
    Traversal(String),

    /// Fatal SQLite persistence error during scan orchestration.
    #[error("scan persistence failed: {0}")]
    Persistence(#[from] DbError),

    /// Scan was cancelled by the user.
    #[error("scan was cancelled")]
    Cancelled,
}

impl ScanError {
    /// Whether this error is recoverable at the individual entry level.
    pub const fn is_recoverable(&self) -> bool {
        matches!(
            self,
            Self::PermissionDenied { .. }
                | Self::NotFound { .. }
                | Self::Io { .. }
                | Self::Traversal(_)
        )
    }
}

/// Classify a `std::io::Error` into a `ScanError` for `path`.
pub fn classify_io_error(path: PathBuf, err: std::io::Error) -> ScanError {
    match err.kind() {
        std::io::ErrorKind::PermissionDenied => ScanError::PermissionDenied { path },
        std::io::ErrorKind::NotFound => ScanError::NotFound { path },
        _ => ScanError::Io { path, source: err },
    }
}
