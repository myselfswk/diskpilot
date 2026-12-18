use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use uuid::Uuid;

const MAX_RECENT_ERRORS: usize = 25;

/// Lifecycle status of a duplicate detection run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuplicateStatus {
    Pending,
    Filtering,
    Hashing,
    Grouping,
    Completed,
    Cancelled,
    Failed,
}

impl DuplicateStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Filtering => "filtering",
            Self::Hashing => "hashing",
            Self::Grouping => "grouping",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }
}

/// Real-time snapshot of duplicate detection progress (no fabricated percentages).
#[derive(Debug, Clone)]
pub struct DuplicateProgress {
    pub scan_id: Uuid,
    pub current_operation: String,
    pub files_processed: u64,
    pub candidate_files: u64,
    pub files_hashed: u64,
    pub cache_hits: u64,
    pub duplicate_groups_discovered: u64,
    pub revalidation_needed: u64,
    pub errors_encountered: u64,
    pub bytes_processed: u64,
    pub elapsed: Duration,
    pub status: DuplicateStatus,
    pub recent_errors: Vec<String>,
}

impl DuplicateProgress {
    pub fn new(scan_id: Uuid) -> Self {
        Self {
            scan_id,
            current_operation: "Initializing".to_owned(),
            files_processed: 0,
            candidate_files: 0,
            files_hashed: 0,
            cache_hits: 0,
            duplicate_groups_discovered: 0,
            revalidation_needed: 0,
            errors_encountered: 0,
            bytes_processed: 0,
            elapsed: Duration::ZERO,
            status: DuplicateStatus::Pending,
            recent_errors: Vec::new(),
        }
    }
}

/// Thread-safe progress reporter shared between the duplicate worker and UI.
#[derive(Debug, Clone)]
pub struct DuplicateProgressReporter {
    inner: Arc<Mutex<DuplicateProgress>>,
    started: Instant,
}

impl DuplicateProgressReporter {
    pub fn new(scan_id: Uuid) -> Self {
        Self {
            inner: Arc::new(Mutex::new(DuplicateProgress::new(scan_id))),
            started: Instant::now(),
        }
    }

    pub fn snapshot(&self) -> DuplicateProgress {
        let mut guard = self
            .inner
            .lock()
            .expect("duplicate progress mutex poisoned");
        if matches!(
            guard.status,
            DuplicateStatus::Pending
                | DuplicateStatus::Filtering
                | DuplicateStatus::Hashing
                | DuplicateStatus::Grouping
        ) {
            guard.elapsed = self.started.elapsed();
        }
        guard.clone()
    }

    pub fn set_phase(&self, status: DuplicateStatus, operation: impl Into<String>) {
        let mut guard = self
            .inner
            .lock()
            .expect("duplicate progress mutex poisoned");
        guard.status = status;
        guard.current_operation = operation.into();
        guard.elapsed = self.started.elapsed();
    }

    pub fn set_totals(&self, files_processed: u64, candidate_files: u64) {
        let mut guard = self
            .inner
            .lock()
            .expect("duplicate progress mutex poisoned");
        guard.files_processed = files_processed;
        guard.candidate_files = candidate_files;
        guard.elapsed = self.started.elapsed();
    }

    pub fn record_hash(&self, bytes: u64, from_cache: bool) {
        let mut guard = self
            .inner
            .lock()
            .expect("duplicate progress mutex poisoned");
        guard.files_hashed = guard.files_hashed.saturating_add(1);
        if from_cache {
            guard.cache_hits = guard.cache_hits.saturating_add(1);
        }
        guard.bytes_processed = guard.bytes_processed.saturating_add(bytes);
        guard.elapsed = self.started.elapsed();
    }

    pub fn record_revalidation(&self) {
        let mut guard = self
            .inner
            .lock()
            .expect("duplicate progress mutex poisoned");
        guard.revalidation_needed = guard.revalidation_needed.saturating_add(1);
        guard.elapsed = self.started.elapsed();
    }

    pub fn record_error(&self, message: String) {
        let mut guard = self
            .inner
            .lock()
            .expect("duplicate progress mutex poisoned");
        guard.errors_encountered = guard.errors_encountered.saturating_add(1);
        if guard.recent_errors.len() >= MAX_RECENT_ERRORS {
            guard.recent_errors.remove(0);
        }
        guard.recent_errors.push(message);
        guard.elapsed = self.started.elapsed();
    }

    pub fn set_groups_discovered(&self, count: u64) {
        let mut guard = self
            .inner
            .lock()
            .expect("duplicate progress mutex poisoned");
        guard.duplicate_groups_discovered = count;
        guard.elapsed = self.started.elapsed();
    }
}
