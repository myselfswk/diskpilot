use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use thiserror::Error;

use crate::scanner::CancellationToken;

const HASH_BUFFER_SIZE: usize = 64 * 1024;

/// Errors produced while streaming and hashing candidate files.
#[derive(Debug, Error)]
pub enum HashError {
    #[error("permission denied reading {path}")]
    PermissionDenied { path: std::path::PathBuf },
    #[error("file not found: {path}")]
    NotFound { path: std::path::PathBuf },
    #[error("I/O error reading {path}: {source}")]
    Io {
        path: std::path::PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("hashing cancelled")]
    Cancelled,
}

/// Stream `path` in 64 KiB chunks and compute its BLAKE3 hex digest.
///
/// Never loads the entire file into memory and checks `cancel` between chunks.
pub fn hash_file_streaming(path: &Path, cancel: &CancellationToken) -> Result<String, HashError> {
    if cancel.is_cancelled() {
        return Err(HashError::Cancelled);
    }

    let mut file = File::open(path).map_err(|err| classify_io(path, err))?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0u8; HASH_BUFFER_SIZE];

    loop {
        if cancel.is_cancelled() {
            return Err(HashError::Cancelled);
        }

        let bytes_read = file
            .read(&mut buffer)
            .map_err(|err| classify_io(path, err))?;
        if bytes_read == 0 {
            break;
        }
        hasher.update(&buffer[..bytes_read]);
    }

    Ok(hasher.finalize().to_hex().to_string())
}

fn classify_io(path: &Path, err: io::Error) -> HashError {
    match err.kind() {
        io::ErrorKind::PermissionDenied => HashError::PermissionDenied {
            path: path.to_path_buf(),
        },
        io::ErrorKind::NotFound => HashError::NotFound {
            path: path.to_path_buf(),
        },
        _ => HashError::Io {
            path: path.to_path_buf(),
            source: err,
        },
    }
}
