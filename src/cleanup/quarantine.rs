use std::fs;
use std::path::Path;

use crate::cleanup::errors::{CleanupError, classify_io};
use crate::cleanup::validation::path_presence;
use crate::platform::{exclusive_rename, is_reparse_point, same_filesystem};

/// Execute an atomic same-filesystem, no-overwrite move into DiskPilot-managed quarantine.
pub fn move_to_quarantine_atomic(source: &Path, destination: &Path) -> Result<(), CleanupError> {
    move_to_quarantine_atomic_with_hook(source, destination, || {})
}

/// Same as `move_to_quarantine_atomic`, invoking `before_rename` immediately before
/// the OS-level exclusive rename (used by concurrency regression tests).
pub fn move_to_quarantine_atomic_with_hook<F>(
    source: &Path,
    destination: &Path,
    before_rename: F,
) -> Result<(), CleanupError>
where
    F: FnOnce(),
{
    let parent = destination
        .parent()
        .ok_or_else(|| CleanupError::ParentInaccessible {
            path: destination.to_path_buf(),
        })?;

    fs::create_dir_all(parent).map_err(|err| classify_io(parent, err))?;

    let parent_meta = fs::symlink_metadata(parent).map_err(|err| classify_io(parent, err))?;
    if parent_meta.file_type().is_symlink() || is_reparse_point(&parent_meta) {
        return Err(CleanupError::ReparsePointRejected {
            path: parent.to_path_buf(),
        });
    }

    let same_fs =
        same_filesystem(source, parent).map_err(|e| CleanupError::InvalidState(e.to_string()))?;
    if !same_fs {
        return Err(CleanupError::CrossFilesystemQuarantine {
            source_path: source.to_path_buf(),
            quarantine_dir: parent.to_path_buf(),
        });
    }

    if path_presence(destination)? {
        return Err(CleanupError::DestinationCollision {
            path: destination.to_path_buf(),
        });
    }

    before_rename();

    exclusive_rename(source, destination).map_err(CleanupError::from)?;

    // Verify post-move filesystem state before claiming success.
    if !path_presence(destination)? || path_presence(source)? {
        return Err(CleanupError::InvalidState(format!(
            "post-move verification failed for {}",
            destination.display()
        )));
    }

    Ok(())
}
