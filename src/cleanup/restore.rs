use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use uuid::Uuid;

use crate::cleanup::errors::{CleanupError, classify_io};
use crate::cleanup::models::{RestoreDestinationMode, RestoreOutcome};
use crate::cleanup::validation::path_presence;
use crate::db::Database;
use crate::db::repositories::cleanup as cleanup_repo;
use crate::domain::cleanup::{CleanupOperationType, CleanupStatus};
use crate::platform::{exclusive_rename, extract_file_identity, is_reparse_point, same_filesystem};

/// Restore a DiskPilot-quarantined file safely with conflict detection and atomic no-overwrite rename.
pub fn restore_quarantined_file(
    db: &Database,
    record_id: Uuid,
    mode: RestoreDestinationMode,
) -> Result<RestoreOutcome, CleanupError> {
    restore_quarantined_file_with_hook(db, record_id, mode, || {})
}

/// Same as `restore_quarantined_file`, invoking `before_rename` immediately before
/// the OS-level exclusive rename (used by concurrency regression tests).
pub fn restore_quarantined_file_with_hook<F>(
    db: &Database,
    record_id: Uuid,
    mode: RestoreDestinationMode,
    before_rename: F,
) -> Result<RestoreOutcome, CleanupError>
where
    F: FnOnce(),
{
    let record = cleanup_repo::get_by_id(db, record_id)?.ok_or_else(|| {
        CleanupError::InvalidState(format!("cleanup record not found: {record_id}"))
    })?;

    if record.operation_type != CleanupOperationType::MoveToQuarantine {
        return Err(CleanupError::InvalidState(
            "only DiskPilot-managed quarantine records can be restored by DiskPilot".to_owned(),
        ));
    }

    if record.status != CleanupStatus::Completed {
        return Err(CleanupError::InvalidState(format!(
            "record status '{}' is not eligible for restoration",
            record.status
        )));
    }

    let quarantine_path = record.destination_path.clone().ok_or_else(|| {
        CleanupError::InvalidState("quarantine record is missing destination_path".to_owned())
    })?;

    // Revalidate quarantined file before restoration.
    let q_meta =
        fs::symlink_metadata(&quarantine_path).map_err(|err| classify_io(&quarantine_path, err))?;
    if q_meta.file_type().is_symlink() {
        return Err(CleanupError::SymbolicLinkRejected {
            path: quarantine_path,
        });
    }
    if is_reparse_point(&q_meta) {
        return Err(CleanupError::ReparsePointRejected {
            path: quarantine_path,
        });
    }
    if !q_meta.file_type().is_file() {
        return Err(CleanupError::UnsupportedEntryType {
            path: quarantine_path,
        });
    }
    if q_meta.len() != record.size_bytes {
        return Err(CleanupError::MetadataChanged {
            path: quarantine_path,
            reason: format!(
                "quarantined file size changed (expected {} B, actual {} B)",
                record.size_bytes,
                q_meta.len()
            ),
        });
    }
    if let (Some(expected_id), Some(actual_id)) = (
        record.file_identity.as_deref(),
        extract_file_identity(&quarantine_path).as_deref(),
    ) && expected_id != actual_id
    {
        return Err(CleanupError::MetadataChanged {
            path: quarantine_path,
            reason: format!(
                "quarantined file identity changed (expected {expected_id}, actual {actual_id})"
            ),
        });
    }

    let target_path = resolve_target_path(&record.original_path, mode)?;
    let target_parent = target_path
        .parent()
        .ok_or_else(|| CleanupError::ParentInaccessible {
            path: target_path.clone(),
        })?;

    let parent_meta =
        fs::symlink_metadata(target_parent).map_err(|_| CleanupError::ParentInaccessible {
            path: target_parent.to_path_buf(),
        })?;
    if parent_meta.file_type().is_symlink() || is_reparse_point(&parent_meta) {
        return Err(CleanupError::ReparsePointRejected {
            path: target_parent.to_path_buf(),
        });
    }
    if !parent_meta.file_type().is_dir() {
        return Err(CleanupError::ParentInaccessible {
            path: target_parent.to_path_buf(),
        });
    }

    let same_fs = same_filesystem(&quarantine_path, target_parent)
        .map_err(|e| CleanupError::InvalidState(e.to_string()))?;
    if !same_fs {
        return Err(CleanupError::CrossFilesystemQuarantine {
            source_path: quarantine_path,
            quarantine_dir: target_parent.to_path_buf(),
        });
    }

    if path_presence(&target_path)? {
        return Err(CleanupError::DestinationCollision { path: target_path });
    }

    // Persist target_path and Restoring intent BEFORE filesystem rename.
    cleanup_repo::begin_restoration(db, record.id, &target_path)?;

    before_rename();

    if let Err(err) = exclusive_rename(&quarantine_path, &target_path) {
        let mapped = CleanupError::from(err);
        let _ = cleanup_repo::update_journal(
            db,
            record.id,
            CleanupStatus::Completed,
            None,
            None,
            Some(&mapped.to_string()),
            Some("Restoration failed before move; file remains in quarantine"),
        );
        return Err(mapped);
    }

    // Verify restored state before marking Restored.
    if !path_presence(&target_path)? || path_presence(&quarantine_path)? {
        let msg = format!(
            "post-restoration verification failed for {}",
            target_path.display()
        );
        let _ = cleanup_repo::update_journal(
            db,
            record.id,
            CleanupStatus::RequiresAttention,
            None,
            None,
            Some(&msg),
            Some(&msg),
        );
        return Err(CleanupError::InvalidState(msg));
    }

    let note = if target_path != record.original_path {
        Some(format!("Restored to {}", target_path.display()))
    } else {
        Some("Restored to original path".to_owned())
    };

    cleanup_repo::update_journal(
        db,
        record.id,
        CleanupStatus::Restored,
        None,
        Some(Utc::now()),
        None,
        note.as_deref(),
    )?;

    let updated = cleanup_repo::get_by_id(db, record.id)?.unwrap_or(record);
    let metadata_note = check_metadata_note(&target_path);

    Ok(RestoreOutcome {
        record: updated,
        restored_path: target_path,
        metadata_note,
    })
}

