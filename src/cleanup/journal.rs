use std::path::Path;

use chrono::Utc;
use uuid::Uuid;

use crate::cleanup::errors::CleanupError;
use crate::cleanup::models::CleanupPreviewItem;
use crate::db::Database;
use crate::db::repositories::cleanup as cleanup_repo;
use crate::domain::cleanup::{CleanupRecord, CleanupStatus};

/// Persist a new journal record in `Validating` state before any filesystem operation.
pub fn begin_operation(
    db: &Database,
    item: &CleanupPreviewItem,
) -> Result<CleanupRecord, CleanupError> {
    let now = Utc::now();
    let record = CleanupRecord {
        id: item.operation_id,
        file_entry_id: item.candidate.file_entry_id,
        original_path: item.candidate.path.clone(),
        destination_path: item.proposed_destination.clone(),
        restore_target_path: None,
        size_bytes: item.live_size_bytes.unwrap_or(0),
        modified_at: item.live_modified_at,
        file_identity: item.live_file_identity.clone(),
        volume_root: item.volume_root.clone(),
        operation_type: item.operation_type,
        status: CleanupStatus::Validating,
        created_at: now,
        updated_at: now,
        completed_at: None,
        error_message: None,
        recovery_note: None,
    };

    cleanup_repo::create(db, &record)?;
    Ok(record)
}

/// Transition an active journal record to `Executing` immediately before the filesystem mutation.
pub fn mark_executing(
    db: &Database,
    id: Uuid,
    destination_path: Option<&Path>,
) -> Result<(), CleanupError> {
    cleanup_repo::update_journal(
        db,
        id,
        CleanupStatus::Executing,
        destination_path,
        None,
        None,
        None,
    )?;
    Ok(())
}

/// Transition a journal record to `Completed` after verifying the filesystem result.
pub fn mark_completed(
    db: &Database,
    id: Uuid,
    destination_path: Option<&Path>,
) -> Result<(), CleanupError> {
    cleanup_repo::update_journal(
        db,
        id,
        CleanupStatus::Completed,
        destination_path,
        Some(Utc::now()),
        None,
        None,
    )?;
    Ok(())
}

/// Transition a journal record to `Failed` with an explicit error reason.
pub fn mark_failed(db: &Database, id: Uuid, error: &str) -> Result<(), CleanupError> {
    cleanup_repo::update_journal(
        db,
        id,
        CleanupStatus::Failed,
        None,
        Some(Utc::now()),
        Some(error),
        None,
    )?;
    Ok(())
}
