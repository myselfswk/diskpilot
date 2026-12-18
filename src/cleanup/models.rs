use std::collections::HashMap;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::domain::cleanup::{CleanupOperationType, CleanupRecord, CleanupStatus};
use crate::domain::file_entry::{EntryType, FileEntry};

/// A user-reviewed candidate eligible for cleanup selection.
#[derive(Debug, Clone)]
pub struct CleanupCandidate {
    pub file_entry_id: Option<Uuid>,
    pub path: PathBuf,
    pub file_name: String,
    pub expected_size_bytes: Option<u64>,
    pub expected_modified_at: Option<DateTime<Utc>>,
    pub expected_file_identity: Option<String>,
    pub entry_type: EntryType,
    pub discovery_reason: String,
}

impl CleanupCandidate {
    /// Build a `CleanupCandidate` from an indexed `FileEntry` and an explicit reason.
    pub fn from_entry(entry: &FileEntry, reason: impl Into<String>) -> Self {
        Self {
            file_entry_id: Some(entry.id),
            path: entry.path.clone(),
            file_name: entry.file_name.clone(),
            expected_size_bytes: Some(entry.size_bytes),
            expected_modified_at: entry.modified_at,
            expected_file_identity: None,
            entry_type: entry.entry_type,
            discovery_reason: reason.into(),
        }
    }
}

/// Request to preview or execute a cleanup operation for selected candidates.
#[derive(Debug, Clone)]
pub struct CleanupRequest {
    pub operation_type: CleanupOperationType,
    pub candidates: Vec<CleanupCandidate>,
    /// User-approved quarantine directories keyed by volume root path.
    pub quarantine_roots: HashMap<PathBuf, PathBuf>,
}

/// Per-file preview item generated from live filesystem inspection.
#[derive(Debug, Clone)]
pub struct CleanupPreviewItem {
    pub operation_id: Uuid,
    pub candidate: CleanupCandidate,
    pub operation_type: CleanupOperationType,
    pub live_size_bytes: Option<u64>,
    pub live_modified_at: Option<DateTime<Utc>>,
    pub live_file_identity: Option<String>,
    pub volume_root: Option<PathBuf>,
    pub proposed_destination: Option<PathBuf>,
    pub warnings: Vec<String>,
    pub rejection_reason: Option<String>,
}

impl CleanupPreviewItem {
    pub fn is_valid(&self) -> bool {
        self.rejection_reason.is_none()
    }
}

/// Dry-run preview summarizing all selected files before explicit confirmation.
#[derive(Debug, Clone)]
pub struct CleanupPreview {
    pub operation_type: CleanupOperationType,
    pub items: Vec<CleanupPreviewItem>,
    pub total_selected_files: usize,
    pub valid_files: usize,
    pub rejected_files: usize,
    pub total_valid_bytes: u64,
    pub generated_at: DateTime<Utc>,
}

/// Progress snapshot for an in-flight cleanup batch.
#[derive(Debug, Clone)]
pub struct CleanupBatchProgress {
    pub total_items: usize,
    pub processed_items: usize,
    pub succeeded_items: usize,
    pub failed_items: usize,
    pub current_file: Option<PathBuf>,
    pub cancelled: bool,
}

/// Outcome of a single executed cleanup item.
#[derive(Debug, Clone)]
pub struct CleanupItemOutcome {
    pub operation_id: Uuid,
    pub original_path: PathBuf,
    pub destination_path: Option<PathBuf>,
    pub status: CleanupStatus,
    pub message: Option<String>,
}

/// Summary report after executing a confirmed cleanup preview.
#[derive(Debug, Clone)]
pub struct CleanupExecutionReport {
    pub operation_type: CleanupOperationType,
    pub total_requested: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub cancelled: bool,
    pub outcomes: Vec<CleanupItemOutcome>,
}

/// User-selected conflict resolution strategy when restoring a quarantined file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreDestinationMode {
    /// Restore to `record.original_path` (fails if destination already exists).
    OriginalPath,
    /// Restore to `record.original_path` if free, otherwise generate a non-conflicting name.
    AutoNonConflicting,
    /// Restore to an explicit user-chosen path (must not already exist).
    CustomPath(PathBuf),
}

/// Outcome of restoring a quarantined file.
#[derive(Debug, Clone)]
pub struct RestoreOutcome {
    pub record: CleanupRecord,
    pub restored_path: PathBuf,
    pub metadata_note: Option<String>,
}

/// Outcome for a single journal entry reconciled during startup crash recovery.
#[derive(Debug, Clone)]
pub struct RecoveryItem {
    pub record_id: Uuid,
    pub original_path: PathBuf,
    pub previous_status: CleanupStatus,
    pub new_status: CleanupStatus,
    pub note: String,
}

/// Summary of idempotent startup crash recovery.
#[derive(Debug, Clone, Default)]
pub struct RecoveryReport {
    pub inspected_count: usize,
    pub items: Vec<RecoveryItem>,
}
