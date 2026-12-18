use std::fs;
use std::path::Path;

use crate::cleanup::errors::{CleanupError, classify_io};
use crate::platform::PlatformOperations;

/// Send a single validated file to the operating system's native Trash / Recycle Bin.
///
/// Never follows symlinks, never falls back to permanent deletion, and verifies
/// the file is no longer at `path` before returning `Ok(())`.
pub fn move_to_os_trash(
    platform: &dyn PlatformOperations,
    path: &Path,
) -> Result<(), CleanupError> {
    let meta = fs::symlink_metadata(path).map_err(|err| classify_io(path, err))?;
    if meta.file_type().is_symlink() {
        return Err(CleanupError::SymbolicLinkRejected {
            path: path.to_path_buf(),
        });
    }
    if meta.file_type().is_dir() {
        return Err(CleanupError::DirectoryRejected {
            path: path.to_path_buf(),
        });
    }

    platform
        .move_to_trash(path)
        .map_err(|e| CleanupError::TrashFailed(e.to_string()))?;

    if fs::symlink_metadata(path).is_ok() {
        return Err(CleanupError::TrashFailed(format!(
            "OS trash returned success, but {} still exists at original path",
            path.display()
        )));
    }

    Ok(())
}
