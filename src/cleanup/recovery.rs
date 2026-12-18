use std::fs;
use std::path::Path;

use chrono::Utc;

use crate::cleanup::errors::CleanupError;
use crate::cleanup::models::{RecoveryItem, RecoveryReport};
use crate::cleanup::validation::path_presence;
use crate::db::Database;
use crate::db::repositories::cleanup as cleanup_repo;
use crate::domain::cleanup::{CleanupOperationType, CleanupRecord, CleanupStatus};
use crate::platform::extract_file_identity;

/// Reconcile any cleanup or restoration operations left in intermediate journal states
/// (`Validating`, `Executing`, `Restoring`) after an unexpected exit or crash.
///
/// Idempotent: running recovery multiple times produces no additional state changes
/// once intermediate records are reconciled, and never deletes or overwrites files.
/// Inaccessible paths are treated conservatively as `RequiresAttention`.
pub fn recover_interrupted_operations(db: &Database) -> Result<RecoveryReport, CleanupError> {
    let pending = cleanup_repo::list_intermediate_for_recovery(db)?;
    let mut report = RecoveryReport {
        inspected_count: pending.len(),
        items: Vec::with_capacity(pending.len()),
    };

    for record in pending {
        let (new_status, note) = reconcile_record(&record);

        let completed_at = matches!(
            new_status,
            CleanupStatus::Completed | CleanupStatus::Restored | CleanupStatus::Failed
        )
        .then_some(Utc::now());

        cleanup_repo::update_journal(
            db,
            record.id,
            new_status,
            None,
            completed_at,
            None,
            Some(&note),
        )?;

        report.items.push(RecoveryItem {
            record_id: record.id,
            original_path: record.original_path,
            previous_status: record.status,
            new_status,
            note,
        });
    }

    Ok(report)
}

fn reconcile_record(record: &CleanupRecord) -> (CleanupStatus, String) {
    let orig_presence = path_presence(&record.original_path);
    let dest_presence = match record.destination_path.as_deref() {
        Some(p) => path_presence(p),
        None => Ok(false),
    };

    match record.status {
        CleanupStatus::Validating => (
            CleanupStatus::Failed,
            "Interrupted during validation before any filesystem change occurred.".to_owned(),
        ),
        CleanupStatus::Executing => match record.operation_type {
            CleanupOperationType::MoveToQuarantine => match (orig_presence, dest_presence) {
                (Ok(false), Ok(true)) => (
                    CleanupStatus::Completed,
                    "Recovered: file confirmed in quarantine after interruption before DB commit."
                        .to_owned(),
                ),
                (Ok(true), Ok(false)) => (
                    CleanupStatus::Interrupted,
                    "Interrupted before move completed; original file remains untouched."
                        .to_owned(),
                ),
                (Ok(true), Ok(true)) => (
                    CleanupStatus::RequiresAttention,
                    "Both original and quarantine paths exist after interruption; inspect manually."
                        .to_owned(),
                ),
                (Ok(false), Ok(false)) => (
                    CleanupStatus::RequiresAttention,
                    "Neither original nor quarantine path found after interruption.".to_owned(),
                ),
                (Err(err), _) | (_, Err(err)) => (
                    CleanupStatus::RequiresAttention,
                    format!("Path inaccessible during crash recovery ({err}); inspect manually."),
                ),
            },
            CleanupOperationType::MoveToTrash => match orig_presence {
                Ok(true) => (
                    CleanupStatus::Interrupted,
                    "Interrupted before OS Trash move completed; original file remains untouched."
                        .to_owned(),
                ),
                Ok(false) => (
                    CleanupStatus::RequiresAttention,
                    "Original file no longer present after OS Trash interruption; verify in OS Trash."
                        .to_owned(),
                ),
                Err(err) => (
                    CleanupStatus::RequiresAttention,
                    format!(
                        "Original path inaccessible during OS Trash recovery ({err}); inspect manually."
                    ),
                ),
            },
            CleanupOperationType::PermanentDelete => (
                CleanupStatus::RequiresAttention,
                "Interrupted permanent delete operation requires manual verification.".to_owned(),
            ),
        },
        CleanupStatus::Restoring => {
            let target_path = record
                .restore_target_path
                .as_deref()
                .unwrap_or(&record.original_path);
            let target_presence = path_presence(target_path);

            match (target_presence, dest_presence) {
                (Ok(true), Ok(false)) => {
                    if verify_expected_file(target_path, record) {
                        (
                            CleanupStatus::Restored,
                            format!(
                                "Recovered: file confirmed restored at {} after interruption.",
                                target_path.display()
                            ),
                        )
                    } else {
                        (
                            CleanupStatus::RequiresAttention,
                            format!(
                                "Target {} exists after restoration interruption, but its size or identity does not match the quarantined file.",
                                target_path.display()
                            ),
                        )
                    }
                }
                (Ok(false), Ok(true)) => (
                    CleanupStatus::Completed,
                    "Restoration interrupted before move; file remains safely in quarantine."
                        .to_owned(),
                ),
                (Ok(true), Ok(true)) => (
                    CleanupStatus::RequiresAttention,
                    format!(
                        "Both quarantine path and restoration target {} exist; inspect manually.",
                        target_path.display()
                    ),
                ),
                (Ok(false), Ok(false)) => (
                    CleanupStatus::RequiresAttention,
                    format!(
                        "Neither quarantine file nor restoration target {} found after interruption.",
                        target_path.display()
                    ),
                ),
                (Err(err), _) | (_, Err(err)) => (
                    CleanupStatus::RequiresAttention,
                    format!(
                        "Path inaccessible during restoration recovery ({err}); inspect manually."
                    ),
                ),
            }
        }
        other => (other, "No recovery action needed.".to_owned()),
    }
}

fn verify_expected_file(path: &Path, record: &CleanupRecord) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() != record.size_bytes {
        return false;
    }
    if let (Some(expected_id), Some(actual_id)) = (
        record.file_identity.as_deref(),
        extract_file_identity(path).as_deref(),
    ) {
        return expected_id == actual_id;
    }
    true
}
