use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::error::{DiskPilotError, Result};

/// Cryptographic hash algorithm used for exact duplicate detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HashAlgorithm {
    #[default]
    Blake3,
}

impl HashAlgorithm {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Blake3 => "blake3",
        }
    }
}

impl fmt::Display for HashAlgorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for HashAlgorithm {
    type Err = DiskPilotError;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "blake3" => Ok(Self::Blake3),
            other => Err(DiskPilotError::Validation(format!(
                "unsupported hash algorithm: {other}"
            ))),
        }
    }
}

/// Review status of a detected exact duplicate group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DuplicateGroupStatus {
    #[default]
    Detected,
    Reviewed,
    Resolved,
    Ignored,
}

impl DuplicateGroupStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Detected => "detected",
            Self::Reviewed => "reviewed",
            Self::Resolved => "resolved",
            Self::Ignored => "ignored",
        }
    }
}

impl fmt::Display for DuplicateGroupStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DuplicateGroupStatus {
    type Err = DiskPilotError;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "detected" => Ok(Self::Detected),
            "reviewed" => Ok(Self::Reviewed),
            "resolved" => Ok(Self::Resolved),
            "ignored" => Ok(Self::Ignored),
            other => Err(DiskPilotError::Validation(format!(
                "invalid duplicate group status: {other}"
            ))),
        }
    }
}

/// A set of files sharing identical content hash and size.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub id: Uuid,
    pub scan_id: Uuid,
    pub algorithm: HashAlgorithm,
    pub content_hash: String,
    pub file_size: u64,
    pub entry_ids: Vec<Uuid>,
    pub detected_at: DateTime<Utc>,
    pub status: DuplicateGroupStatus,
}

impl DuplicateGroup {
    /// Validate invariants before persistence.
    pub fn validate(&self) -> Result<()> {
        if self.content_hash.trim().is_empty() {
            return Err(DiskPilotError::Validation(
                "duplicate group content_hash cannot be empty".to_owned(),
            ));
        }
        if self.entry_ids.len() < 2 {
            return Err(DiskPilotError::Validation(
                "duplicate group must reference at least two file entries".to_owned(),
            ));
        }
        Ok(())
    }
}
