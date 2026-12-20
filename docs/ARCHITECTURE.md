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

## Phase 4: Analysis, Duplicate Detection & File Discovery

All Phase 4 subsystems are strictly read-only and never modify, rename, move, or delete files.

### Storage Analysis & Treemap (`src/analysis/`)
- **Directory Size Aggregation (`directory_sizes.rs`)**: Performs a single bottom-up pass ordered by path depth over indexed `FileEntry` records, distinguishing `direct_bytes`/`direct_files` from `recursive_bytes`/`recursive_files` using integer-only `u64` arithmetic. Marks `is_complete = false` if the scan did not complete cleanly.
- **Storage Statistics (`statistics.rs`) & File Types (`file_types.rs`)**: Computes total indexed bytes (explicitly distinct from physical volume capacity), integer average file size, largest files/directories, hidden-file stats, empty-directory counts, and conservative extension-based `FileCategory` distributions.
- **Treemap Data Model (`treemap.rs`)**: Uses an arena-backed `Vec<TreemapNode>` (`TreemapTree`) to avoid recursive cloning, orders children deterministically (`total_bytes DESC, name ASC`), excludes zero-size nodes from visual area layout (`visual_children` / `layout_children`), and preserves exact underlying byte sizes.

### Duplicate Detection Engine (`src/duplicates/`)
- **Candidate Filtering (`candidate_filter.rs`)**: Filters `RegularFile` entries by minimum size, hidden flag, and optional scope prefix, grouping by `size_bytes` and discarding unique sizes before hashing.
- **Streaming BLAKE3 & Bounded Parallelism (`hashing.rs`, `mod.rs`)**: Uses a bounded `rayon::ThreadPoolBuilder` (`max_concurrency` clamped `1..=64`) and streams files in 64 KiB chunks with `blake3::Hasher`, checking `CancellationToken` between chunks.
- **Metadata Verification & Hash Caching (`verification.rs`, `hash_cache` table)**: Captures `FileSnapshot` (`size_bytes`, `modified_at`, and platform `file_identity` such as Unix `dev:ino`) before and after hashing. Files that change during hashing are flagged in `revalidation_required` and excluded from duplicate groups. On platforms where stable Rust cannot establish a unique file identity (e.g., Windows), `is_cache_valid` enforces conservative revalidation instead of trusting path + mtime alone.
- **Grouping (`grouping.rs`)**: Groups verified `(file_size, content_hash)` pairs with `copies >= 2`, computes theoretical reclaimable bytes `(N - 1) * S`, and persists hashes (`file_entries.content_hash`, `hash_cache`) and `duplicate_groups` / `duplicate_group_members` in SQLite transactions (Migration v7).
- **Progress & Cancellation (`progress.rs`)**: Exposes real-time counters (files evaluated, candidates, files hashed, cache hits, groups found, bytes processed, elapsed time, errors) without fabricated percentages.

### File Discovery Engine (`src/discovery/`)
- **Large Files (`large_files.rs`)**: Configurable byte threshold with extension/directory filters, deterministic sorting, and offset/limit pagination.
- **Old Files (`old_files.rs`)**: Evaluates UTC `modified_at` age against configurable thresholds (30/90/180/365d presets or custom); files with missing timestamps are excluded and counted separately rather than assumed old.
- **Temporary Files (`temporary_files.rs`)**: Conservative classification (`Strong`, `Possible`, `UserDefined`) with explicit reasoning while skipping protected OS system directories.
- **Empty Directories (`empty_directories.rs`)**: Identifies directories with zero direct files and zero child directories, annotated with scan completeness.
- **Broken Symbolic Links (`broken_links.rs`)**: Inspects indexed symlinks via `fs::read_link` + single-step `fs::metadata` without recursive traversal, distinguishing missing targets from permission-denied or loop errors.

## Phase 5: Safe Cleanup, Quarantine & Restoration (`src/cleanup/`)

