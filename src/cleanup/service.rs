use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::cleanup::errors::CleanupError;
use crate::cleanup::journal;
use crate::cleanup::models::{
    CleanupBatchProgress, CleanupExecutionReport, CleanupItemOutcome, CleanupPreview,
};
use crate::cleanup::quarantine::move_to_quarantine_atomic;
use crate::cleanup::trash::move_to_os_trash;
use crate::cleanup::validation::validate_candidate;
use crate::db::Database;
use crate::domain::cleanup::{CleanupOperationType, CleanupStatus};
use crate::platform::PlatformOperations;
use crate::scanner::CancellationToken;

/// Execute a confirmed `CleanupPreview` item-by-item with live revalidation,
/// journal persistence, and cooperative cancellation between files.
///
/// An individual filesystem operation is never interrupted mid-flight; cancellation
/// takes effect cleanly between files.
pub fn execute_cleanup_preview<F>(
    db: &Arc<Mutex<Database>>,
    preview: &CleanupPreview,
    quarantine_roots: &HashMap<PathBuf, PathBuf>,
    platform: &dyn PlatformOperations,
    cancellation: &CancellationToken,
    mut on_progress: F,
) -> Result<CleanupExecutionReport, CleanupError>
where
    F: FnMut(CleanupBatchProgress),
{
    let valid_items: Vec<_> = preview.items.iter().filter(|i| i.is_valid()).collect();
    let total_items = valid_items.len();
    let mut processed = 0usize;
    let mut succeeded = 0usize;
    let mut failed = 0usize;
    let mut cancelled = false;
    let mut outcomes = Vec::with_capacity(total_items);

    on_progress(CleanupBatchProgress {
        total_items,
        processed_items: 0,
        succeeded_items: 0,
        failed_items: 0,
        current_file: None,
        cancelled: false,
    });

    for item in valid_items {
        if cancellation.is_cancelled() {
            cancelled = true;
            break;
        }

        on_progress(CleanupBatchProgress {
            total_items,
            processed_items: processed,
            succeeded_items: succeeded,
            failed_items: failed,
            current_file: Some(item.candidate.path.clone()),
            cancelled: false,
        });

        // 1. Persist Validating intent in SQLite journal before touching disk.
        {
            let guard = db
                .lock()
                .map_err(|_| CleanupError::InvalidState("database mutex poisoned".to_owned()))?;
            journal::begin_operation(&guard, item)?;
        }

        // 2. Revalidate live filesystem state (including previewed file_identity) immediately before execution.
        let mut candidate_with_preview_id = item.candidate.clone();
        if candidate_with_preview_id.expected_file_identity.is_none() {
            candidate_with_preview_id.expected_file_identity = item.live_file_identity.clone();
        }
        let revalidated = match validate_candidate(
            &candidate_with_preview_id,
            item.operation_type,
            item.operation_id,
            quarantine_roots,
        ) {
            Ok(v) => v,
            Err(err) => {
                let msg = err.to_string();
                if let Ok(guard) = db.lock() {
                    let _ = journal::mark_failed(&guard, item.operation_id, &msg);
                }
                failed += 1;
                processed += 1;
                outcomes.push(CleanupItemOutcome {
                    operation_id: item.operation_id,
                    original_path: item.candidate.path.clone(),
                    destination_path: None,
                    status: CleanupStatus::Failed,
                    message: Some(msg),
                });
                continue;
            }
        };

        // 3. Persist Executing state before filesystem mutation.
        {
            let guard = db
                .lock()
                .map_err(|_| CleanupError::InvalidState("database mutex poisoned".to_owned()))?;
            journal::mark_executing(
                &guard,
                item.operation_id,
                revalidated.proposed_destination.as_deref(),
            )?;
        }

        // 4. Perform the filesystem operation.
        let fs_result = match item.operation_type {
            CleanupOperationType::MoveToQuarantine => match revalidated.proposed_destination {
                Some(ref dest) => move_to_quarantine_atomic(&item.candidate.path, dest),
                None => Err(CleanupError::InvalidState(
                    "missing quarantine destination".to_owned(),
                )),
            },
            CleanupOperationType::MoveToTrash => move_to_os_trash(platform, &item.candidate.path),
            CleanupOperationType::PermanentDelete => Err(CleanupError::InvalidState(
                "permanent deletion is disabled in Phase 5".to_owned(),
            )),
        };

        // 5. Verify and persist final journal outcome.
        match fs_result {
            Ok(()) => {
                let guard = db.lock().map_err(|_| {
                    CleanupError::InvalidState("database mutex poisoned".to_owned())
                })?;
                journal::mark_completed(
                    &guard,
                    item.operation_id,
                    revalidated.proposed_destination.as_deref(),
                )?;
                succeeded += 1;
                outcomes.push(CleanupItemOutcome {
                    operation_id: item.operation_id,
                    original_path: item.candidate.path.clone(),
                    destination_path: revalidated.proposed_destination,
                    status: CleanupStatus::Completed,
                    message: None,
                });
            }
            Err(err) => {
                let msg = err.to_string();
                let guard = db.lock().map_err(|_| {
                    CleanupError::InvalidState("database mutex poisoned".to_owned())
                })?;
                journal::mark_failed(&guard, item.operation_id, &msg)?;
                failed += 1;
                outcomes.push(CleanupItemOutcome {
                    operation_id: item.operation_id,
                    original_path: item.candidate.path.clone(),
                    destination_path: revalidated.proposed_destination,
                    status: CleanupStatus::Failed,
                    message: Some(msg),
                });
            }
        }

        processed += 1;
    }

    on_progress(CleanupBatchProgress {
        total_items,
        processed_items: processed,
        succeeded_items: succeeded,
        failed_items: failed,
        current_file: None,
        cancelled,
    });

    Ok(CleanupExecutionReport {
        operation_type: preview.operation_type,
        total_requested: total_items,
        succeeded,
        failed,
        cancelled,
        outcomes,
    })
}
