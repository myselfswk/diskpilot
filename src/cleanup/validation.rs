use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::cleanup::errors::{CleanupError, classify_io};
use crate::cleanup::models::CleanupCandidate;
use crate::domain::cleanup::CleanupOperationType;
use crate::platform::{
    extract_file_identity, is_reparse_point, same_filesystem, volume_root_for_path,
};

/// Live filesystem metadata captured during validation.
#[derive(Debug, Clone)]
pub struct ValidatedFile {
    pub size_bytes: u64,
    pub modified_at: Option<DateTime<Utc>>,
    pub file_identity: Option<String>,
    pub volume_root: PathBuf,
    pub proposed_destination: Option<PathBuf>,
    pub warnings: Vec<String>,
}

/// Check whether `path` is present on disk using `fs::symlink_metadata` (never follows symlinks).
///
/// - Returns `Ok(true)` if the entry exists (including broken symbolic links).
/// - Returns `Ok(false)` **only** when the OS reports `ErrorKind::NotFound`.
/// - Returns `Err(CleanupError)` on `PermissionDenied` or any other filesystem error so
///   inaccessible paths are never misclassified as available destinations.
pub fn path_presence(path: &Path) -> Result<bool, CleanupError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(err) => Err(classify_io(path, err)),
    }
}

/// Validate a `CleanupCandidate` against the live filesystem immediately before preview or execution.
///
/// Never follows symlinks or Windows reparse points, never approves directories,
/// and never falls back to cross-volume moves.
pub fn validate_candidate(
    candidate: &CleanupCandidate,
    operation_type: CleanupOperationType,
    operation_id: Uuid,
    quarantine_roots: &HashMap<PathBuf, PathBuf>,
) -> Result<ValidatedFile, CleanupError> {
    if operation_type == CleanupOperationType::PermanentDelete {
        return Err(CleanupError::InvalidState(
            "permanent deletion is deferred and disabled in Phase 5".to_owned(),
        ));
    }

    let meta =
        fs::symlink_metadata(&candidate.path).map_err(|err| classify_io(&candidate.path, err))?;

    let ftype = meta.file_type();
    if ftype.is_symlink() {
        return Err(CleanupError::SymbolicLinkRejected {
            path: candidate.path.clone(),
        });
    }
    if is_reparse_point(&meta) {
        return Err(CleanupError::ReparsePointRejected {
            path: candidate.path.clone(),
        });
    }
    if ftype.is_dir() {
        return Err(CleanupError::DirectoryRejected {
            path: candidate.path.clone(),
        });
    }
    if !ftype.is_file() {
        return Err(CleanupError::UnsupportedEntryType {
            path: candidate.path.clone(),
        });
    }

    let size_bytes = meta.len();
    let modified_at = meta.modified().ok().map(DateTime::<Utc>::from);
    let file_identity = extract_file_identity(&candidate.path);
    let mut warnings = Vec::new();

    if let Some(expected_size) = candidate.expected_size_bytes
        && size_bytes != expected_size
    {
        return Err(CleanupError::MetadataChanged {
            path: candidate.path.clone(),
            reason: format!(
                "file size changed (expected {expected_size} B, actual {size_bytes} B)"
            ),
        });
    }

    if let (Some(expected_mtime), Some(actual_mtime)) =
        (candidate.expected_modified_at, modified_at)
        && expected_mtime != actual_mtime
    {
        return Err(CleanupError::MetadataChanged {
            path: candidate.path.clone(),
            reason: "modification timestamp changed since indexing".to_owned(),
        });
    }

    if let (Some(expected_id), Some(actual_id)) = (
        candidate.expected_file_identity.as_deref(),
        file_identity.as_deref(),
    ) && expected_id != actual_id
    {
        return Err(CleanupError::MetadataChanged {
            path: candidate.path.clone(),
            reason: format!("file identity changed (expected {expected_id}, actual {actual_id})"),
        });
    }

    if modified_at.is_none() {
        warnings.push("Modification timestamp unavailable on this filesystem".to_owned());
    }

    let volume_root = volume_root_for_path(&candidate.path)
        .map_err(|e| CleanupError::InvalidState(e.to_string()))?;

    let proposed_destination = match operation_type {
        CleanupOperationType::MoveToQuarantine => {
            let quarantine_dir =
                find_quarantine_dir(&volume_root, quarantine_roots).ok_or_else(|| {
                    CleanupError::QuarantineRootUnavailable {
                        volume: volume_root.display().to_string(),
                    }
                })?;

            if let Ok(q_meta) = fs::symlink_metadata(&quarantine_dir)
                && (q_meta.file_type().is_symlink() || is_reparse_point(&q_meta))
            {
                return Err(CleanupError::ReparsePointRejected {
                    path: quarantine_dir,
                });
            }

            let same_fs = same_filesystem(&candidate.path, &quarantine_dir)
                .map_err(|e| CleanupError::InvalidState(e.to_string()))?;
            if !same_fs {
                return Err(CleanupError::CrossFilesystemQuarantine {
                    source_path: candidate.path.clone(),
                    quarantine_dir,
                });
            }

            let dest =
                build_quarantine_destination(&quarantine_dir, operation_id, &candidate.file_name);
            if path_presence(&dest)? {
                return Err(CleanupError::DestinationCollision { path: dest });
            }
            Some(dest)
        }
        CleanupOperationType::MoveToTrash => {
            warnings.push(
                "Sent to OS Trash: restoration is managed by your operating system, not DiskPilot."
                    .to_owned(),
            );
            None
        }
        CleanupOperationType::PermanentDelete => unreachable!(),
    };

    Ok(ValidatedFile {
        size_bytes,
        modified_at,
        file_identity,
        volume_root,
        proposed_destination,
        warnings,
    })
}

/// Construct a unique, collision-resistant destination path inside `quarantine_dir`.
pub fn build_quarantine_destination(
    quarantine_dir: &Path,
    operation_id: Uuid,
    file_name: &str,
) -> PathBuf {
    let safe_name = Path::new(file_name)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("quarantined_file");
    quarantine_dir.join(format!("{operation_id}_{safe_name}"))
}

fn find_quarantine_dir(
    volume_root: &Path,
    quarantine_roots: &HashMap<PathBuf, PathBuf>,
) -> Option<PathBuf> {
    if let Some(dir) = quarantine_roots.get(volume_root) {
        return Some(dir.clone());
    }
    #[cfg(windows)]
    {
        let target = volume_root.to_string_lossy().to_ascii_lowercase();
        for (k, v) in quarantine_roots {
            if k.to_string_lossy().to_ascii_lowercase() == target {
                return Some(v.clone());
            }
        }
    }
    None
}
