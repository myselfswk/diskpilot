use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use uuid::Uuid;

use crate::analysis::{AnalysisReport, AnalysisSortBy, DirectoryStats, FileCategory};
use crate::cleanup::{
    CleanupBatchProgress, CleanupError, CleanupExecutionReport, CleanupPreview, RecoveryReport,
};
use crate::config::{AppConfig, ConfigLoadOutcome};
use crate::core::events::StatusLevel;
use crate::db::Database;
use crate::discovery::{DiscoveryConfig, DiscoveryReport};
use crate::domain::cleanup::{CleanupOperationType, CleanupRecord};
use crate::domain::file_entry::FileEntry;
use crate::domain::scan::ScanSession;
use crate::domain::settings::ApplicationSettings;
use crate::duplicates::{DuplicateDetectionReport, DuplicateProgress, DuplicateProgressReporter};
use crate::platform::{HostPlatform, PlatformInfo, PlatformOperations, VolumeDescriptor};
use crate::scanner::{CancellationToken, ProgressReporter, ScanError};

/// Primary navigation sections in the DiskPilot desktop shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NavSection {
    Dashboard,
    Disks,
    DiskAnalyzer,
    FileExplorer,
    DuplicateFinder,
    FileDiscovery,
    CleanupCenter,
    QuarantineHistory,
    Settings,
}

impl NavSection {
    /// Ordered list of all navigation sections displayed in the sidebar.
    pub const ALL: [Self; 9] = [
        Self::Dashboard,
        Self::Disks,
        Self::DiskAnalyzer,
        Self::FileExplorer,
        Self::DuplicateFinder,
        Self::FileDiscovery,
        Self::CleanupCenter,
        Self::QuarantineHistory,
        Self::Settings,
    ];

    /// Human-readable label for the sidebar and page header.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dashboard => "Dashboard",
            Self::Disks => "Disks & Volumes",
            Self::DiskAnalyzer => "Scanner & Treemap",
            Self::FileExplorer => "File Explorer",
            Self::DuplicateFinder => "Duplicates",
            Self::FileDiscovery => "File Discovery",
            Self::CleanupCenter => "Cleanup Center",
            Self::QuarantineHistory => "Quarantine & History",
            Self::Settings => "Settings",
        }
    }

    /// Short description shown below the page title.
    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::Dashboard => "Storage overview, scan status, and discovery summary",
            Self::Disks => "Mounted volumes, capacity usage, and scan target selection",
            Self::DiskAnalyzer => {
                "Safe filesystem scanning, directory aggregation, and interactive treemap"
            }
            Self::FileExplorer => "Browse, search, sort, and filter indexed scan results",
            Self::DuplicateFinder => {
                "Exact BLAKE3 duplicates, copy comparison, and theoretical reclaimable space"
            }
            Self::FileDiscovery => {
                "Large files, old files, temporary files, empty directories, and broken links"
            }
            Self::CleanupCenter => {
                "Explicit candidate review, live dry-run preview, and confirmed execution"
            }
            Self::QuarantineHistory => {
                "DiskPilot-managed quarantine restoration and cleanup operation journal"
            }
            Self::Settings => "Appearance, scanning, analysis thresholds, storage, and privacy",
        }
    }

    /// Whether this section is active in the current phase.
    pub const fn is_implemented(self) -> bool {
        true
    }
}

/// Sort order for the indexed File Explorer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExplorerSortBy {
    #[default]
    SizeDesc,
    NameAsc,
    ModifiedDesc,
    TypeAsc,
}

impl ExplorerSortBy {
    pub const ALL: [Self; 4] = [
        Self::SizeDesc,
        Self::NameAsc,
        Self::ModifiedDesc,
        Self::TypeAsc,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::SizeDesc => "Size (Largest)",
            Self::NameAsc => "Name (A-Z)",
            Self::ModifiedDesc => "Modified (Newest)",
            Self::TypeAsc => "Type",
        }
    }
}

