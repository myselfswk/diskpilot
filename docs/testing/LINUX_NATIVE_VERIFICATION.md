# DiskPilot — Native Linux Verification Guide

> **Status: NOT YET EXECUTED**
> This document prepares native Linux runtime verification. GitHub Actions (`ubuntu-latest`) has verified compilation, Clippy, and headless unit/integration tests for `x86_64-unknown-linux-gnu`, but **no interactive Linux desktop GUI, Wayland/X11, `renameat2(RENAME_NOREPLACE)`, `xdg-open`, or FreeDesktop Trash runtime tests have been executed yet.**

---

## 1. Repository Baseline

- **Repository**: `https://github.com/myselfswk/diskpilot`
- **Branch**: `build-stagging`
- **Baseline Commit**: `2d7ab02432d4043d8257c0a8c48f0afdfb9f2dc3` (or newer approved commit)

```bash
git clone https://github.com/myselfswk/diskpilot.git
cd diskpilot
git checkout build-stagging
git rev-parse HEAD
git status --short --branch
```

---

## 2. Supported Distributions & Architectures

| Target / Distribution | Evidence | Status |
|---|---|---|
| Ubuntu (`ubuntu-latest`, `x86_64-unknown-linux-gnu`) | CI compilation, Clippy, and headless tests pass | **CI-compiled/tested; runtime GUI NOT YET EXECUTED** |
| Debian / Ubuntu derivatives (`x86_64`) | Shares `apt` system package set with CI | **Not yet verified** |
| Fedora / RHEL-family (`x86_64`) | Platform APIs (`renameat2`, XDG, GTK3) are standard Linux | **Not yet compiled or runtime-tested** |
| Arch Linux (`x86_64`) | Standard Linux APIs | **Not yet compiled or runtime-tested** |
| Linux `aarch64` (`aarch64-unknown-linux-gnu`) | Not in `ci.yml` or `release.yml` matrix | **Not yet supported/tested** |

---

## 3. Required System Packages & Rust Toolchain

### Rust Toolchain
- Stable Rust toolchain supporting **Rust 2024 edition** (`rustup` recommended; CI verified on `rustc 1.100.1`), with `rustfmt` and `clippy` components.

### System Build Dependencies

**Ubuntu / Debian:**
```bash
sudo apt-get update && sudo apt-get install -y --no-install-recommends \
  build-essential pkg-config \
  libxkbcommon-dev libgtk-3-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libssl-dev
```

**Fedora:**
```bash
sudo dnf install -y \
  gcc pkgconf-pkg-config \
  libxkbcommon-devel gtk3-devel libxcb-devel openssl-devel
```

**Arch Linux:**
```bash
sudo pacman -S --needed \
  base-devel pkgconf libxkbcommon gtk3 libxcb openssl
```

### Runtime Dependencies (Desktop Session)
- Graphical display server (**Wayland** or **X11**) with Vulkan or OpenGL/EGL (`wgpu` via `eframe 0.38.1`).
- GTK3 runtime (`rfd 0.18.0` native folder picker) or `xdg-desktop-portal`.
- `xdg-utils` (`xdg-open`, used by `open::that_detached` for Reveal in File Manager).
- FreeDesktop Trash-compliant desktop environment / `~/.local/share/Trash` support (`trash 5.4.2`).

---

## 4. Non-Destructive Verification Script

Validate syntax and run the non-destructive build/test suite:

```bash
bash -n scripts/linux-verify.sh
chmod +x scripts/linux-verify.sh
./scripts/linux-verify.sh
```

Record `EXIT_CODE[fmt]`, `EXIT_CODE[check]`, `EXIT_CODE[clippy]`, `EXIT_CODE[test]`, and `EXIT_CODE[release_build]`.

---

## 5. Manual GUI, Wayland & X11 Verification *(NOT YET EXECUTED)*

Launch from a terminal inside a graphical desktop session:

```bash
./target/release/diskpilot
```

Verify:
1. **Launch & Data Paths**:
   - Window opens cleanly without `wgpu` surface panic.
   - Verify XDG directories (`~/.local/share/diskpilot/`, `~/.config/diskpilot/`, logs in `~/.local/share/diskpilot/logs/`).
2. **Wayland vs X11**:
   - Test under native Wayland (`WAYLAND_DISPLAY` set) and X11/XWayland (`DISPLAY` set, e.g. `WAYLAND_DISPLAY="" ./target/release/diskpilot`).
   - Verify HiDPI fractional scaling, native folder picker (`rfd`), clipboard copy (`Copy Path` / `Copy Filename`), and `Reveal in File Manager` (`open::that_detached`).
3. **Headless Behavior**:
   - Running `./target/release/diskpilot` over SSH without `DISPLAY`/`WAYLAND_DISPLAY` should fail cleanly with a clear error rather than hanging.
