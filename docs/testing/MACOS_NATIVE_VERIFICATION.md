# DiskPilot — Native macOS Verification Guide

> **Status: NOT YET EXECUTED**
> This document prepares native macOS verification on an office Mac mini. No macOS runtime, GUI, APFS, Finder, or Trash tests have been executed yet. Do not treat GitHub Actions `macos-latest` compilation/unit tests as native runtime verification.

---

## 1. Repository Baseline

Expected repository state before starting:

- **Branch**: `build-stagging` (or `master` / `advance-features`)
- **Baseline Commit**: `ea48f1c6d9b9a3d3aca36541b63b14c7f2f0240c` (plus any approved Phase 8.2C local/pushed updates)
- **Working Tree**: Clean

Commands on the Mac mini:

```bash
git clone https://github.com/myselfswk/diskpilot.git
cd diskpilot
git checkout build-stagging
git rev-parse HEAD
git status --short --branch
```

Confirm `git rev-parse HEAD` outputs `ea48f1c6d9b9a3d3aca36541b63b14c7f2f0240c` (or the latest approved commit hash).

---

## 2. macOS Build Requirements

### Confirmed Requirements (from `Cargo.toml` and CI)
- **Xcode Command Line Tools** (`xcode-select --install`): Required for the Apple C compiler (`clang`) and linker used by `libsqlite3-sys` (`rusqlite` `bundled` feature), `blake3`, and macOS system frameworks (`eframe`/`wgpu`/`rfd`/`trash`).
- **Rust Toolchain**: Stable toolchain supporting **Rust 2024 edition** (`rustup` recommended; CI verified on `rustc 1.100.1`).
- **Targets**:
  - Apple Silicon Macs: `rustup target add aarch64-apple-darwin` -> `cargo build --release --locked --target aarch64-apple-darwin`
  - Intel Macs: `rustup target add x86_64-apple-darwin` -> `cargo build --release --locked --target x86_64-apple-darwin`
  - *(Note: Verifying on an Apple Silicon Mac mini tests `aarch64-apple-darwin` only; it does not prove `x86_64-apple-darwin` runtime compatibility.)*
- **macOS Native Dependencies**: Uses system frameworks via transitive crates (`objc2`, `core-foundation`, `core-graphics`, `metal` via `wgpu`, `trash`, `rfd`). No Homebrew packages are required.

### Minimum macOS Version
- No explicit `MACOSX_DEPLOYMENT_TARGET` is pinned in `Cargo.toml`. Exact minimum OS version is governed by `eframe 0.38.1` / `wgpu 30.0.2` (Metal) and `rusqlite`. Record the exact `sw_vers` output of the Mac mini during testing.

---

## 3. Reproducible Non-Destructive Verification Script

Run the prepared script (`scripts/macos-verify.sh`), which checks OS/toolchain info, baseline commit, formatting, compilation, Clippy, tests, and release build without launching the GUI or mutating any files:

```bash
bash -n scripts/macos-verify.sh
chmod +x scripts/macos-verify.sh
./scripts/macos-verify.sh
```

Record the exact exit codes for:
- `EXIT_CODE[fmt]`
- `EXIT_CODE[check]`
- `EXIT_CODE[clippy]`
- `EXIT_CODE[test]`
- `EXIT_CODE[release_build]`

---

## 4. Manual GUI Verification Checklist *(NOT YET EXECUTED)*

Launch the release binary from Terminal so stdout/stderr logs are visible:

```bash
./target/release/diskpilot
```

Verify each item and record **Pass / Fail / Notes**:

1. **Application Launch & Data Paths**
   - Window opens without panic or GPU initialization error.
   - Verify app data directory is created under `~/Library/Application Support/org.diskpilot.DiskPilot/` and logs under `~/Library/Logs/DiskPilot/`.
2. **Window Resizing & Retina Scaling**
   - Test at `1440x900`, `1280x800`, `1024x768`, and `900x620` (and on Retina HiDPI display if connected).
   - Confirm crisp text, no clipped buttons, no overlapping panels, and resizable Navigation Pane + Details Inspector splitters.
3. **Dark, Light, and System Themes**
   - Switch between **System**, **Light**, and **Dark** in toolbar/Settings; confirm macOS system appearance is respected in `System` mode and all screens remain readable.
4. **Navigation & Command Palette**
   - Switch across all 9 screens (`Dashboard`, `Disks & Volumes`, `Scanner & Treemap`, `File Explorer`, `Duplicates`, `File Discovery`, `Cleanup Center`, `Quarantine & History`, `Settings`).
   - Open Command Palette, filter commands, navigate with `ArrowUp`/`ArrowDown`/`Enter`, close with `Escape`.
