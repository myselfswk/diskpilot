use std::collections::HashMap;
use std::path::PathBuf;

use crate::analysis::file_types::classify_entry;
use crate::analysis::models::{
    AnalysisSortBy, CategoryStat, DirectoryStats, ExtensionStat, FileCategory, StorageStatistics,
};
use crate::domain::file_entry::{EntryType, FileEntry};
use crate::domain::scan::{ScanSession, ScanStatus};

/// Compute storage statistics from indexed entries and directory aggregations.
///
/// Uses integer arithmetic only and never confuses indexed file totals with
/// physical filesystem volume capacity.
pub fn compute_statistics(
    scan: &ScanSession,
    entries: &[FileEntry],
    dir_stats: &HashMap<PathBuf, DirectoryStats>,
    top_n: usize,
) -> StorageStatistics {
    let mut total_files = 0u64;
    let mut total_directories = 0u64;
    let mut total_symlinks = 0u64;
    let mut total_other = 0u64;
    let mut total_indexed_bytes = 0u64;
    let mut hidden_file_count = 0u64;
    let mut hidden_file_bytes = 0u64;

    let mut category_totals: HashMap<FileCategory, (u64, u64)> = HashMap::new();
    let mut extension_totals: HashMap<String, (u64, u64)> = HashMap::new();
    let mut regular_files: Vec<&FileEntry> = Vec::new();

    for entry in entries {
        match entry.entry_type {
            EntryType::RegularFile => {
                total_files = total_files.saturating_add(1);
                total_indexed_bytes = total_indexed_bytes.saturating_add(entry.size_bytes);
                regular_files.push(entry);

                if entry.is_hidden {
                    hidden_file_count = hidden_file_count.saturating_add(1);
                    hidden_file_bytes = hidden_file_bytes.saturating_add(entry.size_bytes);
                }

                let cat = classify_entry(entry);
                let cat_entry = category_totals.entry(cat).or_insert((0, 0));
                cat_entry.0 = cat_entry.0.saturating_add(1);
                cat_entry.1 = cat_entry.1.saturating_add(entry.size_bytes);

                let ext_key = entry
                    .extension
                    .as_deref()
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "(none)".to_owned());
                let ext_entry = extension_totals.entry(ext_key).or_insert((0, 0));
                ext_entry.0 = ext_entry.0.saturating_add(1);
                ext_entry.1 = ext_entry.1.saturating_add(entry.size_bytes);
            }
            EntryType::Directory => {
                total_directories = total_directories.saturating_add(1);
            }
            EntryType::SymbolicLink => {
                total_symlinks = total_symlinks.saturating_add(1);
            }
            EntryType::Other => {
                total_other = total_other.saturating_add(1);
            }
        }
    }

    let average_file_bytes = total_indexed_bytes.checked_div(total_files).unwrap_or(0);

    regular_files.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });

    let largest_file = regular_files.first().map(|e| (*e).clone());
    let largest_files = regular_files.into_iter().take(top_n).cloned().collect();

    let mut all_dirs: Vec<DirectoryStats> = dir_stats.values().cloned().collect();
    let empty_directory_count = all_dirs.iter().filter(|d| d.is_empty).count() as u64;
    sort_directories(&mut all_dirs, AnalysisSortBy::TotalBytesDesc);
    all_dirs.truncate(top_n);

    let mut category_distribution: Vec<CategoryStat> = category_totals
        .into_iter()
        .map(|(category, (file_count, total_bytes))| CategoryStat {
            category,
            file_count,
            total_bytes,
        })
        .collect();
    category_distribution.sort_by(|a, b| {
        b.total_bytes
            .cmp(&a.total_bytes)
            .then_with(|| b.file_count.cmp(&a.file_count))
            .then_with(|| a.category.cmp(&b.category))
    });

    let mut extension_distribution: Vec<ExtensionStat> = extension_totals
        .into_iter()
        .map(|(extension, (file_count, total_bytes))| ExtensionStat {
            extension,
            file_count,
            total_bytes,
        })
        .collect();
    extension_distribution.sort_by(|a, b| {
        b.total_bytes
            .cmp(&a.total_bytes)
            .then_with(|| b.file_count.cmp(&a.file_count))
            .then_with(|| a.extension.cmp(&b.extension))
    });

    StorageStatistics {
        total_files,
        total_directories,
        total_symlinks,
        total_other,
        total_indexed_bytes,
        average_file_bytes,
        largest_file,
        largest_files,
        largest_directories: all_dirs,
        category_distribution,
        extension_distribution,
        hidden_file_count,
        hidden_file_bytes,
        empty_directory_count,
        scan_complete: scan.status == ScanStatus::Completed && scan.error_count == 0,
        scan_error_count: scan.error_count,
    }
}

/// Sort directory statistics deterministically according to `sort_by`.
pub fn sort_directories(dirs: &mut [DirectoryStats], sort_by: AnalysisSortBy) {
    dirs.sort_by(|a, b| match sort_by {
        AnalysisSortBy::TotalBytesDesc => b
            .recursive_bytes
            .cmp(&a.recursive_bytes)
            .then_with(|| a.path.cmp(&b.path)),
        AnalysisSortBy::DirectBytesDesc => b
            .direct_bytes
            .cmp(&a.direct_bytes)
            .then_with(|| a.path.cmp(&b.path)),
        AnalysisSortBy::FileCountDesc => b
            .recursive_files
            .cmp(&a.recursive_files)
            .then_with(|| a.path.cmp(&b.path)),
        AnalysisSortBy::NameAsc => a
            .name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.path.cmp(&b.path)),
    });
}
