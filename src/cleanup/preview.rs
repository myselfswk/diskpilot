use chrono::Utc;
use uuid::Uuid;

use crate::cleanup::models::{CleanupPreview, CleanupPreviewItem, CleanupRequest};
use crate::cleanup::validation::validate_candidate;

/// Generate a live-validated dry-run preview for all selected candidates.
///
/// Inspects the current filesystem state for every file and never silently skips
/// validation failures.
pub fn generate_preview(request: &CleanupRequest) -> CleanupPreview {
    let mut items = Vec::with_capacity(request.candidates.len());
    let mut valid_files = 0usize;
    let mut rejected_files = 0usize;
    let mut total_valid_bytes = 0u64;

    for candidate in &request.candidates {
        let operation_id = Uuid::new_v4();
        match validate_candidate(
            candidate,
            request.operation_type,
            operation_id,
            &request.quarantine_roots,
        ) {
            Ok(validated) => {
                valid_files += 1;
                total_valid_bytes = total_valid_bytes.saturating_add(validated.size_bytes);
                items.push(CleanupPreviewItem {
                    operation_id,
                    candidate: candidate.clone(),
                    operation_type: request.operation_type,
                    live_size_bytes: Some(validated.size_bytes),
                    live_modified_at: validated.modified_at,
                    live_file_identity: validated.file_identity,
                    volume_root: Some(validated.volume_root),
                    proposed_destination: validated.proposed_destination,
                    warnings: validated.warnings,
                    rejection_reason: None,
                });
            }
            Err(err) => {
                rejected_files += 1;
                items.push(CleanupPreviewItem {
                    operation_id,
                    candidate: candidate.clone(),
                    operation_type: request.operation_type,
                    live_size_bytes: None,
                    live_modified_at: None,
                    live_file_identity: None,
                    volume_root: None,
                    proposed_destination: None,
                    warnings: Vec::new(),
                    rejection_reason: Some(err.to_string()),
                });
            }
        }
    }

    CleanupPreview {
        operation_type: request.operation_type,
        total_selected_files: items.len(),
        valid_files,
        rejected_files,
        total_valid_bytes,
        items,
        generated_at: Utc::now(),
    }
}