5. **Keyboard Shortcuts**
   - In `src/ui/shell.rs`, UI labels display `Cmd+<key>` on macOS (`cfg!(target_os = "macos")`), and `src/app.rs` (`resolve_global_shortcut`) uses egui's `i.modifiers.command` (`⌘` on macOS, `Ctrl` on Windows/Linux).
   - Test `Cmd+K`, `Cmd+1..9`, `Cmd+F`, `Cmd+B`, `Cmd+O`, `Cmd+T`, `Option+Left` / `Option+Right` (`i.modifiers.alt`) in File Explorer, `Backspace` (Up), `F5` (Refresh), and `Escape` (Close dialog / clear selection).
   - Confirm that physical `Control+K` does not falsely trigger `Cmd+K` and that typing in search inputs does not trigger `F5` or `Backspace`.
6. **File Explorer, Disks & Volumes, Duplicates, Discovery, Cleanup, Quarantine**
   - Verify Disks & Volumes lists APFS volumes (`/` and any mounted external/DMG volumes) with accurate capacities and read-only flags.
   - Verify File Explorer folder tree, virtualized table sorting/multi-select, and Details Inspector.
7. **Clean Shutdown & Restart**
   - Quit (`Cmd+Q` or File → Exit), relaunch `./target/release/diskpilot`, and verify theme, sidebar width, inspector visibility, and scan history persist.

---

## 5. Isolated Filesystem Test Plan *(NOT YET EXECUTED)*

> **Safety Rule**: Only operate inside a disposable directory under `/tmp` (e.g. `/tmp/diskpilot_macos_test`). Never target `~/Documents`, `~/Desktop`, or system directories.

### Setup Script (Disposable Test Fixture)

Run in Terminal before testing:

```bash
export DP_TEST_ROOT="/tmp/diskpilot_macos_test"
export DP_QUARANTINE="/tmp/diskpilot_macos_quarantine"
rm -rf "$DP_TEST_ROOT" "$DP_QUARANTINE"
mkdir -p "$DP_TEST_ROOT/nested/deep" "$DP_TEST_ROOT/empty_dir" "$DP_QUARANTINE"

printf "alpha duplicate content\n" > "$DP_TEST_ROOT/dup_a.txt"
printf "alpha duplicate content\n" > "$DP_TEST_ROOT/nested/dup_b.txt"
printf "unique file content\n"     > "$DP_TEST_ROOT/nested/deep/unique.log"
printf "readonly data\n"           > "$DP_TEST_ROOT/readonly.txt"
chmod 444 "$DP_TEST_ROOT/readonly.txt"

ln -s "$DP_TEST_ROOT/nested/deep/unique.log" "$DP_TEST_ROOT/link_to_unique.lnk"
ln -s "$DP_TEST_ROOT/does_not_exist"         "$DP_TEST_ROOT/broken_link.lnk"
```

*(Optional cross-volume setup: create and mount a small temporary read-write `.dmg` at `/Volumes/DiskPilotTestVol` using `hdiutil` to test cross-volume quarantine rejection against `/tmp/diskpilot_macos_quarantine`.)*

### Test Scenarios

| # | Scenario | Setup | Action | Expected Result | Verification Method |
|---|---|---|---|---|---|
| 1 | **Normal, Nested & Empty Dirs** | `$DP_TEST_ROOT` above | Scan `$DP_TEST_ROOT` in Scanner & Treemap | All files indexed; `empty_dir` reported in File Discovery → Empty Directories; tree sizes match `du` without double-counting | Compare Explorer/Treemap sizes against `ls -laR "$DP_TEST_ROOT"` |
| 2 | **Symlinks & Broken Links** | `link_to_unique.lnk`, `broken_link.lnk` | Scan `$DP_TEST_ROOT` and open File Discovery → Broken Links | Symlinks not followed during scan (`unique.log` counted once); `broken_link.lnk` flagged as broken symlink | Check indexed file count and Broken Links tab |
| 3 | **Duplicate Detection (BLAKE3)** | `dup_a.txt`, `dup_b.txt` | Run Duplicate Detection on scan | 1 duplicate group (2 copies, identical BLAKE3 hash); `unique.log` not grouped | Inspect Duplicates screen hash & copy paths |
| 4 | **Read-Only File Handling** | `readonly.txt` (`chmod 444`) | Scan and inspect in Explorer / Cleanup | Indexed read-only; if quarantined on APFS, `renamex_np` moves directory entry cleanly or reports permission error without partial state | Check file location & permissions |
| 5 | **Same-Volume Quarantine** | Set Quarantine root to `$DP_QUARANTINE` | Select `dup_b.txt` in Cleanup Center → Preview → Confirm `Move selected items to Quarantine` | `dup_b.txt` moved atomically via `renamex_np(RENAME_EXCL)` into `$DP_QUARANTINE`; original path absent; Quarantine & History shows `Completed` | `ls -la "$DP_QUARANTINE"` and check original path absent |
| 6 | **Destination Collision** | Create file at exact target path or test restoration conflict | Restore `dup_b.txt` after placing a different file at `$DP_TEST_ROOT/nested/dup_b.txt` | `OriginalPath` restore rejects overwrite (`DestinationCollision` / conflict); existing file untouched; `AutoNonConflicting` restores to renamed path | Verify both files exist with original contents intact |
| 7 | **Normal Restoration** | Quarantined `dup_b.txt`, original path empty | Restore via Quarantine & History → `OriginalPath` | File restored to `$DP_TEST_ROOT/nested/dup_b.txt`; Quarantine status becomes `Restored` | `cat "$DP_TEST_ROOT/nested/dup_b.txt"` |
| 8 | **Cross-Volume Quarantine Rejection** | File on `/Volumes/DiskPilotTestVol`, Quarantine root in `/tmp/...` (APFS root volume) | Preview & attempt Quarantine | Rejected cleanly (`CrossFilesystemQuarantine`); file remains untouched on `/Volumes/DiskPilotTestVol` | Verify file still exists at source |
| 9 | **Finder Reveal (`open -R`)** | `dup_a.txt` in File Explorer | Right-click `dup_a.txt` → `Reveal in File Manager` | Finder opens and selects `dup_a.txt` | Visual check in macOS Finder |
| 10 | **System Trash (`trash`)** | `unique.log` | Select `unique.log` in Cleanup Center → Preview → Confirm `Move selected items to System Trash` | `unique.log` moved to macOS Trash (not DiskPilot Quarantine); Quarantine tab does not mark it DiskPilot-restorable | Check macOS Trash & Quarantine history |

