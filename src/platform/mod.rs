use std::path::{Path, PathBuf};

use directories::ProjectDirs;

use crate::core::error::{DiskPilotError, Result};

/// Supported operating system families for DiskPilot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformKind {
    MacOs,
    Windows,
    Linux,
    Other(&'static str),
}

impl PlatformKind {
    /// Detect the current target operating system at compile time.
    pub const fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(target_os = "linux")]
        {
            Self::Linux
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Self::Other(std::env::consts::OS)
        }
    }

    /// Human-readable OS name.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::MacOs => "macOS",
            Self::Windows => "Windows",
            Self::Linux => "Linux",
            Self::Other(name) => name,
        }
    }
}

/// OS-specific application directories resolved via `directories::ProjectDirs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
    pub cache_dir: PathBuf,
}

impl AppPaths {
    /// Resolve standard OS-specific directories for DiskPilot.
    pub fn resolve() -> Result<Self> {
        let proj = ProjectDirs::from("org", "diskpilot", "DiskPilot").ok_or_else(|| {
            DiskPilotError::PlatformUnavailable(
                "unable to determine home/application directory".to_owned(),
            )
        })?;

        let data_dir = proj.data_local_dir().to_path_buf();
        let log_dir = resolve_log_dir(&proj, &data_dir);

        Ok(Self {
            config_dir: proj.config_dir().to_path_buf(),
            data_dir,
            log_dir,
            cache_dir: proj.cache_dir().to_path_buf(),
        })
    }

    /// Default configuration file path (`config.json` inside `config_dir`).
    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.json")
    }

    /// Default SQLite database file path (`diskpilot.db` inside `data_dir`).
    pub fn database_file(&self) -> PathBuf {
        self.data_dir.join("diskpilot.db")
    }
}

fn resolve_log_dir(proj: &ProjectDirs, data_dir: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        // Standard macOS log location when available, falling back to data_dir/logs.
        let _ = proj;
        directories::BaseDirs::new()
            .map(|b| b.home_dir().join("Library/Logs/DiskPilot"))
            .unwrap_or_else(|| data_dir.join("logs"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = proj;
        data_dir.join("logs")
    }
}

/// Summary of the host platform and resolved directories.
#[derive(Debug, Clone)]
pub struct PlatformInfo {
    pub kind: PlatformKind,
    pub arch: &'static str,
    pub paths: Option<AppPaths>,
}

impl PlatformInfo {
    /// Gather host platform metadata and attempt to resolve application paths.
    pub fn detect() -> Self {
        Self {
            kind: PlatformKind::current(),
            arch: std::env::consts::ARCH,
            paths: AppPaths::resolve().ok(),
        }
    }
}

/// Ensure a directory exists, creating it and any missing parents if needed.
pub fn ensure_dir(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path).map_err(|source| DiskPilotError::ConfigIo {
        path: path.to_path_buf(),
        source,
    })
}

/// Cross-platform storage volume descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeDescriptor {
    pub id: Option<String>,
    pub mount_point: PathBuf,
    pub display_name: Option<String>,
    pub total_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
    pub filesystem_type: Option<String>,
    pub is_read_only: Option<bool>,
    pub is_removable: Option<bool>,
}

/// Platform abstraction boundary for volume detection and safe trash operations.
pub trait PlatformOperations {
    /// List currently mounted storage volumes on the host OS.
    fn list_volumes(&self) -> Result<Vec<VolumeDescriptor>>;

    /// Move a path to the OS trash facility (implemented in Phase 5).
    fn move_to_trash(&self, path: &Path) -> Result<()>;
}

/// Default host platform adapter.
#[derive(Debug, Default)]
pub struct HostPlatform;

impl PlatformOperations for HostPlatform {
    fn list_volumes(&self) -> Result<Vec<VolumeDescriptor>> {
        let disks = sysinfo::Disks::new_with_refreshed_list()
            .map_err(|err| DiskPilotError::PlatformUnavailable(err.to_string()))?;
        let mut volumes = Vec::with_capacity(disks.len());

        for disk in &disks {
            let mount_point = disk.mount_point().to_path_buf();
            let raw_name = disk.name().to_string_lossy();
            let display_name = if raw_name.trim().is_empty() {
                None
            } else {
                Some(raw_name.into_owned())
            };

            let raw_fs = disk.file_system().to_string_lossy();
            let filesystem_type = if raw_fs.trim().is_empty() {
                None
            } else {
                Some(raw_fs.into_owned())
            };

            let total = disk.total_space();
            let available = disk.available_space();

            volumes.push(VolumeDescriptor {
                id: Some(mount_point.to_string_lossy().into_owned()),
                mount_point,
                display_name,
                total_bytes: (total > 0).then_some(total),
                available_bytes: (total > 0).then_some(available),
                filesystem_type,
                is_read_only: Some(disk.is_read_only()),
                is_removable: Some(disk.is_removable()),
            });
        }

        volumes.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
        Ok(volumes)
    }

    fn move_to_trash(&self, path: &Path) -> Result<()> {
        let _ = path;
        Err(DiskPilotError::PlatformUnavailable(
            "trash operations are not enabled until Phase 5".to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_kind_is_detected() {
        let kind = PlatformKind::current();
        assert!(!kind.display_name().is_empty());
    }

    #[test]
    fn app_paths_resolve_successfully() {
        let paths = AppPaths::resolve().expect("ProjectDirs should resolve on desktop OS");
        assert!(paths.config_file().ends_with("config.json"));
        assert!(!paths.data_dir.as_os_str().is_empty());
        assert!(!paths.log_dir.as_os_str().is_empty());
    }
}
