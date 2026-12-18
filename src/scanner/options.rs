use std::path::PathBuf;
use std::time::Duration;

use crate::config::AppConfig;
use crate::domain::exclusion::{ExclusionType, ScanExclusion};
use crate::domain::settings::ApplicationSettings;
use crate::scanner::errors::ScanError;

/// Configuration for a single filesystem scan execution.
///
/// Defaults are strictly conservative: `follow_symlinks` is `false`,
/// `include_hidden` is `false`, and concurrency/batching are bounded.
#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub roots: Vec<PathBuf>,
    pub max_depth: Option<usize>,
    pub include_hidden: bool,
    pub follow_symlinks: bool,
    pub excluded_paths: Vec<PathBuf>,
    pub excluded_patterns: Vec<String>,
    pub max_concurrency: usize,
    pub batch_size: usize,
    pub channel_capacity: usize,
    pub progress_interval: Duration,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            roots: Vec::new(),
            max_depth: None,
            include_hidden: false,
            follow_symlinks: false,
            excluded_paths: Vec::new(),
            excluded_patterns: Vec::new(),
            max_concurrency: 4,
            batch_size: 250,
            channel_capacity: 8,
            progress_interval: Duration::from_millis(100),
        }
    }
}

impl ScanOptions {
    /// Build `ScanOptions` from persisted application configuration, settings, and exclusions.
    pub fn from_app_state(
        roots: Vec<PathBuf>,
        config: &AppConfig,
        settings: &ApplicationSettings,
        db_exclusions: &[ScanExclusion],
    ) -> Self {
        let mut excluded_paths = config.exclusions.excluded_paths.clone();
        let mut excluded_patterns = config.exclusions.excluded_patterns.clone();

        for excl in db_exclusions.iter().filter(|e| e.enabled) {
            match excl.exclusion_type {
                ExclusionType::ExactPath => {
                    let p = PathBuf::from(&excl.value);
                    if !excluded_paths.contains(&p) {
                        excluded_paths.push(p);
                    }
                }
                ExclusionType::Pattern => {
                    if !excluded_patterns.contains(&excl.value) {
                        excluded_patterns.push(excl.value.clone());
                    }
                }
            }
        }

        Self {
            roots,
            max_depth: None,
            include_hidden: settings.include_hidden,
            // Never silently enable symlink following.
            follow_symlinks: settings.follow_symlinks && config.exclusions.follow_symlinks,
            excluded_paths,
            excluded_patterns,
            max_concurrency: usize::from(settings.max_scan_concurrency.clamp(1, 64)),
            ..Self::default()
        }
    }

    /// Validate scan options before starting any traversal.
    pub fn validate(&self) -> Result<(), ScanError> {
        if self.roots.is_empty() {
            return Err(ScanError::InvalidOptions(
                "at least one scan root directory must be selected".to_owned(),
            ));
        }

        for root in &self.roots {
            if root.as_os_str().is_empty() {
                return Err(ScanError::InvalidOptions(
                    "scan root path cannot be empty".to_owned(),
                ));
            }
            if !root.exists() {
                return Err(ScanError::InvalidOptions(format!(
                    "scan root does not exist: {}",
                    root.display()
                )));
            }
            if !root.is_dir() {
                return Err(ScanError::InvalidOptions(format!(
                    "scan root is not a directory: {}",
                    root.display()
                )));
            }
        }

        if self.max_concurrency == 0 || self.max_concurrency > 64 {
            return Err(ScanError::InvalidOptions(
                "max_concurrency must be between 1 and 64".to_owned(),
            ));
        }
        if self.batch_size == 0 {
            return Err(ScanError::InvalidOptions(
                "batch_size must be at least 1".to_owned(),
            ));
        }
        if self.channel_capacity == 0 {
            return Err(ScanError::InvalidOptions(
                "channel_capacity must be at least 1".to_owned(),
            ));
        }

        Ok(())
    }
}
