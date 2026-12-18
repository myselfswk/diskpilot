# DiskPilot Architecture

## High-Level Design

DiskPilot is structured as a modular Rust desktop application with strict separation between:

1. **UI Layer (`src/ui/`, `src/app.rs`)**: `eframe`/`egui` rendering, theme application, navigation, and user command dispatch. Never accesses raw SQL or `rusqlite` types directly.
2. **Application Core (`src/core/`, `src/config.rs`)**: Application state, command/event definitions, error types, and safe JSON configuration persistence.
3. **Domain Layer (`src/domain/`)**: Pure Rust domain entities (`ScanSession`, `FileEntry`, `DuplicateGroup`, `CleanupRecord`, `ApplicationSettings`, `ScanExclusion`) independent of SQLite and UI rendering.
4. **Persistence Layer (`src/db/`)**: Local SQLite connection management, versioned migrations, and typed repositories.
5. **Platform Layer (`src/platform/`)**: OS-specific directory resolution (`directories`) and conditional compilation boundaries for macOS, Windows, and Linux.
6. **Engine Subsystems (`src/scanner/`, `src/analysis/`, `src/duplicates/`, `src/discovery/`, `src/cleanup/`)**: Planned for Phases 3–5.
7. **Diagnostics (`src/utils/`)**: Process-wide `tracing` initialization with `RUST_LOG` filtering and resilient optional file logging.

## Data Flow

```
User Interaction (ui)
  └─> AppCommand
        └─> DiskPilotApp::handle_command (app.rs)
              ├─> AppState / AppConfig (core, config)
              ├─> Typed Repositories (db::repositories)
              └─> [Planned] Background Tokio/Rayon workers (scanner, duplicates, cleanup)
                    └─> Progress / Result Events ─> AppState ─> UI Repaint
```

## Domain Model Relationships

- `ScanSession` (`1`) ──< `FileEntry` (`N`): Each indexed file or directory belongs to a scan session.
- `ScanSession` (`1`) ──< `DuplicateGroup` (`N`): Exact duplicate groups are scoped to a scan session.
- `DuplicateGroup` (`M`) ──< `FileEntry` (`N`): Joined through `duplicate_group_members`.
- `FileEntry` (`0..1`) ──< `CleanupRecord` (`N`): Cleanup and restoration records optionally reference a `FileEntry`, but retain `original_path` and metadata independently so history survives scan pruning.
- `ApplicationSettings`: Singleton persisted preferences (`id = 1`) with conservative defaults (`follow_symlinks = false`, `default_cleanup_mode = move_to_trash`).
- `ScanExclusion`: Independent user-defined `exact_path` and `pattern` rules.

## SQLite Database & Migration Strategy

- **Location**: Stored in `AppPaths::database_file()` (`diskpilot.db` inside the OS-specific local data directory), never inside the repository.
- **Pragmas**:
  - `PRAGMA foreign_keys = ON` for referential integrity.
  - `PRAGMA journal_mode = WAL` and `PRAGMA synchronous = NORMAL` for crash-safe, responsive reads/writes.
  - `busy_timeout = 5000ms`.
- **Single-Connection Strategy**: Because DiskPilot is a single-user desktop utility, `Database` wraps a single managed `rusqlite::Connection` rather than a connection pool. When background workers are added in Phase 3+, writes will be serialized through a single database actor or mutex-guarded connection with batched transactions.
- **Versioned Migrations (`src/db/migrations.rs`)**:
  - Tracked in `schema_migrations (version, name, applied_at)`.
  - Versions 1–6 create `scan_sessions`, `file_entries`, `duplicate_groups` + `duplicate_group_members`, `cleanup_records`, `app_settings`, and `scan_exclusions`.
  - Each migration executes inside a transaction and is idempotent across restarts. Existing databases are never dropped or silently replaced on error.

## Repository Responsibilities (`src/db/repositories/`)

