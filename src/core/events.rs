use std::path::PathBuf;

use crate::config::ThemePreference;
use crate::core::state::NavSection;

/// Severity level for user-visible status feedback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusLevel {
    Info,
    Success,
    Warning,
    Error,
}

/// Commands dispatched from the UI to update application state or configuration.
#[derive(Debug, Clone)]
pub enum AppCommand {
    Navigate(NavSection),
    SetTheme(ThemePreference),
    SaveConfig,
    BackupAndResetConfig,
    DismissStatus,
    RefreshVolumes,
    BrowseScanRoot,
    SetScanRoot(PathBuf),
    StartScan,
    CancelScan,
}

/// Events emitted after state or configuration updates.
#[derive(Debug, Clone)]
pub enum AppEvent {
    Status { level: StatusLevel, message: String },
}
