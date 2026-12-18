use std::collections::HashMap;
use std::path::PathBuf;

use chrono::Utc;
use uuid::Uuid;

use crate::domain::duplicate::{DuplicateGroup, DuplicateGroupStatus, HashAlgorithm};
use crate::domain::file_entry::FileEntry;

/// A verified group of exact duplicate files with theoretical reclaimable space.
#[derive(Debug, Clone)]
pub struct DuplicateGroupSummary {
    pub group: DuplicateGroup,
    pub entries: Vec<FileEntry>,
    pub copies: usize,
    pub total_duplicated_bytes: u64,
    /// Theoretical reclaimable bytes: `(N - 1) * file_size`.
    /// Informational only; never implies automatic deletion.
    pub reclaimable_bytes: u64,
}

/// Complete result of a duplicate detection run.
#[derive(Debug, Clone)]
pub struct DuplicateDetectionReport {
    pub scan_id: Uuid,
    pub groups: Vec<DuplicateGroupSummary>,
    pub files_processed: u64,
    pub candidate_files: u64,
    pub files_hashed: u64,
    pub cache_hits: u64,
    pub revalidation_required: Vec<PathBuf>,
    pub errors: Vec<String>,
    pub total_reclaimable_bytes: u64,
    pub cancelled: bool,
}

/// Verified file entry paired with its computed BLAKE3 digest and actual size.
#[derive(Debug, Clone)]
pub struct HashedCandidate {
    pub entry: FileEntry,
    pub content_hash: String,
    pub verified_size: u64,
}

/// Group verified hashed candidates by `(verified_size, content_hash)` where `copies >= 2`.
pub fn build_duplicate_groups(
    scan_id: Uuid,
    hashed: Vec<HashedCandidate>,
) -> Vec<DuplicateGroupSummary> {
    let mut buckets: HashMap<(u64, String), Vec<FileEntry>> = HashMap::new();
    for item in hashed {
        buckets
            .entry((item.verified_size, item.content_hash))
            .or_default()
            .push(item.entry);
    }

    let now = Utc::now();
    let mut summaries: Vec<DuplicateGroupSummary> = buckets
        .into_iter()
        .filter_map(|((file_size, content_hash), mut entries)| {
            if entries.len() < 2 {
                return None;
            }
            entries.sort_by(|a, b| a.path.cmp(&b.path));
            let copies = entries.len();
            let entry_ids: Vec<Uuid> = entries.iter().map(|e| e.id).collect();
            let total_duplicated_bytes = file_size.saturating_mul(copies as u64);
            let reclaimable_bytes = file_size.saturating_mul((copies - 1) as u64);

            let group = DuplicateGroup {
                id: Uuid::new_v4(),
                scan_id,
                algorithm: HashAlgorithm::Blake3,
                content_hash,
                file_size,
                entry_ids,
                detected_at: now,
                status: DuplicateGroupStatus::Detected,
            };

            Some(DuplicateGroupSummary {
                group,
                entries,
                copies,
                total_duplicated_bytes,
                reclaimable_bytes,
            })
        })
        .collect();

    summaries.sort_by(|a, b| {
        b.reclaimable_bytes
            .cmp(&a.reclaimable_bytes)
            .then_with(|| b.group.file_size.cmp(&a.group.file_size))
            .then_with(|| a.group.content_hash.cmp(&b.group.content_hash))
    });

    summaries
}
