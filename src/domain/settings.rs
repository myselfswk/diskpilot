use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::config::ThemePreference;
use crate::core::error::{DiskPilotError, Result};
use crate::domain::cleanup::CleanupOperationType;

/// Persistent application preferences stored in SQLite.
///
/// Defaults are intentionally conservative: symlinks are not followed and
/// permanent deletion cannot be configured as the default cleanup mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplicationSettings {
    pub theme: ThemePreference,
    pub max_scan_concurrency: u16,
    pub include_hidden: bool,
    pub follow_symlinks: bool,
    pub default_cleanup_mode: CleanupOperationType,
    pub enable_file_logging: bool,
    pub scan_history_retention_days: u32,
    pub updated_at: DateTime<Utc>,
}

impl Default for ApplicationSettings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            max_scan_concurrency: 4,
            include_hidden: false,
            follow_symlinks: false,
            default_cleanup_mode: CleanupOperationType::MoveToTrash,
            enable_file_logging: true,
            scan_history_retention_days: 90,
            updated_at: Utc::now(),
        }
    }
}

impl ApplicationSettings {
    /// Validate settings invariants before persisting.
    pub fn validate(&self) -> Result<()> {
        if self.max_scan_concurrency == 0 || self.max_scan_concurrency > 64 {
            return Err(DiskPilotError::Validation(
                "max_scan_concurrency must be between 1 and 64".to_owned(),
            ));
        }
        if self.default_cleanup_mode == CleanupOperationType::PermanentDelete {
            return Err(DiskPilotError::Validation(
                "permanent deletion cannot be configured as the default cleanup mode".to_owned(),
            ));
        }
        if self.scan_history_retention_days == 0 {
            return Err(DiskPilotError::Validation(
                "scan_history_retention_days must be at least 1".to_owned(),
            ));
        }
        Ok(())
    }
}
