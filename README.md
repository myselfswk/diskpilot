# DiskPilot

DiskPilot is a privacy-focused, open-source desktop storage management application written 100% in Rust. It is designed to help users understand, analyze, organize, and safely reclaim disk storage on macOS, Windows, and Linux—completely offline, with zero telemetry.

## Vision

- **Local-first & Offline-first**: All indexing, hashing, and analysis happen locally on your machine. No accounts, no cloud uploads, no network telemetry.
- **Safety-first**: Never permanently delete files automatically, never follow symlinks by default, and always preview before cleanup with OS trash and recoverable quarantine support.
- **Native & Fast**: Built with `eframe`/`egui`, `tokio`, `rayon`, `blake3`, and bundled `rusqlite`.

## Current Development Status

**Phase 3: Safe Filesystem Scanner & Volume Detection (Implemented)**

### Implemented
- **Phase 1**: Modular Rust architecture, OS-specific directories (`directories`), safe JSON config with explicit recovery, `tracing` diagnostics, and functional `eframe`/`egui` desktop shell with live System / Light / Dark themes
- **Phase 2**: Pure Rust domain models (`ScanSession`, `FileEntry`, `DuplicateGroup`, `CleanupRecord`, `ApplicationSettings`, `ScanExclusion`), bundled SQLite (`rusqlite`) with WAL mode, foreign keys, versioned schema migrations (v1–v6), and typed repositories
- **Phase 3**: Cross-platform mounted volume detection (`sysinfo`), bounded/cancellable read-only `walkdir` scanner, metadata collection without following symlinks by default, batched SQLite persistence, and interactive Disk Analyzer UI with folder picker, live progress, cancellation, and scan history

### Planned (Not Yet Implemented)
- **Phase 4**: Directory size analysis, interactive treemap, parallel `blake3` duplicate detection (`rayon`), and file discovery (large, old, temporary, empty directories, broken symlinks)
- **Phase 5**: Dry-run cleanup preview, OS trash (`trash`), recoverable quarantine, and conflict-checked file restoration

## Technology Stack

- **Language**: Rust (Edition 2024, stable toolchain)
- **Desktop UI**: `eframe` / `egui`
- **Async & Parallelism**: `tokio`, `rayon`
- **Filesystem & Hashing**: `walkdir`, `blake3`, `notify`, `directories`, `trash`, `rfd`, `open`, `bytesize`
- **Persistence & Serialization**: `rusqlite` (bundled), `serde`, `serde_json`, `chrono`, `uuid`
- **Diagnostics & Errors**: `tracing`, `tracing-subscriber`, `anyhow`, `thiserror`

## Prerequisites

- Rust stable toolchain (`rustup`, `rustc`, `cargo`)
- On macOS: Xcode Command Line Tools (`xcode-select --install`)
- On Linux: standard C compiler and system libraries required by `eframe`/`winit`/`rfd` (e.g. `libxkbcommon-dev`, `libgtk-3-dev`, `pkg-config`)
- On Windows: MSVC build tools

## Build & Run

```bash
# Clone the repository (once published)
git clone <repository-url>
cd diskpilot

# Check formatting, lints, and tests
cargo fmt --check
cargo check
cargo clippy --all-targets --all-features
cargo test

# Run the desktop application
cargo run
```

To customize log verbosity:

```bash
RUST_LOG=diskpilot=debug,warn cargo run
```

## Contributing

Contributions are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md) and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) before opening a pull request.

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
