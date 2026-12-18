use crate::analysis::directory_sizes::compute_directory_sizes;
use crate::analysis::models::AnalysisReport;
use crate::analysis::statistics::compute_statistics;
use crate::analysis::treemap::build_treemap;
use crate::domain::file_entry::FileEntry;
use crate::domain::scan::ScanSession;

const DEFAULT_TOP_N: usize = 50;

/// Perform complete read-only storage analysis for an indexed `ScanSession`.
pub fn analyze_scan(scan: &ScanSession, entries: &[FileEntry]) -> AnalysisReport {
    let directories = compute_directory_sizes(scan, entries);
    let statistics = compute_statistics(scan, entries, &directories, DEFAULT_TOP_N);
    let treemap = build_treemap(&scan.root_path, &directories, entries);

    AnalysisReport {
        scan: scan.clone(),
        directories,
        statistics,
        treemap,
    }
}
