use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::error::{DiskPilotError, Result};

/// Lifecycle state of a filesystem scan session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanStatus {
    Pending,
    Running,
    Completed,
    Cancelled,
    Failed,
}

impl ScanStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }
}

impl fmt::Display for ScanStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ScanStatus {
    type Err = DiskPilotError;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "pending" => Ok(Self::Pending),
            "running" => Ok(Self::Running),
            "completed" => Ok(Self::Completed),
            "cancelled" => Ok(Self::Cancelled),
            "failed" => Ok(Self::Failed),
            other => Err(DiskPilotError::Validation(format!(
                "invalid scan status: {other}"
            ))),
        }
    }
}

/// Represents an individual filesystem scanning session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanSession {
    pub id: Uuid,
    pub root_path: PathBuf,
    pub status: ScanStatus,
    pub started_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub files_processed: u64,
    pub directories_processed: u64,
    pub total_bytes: u64,
    pub error_count: u64,
    pub error_summary: Option<String>,
}

impl ScanSession {
    /// Create a new `Pending` scan session for `root_path`.
    pub fn new(root_path: PathBuf) -> Result<Self> {
        if root_path.as_os_str().is_empty() {
            return Err(DiskPilotError::Validation(
                "scan root path cannot be empty".to_owned(),
            ));
        }

        Ok(Self {
            id: Uuid::new_v4(),
            root_path,
            status: ScanStatus::Pending,
            started_at: Utc::now(),
            completed_at: None,
            files_processed: 0,
            directories_processed: 0,
            total_bytes: 0,
            error_count: 0,
            error_summary: None,
        })
    }

    /// Validate invariants before persistence.
    pub fn validate(&self) -> Result<()> {
        if self.root_path.as_os_str().is_empty() {
            return Err(DiskPilotError::Validation(
                "scan root path cannot be empty".to_owned(),
            ));
        }
        if let Some(completed_at) = self.completed_at
            && completed_at < self.started_at
        {
            return Err(DiskPilotError::Validation(
                "scan completed_at cannot precede started_at".to_owned(),
            ));
        }
        Ok(())
    }
}