- `scans`: Create, retrieve, list recent scans, update status/statistics, and delete only terminal-state scans.
- `files`: Transactional batch inserts with prepared statements, paginated scan queries, path/extension lookups, counting, and explicit retention pruning.
- `duplicates`: Transactional insertion of `DuplicateGroup` and `duplicate_group_members`, retrieval, and paginated listing.
- `cleanup`: Create cleanup records, update lifecycle status (`pending` -> `previewed` -> `completed` / `failed` -> `restored`), list history, and query recoverable records.
- `settings`: Save/load singleton `ApplicationSettings` and explicit `restore_defaults`.
- `exclusions`: CRUD for `ScanExclusion` rules with `(exclusion_type, value)` uniqueness enforcement.

## Persistence Lifecycle & Data Retention

- On startup (`src/main.rs`), `Database::open` opens/creates `diskpilot.db`, applies pending migrations, and loads `ApplicationSettings` (persisting defaults on first run).
- If database initialization fails, the existing file is preserved untouched, the error is logged, and the UI displays a diagnostic banner without crashing.
- **Retention**: Deleting a terminal `ScanSession` or calling `files::delete_by_scan` prunes indexed `file_entries` (`ON DELETE CASCADE`), while `cleanup_records.file_entry_id` uses `ON DELETE SET NULL` so cleanup and restoration audit history is preserved.

## Scanner Architecture (Phase 3)

Implemented under `src/scanner/` and kept completely independent of `egui`:

- **`options.rs` (`ScanOptions`)**: Typed scan configuration with conservative defaults (`follow_symlinks = false`, `include_hidden = false`, bounded `batch_size = 250`, `channel_capacity = 8`).
- **`walker.rs`**: Incremental `walkdir` traversal honoring `max_depth`, `follow_symlinks`, `excluded_paths`, `excluded_patterns`, and `include_hidden` without loading entire trees into memory.
- **`metadata.rs`**: Extracts `FileEntry` metadata via `symlink_metadata` (when `follow_symlinks = false`) without reading file contents, hashing, or aggregating directory sizes. Handles non-UTF-8 paths via `PathBuf`/`to_string_lossy()` and treats timestamps as optional.
- **`cancellation.rs` (`CancellationToken`)**: `Arc<AtomicBool>` checked during traversal, batching, and before SQLite writes.
- **`progress.rs` (`ProgressReporter`, `ScanProgress`)**: Thread-safe real-time counters (files, directories, bytes, recoverable errors, elapsed time, current directory) without fabricated percentages.
- **`worker.rs` (`run_scan_blocking`)**: Bounded producer-consumer pipeline (`walkdir` on `tokio::task::spawn_blocking` -> bounded `tokio::sync::mpsc::channel` -> batched SQLite transactions via `files::insert_batch` and `scans::update_stats`). Cancelled scans persist as `ScanStatus::Cancelled` with partial results preserved.
- **`errors.rs` (`ScanError`)**: Distinguishes recoverable entry-level errors (`PermissionDenied`, `NotFound`, `Io`, `Traversal`) from fatal `InvalidOptions` / `Persistence` errors.

## Volume Detection & Platform Limitations

- `HostPlatform::list_volumes()` in `src/platform/mod.rs` uses `sysinfo::Disks` (`disk` feature only) to query native OS APIs on macOS, Windows, and Linux without spawning localized CLI commands or requiring administrator privileges.
- **Limitations**: Hardware volume UUIDs are not universally exposed by `sysinfo::Disks`, so `VolumeDescriptor::id` uses the mount point path. Read-only/removable flags and capacity values are reported when provided by the OS and marked `Unavailable` otherwise.

## Filesystem Safety Architecture

- `follow_symlinks` defaults to `false` in both `ExclusionConfig` and `ApplicationSettings`.
- `ApplicationSettings::validate` rejects `PermanentDelete` as the default cleanup mode.
- Malformed JSON configuration files and failing SQLite databases are never silently overwritten.
