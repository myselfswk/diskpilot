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
        trash::delete(path).map_err(|err| {
            DiskPilotError::PlatformUnavailable(format!(
                "OS trash operation failed for {}: {err}",
                path.display()
            ))
        })
    }
}

/// Typed error for atomic exclusive (no-overwrite) rename operations.
#[derive(Debug, thiserror::Error)]
pub enum ExclusiveRenameError {
    #[error("destination already exists: {0}")]
    AlreadyExists(PathBuf),
    #[error("source or parent not found: {0}")]
    NotFound(PathBuf),
    #[error("permission denied")]
    PermissionDenied,
    #[error("file is locked or in use (sharing violation)")]
    SharingViolation,
    #[error("source and destination are on different filesystems")]
    CrossDevice,
    #[error("exclusive atomic rename is unsupported on this filesystem or OS: {0}")]
    Unsupported(String),
    #[error("filesystem I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Atomically rename `source` to `destination` **without** replacing an existing destination.
///
/// Uses OS-native no-replace primitives (`MoveFileExW` without `MOVEFILE_REPLACE_EXISTING` on
/// Windows, `renamex_np` with `RENAME_EXCL` on macOS, `renameat2` with `RENAME_NOREPLACE` on Linux).
/// Fails closed if exclusive rename is unsupported on the target filesystem or OS.
pub fn exclusive_rename(
    source: &Path,
    destination: &Path,
) -> std::result::Result<(), ExclusiveRenameError> {
    #[cfg(windows)]
    {
        windows_impl::exclusive_rename_win(source, destination)
    }
    #[cfg(target_os = "macos")]
    {
        unix_impl::exclusive_rename_macos(source, destination)
    }
    #[cfg(target_os = "linux")]
    {
        unix_impl::exclusive_rename_linux(source, destination)
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = (source, destination);
        Err(ExclusiveRenameError::Unsupported(
            std::env::consts::OS.to_owned(),
        ))
    }
}

/// Extract a platform-specific file identity string without following symlinks/reparse points.
pub fn extract_file_identity(path: &Path) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::symlink_metadata(path).ok()?;
        Some(format!("{}:{}", meta.dev(), meta.ino()))
    }
    #[cfg(windows)]
    {
        windows_impl::file_identity_win(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        None
    }
}

/// Return `true` if `meta` represents a Windows reparse point (junction, symlink, mount point).
pub fn is_reparse_point(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

/// Determine the mounted volume / filesystem root containing `path`.
pub fn volume_root_for_path(path: &Path) -> Result<PathBuf> {
    #[cfg(windows)]
    {
        windows_impl::volume_path_name_win(path)
    }
    #[cfg(not(windows))]
    {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map_err(|e| DiskPilotError::PlatformUnavailable(e.to_string()))?
                .join(path)
        };

        if let Ok(volumes) = HostPlatform.list_volumes() {
            let mut best: Option<PathBuf> = None;
            for vol in volumes {
                if abs.starts_with(&vol.mount_point)
                    && best
                        .as_ref()
                        .is_none_or(|b| vol.mount_point.as_os_str().len() > b.as_os_str().len())
                {
                    best = Some(vol.mount_point);
                }
            }
            if let Some(found) = best {
                return Ok(found);
            }
        }

        Ok(PathBuf::from("/"))
    }
}

/// Determine whether `a` and `b` reside on the same filesystem/volume.
///
/// If either path does not yet exist, its nearest existing ancestor directory is checked.
/// On Windows, if any existing ancestor is an unresolvable reparse point or volume identity
/// cannot be determined, returns an error rather than assuming same-volume.
pub fn same_filesystem(a: &Path, b: &Path) -> Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta_a = existing_ancestor_metadata(a)?;
        let meta_b = existing_ancestor_metadata(b)?;
        Ok(meta_a.dev() == meta_b.dev())
    }
    #[cfg(windows)]
    {
        let root_a = volume_root_for_path(a)?;
        let root_b = volume_root_for_path(b)?;
        Ok(root_a
            .to_string_lossy()
            .eq_ignore_ascii_case(&root_b.to_string_lossy()))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (a, b);
        Err(DiskPilotError::PlatformUnavailable(
            "same_filesystem check unsupported on this platform".to_owned(),
        ))
    }
}

