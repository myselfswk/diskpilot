use std::path::PathBuf;

use crate::domain::file_entry::{EntryType, FileEntry};

/// Query parameters for identifying large indexed files.
#[derive(Debug, Clone)]
pub struct LargeFileQuery {
    pub min_size_bytes: u64,
    pub extension_filter: Option<String>,
    pub directory_filter: Option<PathBuf>,
    pub limit: usize,
    pub offset: usize,
}

impl Default for LargeFileQuery {
    fn default() -> Self {
        Self {
            min_size_bytes: 50 * 1024 * 1024,
            extension_filter: None,
            directory_filter: None,
            limit: 500,
            offset: 0,
        }
    }
}

/// Find regular files meeting or exceeding `query.min_size_bytes`, sorted largest-first.
pub fn find_large_files(entries: &[FileEntry], query: &LargeFileQuery) -> Vec<FileEntry> {
    let ext_filter = query
        .extension_filter
        .as_deref()
        .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let mut matched: Vec<FileEntry> = entries
        .iter()
        .filter(|e| e.entry_type == EntryType::RegularFile && e.size_bytes >= query.min_size_bytes)
        .filter(|e| {
            if let Some(ref ext) = ext_filter {
                e.extension
                    .as_deref()
                    .is_some_and(|actual| actual.eq_ignore_ascii_case(ext))
            } else {
                true
            }
        })
        .filter(|e| {
            if let Some(ref dir) = query.directory_filter {
                e.path.starts_with(dir)
            } else {
                true
            }
        })
        .cloned()
        .collect();

    matched.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });

    matched
        .into_iter()
        .skip(query.offset)
        .take(query.limit)
        .collect()
}