- **Live Validation & Dry-Run Preview (`validation.rs`, `preview.rs`)**: Inspects live `fs::symlink_metadata` before preview and again immediately before execution. Rejects symbolic links, directories, missing files, and files whose size or `modified_at` changed since indexing.
- **Same-Filesystem Quarantine (`quarantine.rs`, `quarantine_roots` table)**: Requires a user-approved quarantine directory on the same filesystem/volume as the source file (`same_filesystem` via Unix `dev()` or Windows volume/mount-point matching). Uses atomic `fs::rename` with unique `<operation_id>_<filename>` names, zero-overwrite checks, and post-move verification. Cross-filesystem quarantine is explicitly rejected without copy-and-delete fallback.
- **OS Trash (`trash.rs`, `HostPlatform::move_to_trash`)**: Integrates `trash::delete` for explicitly selected files, never silently falls back to permanent deletion, and clearly distinguishes OS-managed trash from DiskPilot-managed quarantine.
- **Operation Journal & Crash Recovery (`journal.rs`, `recovery.rs`, Migration v8)**: Persists `Validating` → `Executing` → `Completed`/`Failed` (and `Restoring` → `Restored`) in `cleanup_records`. On startup (`main.rs`), `recover_interrupted_operations` idempotently reconciles intermediate states by inspecting original and quarantine paths without deleting or overwriting anything.
- **Restoration (`restore.rs`)**: Revalidates quarantined files, checks parent directory accessibility and same-filesystem constraints, prevents overwrites, and offers `OriginalPath`, `AutoNonConflicting` (`stem (restored N).ext`), and `CustomPath` modes.
- **Deferred**: Permanent deletion is intentionally deferred and disabled in Phase 5.

## Phase 6: Desktop UI Architecture (`src/ui/`, `src/app.rs`)

- **Shell Layout**: Desktop menu bar (`File`, `View`, `Scan`, `Tools`, `Help`), screen-aware contextual toolbar (with responsive `More` overflow menu at narrow widths and interactive Explorer breadcrumbs), resizable/collapsible navigation pane, shared right-hand Details Inspector (`Panel::right`, hidden by default until toggled), command palette (`Ctrl+K`), and bottom status bar.
- **Three-Pane File Explorer (`src/ui/explorer_view.rs`)**:
  - **Left Pane (Folder Tree)**: Uses a cached `ExplorerTreeIndex` built once per scan with lazy node expansion (`explorer_tree_expanded`), folder name filtering, vector icons (`src/ui/icons.rs`), recursive directory sizes from `AnalysisReport`, and a resizable vertical splitter (`explorer_tree_width` persisted in `WorkspaceConfig`).
  - **Center Pane (Virtualized File Table)**: Uses `ScrollArea::show_rows` to render only visible rows, supports bidirectional sorting (`Name`, `Type`, `Size`, `Modified`, `Created`, `Location`), single/Ctrl/Shift multi-selection, keyboard navigation (`Up`/`Down`/`Enter`/`Escape`), scoped search (`Folder` vs `Scan`), and safe context menus (`Open Folder`, `Copy Path`, `Copy Filename`, `Reveal in File Manager` validated via `symlink_metadata`, `Inspect Details`, and `Review in Cleanup`).
  - **Right Pane (Details Inspector)**: Displays indexed metadata for single files (including BLAKE3 hash status), directories (`direct_bytes`/`recursive_bytes`, file/folder counts, completeness), multi-selection summaries, selected OS volumes (`NavSection::Disks`), and selected treemap nodes (`NavSection::DiskAnalyzer`) without reading file contents.