/// Lazy-expandable directory tree index built once per loaded scan.
#[derive(Debug, Clone, Default)]
pub struct ExplorerTreeIndex {
    pub root: PathBuf,
    pub children_by_parent: std::collections::HashMap<PathBuf, Vec<usize>>,
    pub dir_entries: std::collections::HashMap<PathBuf, usize>,
}

impl ExplorerTreeIndex {
    /// Build a parent -> sorted child directory index from indexed `FileEntry` records.
    pub fn build(root: PathBuf, entries: &[crate::domain::file_entry::FileEntry]) -> Self {
        let mut children_by_parent: std::collections::HashMap<PathBuf, Vec<usize>> =
            std::collections::HashMap::new();
        let mut dir_entries = std::collections::HashMap::new();

        for (idx, entry) in entries.iter().enumerate() {
            if entry.entry_type == crate::domain::file_entry::EntryType::Directory {
                dir_entries.insert(entry.path.clone(), idx);
                if let Some(parent) = entry.path.parent() {
                    children_by_parent
                        .entry(parent.to_path_buf())
                        .or_default()
                        .push(idx);
                }
            }
        }

        for children in children_by_parent.values_mut() {
            children.sort_by(|&a, &b| {
                entries[a]
                    .file_name
                    .to_ascii_lowercase()
                    .cmp(&entries[b].file_name.to_ascii_lowercase())
                    .then_with(|| entries[a].path.cmp(&entries[b].path))
            });
        }

        Self {
            root,
            children_by_parent,
            dir_entries,
        }
    }
}

/// Sort order for Duplicate Finder groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DuplicateSortBy {
    #[default]
    ReclaimableDesc,
    FileSizeDesc,
    CopiesDesc,
    NameAsc,
    LocationAsc,
}

impl DuplicateSortBy {
    pub const ALL: [Self; 5] = [
        Self::ReclaimableDesc,
        Self::FileSizeDesc,
        Self::CopiesDesc,
        Self::NameAsc,
        Self::LocationAsc,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::ReclaimableDesc => "Reclaimable Space",
            Self::FileSizeDesc => "File Size",
            Self::CopiesDesc => "Copy Count",
            Self::NameAsc => "Name (A-Z)",
            Self::LocationAsc => "Location (A-Z)",
        }
    }
}

/// Sub-tabs inside the Quarantine & History view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QuarantineTab {
    #[default]
    Quarantine,
    History,
}

impl QuarantineTab {
    pub const ALL: [Self; 2] = [Self::Quarantine, Self::History];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Quarantine => "Quarantined Files",
            Self::History => "Operation History",
        }
    }
}

/// Sub-tabs inside the File Discovery view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DiscoveryTab {
    #[default]
    LargeFiles,
    OldFiles,
    TemporaryFiles,
    EmptyDirectories,
    BrokenLinks,
}

impl DiscoveryTab {
    pub const ALL: [Self; 5] = [
        Self::LargeFiles,
        Self::OldFiles,
        Self::TemporaryFiles,
        Self::EmptyDirectories,
        Self::BrokenLinks,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::LargeFiles => "Large Files",
            Self::OldFiles => "Old Files",
            Self::TemporaryFiles => "Temporary Files",
            Self::EmptyDirectories => "Empty Directories",
            Self::BrokenLinks => "Broken Links",
        }
    }
}

/// Sub-tabs inside the Settings view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsTab {
    #[default]
    Appearance,
    Scanning,
    Analysis,
    Storage,
    Privacy,
}

impl SettingsTab {
    pub const ALL: [Self; 5] = [
        Self::Appearance,
        Self::Scanning,
        Self::Analysis,
        Self::Storage,
        Self::Privacy,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Scanning => "Scanning & Exclusions",
            Self::Analysis => "Analysis Thresholds",
            Self::Storage => "Storage & Quarantine",
            Self::Privacy => "Privacy & Safety",
        }
    }
}

/// Sub-tabs inside the Cleanup Center view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CleanupTab {
    #[default]
    Review,
    Preview,
}

