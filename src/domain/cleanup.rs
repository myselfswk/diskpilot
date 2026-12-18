use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::error::{DiskPilotError, Result};

/// Kind of cleanup action for a target file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanupOperationType {
    MoveToQuarantine,
    #[default]
    MoveToTrash,
    PermanentDelete,
}

impl CleanupOperationType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MoveToQuarantine => "move_to_quarantine",
            Self::MoveToTrash => "move_to_trash",
            Self::PermanentDelete => "permanent_delete",
        }
    }
}

impl fmt::Display for CleanupOperationType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CleanupOperationType {
    type Err = DiskPilotError;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "move_to_quarantine" => Ok(Self::MoveToQuarantine),
            "move_to_trash" => Ok(Self::MoveToTrash),
            "permanent_delete" => Ok(Self::PermanentDelete),
            other => Err(DiskPilotError::Validation(format!(
                "invalid cleanup operation type: {other}"
            ))),
        }
    }
}

/// Lifecycle state of a cleanup, quarantine, or restoration journal record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanupStatus {
    #[default]
    Pending,
    Previewed,
    Validating,
    Executing,
    Completed,
    Failed,
    Interrupted,
    Restoring,
    Restored,
    RequiresAttention,
}

impl CleanupStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Previewed => "previewed",
            Self::Validating => "validating",
            Self::Executing => "executing",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
            Self::Restoring => "restoring",
            Self::Restored => "restored",
            Self::RequiresAttention => "requires_attention",
        }
    }

    /// Whether this state represents an in-flight operation interrupted by a crash/exit.
    pub const fn is_intermediate(self) -> bool {
        matches!(self, Self::Validating | Self::Executing | Self::Restoring)
    }
}

impl fmt::Display for CleanupStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CleanupStatus {
    type Err = DiskPilotError;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "pending" => Ok(Self::Pending),
            "previewed" => Ok(Self::Previewed),
            "validating" => Ok(Self::Validating),
            "executing" => Ok(Self::Executing),
            "completed" => Ok(Self::Completed),
            "failed" => Ok(Self::Failed),
            "interrupted" => Ok(Self::Interrupted),
            "restoring" => Ok(Self::Restoring),
            "restored" => Ok(Self::Restored),
            "requires_attention" => Ok(Self::RequiresAttention),
            other => Err(DiskPilotError::Validation(format!(
                "invalid cleanup status: {other}"
            ))),
        }
    }
}

/// Persistent audit, journal, and recovery record for a proposed or executed cleanup operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupRecord {
    pub id: Uuid,
    pub file_entry_id: Option<Uuid>,
    pub original_path: PathBuf,
    pub destination_path: Option<PathBuf>,
    pub restore_target_path: Option<PathBuf>,
    pub size_bytes: u64,
    pub modified_at: Option<DateTime<Utc>>,
    pub file_identity: Option<String>,
    pub volume_root: Option<PathBuf>,
    pub operation_type: CleanupOperationType,
    pub status: CleanupStatus,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub error_message: Option<String>,
    pub recovery_note: Option<String>,
}

impl CleanupRecord {
    /// Validate invariants before persistence.
    pub fn validate(&self) -> Result<()> {
        if self.original_path.as_os_str().is_empty() {
            return Err(DiskPilotError::Validation(
                "cleanup original_path cannot be empty".to_owned(),
            ));
        }
        Ok(())
    }
}