4. **Shortcuts, Themes & Layout**:
   - Test `Ctrl+K`, `Ctrl+1..9`, `Ctrl+F`, `Ctrl+B`, `Ctrl+O`, `Ctrl+T`, `Alt+Left/Right`, `Backspace`, `F5`, `Esc`.
   - Verify `1440x900`, `1280x800`, `1024x768`, and `900x620` window sizes in Dark, Light, and System themes.

---

## 6. Isolated Filesystem Test Plan *(NOT YET EXECUTED)*

> **Safety Rule**: Only test inside a disposable directory (e.g. `/tmp/diskpilot_linux_test` or `$HOME/.cache/diskpilot_linux_test` if `/tmp` is `tmpfs` on a different device than `$HOME`). Never target personal documents or system directories.

### Setup (Same-Filesystem Fixture)

Note: On many Linux distros `/tmp` is `tmpfs` (`st_dev` != `/home`). To test same-filesystem quarantine AND cross-filesystem rejection cleanly:
- Put the **same-filesystem** fixture and quarantine dir under `/tmp/diskpilot_linux_test` (both on `tmpfs`, or both under `$HOME/diskpilot_linux_test_disposable` on `ext4`/`btrfs`/`xfs`).
- Put a **cross-filesystem** file on a different mount (e.g. `/tmp` vs `$HOME`, or a separate loopback mount) to verify `CrossFilesystemQuarantine` rejection.

```bash
export DP_TEST_ROOT="/tmp/diskpilot_linux_test"
export DP_QUARANTINE="/tmp/diskpilot_linux_quarantine"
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

### Scenarios to Verify

1. **File & Directory Scanning**: Verify nested sizes match `du -sb`, `empty_dir` is detected, and no double-counting occurs.
2. **Symlinks & Broken Symlinks**: Confirm `link_to_unique.lnk` is not followed and `broken_link.lnk` appears under Broken Links.
3. **Duplicate Detection (BLAKE3)**: Confirm `dup_a.txt` and `dup_b.txt` form 1 group and `unique.log` is excluded.
4. **Read-Only File (`chmod 444`) & Ownership Edge Cases**: Verify read-only file is scanned; test quarantine behavior when parent directory is writable vs non-writable (`chmod 555` parent -> `PermissionDenied` without partial state).
5. **Same-Filesystem Quarantine (`renameat2` + `RENAME_NOREPLACE`)**: Quarantine `dup_b.txt` to `$DP_QUARANTINE`; confirm atomic move and `Completed` journal status. Test on `ext4`, `Btrfs`, or `XFS` if available (note: Btrfs subvolumes have distinct `st_dev` and trigger `CrossFilesystemQuarantine` / `EXDEV` safely).
6. **Destination Collision**: Place an unrelated file at `$DP_TEST_ROOT/nested/dup_b.txt`, attempt `OriginalPath` restore -> must reject without overwriting; `AutoNonConflicting` must restore to a new name.
7. **Normal Restoration**: Restore `dup_b.txt` to empty original path -> status becomes `Restored`.
8. **Cross-Filesystem Quarantine Rejection**: Attempt to quarantine a file from `$HOME` into `/tmp` (different `st_dev` when `/tmp` is `tmpfs`) -> must fail with `CrossFilesystemQuarantine` without copy-and-delete.
9. **Reveal in File Manager (`open::that_detached`)**: Right-click `dup_a.txt` -> `Reveal in File Manager` -> confirm file manager opens containing directory.
10. **System Trash (`trash`)**: Move `unique.log` to System Trash -> confirm it moves to FreeDesktop Trash (`~/.local/share/Trash/files/` or mount `.Trash-$UID`) and is not marked DiskPilot-restorable.

### Cleanup Procedure

```bash
chmod 644 "$DP_TEST_ROOT/readonly.txt" 2>/dev/null || true
rm -rf "$DP_TEST_ROOT" "$DP_QUARANTINE"
```

---

## 7. Linux-Specific Safety & Failure Reporting Notes
- `exclusive_rename_linux` (`src/platform/mod.rs:607-632`) invokes `libc::syscall(libc::SYS_renameat2, libc::AT_FDCWD, src, libc::AT_FDCWD, dst, libc::RENAME_NOREPLACE)`.
- Filesystems lacking `RENAME_NOREPLACE` support (older kernels < 3.15 or certain FUSE/network mounts) return `ENOSYS`/`ENOTSUP`/`EINVAL`, which maps to `ExclusiveRenameError::Unsupported` (fail-closed, never falling back to `rename(2)`).
- Collect terminal stdout/stderr, `EXIT_CODE[...]` output from `./scripts/linux-verify.sh`, distro/kernel (`uname -a`), filesystem type (`df -T`), and `~/.local/share/diskpilot/logs/` when reporting results.
