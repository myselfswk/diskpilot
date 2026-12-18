use std::path::Path;

use walkdir::{DirEntry, WalkDir};

use crate::scanner::cancellation::CancellationToken;
use crate::scanner::errors::ScanError;
use crate::scanner::options::ScanOptions;

/// Outcome of walking a single entry in the directory tree.
#[derive(Debug)]
pub enum WalkItem {
    Entry(DirEntry),
    Error(ScanError),
}

/// Traverse `root` incrementally using `walkdir`, respecting depth, exclusions,
/// symlink safety, and cooperative cancellation.
pub fn traverse_root<F>(
    root: &Path,
    options: &ScanOptions,
    cancellation: &CancellationToken,
    mut on_item: F,
) -> Result<(), ScanError>
where
    F: FnMut(WalkItem) -> Result<(), ScanError>,
{
    let mut walker = WalkDir::new(root).follow_links(options.follow_symlinks);
    if let Some(depth) = options.max_depth {
        walker = walker.max_depth(depth);
    }

    let iter = walker
        .into_iter()
        .filter_entry(|entry| !should_exclude(entry, root, options));

    for result in iter {
        if cancellation.is_cancelled() {
            return Err(ScanError::Cancelled);
        }

        match result {
            Ok(entry) => on_item(WalkItem::Entry(entry))?,
            Err(err) => {
                let scan_err = classify_walkdir_error(err);
                on_item(WalkItem::Error(scan_err))?;
            }
        }
    }

    Ok(())
}

fn should_exclude(entry: &DirEntry, root: &Path, options: &ScanOptions) -> bool {
    let path = entry.path();

    // Never exclude the explicitly selected root itself.
    if path == root {
        return false;
    }

    if options
        .excluded_paths
        .iter()
        .any(|excluded| path == excluded || path.starts_with(excluded))
    {
        return true;
    }

    let name_lossy = entry.file_name().to_string_lossy();

    if !options.include_hidden && is_hidden_dir_entry(entry, &name_lossy) {
        return true;
    }

    if options
        .excluded_patterns
        .iter()
        .any(|pattern| matches_pattern(&name_lossy, pattern))
    {
        return true;
    }

    false
}

fn is_hidden_dir_entry(entry: &DirEntry, name: &str) -> bool {
    if name.starts_with('.') {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        if let Ok(meta) = entry.metadata() {
            return meta.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0;
        }
    }
    let _ = entry;
    false
}

fn matches_pattern(name: &str, pattern: &str) -> bool {
    if let Some(suffix) = pattern.strip_prefix('*') {
        name.ends_with(suffix)
    } else if let Some(prefix) = pattern.strip_suffix('*') {
        name.starts_with(prefix)
    } else {
        name == pattern
    }
}

fn classify_walkdir_error(err: walkdir::Error) -> ScanError {
    let path = err.path().map(Path::to_path_buf);
    if let Some(io_err) = err.io_error() {
        let p = path.unwrap_or_default();
        return match io_err.kind() {
            std::io::ErrorKind::PermissionDenied => ScanError::PermissionDenied { path: p },
            std::io::ErrorKind::NotFound => ScanError::NotFound { path: p },
            _ => ScanError::Traversal(err.to_string()),
        };
    }
    ScanError::Traversal(err.to_string())
}
