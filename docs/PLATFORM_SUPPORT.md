# Platform Support & Safety Matrix

DiskPilot targets Windows 10/11, macOS, and Linux using a single Rust codebase (`src/platform/mod.rs`) with explicit OS-specific primitives for filesystem safety.

## 1. Platform Matrix

| Capability | Windows 10/11 | macOS | Linux |
|---|---|---|---|
| **GUI Rendering** | `eframe` / `egui` (`wgpu`) | `eframe` / `egui` (`wgpu`) | `eframe` / `egui` (`wgpu`, X11/Wayland) |
| **Volume Detection** | `sysinfo::Disks` | `sysinfo::Disks` | `sysinfo::Disks` |
| **Same-Filesystem Check** | `GetVolumePathNameW` (case-insensitive root match; rejects unresolvable reparse points) | `MetadataExt::dev()` on existing ancestor | `MetadataExt::dev()` on existing ancestor |
| **Atomic No-Overwrite Rename** | `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING` | `renamex_np` with `RENAME_EXCL` | `renameat2` with `RENAME_NOREPLACE` |
| **File Identity Validation** | `CreateFileW` (`FILE_FLAG_BACKUP_SEMANTICS \| FILE_FLAG_OPEN_REPARSE_POINT`) + `GetFileInformationByHandle` (volume serial + file index) | `symlink_metadata` `dev:ino` | `symlink_metadata` `dev:ino` |
| **Symlink / Reparse Handling** | Skips symlinks and `FILE_ATTRIBUTE_REPARSE_POINT` | Skips symlinks (`symlink_metadata`) | Skips symlinks (`symlink_metadata`) |
| **System Trash** | `trash` crate (Windows Recycle Bin) | `trash` crate (macOS Finder Trash) | `trash` crate (FreeDesktop Trash spec) |
| **Reveal in File Manager** | `explorer.exe /select,<path>` | `open -R <path>` | `open::that_detached(target)` |
| **App Data / Logs** | `ProjectDirs` (`%APPDATA%\diskpilot\DiskPilot`) | `ProjectDirs` (`~/Library/Application Support/org.diskpilot.DiskPilot`, logs in `~/Library/Logs/DiskPilot`) | `ProjectDirs` (XDG Base Directories) |

## 2. Verification Status (v0.1.0)

| Platform | Status | Details |
|---|---|---|
| **Windows** (`x86_64-pc-windows-msvc`) | **Natively verified** | Compiled, tested (65/65 unit + integration tests), and runtime GUI smoke-tested on Windows 10/11 (`x86_64`). |
| **macOS** (`aarch64-apple-darwin`, `x86_64-apple-darwin`) | **Pending native Mac mini testing** | Compiled and unit-tested in GitHub Actions CI (`macos-latest`); native GUI/APFS/Finder/Trash verification prepared in [MACOS_NATIVE_VERIFICATION.md](testing/MACOS_NATIVE_VERIFICATION.md). |
| **Linux** (`x86_64-unknown-linux-gnu`) | **Pending native Linux testing** | Compiled and unit-tested in GitHub Actions CI (`ubuntu-latest`); native desktop/Wayland/X11/Trash verification prepared in [LINUX_NATIVE_VERIFICATION.md](testing/LINUX_NATIVE_VERIFICATION.md). |

## 3. Platform-Specific Notes & Limitations

- **Exclusive Rename Fail-Closed Semantics**: If the underlying filesystem does not support exclusive atomic rename (e.g., certain network shares or legacy filesystems returning `ENOTSUP`/`EINVAL`), DiskPilot returns `ExclusiveRenameError::Unsupported` and refuses the move rather than falling back to an unsafe overwrite-capable rename.
- **Cross-Volume Quarantine**: Quarantine operations require source and destination on the same filesystem. Cross-volume moves return `CleanupError::CrossFilesystemQuarantine` and do not fall back to copy-and-delete.
- **Linux Headless Environments**: Running the GUI requires a graphical display server (X11 or Wayland). Unit and non-GUI integration tests run headlessly in CI.
- **Residual TOCTOU**: Pre-execution validation checks file type, size, modification timestamp, and platform file identity immediately before invoking OS-level exclusive rename. Destination replacement is prevented atomically by the OS, though a narrow race remains between source metadata validation and rename on path-based APIs.
