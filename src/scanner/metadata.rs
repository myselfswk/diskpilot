use std::fs::{self, Metadata};
use std::path::Path;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::domain::file_entry::{EntryType, FileEntry};
use crate::scanner::errors::{ScanError, classify_io_error};

/// Extract filesystem metadata for `path` without reading file contents.
///
/// Uses `symlink_metadata` when `follow_symlinks` is `false` so symbolic links
/// are never dereferenced by default.
pub fn extract_entry(
    scan_id: Uuid,
    path: &Path,
    follow_symlinks: bool,
) -> Result<FileEntry, ScanError> {
    let meta = if follow_symlinks {
        fs::metadata(path)
    } else {
        fs::symlink_metadata(path)
    }
    .map_err(|err| classify_io_error(path.to_path_buf(), err))?;

    Ok(entry_from_metadata(scan_id, path, &meta))
}

/// Build a `FileEntry` from an already-fetched `std::fs::Metadata` to avoid redundant stat calls.
pub fn entry_from_metadata(scan_id: Uuid, path: &Path, meta: &Metadata) -> FileEntry {
    let file_type = meta.file_type();
    let is_symlink = file_type.is_symlink();
    let entry_type = if is_symlink {
        EntryType::SymbolicLink
    } else if file_type.is_file() {
        EntryType::RegularFile
    } else if file_type.is_dir() {
        EntryType::Directory
    } else {
        EntryType::Other
    };

    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());

    let extension = if entry_type == EntryType::RegularFile {
        path.extension().map(|e| e.to_string_lossy().into_owned())
    } else {
        None
    };

    // Directories report 0 bytes here; directory size aggregation belongs to Phase 4.
    let size_bytes = if entry_type == EntryType::RegularFile {
        meta.len()
    } else {
        0
    };

    FileEntry {
        id: Uuid::new_v4(),
        scan_id,
        path: path.to_path_buf(),
        file_name,
        extension,
        size_bytes,
        entry_type,
        created_at: meta.created().ok().map(system_time_to_utc),
        modified_at: meta.modified().ok().map(system_time_to_utc),
        accessed_at: meta.accessed().ok().map(system_time_to_utc),
        content_hash: None,
        is_hidden: is_hidden_entry(path, meta),
        is_symlink,
    }
}

fn system_time_to_utc(time: SystemTime) -> DateTime<Utc> {
    DateTime::<Utc>::from(time)
}

/// Determine whether a filesystem entry is hidden on the current OS.
pub fn is_hidden_entry(path: &Path, meta: &Metadata) -> bool {
    let dot_prefixed = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.'));

    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        dot_prefixed || (meta.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0)
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        dot_prefixed
    }
}