fn resolve_target_path(
    original_path: &Path,
    mode: RestoreDestinationMode,
) -> Result<PathBuf, CleanupError> {
    match mode {
        RestoreDestinationMode::OriginalPath => {
            if path_presence(original_path)? {
                return Err(CleanupError::DestinationCollision {
                    path: original_path.to_path_buf(),
                });
            }
            Ok(original_path.to_path_buf())
        }
        RestoreDestinationMode::CustomPath(custom) => {
            if path_presence(&custom)? {
                return Err(CleanupError::DestinationCollision { path: custom });
            }
            Ok(custom)
        }
        RestoreDestinationMode::AutoNonConflicting => {
            if !path_presence(original_path)? {
                return Ok(original_path.to_path_buf());
            }
            let parent =
                original_path
                    .parent()
                    .ok_or_else(|| CleanupError::ParentInaccessible {
                        path: original_path.to_path_buf(),
                    })?;
            let stem = original_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("restored");
            let ext = original_path.extension().and_then(|e| e.to_str());

            for idx in 1..=10_000u32 {
                let candidate_name = match ext {
                    Some(e) if !e.is_empty() => format!("{stem} (restored {idx}).{e}"),
                    _ => format!("{stem} (restored {idx})"),
                };
                let candidate = parent.join(candidate_name);
                if !path_presence(&candidate)? {
                    return Ok(candidate);
                }
            }

            Err(CleanupError::DestinationCollision {
                path: original_path.to_path_buf(),
            })
        }
    }
}

fn check_metadata_note(path: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        let _ = path;
        Some("Permissions and timestamps preserved via same-volume rename; Windows ACL inheritance reflects destination folder.".to_owned())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}
