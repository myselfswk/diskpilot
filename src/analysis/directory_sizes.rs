use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::analysis::models::DirectoryStats;
use crate::domain::file_entry::{EntryType, FileEntry};
use crate::domain::scan::{ScanSession, ScanStatus};

/// Compute direct and recursive directory sizes from indexed `FileEntry` records.
///
/// Uses a single bottom-up pass ordered by path depth so each file is counted
/// at most once and no floating-point arithmetic is used.
pub fn compute_directory_sizes(
    scan: &ScanSession,
    entries: &[FileEntry],
) -> HashMap<PathBuf, DirectoryStats> {
    let is_complete = scan.status == ScanStatus::Completed && scan.error_count == 0;
    let mut dirs: HashMap<PathBuf, DirectoryStats> = HashMap::new();
    let mut seen_files: HashSet<&PathBuf> = HashSet::new();

    // Ensure scan root is always present.
    let root_name = display_name(&scan.root_path);
    dirs.insert(
        scan.root_path.clone(),
        DirectoryStats {
            path: scan.root_path.clone(),
            name: root_name,
            parent_path: None,
            direct_bytes: 0,
            recursive_bytes: 0,
            direct_files: 0,
            recursive_files: 0,
            direct_dirs: 0,
            recursive_dirs: 0,
            is_empty: true,
            is_complete,
        },
    );

    // Register all indexed directories.
    for entry in entries {
        if entry.entry_type != EntryType::Directory {
            continue;
        }
        let parent_path = if entry.path == scan.root_path {
            None
        } else {
            entry.path.parent().map(PathBuf::from)
        };
        dirs.entry(entry.path.clone())
            .or_insert_with(|| DirectoryStats {
                path: entry.path.clone(),
                name: entry.file_name.clone(),
                parent_path,
                direct_bytes: 0,
                recursive_bytes: 0,
                direct_files: 0,
                recursive_files: 0,
                direct_dirs: 0,
                recursive_dirs: 0,
                is_empty: true,
                is_complete,
            });
    }

    // Attribute regular files to their immediate parent directory.
    for entry in entries {
        if entry.entry_type != EntryType::RegularFile {
            continue;
        }
        if !seen_files.insert(&entry.path) {
            continue;
        }

        if let Some(parent) = entry.path.parent()
            && let Some(parent_stats) = dirs.get_mut(parent)
        {
            parent_stats.direct_bytes = parent_stats.direct_bytes.saturating_add(entry.size_bytes);
            parent_stats.direct_files = parent_stats.direct_files.saturating_add(1);
            parent_stats.is_empty = false;
        }
    }

    // Initialize recursive totals with direct totals before bottom-up aggregation.
    for stats in dirs.values_mut() {
        stats.recursive_bytes = stats.direct_bytes;
        stats.recursive_files = stats.direct_files;
    }

    // Sort directory paths deepest-first so children always aggregate before parents.
    let mut paths_by_depth: Vec<PathBuf> = dirs.keys().cloned().collect();
    paths_by_depth.sort_by(|a, b| {
        let depth_a = a.components().count();
        let depth_b = b.components().count();
        depth_b.cmp(&depth_a).then_with(|| a.cmp(b))
    });

    for path in paths_by_depth {
        if path == scan.root_path {
            continue;
        }
        let Some(child) = dirs.get(&path).cloned() else {
            continue;
        };
        let Some(parent_path) = child.parent_path.as_ref() else {
            continue;
        };
        if let Some(parent) = dirs.get_mut(parent_path) {
            parent.direct_dirs = parent.direct_dirs.saturating_add(1);
            parent.recursive_dirs = parent
                .recursive_dirs
                .saturating_add(1)
                .saturating_add(child.recursive_dirs);
            parent.recursive_files = parent.recursive_files.saturating_add(child.recursive_files);
            parent.recursive_bytes = parent.recursive_bytes.saturating_add(child.recursive_bytes);
            parent.is_empty = false;
        }
    }

    dirs
}

fn display_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}