impl CleanupTab {
    pub const ALL: [Self; 2] = [Self::Review, Self::Preview];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Review => "Candidate Review",
            Self::Preview => "Operation Preview",
        }
    }
}

/// User-visible feedback banner.
#[derive(Debug, Clone)]
pub struct StatusBanner {
    pub level: StatusLevel,
    pub message: String,
}

/// Handle to a running background scan worker.
#[derive(Debug)]
pub struct ActiveScanHandle {
    pub cancellation: CancellationToken,
    pub progress: ProgressReporter,
    pub join_handle: Option<JoinHandle<Result<ScanSession, ScanError>>>,
}

/// Result payload returned by the background analysis & discovery worker.
pub type AnalysisWorkerOutput = (AnalysisReport, DiscoveryReport, Vec<FileEntry>);

/// Handle to a running background analysis + discovery worker.
#[derive(Debug)]
pub struct ActiveAnalysisHandle {
    pub join_handle: Option<JoinHandle<Result<AnalysisWorkerOutput, String>>>,
}

/// Handle to a running background duplicate detection worker.
#[derive(Debug)]
pub struct ActiveDuplicateHandle {
    pub cancellation: CancellationToken,
    pub progress: DuplicateProgressReporter,
    pub join_handle: Option<JoinHandle<Result<DuplicateDetectionReport, String>>>,
}

/// Handle to a running background cleanup batch worker.
#[derive(Debug)]
pub struct ActiveCleanupHandle {
    pub cancellation: CancellationToken,
    pub progress: Arc<Mutex<CleanupBatchProgress>>,
    pub join_handle: Option<JoinHandle<Result<CleanupExecutionReport, CleanupError>>>,
}