#[cfg(unix)]
fn existing_ancestor_metadata(path: &Path) -> Result<std::fs::Metadata> {
    let mut cur = Some(path);
    while let Some(p) = cur {
        if let Ok(meta) = std::fs::symlink_metadata(p) {
            return Ok(meta);
        }
        cur = p.parent();
    }
    Err(DiskPilotError::PlatformUnavailable(format!(
        "cannot resolve filesystem for {}",
        path.display()
    )))
}

#[cfg(windows)]
mod windows_impl {
    use std::ffi::OsStr;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};

    use crate::core::error::{DiskPilotError, Result};
    use crate::platform::ExclusiveRenameError;

    #[repr(C)]
    #[allow(non_snake_case, clippy::upper_case_acronyms)]
    struct FILETIME {
        dwLowDateTime: u32,
        dwHighDateTime: u32,
    }

    #[repr(C)]
    #[allow(non_snake_case)]
    struct BY_HANDLE_FILE_INFORMATION {
        dwFileAttributes: u32,
        ftCreationTime: FILETIME,
        ftLastAccessTime: FILETIME,
        ftLastWriteTime: FILETIME,
        dwVolumeSerialNumber: u32,
        nFileSizeHigh: u32,
        nFileSizeLow: u32,
        nNumberOfLinks: u32,
        nFileIndexHigh: u32,
        nFileIndexLow: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(
            lpExistingFileName: *const u16,
            lpNewFileName: *const u16,
            dwFlags: u32,
        ) -> i32;
        fn GetVolumePathNameW(
            lpszFileName: *const u16,
            lpszVolumePathName: *mut u16,
            cchBufferLength: u32,
        ) -> i32;
        fn CreateFileW(
            lpFileName: *const u16,
            dwDesiredAccess: u32,
            dwShareMode: u32,
            lpSecurityAttributes: *const std::ffi::c_void,
            dwCreationDisposition: u32,
            dwFlagsAndAttributes: u32,
            hTemplateFile: *mut std::ffi::c_void,
        ) -> *mut std::ffi::c_void;
        fn GetFileInformationByHandle(
            hFile: *mut std::ffi::c_void,
            lpFileInformation: *mut BY_HANDLE_FILE_INFORMATION,
        ) -> i32;
        fn CloseHandle(hObject: *mut std::ffi::c_void) -> i32;
        fn GetLastError() -> u32;
    }

    fn to_wide(path: &Path) -> Vec<u16> {
        OsStr::new(path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn exclusive_rename_win(
        source: &Path,
        destination: &Path,
    ) -> std::result::Result<(), ExclusiveRenameError> {
        const ERROR_FILE_NOT_FOUND: u32 = 2;
        const ERROR_PATH_NOT_FOUND: u32 = 3;
        const ERROR_ACCESS_DENIED: u32 = 5;
        const ERROR_NOT_SAME_DEVICE: u32 = 17;
        const ERROR_SHARING_VIOLATION: u32 = 32;
        const ERROR_LOCK_VIOLATION: u32 = 33;
        const ERROR_FILE_EXISTS: u32 = 80;
        const ERROR_ALREADY_EXISTS: u32 = 183;

        let src_w = to_wide(source);
        let dst_w = to_wide(destination);

        // dwFlags = 0 guarantees MoveFileExW will NOT replace an existing destination.
        let ok = unsafe { MoveFileExW(src_w.as_ptr(), dst_w.as_ptr(), 0) };
        if ok != 0 {
            return Ok(());
        }

        let code = unsafe { GetLastError() };
        match code {
            ERROR_FILE_EXISTS | ERROR_ALREADY_EXISTS => Err(ExclusiveRenameError::AlreadyExists(
                destination.to_path_buf(),
            )),
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => {
                Err(ExclusiveRenameError::NotFound(source.to_path_buf()))
            }
            ERROR_ACCESS_DENIED => Err(ExclusiveRenameError::PermissionDenied),
            ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION => {
                Err(ExclusiveRenameError::SharingViolation)
            }
            ERROR_NOT_SAME_DEVICE => Err(ExclusiveRenameError::CrossDevice),
            _ => Err(ExclusiveRenameError::Io(std::io::Error::from_raw_os_error(
                code as i32,
            ))),
        }
    }

    pub fn volume_path_name_win(path: &Path) -> Result<PathBuf> {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map_err(|e| DiskPilotError::PlatformUnavailable(e.to_string()))?
                .join(path)
        };

        // Find the nearest existing path if `abs` does not exist yet.
        let mut probe = abs.as_path();
        while !probe.exists() {
            if let Some(parent) = probe.parent() {
                probe = parent;
            } else {
                break;
            }
        }

        let probe_w = to_wide(probe);
        let mut buf = vec![0u16; 1024];
        let ok =
            unsafe { GetVolumePathNameW(probe_w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            return Err(DiskPilotError::PlatformUnavailable(format!(
                "GetVolumePathNameW failed for {}: {err}",
                abs.display()
            )));
        }

        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let os = std::ffi::OsString::from_wide(&buf[..len]);
        Ok(PathBuf::from(os))
    }

    pub fn file_identity_win(path: &Path) -> Option<String> {
        const FILE_READ_ATTRIBUTES: u32 = 0x0080;
        const FILE_SHARE_ALL: u32 = 0x0000_0001 | 0x0000_0002 | 0x0000_0004;
        const OPEN_EXISTING: u32 = 3;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        let invalid_handle = (-1isize) as *mut std::ffi::c_void;

        let wide = to_wide(path);
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_READ_ATTRIBUTES,
                FILE_SHARE_ALL,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                std::ptr::null_mut(),
            )
        };
        if handle.is_null() || handle == invalid_handle {
            return None;
        }

        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::zeroed();
        let ok = unsafe { GetFileInformationByHandle(handle, info.as_mut_ptr()) };
        unsafe { CloseHandle(handle) };

        if ok == 0 {
            return None;
        }
        let info = unsafe { info.assume_init() };
        Some(format!(
            "{:08x}:{:08x}{:08x}",
            info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow
        ))
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod unix_impl {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    use crate::platform::ExclusiveRenameError;

    fn to_cstr(path: &Path) -> std::result::Result<CString, ExclusiveRenameError> {
        CString::new(path.as_os_str().as_bytes()).map_err(|_| {
            ExclusiveRenameError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "path contains interior NUL byte",
            ))
        })
    }

    fn map_errno(err: std::io::Error, source: &Path, dest: &Path) -> ExclusiveRenameError {
        match err.raw_os_error() {
            Some(libc::EEXIST) | Some(libc::ENOTEMPTY) => {
                ExclusiveRenameError::AlreadyExists(dest.to_path_buf())
            }
            Some(libc::ENOENT) => ExclusiveRenameError::NotFound(source.to_path_buf()),
            Some(libc::EACCES) | Some(libc::EPERM) => ExclusiveRenameError::PermissionDenied,
            Some(libc::EXDEV) => ExclusiveRenameError::CrossDevice,
            Some(libc::ENOSYS) | Some(libc::ENOTSUP) | Some(libc::EINVAL) => {
                ExclusiveRenameError::Unsupported(err.to_string())
            }
            _ => ExclusiveRenameError::Io(err),
        }
    }

    #[cfg(target_os = "macos")]
    pub fn exclusive_rename_macos(
        source: &Path,
        destination: &Path,
    ) -> std::result::Result<(), ExclusiveRenameError> {
        let src = to_cstr(source)?;
        let dst = to_cstr(destination)?;
        let rc = unsafe { libc::renamex_np(src.as_ptr(), dst.as_ptr(), libc::RENAME_EXCL) };
        if rc == 0 {
            Ok(())
        } else {
            Err(map_errno(
                std::io::Error::last_os_error(),
                source,
                destination,
            ))
        }
    }

    #[cfg(target_os = "linux")]
    pub fn exclusive_rename_linux(
        source: &Path,
        destination: &Path,
    ) -> std::result::Result<(), ExclusiveRenameError> {
        let src = to_cstr(source)?;
        let dst = to_cstr(destination)?;
        let rc = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                libc::AT_FDCWD,
                src.as_ptr(),
                libc::AT_FDCWD,
                dst.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        if rc == 0 {
            Ok(())
        } else {
            Err(map_errno(
                std::io::Error::last_os_error(),
                source,
                destination,
            ))
        }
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