- **Disks & Volumes (`src/ui/disks_view.rs`)**: Renders OS-reported physical storage in a structured desktop table at `>= 660.0` logical px (or compact cards when narrower), with volume detection error states (`volume_error`), an aggregate capacity strip, contextual actions (`SelectVolume`, `OpenVolumeInScanner`, `ScanVolume`, `OpenVolumeInExplorer`), and accurate scan-association matching (`find_volume_scan`).
- **Scanner & Treemap (`src/ui/dashboard.rs`, `src/ui/analysis_view.rs`)**: Provides a compact scan setup strip wired directly to `ScanOptions::from_app_state` (`max_depth`, `include_hidden`, exclusion rule count, symlink indicator), an indeterminate `ProgressBar` during active scans (never fabricating completion percentages), persisted scan history with `Inspect`/`Explorer` actions, a breadcrumb-navigable nested treemap (`treemap_breadcrumbs`, click to inspect, double-click folder to drill in), inline proportional category/extension distributions, and largest-directory/largest-file summaries.
- **Duplicates (`src/ui/duplicates_view.rs`)**: Presents real BLAKE3 duplicate groups with an aggregate summary strip (`compute_duplicate_summary`: groups, duplicate files, occupied bytes, theoretical reclaimable bytes `(N - 1) × size`), indeterminate progress while hashing, text/category filtering and sorting (`ReclaimableDesc`, `FileSizeDesc`, `CopiesDesc`, `NameAsc`, `LocationAsc`), expandable copy details without labeling any file as an "original", and safe actions (`Copy`, `Reveal`, `Review`).
- **File Discovery (`src/ui/discovery_view.rs`)**: Organizes `Large Files`, `Old Files`, `Temporary Files`, `Empty Directories`, and `Broken Links` into summary tabs showing real counts and supported byte totals (`compute_discovery_summary`), threshold/extension/search/sort controls, incomplete-scan warnings, missing-timestamp notes, temporary classification confidence badges, and broken-link status distinctions.
- **Cleanup Center & Quarantine (`src/ui/cleanup_view.rs`)**: Provides category-filtered candidate review (`compute_cleanup_selection_summary`), preserves Explorer-queued items during preview generation, requires an explicit confirmation checkbox alongside explicit action labels (`Move selected items to Quarantine` / `Move selected items to System Trash`) on live-validated previews, and renders Quarantine & History (`compute_quarantine_overview`) with live destination conflict checks (`OriginalPath`, `AutoNonConflicting`, `Choose Alternative`) and chronological operation filtering.
- **Settings (`src/ui/settings_view.rs`)**: Responsive split/compact preferences workspace covering Appearance & Workspace panels, Scanning & Exclusions, validated Analysis & Duplicate thresholds, copyable Storage/DB/Quarantine paths, and offline-first About & Diagnostics.
- **Dashboard (`src/ui/dashboard.rs`)**: Acts as the central overview combining OS-reported physical storage (`compute_dashboard_storage`), active/selected scan session overview, dataset-attributed Analysis & Discovery highlights (matching `selected_scan_id` so unrelated scans are never mixed), chronological persisted activity (`collect_recent_activity`), and direct quick-navigation actions.
- **Cross-Screen Integration & Stale-Result Guards (`src/app.rs`)**: `SelectScan` clears mismatched `duplicate_report` state, `poll_active_analysis` and `poll_active_duplicate_scan` discard stale worker results if `selected_scan_id` changed while in flight, and `StartDuplicateDetection` reads `config.exclusions.include_hidden` to match Scanner configuration.
- **Zero-Clone Caching**: `AnalysisReport`, `DiscoveryReport`, and `Vec<FileEntry>` are stored in `Arc` inside `AppState`, and filtered/sorted Explorer and Directory tables are cached (`explorer_cached_indices`, `dir_table_cached`) with dirty flags so rendering never clones or re-sorts large collections every frame.
- **Keyboard Shortcuts**: `Ctrl+1..9` switches sections, `Ctrl+F` focuses search, `Ctrl+K` opens Command Palette, `Ctrl+B` toggles Navigation Pane, `Ctrl+T` cycles Theme, `F5` refreshes volumes, `Alt+Left`/`Alt+Right`/`Backspace` navigate Explorer history, and `Esc` closes transient dialogs or clears Explorer selection.
