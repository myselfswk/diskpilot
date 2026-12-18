use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::config::{AppConfig, ConfigLoadOutcome};
use crate::core::events::StatusLevel;
use crate::db::Database;
use crate::domain::scan::ScanSession;
use crate::domain::settings::ApplicationSettings;
use crate::platform::{HostPlatform, PlatformInfo, PlatformOperations, VolumeDescriptor};
use crate::scanner::{CancellationToken, ProgressReporter, ScanError};

/// Primary navigation sections in the DiskPilot desktop shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NavSection {
    Overview,
    DiskAnalyzer,
    DuplicateFinder,
    CleanupCenter,
    Settings,
}

impl NavSection {
    /// Ordered list of all navigation sections displayed in the sidebar.
    pub const ALL: [Self; 5] = [
        Self::Overview,
        Self::DiskAnalyzer,
        Self::DuplicateFinder,
        Self::CleanupCenter,
        Self::Settings,
    ];

    /// Human-readable label for the sidebar and page header.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::DiskAnalyzer => "Disk Analyzer",
            Self::DuplicateFinder => "Duplicate Finder",
            Self::CleanupCenter => "Cleanup Center",
            Self::Settings => "Settings",
        }
    }

    /// Short description shown below the page title.
    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::Overview => "Application status, safety guarantees, and module readiness",
            Self::DiskAnalyzer => {
                "Mounted volumes, directory selection, and safe filesystem scanning"
            }
            Self::DuplicateFinder => "Exact BLAKE3 and similar file discovery (planned)",
            Self::CleanupCenter => "Dry-run preview, trash, and recoverable quarantine (planned)",
            Self::Settings => "Theme, scan exclusions, and local configuration",
        }
    }

    /// Whether this section is active in the current phase (vs. a clearly labeled placeholder).
    pub const fn is_implemented(self) -> bool {
        matches!(self, Self::Overview | Self::DiskAnalyzer | Self::Settings)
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

        Self {
            active_section: NavSection::Overview,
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
            status_banner: None,
            platform,
        }
    }
}
