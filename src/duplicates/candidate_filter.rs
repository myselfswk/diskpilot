use std::collections::HashMap;
use std::path::PathBuf;

use crate::domain::file_entry::{EntryType, FileEntry};

/// Options controlling duplicate candidate filtering and bounded hashing.
#[derive(Debug, Clone)]
pub struct DuplicateScanOptions {
    /// Minimum file size in bytes to consider. Files smaller than this are skipped.
    pub min_size_bytes: u64,
    /// Whether to include hidden files that were indexed.
    pub include_hidden: bool,
    /// Optional directory scope prefix to restrict duplicate detection.
    pub scope_prefix: Option<PathBuf>,
    /// Maximum worker threads for bounded parallel hashing.
    pub max_concurrency: usize,
}

impl Default for DuplicateScanOptions {
    fn default() -> Self {
        Self {
            min_size_bytes: 1,
            include_hidden: true,
            scope_prefix: None,
            max_concurrency: 4,
        }
    }
}

/// Group of regular files sharing an identical indexed size (`entries.len() >= 2`).
#[derive(Debug, Clone)]
pub struct CandidateGroup {
    pub size_bytes: u64,
    pub entries: Vec<FileEntry>,
}

/// Pre-filter indexed entries by file type, minimum size, scope, and size uniqueness.
///
/// Returns `(total_regular_files_evaluated, candidate_groups)` where every
/// `CandidateGroup` contains at least 2 regular files of identical size.
/// Files with unique sizes are excluded and never hashed.
pub fn filter_candidates(
    entries: &[FileEntry],
    options: &DuplicateScanOptions,
) -> (u64, Vec<CandidateGroup>) {
    let mut evaluated = 0u64;
    let mut by_size: HashMap<u64, Vec<FileEntry>> = HashMap::new();

    for entry in entries {
        if entry.entry_type != EntryType::RegularFile {
            continue;
        }
        if !options.include_hidden && entry.is_hidden {
            continue;
        }
        if let Some(prefix) = &options.scope_prefix
            && !entry.path.starts_with(prefix)
        {
            continue;
        }

        evaluated = evaluated.saturating_add(1);

        if entry.size_bytes < options.min_size_bytes {
            continue;
        }

        by_size
            .entry(entry.size_bytes)
            .or_default()
            .push(entry.clone());
    }

    let mut groups: Vec<CandidateGroup> = by_size
        .into_iter()
        .filter_map(|(size_bytes, mut group)| {
            if group.len() >= 2 {
                group.sort_by(|a, b| a.path.cmp(&b.path));
                Some(CandidateGroup {
                    size_bytes,
                    entries: group,
                })
            } else {
                None
            }
        })
        .collect();

    groups.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
    (evaluated, groups)
}
