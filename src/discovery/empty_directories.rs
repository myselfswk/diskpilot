use std::collections::HashMap;
use std::path::PathBuf;

use crate::analysis::models::DirectoryStats;
use crate::domain::scan::{ScanSession, ScanStatus};

/// An indexed directory with zero files and zero child directories.
#[derive(Debug, Clone)]
pub struct EmptyDirectoryFinding {
    pub path: PathBuf,
    pub name: String,
    /// `true` if the scan completed without errors; `false` if inaccessible entries
    /// or cancellation may mean the directory is not genuinely empty.
    pub scan_complete: bool,
    pub note: String,
}

/// Identify empty directories from aggregated `DirectoryStats`, respecting scan completeness.
pub fn find_empty_directories(
    scan: &ScanSession,
    dir_stats: &HashMap<PathBuf, DirectoryStats>,
) -> Vec<EmptyDirectoryFinding> {
    let scan_complete = scan.status == ScanStatus::Completed && scan.error_count == 0;
    let note = if scan_complete {
        "Verified empty in completed scan".to_owned()
    } else {
        format!(
            "Appears empty, but scan status is '{}' with {} error(s) — contents may be incomplete",
            scan.status, scan.error_count
        )
    };

    let mut results: Vec<EmptyDirectoryFinding> = dir_stats
        .values()
        .filter(|d| d.is_empty)
        .map(|d| EmptyDirectoryFinding {
            path: d.path.clone(),
            name: d.name.clone(),
            scan_complete,
            note: note.clone(),
        })
        .collect();

    results.sort_by(|a, b| a.path.cmp(&b.path));
    results
}
