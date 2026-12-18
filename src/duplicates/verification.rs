use std::fs::{self, Metadata};
use std::path::Path;
use std::time::SystemTime;

use chrono::{DateTime, Utc};

use crate::db::repositories::hash_cache::CachedHashRecord;
use crate::domain::file_entry::FileEntry;

/// Observed filesystem metadata snapshot taken before and after hashing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSnapshot {
    pub size_bytes: u64,
    pub modified_at: Option<DateTime<Utc>>,
    pub file_identity: Option<String>,
}

/// Result of verifying a file before/after hashing against indexed metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerificationOutcome {
    Valid,
    ChangedDuringHashing(String),
}

/// Capture current metadata for `path` without following symbolic links.
pub fn capture_snapshot(path: &Path) -> std::io::Result<FileSnapshot> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.file_type().is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "path is no longer a regular file",
        ));
    }

    Ok(FileSnapshot {
        size_bytes: meta.len(),
        modified_at: meta.modified().ok().map(DateTime::<Utc>::from),
        file_identity: extract_file_identity(&meta),
    })
}

/// Determine whether a cached hash record is still valid for `snapshot`.
///
/// Requires matching size, modification timestamp, AND reliable platform file identity.
/// On platforms where stable Rust cannot establish a unique file identity (`file_identity`
/// is `None`), conservative revalidation is enforced by returning `false`.
pub fn is_cache_valid(snapshot: &FileSnapshot, cached: &CachedHashRecord) -> bool {
    let Some(ref snap_id) = snapshot.file_identity else {
        return false;
    };
    let Some(ref cached_id) = cached.file_identity else {
        return false;
    };

    snapshot.size_bytes == cached.size_bytes
        && snapshot.modified_at.is_some()
        && snapshot.modified_at == cached.modified_at
        && snap_id == cached_id
}

/// Verify that a file did not change between pre-hash snapshot, post-hash snapshot,
/// and the indexed `FileEntry` size.
pub fn verify_unchanged(
    before: &FileSnapshot,
    after: &FileSnapshot,
    indexed: &FileEntry,
) -> VerificationOutcome {
    if before.size_bytes != after.size_bytes {
        return VerificationOutcome::ChangedDuringHashing(format!(
            "file size changed during hashing ({} -> {} bytes)",
            before.size_bytes, after.size_bytes
        ));
    }
    if before.modified_at != after.modified_at {
        return VerificationOutcome::ChangedDuringHashing(
            "modification timestamp changed during hashing".to_owned(),
        );
    }
    if before.file_identity != after.file_identity {
        return VerificationOutcome::ChangedDuringHashing(
            "file identity changed during hashing".to_owned(),
        );
    }
    if after.size_bytes != indexed.size_bytes {
        return VerificationOutcome::ChangedDuringHashing(format!(
            "file size differs from indexed scan metadata (indexed {}, actual {})",
            indexed.size_bytes, after.size_bytes
        ));
    }
    VerificationOutcome::Valid
}

fn extract_file_identity(meta: &Metadata) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(format!("{}:{}", meta.dev(), meta.ino()))
    }
    #[cfg(not(unix))]
    {
        // Stable Rust on Windows does not expose volume_serial_number / file_index
        // without unstable `windows_by_handle`; return None so conservative
        // revalidation is used instead of relying solely on path + mtime.
        let _ = meta;
        let _ = SystemTime::UNIX_EPOCH;
        None
    }
}
