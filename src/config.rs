use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::core::error::{DiskPilotError, Result};

/// Current configuration schema version.
pub const CONFIG_SCHEMA_VERSION: u32 = 1;

/// UI theme selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

/// Configurable scan exclusions and traversal safety settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExclusionConfig {
    /// Absolute or relative paths excluded from scans.
    pub excluded_paths: Vec<PathBuf>,
    /// Directory or filename patterns excluded from scans.
    pub excluded_patterns: Vec<String>,
    /// Whether recursive scans follow symbolic links. Disabled by default for safety.
    pub follow_symlinks: bool,
    /// Whether hidden files and directories are included during scans.
    pub include_hidden: bool,
}

impl Default for ExclusionConfig {
    fn default() -> Self {
        Self {
            excluded_paths: Vec::new(),
            excluded_patterns: vec![
                ".git".to_owned(),
                "node_modules".to_owned(),
                "target".to_owned(),
            ],
            follow_symlinks: false,
            include_hidden: false,
        }
    }
}

/// Top-level persisted application configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub schema_version: u32,
    pub theme: ThemePreference,
    pub exclusions: ExclusionConfig,
    pub enable_file_logging: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            theme: ThemePreference::System,
            exclusions: ExclusionConfig::default(),
            enable_file_logging: true,
        }
    }
}

/// Result of attempting to load configuration from disk.
#[derive(Debug)]
pub enum ConfigLoadOutcome {
    /// Configuration file existed and was parsed cleanly.
    Loaded(AppConfig),
    /// Configuration file did not exist; defaults are used in memory without writing.
    NotFoundUseDefaults(AppConfig),
    /// Configuration file existed but could not be read or parsed.
    /// The existing file is preserved untouched on disk.
    LoadFailed {
        error: DiskPilotError,
        fallback_in_memory: AppConfig,
    },
}

/// Load configuration from `path` without ever overwriting a malformed file.
pub fn load_config(path: &Path) -> ConfigLoadOutcome {
    if !path.exists() {
        return ConfigLoadOutcome::NotFoundUseDefaults(AppConfig::default());
    }

    let raw = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(source) => {
            return ConfigLoadOutcome::LoadFailed {
                error: DiskPilotError::ConfigIo {
                    path: path.to_path_buf(),
                    source,
                },
                fallback_in_memory: AppConfig::default(),
            };
        }
    };

    match serde_json::from_str::<AppConfig>(&raw) {
        Ok(config) => ConfigLoadOutcome::Loaded(config),
        Err(source) => ConfigLoadOutcome::LoadFailed {
            error: DiskPilotError::ConfigParse {
                path: path.to_path_buf(),
                source,
            },
            fallback_in_memory: AppConfig::default(),
        },
    }
}

/// Safely save `config` to `path` using a temporary file in the same directory and rename.
pub fn save_config(path: &Path, config: &AppConfig) -> Result<()> {
    let parent = path.parent().ok_or_else(|| {
        DiskPilotError::PlatformUnavailable("configuration path has no parent directory".to_owned())
    })?;

    fs::create_dir_all(parent).map_err(|source| DiskPilotError::ConfigIo {
        path: parent.to_path_buf(),
        source,
    })?;

    let payload = serde_json::to_string_pretty(config)?;
    let tmp_path = parent.join(format!(".config.tmp.{}", std::process::id()));

    {
        let mut file = fs::File::create(&tmp_path).map_err(|source| DiskPilotError::ConfigIo {
            path: tmp_path.clone(),
            source,
        })?;
        file.write_all(payload.as_bytes())
            .and_then(|()| file.write_all(b"\n"))
            .and_then(|()| file.sync_all())
            .map_err(|source| DiskPilotError::ConfigIo {
                path: tmp_path.clone(),
                source,
            })?;
    }

    fs::rename(&tmp_path, path).map_err(|source| DiskPilotError::ConfigIo {
        path: path.to_path_buf(),
        source,
    })
}

/// Move a malformed or unreadable config file to a timestamped `.bak` file so defaults
/// can be saved explicitly without losing the user's previous file.
pub fn backup_corrupt_config(path: &Path) -> Result<PathBuf> {
    let timestamp = Utc::now().format("%Y%m%dT%H%M%SZ");
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.json");
    let backup_path = path.with_file_name(format!("{file_name}.bak.{timestamp}"));

    fs::rename(path, &backup_path).map_err(|source| DiskPilotError::ConfigIo {
        path: path.to_path_buf(),
        source,
    })?;

    Ok(backup_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn default_config_is_safe_and_consistent() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.schema_version, CONFIG_SCHEMA_VERSION);
        assert_eq!(cfg.theme, ThemePreference::System);
        assert!(!cfg.exclusions.follow_symlinks);
        assert!(cfg.enable_file_logging);
        assert!(!cfg.exclusions.excluded_patterns.is_empty());
    }

    #[test]
    fn config_round_trip_serialization() {
        let mut cfg = AppConfig {
            theme: ThemePreference::Dark,
            ..Default::default()
        };
        cfg.exclusions.include_hidden = true;
        cfg.exclusions
            .excluded_paths
            .push(PathBuf::from("/example/skip"));

        let json = serde_json::to_string_pretty(&cfg).expect("serialize config");
        let parsed: AppConfig = serde_json::from_str(&json).expect("deserialize config");
        assert_eq!(cfg, parsed);
    }

    #[test]
    fn missing_config_returns_defaults_without_creating_file() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("config.json");

        let outcome = load_config(&path);
        assert!(matches!(outcome, ConfigLoadOutcome::NotFoundUseDefaults(_)));
        assert!(!path.exists());
    }

    #[test]
    fn malformed_config_is_never_overwritten() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("config.json");
        let raw_bad = "{ invalid json !!!";
        fs::write(&path, raw_bad).expect("write malformed config");

        let outcome = load_config(&path);
        assert!(matches!(outcome, ConfigLoadOutcome::LoadFailed { .. }));

        let still_on_disk = fs::read_to_string(&path).expect("read original file");
        assert_eq!(still_on_disk, raw_bad);
    }

    #[test]
    fn save_and_reload_config() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("nested/config.json");

        let cfg = AppConfig {
            theme: ThemePreference::Light,
            enable_file_logging: false,
            ..Default::default()
        };

        save_config(&path, &cfg).expect("save config");
        let outcome = load_config(&path);

        match outcome {
            ConfigLoadOutcome::Loaded(loaded) => assert_eq!(loaded, cfg),
            other => panic!("expected Loaded, got {other:?}"),
        }
    }

    #[test]
    fn backup_corrupt_config_preserves_original_data() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("config.json");
        fs::write(&path, "{broken").expect("write broken config");

        let backup_path = backup_corrupt_config(&path).expect("backup should succeed");
        assert!(!path.exists());
        assert!(backup_path.exists());
        assert_eq!(
            fs::read_to_string(&backup_path).expect("read backup"),
            "{broken"
        );
    }
}