/// Central application state kept independent from egui rendering types.
#[derive(Debug)]
pub struct AppState {
    pub active_section: NavSection,
    pub config: AppConfig,
    pub config_path: Option<PathBuf>,
    pub config_load_error: Option<String>,
    pub db: Option<Arc<Mutex<Database>>>,
    pub db_path: Option<PathBuf>,
    pub db_schema_version: Option<u32>,
    pub db_init_error: Option<String>,
    pub settings: ApplicationSettings,
    pub volumes: Vec<VolumeDescriptor>,
    pub selected_scan_root: Option<PathBuf>,
    pub max_scan_depth_input: String,
    pub active_scan: Option<ActiveScanHandle>,
    pub last_scan_progress: Option<crate::scanner::ScanProgress>,
    pub recent_scans: Vec<ScanSession>,
    pub selected_scan_id: Option<Uuid>,
    pub active_analysis: Option<ActiveAnalysisHandle>,
    pub analysis_report: Option<Arc<AnalysisReport>>,
    pub indexed_entries: Arc<Vec<FileEntry>>,
    pub analysis_sort: AnalysisSortBy,
    pub treemap_focus_node: Option<usize>,
    pub treemap_selected_node: Option<usize>,
    pub dir_filter_text: String,
    pub dir_table_cached: Vec<DirectoryStats>,
    pub dir_table_dirty: bool,
    pub explorer_current_dir: Option<PathBuf>,
    pub explorer_back_stack: Vec<PathBuf>,
    pub explorer_forward_stack: Vec<PathBuf>,
    pub explorer_search: String,
    pub explorer_category_filter: Option<FileCategory>,
    pub explorer_sort: ExplorerSortBy,
    pub explorer_min_size_kb: String,
    pub explorer_max_size_kb: String,
    pub explorer_page: usize,
    pub explorer_selected_entry: Option<usize>,
    pub explorer_selected_paths: HashSet<PathBuf>,
    pub explorer_cached_indices: Vec<usize>,
    pub explorer_cache_dirty: bool,
    pub explorer_tree_index: Option<ExplorerTreeIndex>,
    pub explorer_tree_dirty: bool,
    pub explorer_tree_expanded: HashSet<PathBuf>,
    pub explorer_tree_filter: String,
    pub explorer_scope_current_dir_only: bool,
    pub explorer_selection_anchor: Option<usize>,
    pub explorer_focused_row: Option<usize>,
    pub explorer_pending_scroll_to_row: Option<usize>,
    pub selected_volume: Option<PathBuf>,
    pub volume_error: Option<String>,
    pub command_palette_open: bool,
    pub command_palette_query: String,
    pub command_palette_selected: usize,
    pub show_shortcuts_dialog: bool,
    pub show_about_dialog: bool,
    pub global_search_buf: String,
    pub active_duplicate_scan: Option<ActiveDuplicateHandle>,
    pub last_duplicate_progress: Option<DuplicateProgress>,
    pub duplicate_report: Option<DuplicateDetectionReport>,
    pub dup_min_size_kb_input: String,
    pub dup_filter_text: String,
    pub dup_category_filter: Option<FileCategory>,
    pub dup_sort: DuplicateSortBy,
    pub dup_expanded_groups: HashSet<Uuid>,
    pub discovery_tab: DiscoveryTab,
    pub discovery_config: DiscoveryConfig,
    pub discovery_large_mb_input: String,
    pub discovery_old_days_input: String,
    pub discovery_ext_filter: String,
    pub discovery_search_text: String,
    pub discovery_sort_desc: bool,
    pub discovery_report: Option<Arc<DiscoveryReport>>,
    pub cleanup_tab: CleanupTab,
    pub quarantine_tab: QuarantineTab,
    pub settings_tab: SettingsTab,
    pub cleanup_operation_type: CleanupOperationType,
    pub cleanup_selected_paths: HashSet<PathBuf>,
    pub cleanup_search_text: String,
    pub cleanup_category_tag: Option<String>,
    pub cleanup_sort_desc: bool,
    pub cleanup_confirm_checked: bool,
    pub cleanup_preview: Option<CleanupPreview>,
    pub active_cleanup: Option<ActiveCleanupHandle>,
    pub last_cleanup_progress: Option<CleanupBatchProgress>,
    pub last_cleanup_report: Option<CleanupExecutionReport>,
    pub quarantine_roots: HashMap<PathBuf, PathBuf>,
    pub quarantined_records: Vec<CleanupRecord>,
    pub cleanup_history: Vec<CleanupRecord>,
    pub quarantine_search_text: String,
    pub quarantine_op_filter: Option<CleanupOperationType>,
    pub quarantine_status_filter: Option<crate::domain::cleanup::CleanupStatus>,
    pub quarantine_selected_id: Option<Uuid>,
    pub quarantine_sort_desc: bool,
    pub startup_recovery: Option<RecoveryReport>,
    pub status_banner: Option<StatusBanner>,
    pub platform: PlatformInfo,
}

