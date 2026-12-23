# DiskPilot

DiskPilot is a privacy-focused, offline-first, open-source desktop storage management application written entirely in Rust (`eframe`/`egui`).

> **Platform Availability**: DiskPilot currently works on **Windows** and **macOS**. **Linux** support is currently in progress (pending native platform verification).

## Screenshots

### Dashboard Overview (Windows)
![DiskPilot Dashboard](docs/screenshots/dashboard.png)

## Key Capabilities

- **Desktop-Native Workspace**: Menu bar, contextual toolbar, resizable/collapsible navigation pane and Details Inspector, status bar, `Ctrl+K` Command Palette, and persisted Dark / Light / System themes.
- **Disks & Volumes**: Live OS volume detection (`sysinfo`) showing mount points, filesystems, capacity, usage, and read-only/removable flags.
- **Safe Filesystem Scanner & Treemap**: Read-only traversal (`walkdir`) that does not follow symlinks by default, with live progress, cancellation, SQLite-persisted scan sessions, and interactive treemap + directory size aggregation.
- **Three-Pane File Explorer**: Hierarchical folder tree, sortable/filterable file table with multi-selection and context menus, breadcrumb navigation, and contextual Details Inspector.
- **BLAKE3 Duplicate Detection**: Size-based candidate pre-filtering, bounded parallel streaming BLAKE3 hashing (`rayon`), and pre/post-hash metadata verification.
- **File Discovery**: Categorized discovery for Large Files, Old Files, Temporary Files (with classification reasons), Empty Directories, and Broken Symlinks.
- **Safe Cleanup, Quarantine & Restoration**:
  - Explicit preview and confirmation before any file operation.
  - Pre-execution revalidation of file type, size, modification timestamp, and platform file identity.
  - DiskPilot-managed **Quarantine** using atomic same-filesystem, no-overwrite OS rename primitives (`MoveFileExW`, `renamex_np`, `renameat2`), with crash-recovery journaling in SQLite and non-overwriting restoration.
  - Separate **System Trash** integration (`trash` crate) that is never conflated with DiskPilot Quarantine.
  - Cross-volume quarantine moves fail closed rather than falling back to copy-and-delete.

## Privacy & Offline-First Guarantees

- **100% Local**: No telemetry, analytics, cloud services, or outbound network requests.
- **Read-Only by Default**: Scanning, analysis, duplicate detection, and discovery never modify or delete user files.
- **No Unattended Cleanup**: Every quarantine, trash, or restore action requires explicit user selection, preview review, and confirmation.

## Supported Platforms

| Platform | Target | Status |
|---|---|---|
| Windows 10 / 11 (x64) | `x86_64-pc-windows-msvc` | **Working / Natively Verified** |
| macOS (Apple Silicon / Intel) | `aarch64-apple-darwin`, `x86_64-apple-darwin` | **Working / Natively Verified** |
| Linux (x64, X11 / Wayland) | `x86_64-unknown-linux-gnu` | **In Progress** (pending native Linux testing) |

See [docs/PLATFORM_SUPPORT.md](docs/PLATFORM_SUPPORT.md) for platform-specific behavior, filesystem guarantees, and limitations.

## Quick Start (Build from Source)

Prerequisites: Rust stable toolchain (`rustc` / `cargo`, edition 2024).

```bash
cargo build --release --locked
```

Run the application:

```bash
cargo run --release --locked
```

### Build & Run on macOS

On macOS (`Xcode Command Line Tools` + Rust stable toolchain):

```bash
# Build the release binary
cargo build --release --locked

# Run directly
./target/release/diskpilot

# Or build a runnable DiskPilot.app bundle + portable .tar.gz in dist/
chmod +x scripts/package-macos.sh
./scripts/package-macos.sh
open dist/DiskPilot.app
```

> **macOS Verification**: Verified on `macOS 15.8.4` (`x86_64-apple-darwin`) via `scripts/macos-verify.sh` (all 69 tests + Clippy `-D warnings`), `dist/DiskPilot.app` launch, and `~/Library/Application Support/org.diskpilot.DiskPilot/` persistence. See [docs/testing/MACOS_NATIVE_VERIFICATION.md](docs/testing/MACOS_NATIVE_VERIFICATION.md) for the full checklist.

For platform-specific build dependencies and portable archive installation, see [docs/INSTALLATION.md](docs/INSTALLATION.md).

## Keyboard Shortcuts

- `Ctrl+K` — Open Command Palette
- `Ctrl+F` — Focus search (where supported on the active screen)
- `F5` — Refresh current view / volumes
- `Esc` — Close Command Palette or active modal dialog

## Development & Verification

```bash
cargo fmt --check
cargo check --locked
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
```

See [docs/RELEASING.md](docs/RELEASING.md) for release packaging and verification procedures, [SECURITY.md](SECURITY.md) for vulnerability reporting and safety invariants, and [CONTRIBUTING.md](CONTRIBUTING.md) for contribution guidelines.

## Known Limitations (v0.1.0)

- **Cross-volume quarantine**: Moving files to Quarantine requires source and quarantine directory to reside on the same filesystem/volume; cross-volume moves are rejected safely.
- **No permanent deletion**: DiskPilot v0.1.0 intentionally does not perform permanent file deletion (`rm`).
- **Release binaries are unsigned**: Portable release archives are accompanied by `SHA256SUMS.txt` checksums rather than OS-specific Authenticode or Apple notarization signatures.
- **Linux runtime verification**: Automated CI validates compilation, Clippy, and tests on `windows-latest`, `macos-latest`, and `ubuntu-latest`; native runtime verification on v0.1.0 has been performed on Windows and macOS, leaving Linux pending.

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
