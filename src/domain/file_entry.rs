use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::error::{DiskPilotError, Result};

/// Filesystem entry classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryType {
    RegularFile,
    Directory,
    SymbolicLink,
    Other,
}

impl EntryType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RegularFile => "regular_file",
            Self::Directory => "directory",
            Self::SymbolicLink => "symbolic_link",
            Self::Other => "other",
        }
    }
}

impl fmt::Display for EntryType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for EntryType {
    type Err = DiskPilotError;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "regular_file" => Ok(Self::RegularFile),
            "directory" => Ok(Self::Directory),
            "symbolic_link" => Ok(Self::SymbolicLink),
            "other" => Ok(Self::Other),
            other => Err(DiskPilotError::Validation(format!(
                "invalid entry type: {other}"
            ))),
        }
    }
}

/// Indexed metadata for a single filesystem entry. File contents are never stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub id: Uuid,
    pub scan_id: Uuid,
    pub path: PathBuf,
    pub file_name: String,
    pub extension: Option<String>,
    pub size_bytes: u64,
    pub entry_type: EntryType,
    pub created_at: Option<DateTime<Utc>>,
    pub modified_at: Option<DateTime<Utc>>,
    pub accessed_at: Option<DateTime<Utc>>,
    pub content_hash: Option<String>,
    pub is_hidden: bool,
    pub is_symlink: bool,
}

impl FileEntry {
    /// Validate invariants before persistence.
    pub fn validate(&self) -> Result<()> {
        if self.path.as_os_str().is_empty() {
            return Err(DiskPilotError::Validation(
                "file entry path cannot be empty".to_owned(),
            ));
        }
        if self.file_name.is_empty() {
            return Err(DiskPilotError::Validation(
                "file entry name cannot be empty".to_owned(),
            ));
        }
        Ok(())
    }
}