impl AppState {
    /// Construct initial application state from platform info, config outcome, and database handle.
    pub fn new(
        platform: PlatformInfo,
        config_path: Option<PathBuf>,
        outcome: ConfigLoadOutcome,
        db_path: Option<PathBuf>,
        db_result: Result<Database, String>,
        persisted_settings: Option<ApplicationSettings>,
        recent_scans: Vec<ScanSession>,
    ) -> Self {
        let (config, config_load_error) = match outcome {
            ConfigLoadOutcome::Loaded(cfg) | ConfigLoadOutcome::NotFoundUseDefaults(cfg) => {
                (cfg, None)
            }
            ConfigLoadOutcome::LoadFailed {
                error,
                fallback_in_memory,
            } => (fallback_in_memory, Some(error.to_string())),
        };

        let (db, db_schema_version, db_init_error) = match db_result {
            Ok(database) => {
                let version = database.schema_version().ok();
                (Some(Arc::new(Mutex::new(database))), version, None)
            }
            Err(err) => (None, None, Some(err)),
        };

        let settings = persisted_settings.unwrap_or_else(|| ApplicationSettings {
            theme: config.theme,
            include_hidden: config.exclusions.include_hidden,
            follow_symlinks: config.exclusions.follow_symlinks,
            enable_file_logging: config.enable_file_logging,
            ..ApplicationSettings::default()
        });

        let volumes = HostPlatform.list_volumes().unwrap_or_default();

        let selected_scan_id = recent_scans.first().map(|s| s.id);

        let cleanup_operation_type =
            if settings.default_cleanup_mode == CleanupOperationType::PermanentDelete {
                CleanupOperationType::MoveToQuarantine
            } else {
                settings.default_cleanup_mode
            };

        Self {
            active_section: NavSection::Dashboard,
            config,
            config_path,
            config_load_error,
            db,
            db_path,
            db_schema_version,
            db_init_error,
            settings,
            volumes,
            selected_scan_root: None,
            max_scan_depth_input: String::new(),
            active_scan: None,
            last_scan_progress: None,
            recent_scans,
            selected_scan_id,
            active_analysis: None,
            analysis_report: None,
            indexed_entries: Arc::new(Vec::new()),
            analysis_sort: AnalysisSortBy::default(),
            treemap_focus_node: None,
            treemap_selected_node: None,
            dir_filter_text: String::new(),
            dir_table_cached: Vec::new(),
            dir_table_dirty: true,
            explorer_current_dir: None,
            explorer_back_stack: Vec::new(),
            explorer_forward_stack: Vec::new(),
            explorer_search: String::new(),
            explorer_category_filter: None,
            explorer_sort: ExplorerSortBy::default(),
            explorer_min_size_kb: String::new(),
            explorer_max_size_kb: String::new(),
            explorer_page: 0,
            explorer_selected_entry: None,
            explorer_selected_paths: HashSet::new(),
            explorer_cached_indices: Vec::new(),
            explorer_cache_dirty: true,
            explorer_tree_index: None,
            explorer_tree_dirty: true,
            explorer_tree_expanded: HashSet::new(),
            explorer_tree_filter: String::new(),
            explorer_scope_current_dir_only: false,
            explorer_selection_anchor: None,
            explorer_focused_row: None,
            explorer_pending_scroll_to_row: None,
            selected_volume: None,
            volume_error: None,
            command_palette_open: false,
            command_palette_query: String::new(),
            command_palette_selected: 0,
            show_shortcuts_dialog: false,
            show_about_dialog: false,
            global_search_buf: String::new(),
            active_duplicate_scan: None,
            last_duplicate_progress: None,
            duplicate_report: None,
            dup_min_size_kb_input: "0".to_owned(),
            dup_filter_text: String::new(),
            dup_category_filter: None,
            dup_sort: DuplicateSortBy::default(),
            dup_expanded_groups: HashSet::new(),
            discovery_tab: DiscoveryTab::default(),
            discovery_config: DiscoveryConfig::default(),
            discovery_large_mb_input: "50".to_owned(),
            discovery_old_days_input: "180".to_owned(),
            discovery_ext_filter: String::new(),
            discovery_search_text: String::new(),
            discovery_sort_desc: true,
            discovery_report: None,
            cleanup_tab: CleanupTab::default(),
            quarantine_tab: QuarantineTab::default(),
            settings_tab: SettingsTab::default(),
            cleanup_operation_type,
            cleanup_selected_paths: HashSet::new(),
            cleanup_search_text: String::new(),
            cleanup_category_tag: None,
            cleanup_sort_desc: true,
            cleanup_confirm_checked: false,
            cleanup_preview: None,
            active_cleanup: None,
            last_cleanup_progress: None,
            last_cleanup_report: None,
            quarantine_roots: HashMap::new(),
            quarantined_records: Vec::new(),
            cleanup_history: Vec::new(),
            quarantine_search_text: String::new(),
            quarantine_op_filter: None,
            quarantine_status_filter: None,
            quarantine_selected_id: None,
            quarantine_sort_desc: true,
            startup_recovery: None,
            status_banner: None,
            platform,
        }
    }
}
