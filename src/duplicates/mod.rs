//! Read-only exact duplicate detection subsystem using size pre-filtering,
//! conservative metadata verification, SQLite hash caching, and bounded parallel BLAKE3 hashing.

pub mod candidate_filter;
pub mod grouping;
pub mod hashing;
pub mod progress;
pub mod verification;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use rayon::prelude::*;
use uuid::Uuid;

use crate::db::Database;
use crate::db::repositories::hash_cache::CachedHashRecord;
use crate::db::repositories::{duplicates as dup_repo, files as files_repo, hash_cache};
use crate::domain::duplicate::HashAlgorithm;
use crate::domain::file_entry::FileEntry;
use crate::scanner::CancellationToken;

pub use candidate_filter::{CandidateGroup, DuplicateScanOptions, filter_candidates};
pub use grouping::{DuplicateDetectionReport, DuplicateGroupSummary, HashedCandidate};
pub use hashing::{HashError, hash_file_streaming};
pub use progress::{DuplicateProgress, DuplicateProgressReporter, DuplicateStatus};
pub use verification::{FileSnapshot, VerificationOutcome, capture_snapshot, verify_unchanged};

enum CandidateProcessResult {
    Hashed {
        candidate: Box<HashedCandidate>,
        cache_record: Option<CachedHashRecord>,
        from_cache: bool,
    },
    RevalidationNeeded(PathBuf, String),
    Error(String),
    Cancelled,
}

/// Execute duplicate detection for `scan_id` using bounded Rayon parallelism and SQLite persistence.
pub fn run_duplicate_detection_blocking(
    db: Arc<Mutex<Database>>,
    scan_id: Uuid,
    options: DuplicateScanOptions,
    cancellation: CancellationToken,
    progress: DuplicateProgressReporter,
) -> Result<DuplicateDetectionReport, String> {
    progress.set_phase(
        DuplicateStatus::Filtering,
        "Loading indexed files and pre-filtering by size",
    );

    let entries = {
        let guard = db
            .lock()
            .map_err(|_| "database mutex poisoned".to_owned())?;
        files_repo::list_regular_files_by_scan(&guard, scan_id, 0).map_err(|e| e.to_string())?
    };

    if cancellation.is_cancelled() {
        progress.set_phase(DuplicateStatus::Cancelled, "Cancelled");
        return Ok(cancelled_report(scan_id, &progress));
    }

    let (files_processed, candidate_groups) = filter_candidates(&entries, &options);
    let candidate_files: Vec<FileEntry> = candidate_groups
        .into_iter()
        .flat_map(|g| g.entries)
        .collect();
    let candidate_count = candidate_files.len() as u64;
    progress.set_totals(files_processed, candidate_count);

    if candidate_files.is_empty() {
        {
            let mut guard = db
                .lock()
                .map_err(|_| "database mutex poisoned".to_owned())?;
            dup_repo::delete_by_scan(&guard, scan_id).map_err(|e| e.to_string())?;
            let _ = &mut *guard;
        }
        progress.set_phase(DuplicateStatus::Completed, "No duplicate candidates found");
        return Ok(DuplicateDetectionReport {
            scan_id,
            groups: Vec::new(),
            files_processed,
            candidate_files: 0,
            files_hashed: 0,
            cache_hits: 0,
            revalidation_required: Vec::new(),
            errors: Vec::new(),
            total_reclaimable_bytes: 0,
            cancelled: false,
        });
    }

    progress.set_phase(
        DuplicateStatus::Hashing,
        format!("Hashing {candidate_count} candidate file(s) with BLAKE3"),
    );

    let threads = options.max_concurrency.clamp(1, 64);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .map_err(|e| format!("failed to build Rayon thread pool: {e}"))?;

    let results: Vec<CandidateProcessResult> = pool.install(|| {
        candidate_files
            .par_iter()
            .map(|entry| process_candidate(entry, &db, &cancellation, &progress))
            .collect()
    });

    let mut hashed_candidates = Vec::new();
    let mut new_cache_records = Vec::new();
    let mut file_hash_updates = Vec::new();
    let mut revalidation_required = Vec::new();
    let mut errors = Vec::new();
    let mut cache_hits = 0u64;
    let mut files_hashed = 0u64;

    for res in results {
        match res {
            CandidateProcessResult::Hashed {
                candidate,
                cache_record,
                from_cache,
            } => {
                files_hashed += 1;
                if from_cache {
                    cache_hits += 1;
                }
                file_hash_updates.push((candidate.entry.id, candidate.content_hash.clone()));
                if let Some(rec) = cache_record {
                    new_cache_records.push(rec);
                }
                hashed_candidates.push(*candidate);
            }
            CandidateProcessResult::RevalidationNeeded(path, reason) => {
                revalidation_required.push(path.clone());
                errors.push(format!("{}: {reason}", path.display()));
            }
            CandidateProcessResult::Error(msg) => {
                errors.push(msg);
            }
            CandidateProcessResult::Cancelled => {}
        }
    }

    if cancellation.is_cancelled() {
        progress.set_phase(DuplicateStatus::Cancelled, "Cancelled");
        return Ok(DuplicateDetectionReport {
            scan_id,
            groups: Vec::new(),
            files_processed,
            candidate_files: candidate_count,
            files_hashed,
            cache_hits,
            revalidation_required,
            errors,
            total_reclaimable_bytes: 0,
            cancelled: true,
        });
    }

    progress.set_phase(DuplicateStatus::Grouping, "Grouping verified duplicates");
    let groups = grouping::build_duplicate_groups(scan_id, hashed_candidates);
    let total_reclaimable_bytes: u64 = groups.iter().map(|g| g.reclaimable_bytes).sum();
    progress.set_groups_discovered(groups.len() as u64);

    // Persist hashes, cache records, and duplicate groups in SQLite transactions.
    {
        let mut guard = db
            .lock()
            .map_err(|_| "database mutex poisoned".to_owned())?;
        files_repo::update_content_hashes_batch(&mut guard, &file_hash_updates)
            .map_err(|e| e.to_string())?;
        hash_cache::upsert_batch(&mut guard, &new_cache_records).map_err(|e| e.to_string())?;
        let domain_groups: Vec<_> = groups.iter().map(|g| g.group.clone()).collect();
        dup_repo::replace_for_scan(&mut guard, scan_id, &domain_groups)
            .map_err(|e| e.to_string())?;
    }

    progress.set_phase(DuplicateStatus::Completed, "Duplicate detection complete");

    Ok(DuplicateDetectionReport {
        scan_id,
        groups,
        files_processed,
        candidate_files: candidate_count,
        files_hashed,
        cache_hits,
        revalidation_required,
        errors,
        total_reclaimable_bytes,
        cancelled: false,
    })
}