### Cleanup Procedure

After completing all tests:

```bash
chmod 644 "$DP_TEST_ROOT/readonly.txt" 2>/dev/null || true
rm -rf "$DP_TEST_ROOT" "$DP_QUARANTINE"
# If a test DMG was mounted:
# hdiutil detach /Volumes/DiskPilotTestVol
# rm -f /tmp/diskpilot_test_vol.dmg
```

Empty `unique.log` from macOS Trash manually if desired.

---

## 6. macOS-Specific Safety Review (Code Audit)

Based on direct inspection of `src/platform/mod.rs`, `src/app.rs`, and `src/cleanup/`:

1. **`renamex_np` & `RENAME_EXCL`** (`src/platform/mod.rs:588-604`):
   - Calls `libc::renamex_np(src.as_ptr(), dst.as_ptr(), libc::RENAME_EXCL)`.
   - Maps `EEXIST`/`ENOTEMPTY` -> `AlreadyExists`, `ENOENT` -> `NotFound`, `EACCES`/`EPERM` -> `PermissionDenied`, `EXDEV` -> `CrossDevice`, `ENOSYS`/`ENOTSUP`/`EINVAL` -> `Unsupported`.
   - **Assumption / Risk**: On APFS and HFS+, `RENAME_EXCL` is supported atomically by the kernel. On non-APFS network mounts (SMB/NFS) or certain virtual filesystems, `renamex_np(..., RENAME_EXCL)` may return `ENOTSUP`/`EINVAL`, in which case DiskPilot intentionally fails closed (`ExclusiveRenameError::Unsupported`).
2. **APFS Same-Volume Detection** (`src/platform/mod.rs:332-339`):
   - Uses `MetadataExt::dev()` on existing ancestor directories (`existing_ancestor_metadata`).
   - **Note**: On macOS APFS, distinct APFS volumes inside the same APFS container (e.g. `/` vs `/System/Volumes/Data` vs mounted `.dmg` volumes) have distinct `st_dev` IDs, so `dev_a == dev_b` accurately distinguishes APFS volumes, and `renamex_np` enforces `EXDEV` at the kernel level as a second barrier.
3. **Finder Reveal (`open -R`)** (`src/app.rs:1408-1416`):
   - Spawns `open -R <path>` after `validate_reveal_path(path)` (which uses `symlink_metadata`).
   - **Risk**: Requires a logged-in macOS GUI session (Finder); headless SSH sessions without WindowServer will fail to reveal.
4. **System Trash Integration** (`src/platform/mod.rs:198-205`):
   - Uses `trash::delete(path)` (`trash 5.4.2`).
   - **Risk**: On macOS, `trash` uses Finder/AppleEvents or Cocoa `NSFileManager.trashItemAtURL` depending on crate implementation; verify during native test that Trash works without unexpected macOS Automation/TCC permission blocks or fails cleanly with `CleanupError::TrashFailed`.
5. **Permissions & Symlinks**:
   - `fs::symlink_metadata` is used across validation, quarantine, and restore; symlinks are rejected (`ReparsePointRejected` / non-regular file rejection) and never followed.
   - `AppPaths::resolve()` stores macOS logs in `~/Library/Logs/DiskPilot` and app data in `~/Library/Application Support/org.diskpilot.DiskPilot`.
