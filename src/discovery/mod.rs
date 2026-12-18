//! Read-only file discovery subsystem: large files, old files, conservative
//! temporary file classification, empty directories, and broken symbolic links.

pub mod broken_links;
pub mod classification;
pub mod empty_directories;
pub mod large_files;
pub mod old_files;
pub mod temporary_files;

use std::collections::HashMap;
use std::path::PathBuf;

use chrono::Utc;

use crate::analysis::models::DirectoryStats;
use crate::domain::file_entry::FileEntry;
use crate::domain::scan::ScanSession;

pub use broken_links::{BrokenLinkFinding, LinkStatus, find_broken_links};
pub use classification::{DiscoveryConfig, TempConfidence};
pub use empty_directories::{EmptyDirectoryFinding, find_empty_directories};
pub use large_files::{LargeFileQuery, find_large_files};
pub use old_files::{AGE_PRESETS_DAYS, OldFileFinding, OldFilesReport, find_old_files};
pub use temporary_files::{TemporaryFileFinding, find_temporary_files};

/// Combined read-only discovery output for a `ScanSession`.
#[derive(Debug, Clone)]
pub struct DiscoveryReport {
    pub large_files: Vec<FileEntry>,
    pub old_files: OldFilesReport,
    pub temporary_files: Vec<TemporaryFileFinding>,
    pub empty_directories: Vec<EmptyDirectoryFinding>,
    pub broken_links: Vec<BrokenLinkFinding>,
}

/// Run all read-only file discovery checks against indexed scan entries.
pub fn run_discovery(
    scan: &ScanSession,
    entries: &[FileEntry],
    dir_stats: &HashMap<PathBuf, DirectoryStats>,
    config: &DiscoveryConfig,
) -> DiscoveryReport {
    let large_query = LargeFileQuery {
        min_size_bytes: config.large_file_min_bytes,
        extension_filter: config.extension_filter.clone(),
        directory_filter: config.directory_filter.clone(),
        limit: config.max_results,
        offset: 0,
    };

    let large_files = find_large_files(entries, &large_query);
    let old_files = find_old_files(
        entries,
        config.old_file_min_age_days,
        Utc::now(),
        config.extension_filter.as_deref(),
        config.directory_filter.as_ref(),
        config.max_results,
    );
    let temporary_files =
        find_temporary_files(entries, &config.custom_temp_patterns, config.max_results);
    let empty_directories = find_empty_directories(scan, dir_stats);
    let broken_links = find_broken_links(entries);

    DiscoveryReport {
        large_files,
        old_files,
        temporary_files,
        empty_directories,
        broken_links,
    }
}