fn process_candidate(
    entry: &FileEntry,
    db: &Arc<Mutex<Database>>,
    cancel: &CancellationToken,
    progress: &DuplicateProgressReporter,
) -> CandidateProcessResult {
    if cancel.is_cancelled() {
        return CandidateProcessResult::Cancelled;
    }

    let before = match capture_snapshot(&entry.path) {
        Ok(s) => s,
        Err(err) => {
            let msg = format!("Cannot inspect {}: {err}", entry.path.display());
            progress.record_error(msg.clone());
            return CandidateProcessResult::Error(msg);
        }
    };

    if before.size_bytes != entry.size_bytes {
        let reason = format!(
            "file size changed since scan (indexed {}, current {})",
            entry.size_bytes, before.size_bytes
        );
        progress.record_revalidation();
        progress.record_error(format!("{}: {reason}", entry.path.display()));
        return CandidateProcessResult::RevalidationNeeded(entry.path.clone(), reason);
    }

    // Check SQLite hash cache (only valid when size, mtime, AND file_identity match).
    let cached = db
        .lock()
        .ok()
        .and_then(|guard| hash_cache::get(&guard, &entry.path, HashAlgorithm::Blake3).ok())
        .flatten();

    if let Some(cached_rec) = cached
        && verification::is_cache_valid(&before, &cached_rec)
    {
        progress.record_hash(before.size_bytes, true);
        return CandidateProcessResult::Hashed {
            candidate: Box::new(HashedCandidate {
                entry: entry.clone(),
                content_hash: cached_rec.content_hash,
                verified_size: before.size_bytes,
            }),
            cache_record: None,
            from_cache: true,
        };
    }

    // Stream file and compute BLAKE3 hash.
    let content_hash = match hash_file_streaming(&entry.path, cancel) {
        Ok(h) => h,
        Err(HashError::Cancelled) => return CandidateProcessResult::Cancelled,
        Err(err) => {
            let msg = err.to_string();
            progress.record_error(msg.clone());
            return CandidateProcessResult::Error(msg);
        }
    };

    let after = match capture_snapshot(&entry.path) {
        Ok(s) => s,
        Err(err) => {
            let msg = format!("Post-hash check failed for {}: {err}", entry.path.display());
            progress.record_error(msg.clone());
            return CandidateProcessResult::Error(msg);
        }
    };

    if let VerificationOutcome::ChangedDuringHashing(reason) =
        verify_unchanged(&before, &after, entry)
    {
        progress.record_revalidation();
        progress.record_error(format!("{}: {reason}", entry.path.display()));
        return CandidateProcessResult::RevalidationNeeded(entry.path.clone(), reason);
    }

    progress.record_hash(after.size_bytes, false);

    let cache_record = CachedHashRecord {
        path: entry.path.clone(),
        algorithm: HashAlgorithm::Blake3,
        size_bytes: after.size_bytes,
        modified_at: after.modified_at,
        file_identity: after.file_identity,
        content_hash: content_hash.clone(),
        cached_at: Utc::now(),
    };

    CandidateProcessResult::Hashed {
        candidate: Box::new(HashedCandidate {
            entry: entry.clone(),
            content_hash,
            verified_size: after.size_bytes,
        }),
        cache_record: Some(cache_record),
        from_cache: false,
    }
}

fn cancelled_report(
    scan_id: Uuid,
    progress: &DuplicateProgressReporter,
) -> DuplicateDetectionReport {
    let snap = progress.snapshot();
    DuplicateDetectionReport {
        scan_id,
        groups: Vec::new(),
        files_processed: snap.files_processed,
        candidate_files: snap.candidate_files,
        files_hashed: snap.files_hashed,
        cache_hits: snap.cache_hits,
        revalidation_required: Vec::new(),
        errors: snap.recent_errors,
        total_reclaimable_bytes: 0,
        cancelled: true,
    }
}
