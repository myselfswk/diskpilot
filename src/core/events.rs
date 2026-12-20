use std::path::PathBuf;

use uuid::Uuid;

use crate::cleanup::RestoreDestinationMode;
use crate::config::{ExplorerSortColumn, ThemePreference};
use crate::core::state::{CleanupTab, DiscoveryTab, NavSection, QuarantineTab};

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
    SelectVolume(PathBuf),
    OpenVolumeInScanner(PathBuf),
    ScanVolume(PathBuf),
    OpenVolumeInExplorer(PathBuf),
    OpenScanInExplorer(Uuid),
    SelectTreemapNode(usize),
    BrowseScanRoot,
    SetScanRoot(PathBuf),
    StartScan,
    CancelScan,
    SelectScan(Uuid),
    RunAnalysis(Uuid),
    StartDuplicateDetection(Uuid),
    CancelDuplicateDetection,
    RunDiscovery(Uuid),
    SetDiscoveryTab(DiscoveryTab),
    SetCleanupTab(CleanupTab),
    SetQuarantineTab(QuarantineTab),
    GlobalSearch(String),
    ToggleCleanupSelection(PathBuf),
    ToggleNavPane,
    ToggleInspector,
    ToggleCommandPalette,
    ShowShortcutsDialog(bool),
    ShowAboutDialog(bool),
    ExplorerBack,
    ExplorerForward,
    ExplorerUp,
    ExplorerNavigateTo(PathBuf),
    ExplorerToggleTree,
    ExplorerSetSort(ExplorerSortColumn),
    RevealInFileManager(PathBuf),
    QueueCleanupPaths(Vec<PathBuf>),
    ExitApp,
    ApproveQuarantineFolder(PathBuf),
    UseDefaultQuarantineFolder(PathBuf),
    GenerateCleanupPreview,
    ExecuteCleanupPreview,
    CancelCleanup,
    RestoreQuarantined {
        record_id: Uuid,
        mode: RestoreDestinationMode,
    },
    ChooseRestoreDestination(Uuid),
    RefreshCleanupData,
}

/// Events emitted after state or configuration updates.
#[derive(Debug, Clone)]
pub enum AppEvent {
    Status { level: StatusLevel, message: String },
}
