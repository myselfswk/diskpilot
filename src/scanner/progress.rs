use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use uuid::Uuid;

use crate::domain::scan::ScanStatus;

const MAX_RECENT_ERRORS: usize = 25;

/// Snapshot of real-time scan progress exposed to the UI.
#[derive(Debug, Clone)]
pub struct ScanProgress {
    pub scan_id: Uuid,
    pub current_directory: Option<PathBuf>,
    pub files_processed: u64,
    pub directories_processed: u64,
    pub total_bytes: u64,
    pub errors_encountered: u64,
    pub elapsed: Duration,
    pub status: ScanStatus,
    pub recent_errors: Vec<String>,
}

impl ScanProgress {
    pub fn new(scan_id: Uuid) -> Self {
        Self {
            scan_id,
            current_directory: None,
            files_processed: 0,
            directories_processed: 0,
            total_bytes: 0,
            errors_encountered: 0,
            elapsed: Duration::ZERO,
            status: ScanStatus::Pending,
            recent_errors: Vec::new(),
        }
    }
}

/// Thread-safe progress reporter shared between the background worker and UI.
#[derive(Debug, Clone)]
pub struct ProgressReporter {
    inner: Arc<Mutex<ScanProgress>>,
    started_instant: Instant,
}

impl ProgressReporter {
    pub fn new(scan_id: Uuid) -> Self {
        Self {
            inner: Arc::new(Mutex::new(ScanProgress::new(scan_id))),
            started_instant: Instant::now(),
        }
    }

    /// Return a cloned snapshot of the current progress.
    pub fn snapshot(&self) -> ScanProgress {
        let mut guard = self.inner.lock().expect("progress mutex poisoned");
        if matches!(guard.status, ScanStatus::Pending | ScanStatus::Running) {
            guard.elapsed = self.started_instant.elapsed();
        }
        guard.clone()
    }

    pub fn set_status(&self, status: ScanStatus) {
        let mut guard = self.inner.lock().expect("progress mutex poisoned");
        guard.status = status;
        guard.elapsed = self.started_instant.elapsed();
    }

    pub fn update_counts(
        &self,
        current_directory: Option<PathBuf>,
        files_processed: u64,
        directories_processed: u64,
        total_bytes: u64,
        errors_encountered: u64,
    ) {
        let mut guard = self.inner.lock().expect("progress mutex poisoned");
        if current_directory.is_some() {
            guard.current_directory = current_directory;
        }
        guard.files_processed = files_processed;
        guard.directories_processed = directories_processed;
        guard.total_bytes = total_bytes;
        guard.errors_encountered = errors_encountered;
        guard.elapsed = self.started_instant.elapsed();
    }

    pub fn record_error(&self, message: String) {
        let mut guard = self.inner.lock().expect("progress mutex poisoned");
        guard.errors_encountered = guard.errors_encountered.saturating_add(1);
        if guard.recent_errors.len() >= MAX_RECENT_ERRORS {
            guard.recent_errors.remove(0);
        }
        guard.recent_errors.push(message);
        guard.elapsed = self.started_instant.elapsed();
    }
}
