use std::path::PathBuf;

use thiserror::Error;

use crate::db::DbError;

/// Errors produced by the safe cleanup, quarantine, and restoration subsystem.
#[derive(Debug, Error)]
pub enum CleanupError {
    #[error("file not found: {path}")]
    NotFound { path: PathBuf },

    #[error("permission denied accessing {path}")]
    PermissionDenied { path: PathBuf },

    #[error("symbolic links cannot be cleaned up by default: {path}")]
    SymbolicLinkRejected { path: PathBuf },

    #[error("Windows reparse point or junction rejected for safety: {path}")]
    ReparsePointRejected { path: PathBuf },

    #[error("directories are not supported for cleanup in Phase 5: {path}")]
    DirectoryRejected { path: PathBuf },

    #[error("unsupported filesystem entry type at {path}")]
    UnsupportedEntryType { path: PathBuf },

    #[error("file changed since indexing/preview at {path}: {reason}")]
    MetadataChanged { path: PathBuf, reason: String },

    #[error("no user-approved quarantine directory configured for volume {volume}")]
    QuarantineRootUnavailable { volume: String },

    #[error(
        "cross-filesystem quarantine is not supported ({source_path} -> {quarantine_dir}); \
         select a quarantine directory on the same volume or use System Trash"
    )]
    CrossFilesystemQuarantine {
        source_path: PathBuf,
        quarantine_dir: PathBuf,
    },

    #[error("destination already exists and will not be overwritten: {path}")]
    DestinationCollision { path: PathBuf },

    #[error("parent directory is missing or inaccessible: {path}")]
    ParentInaccessible { path: PathBuf },

    #[error("OS trash operation failed: {0}")]
    TrashFailed(String),

    #[error("file is locked or in use at {path}")]
    SharingViolation { path: PathBuf },

    #[error("exclusive no-overwrite rename is unsupported: {0}")]
    UnsupportedExclusiveRename(String),

    #[error("filesystem I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("database persistence error: {0}")]
    Database(#[from] DbError),

    #[error("invalid cleanup state: {0}")]
    InvalidState(String),

    #[error("cleanup batch cancelled by user")]
    Cancelled,
}

impl From<crate::platform::ExclusiveRenameError> for CleanupError {
    fn from(err: crate::platform::ExclusiveRenameError) -> Self {
        use crate::platform::ExclusiveRenameError;
        match err {
            ExclusiveRenameError::AlreadyExists(path) => Self::DestinationCollision { path },
            ExclusiveRenameError::NotFound(path) => Self::NotFound { path },
            ExclusiveRenameError::PermissionDenied => Self::PermissionDenied {
                path: PathBuf::new(),
            },
            ExclusiveRenameError::SharingViolation => Self::SharingViolation {
                path: PathBuf::new(),
            },
            ExclusiveRenameError::CrossDevice => {
                Self::InvalidState("cross-device rename rejected".to_owned())
            }
            ExclusiveRenameError::Unsupported(reason) => Self::UnsupportedExclusiveRename(reason),
            ExclusiveRenameError::Io(source) => Self::Io {
                path: PathBuf::new(),
                source,
            },
        }
    }
}

pub fn classify_io(path: &std::path::Path, err: std::io::Error) -> CleanupError {
    match err.kind() {
        std::io::ErrorKind::NotFound => CleanupError::NotFound {
            path: path.to_path_buf(),
        },
        std::io::ErrorKind::PermissionDenied => CleanupError::PermissionDenied {
            path: path.to_path_buf(),
        },
        _ => CleanupError::Io {
            path: path.to_path_buf(),
            source: err,
        },
    }
}
