use chrono::Utc;
use rusqlite::Connection;

use crate::db::error::{DbError, DbResult};

struct Migration {
    version: u32,
    name: &'static str,
    sql: &'static str,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "create_scan_sessions",
        sql: r#"
            CREATE TABLE scan_sessions (
                id TEXT PRIMARY KEY NOT NULL,
                root_path TEXT NOT NULL,
                status TEXT NOT NULL CHECK (status IN ('pending', 'running', 'completed', 'cancelled', 'failed')),
                started_at TEXT NOT NULL,
                completed_at TEXT,
                files_processed INTEGER NOT NULL DEFAULT 0 CHECK (files_processed >= 0),
                directories_processed INTEGER NOT NULL DEFAULT 0 CHECK (directories_processed >= 0),
                total_bytes INTEGER NOT NULL DEFAULT 0 CHECK (total_bytes >= 0),
                error_count INTEGER NOT NULL DEFAULT 0 CHECK (error_count >= 0),
                error_summary TEXT
            );
            CREATE INDEX idx_scan_sessions_started_at ON scan_sessions(started_at DESC);
            CREATE INDEX idx_scan_sessions_status ON scan_sessions(status);
        "#,
    },
    Migration {
        version: 2,
        name: "create_file_entries",
        sql: r#"
            CREATE TABLE file_entries (
                id TEXT PRIMARY KEY NOT NULL,
                scan_id TEXT NOT NULL REFERENCES scan_sessions(id) ON DELETE CASCADE,
                path TEXT NOT NULL,
                file_name TEXT NOT NULL,
                extension TEXT,
                size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
                entry_type TEXT NOT NULL CHECK (entry_type IN ('regular_file', 'directory', 'symbolic_link', 'other')),
                created_at TEXT,
                modified_at TEXT,
                accessed_at TEXT,
                content_hash TEXT,
                is_hidden INTEGER NOT NULL CHECK (is_hidden IN (0, 1)),
                is_symlink INTEGER NOT NULL CHECK (is_symlink IN (0, 1)),
                UNIQUE (scan_id, path)
            );
            CREATE INDEX idx_file_entries_scan_id ON file_entries(scan_id);
            CREATE INDEX idx_file_entries_path ON file_entries(path);
            CREATE INDEX idx_file_entries_extension ON file_entries(extension);
            CREATE INDEX idx_file_entries_size_bytes ON file_entries(size_bytes DESC);
        "#,
    },
    Migration {
        version: 3,
        name: "create_duplicate_groups",
        sql: r#"
            CREATE TABLE duplicate_groups (
                id TEXT PRIMARY KEY NOT NULL,
                scan_id TEXT NOT NULL REFERENCES scan_sessions(id) ON DELETE CASCADE,
                algorithm TEXT NOT NULL CHECK (algorithm IN ('blake3')),
                content_hash TEXT NOT NULL,
                file_size INTEGER NOT NULL CHECK (file_size >= 0),
                detected_at TEXT NOT NULL,
                status TEXT NOT NULL CHECK (status IN ('detected', 'reviewed', 'resolved', 'ignored')),
                UNIQUE (scan_id, algorithm, content_hash, file_size)
            );
            CREATE INDEX idx_duplicate_groups_scan_id ON duplicate_groups(scan_id);

            CREATE TABLE duplicate_group_members (
                group_id TEXT NOT NULL REFERENCES duplicate_groups(id) ON DELETE CASCADE,
                file_entry_id TEXT NOT NULL REFERENCES file_entries(id) ON DELETE CASCADE,
                PRIMARY KEY (group_id, file_entry_id)
            );
            CREATE INDEX idx_duplicate_group_members_file_entry_id ON duplicate_group_members(file_entry_id);
        "#,
    },
    Migration {
        version: 4,
        name: "create_cleanup_records",
        sql: r#"
            CREATE TABLE cleanup_records (
                id TEXT PRIMARY KEY NOT NULL,
                file_entry_id TEXT REFERENCES file_entries(id) ON DELETE SET NULL,
                original_path TEXT NOT NULL,
                destination_path TEXT,
                size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
                operation_type TEXT NOT NULL CHECK (operation_type IN ('move_to_quarantine', 'move_to_trash', 'permanent_delete')),
                status TEXT NOT NULL CHECK (status IN ('pending', 'previewed', 'completed', 'failed', 'restored')),
                created_at TEXT NOT NULL,
                completed_at TEXT,
                error_message TEXT
            );
            CREATE INDEX idx_cleanup_records_status ON cleanup_records(status);
            CREATE INDEX idx_cleanup_records_created_at ON cleanup_records(created_at DESC);
        "#,
    },
    Migration {
        version: 5,
        name: "create_app_settings",
        sql: r#"
            CREATE TABLE app_settings (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                theme TEXT NOT NULL CHECK (theme IN ('system', 'light', 'dark')),
                max_scan_concurrency INTEGER NOT NULL CHECK (max_scan_concurrency >= 1 AND max_scan_concurrency <= 64),
                include_hidden INTEGER NOT NULL CHECK (include_hidden IN (0, 1)),
                follow_symlinks INTEGER NOT NULL CHECK (follow_symlinks IN (0, 1)),
                default_cleanup_mode TEXT NOT NULL CHECK (default_cleanup_mode IN ('move_to_quarantine', 'move_to_trash')),
                enable_file_logging INTEGER NOT NULL CHECK (enable_file_logging IN (0, 1)),
                scan_history_retention_days INTEGER NOT NULL CHECK (scan_history_retention_days >= 1),
                updated_at TEXT NOT NULL
            );
        "#,
    },
    Migration {
        version: 6,
        name: "create_scan_exclusions",
        sql: r#"
            CREATE TABLE scan_exclusions (
                id TEXT PRIMARY KEY NOT NULL,
                value TEXT NOT NULL,
                exclusion_type TEXT NOT NULL CHECK (exclusion_type IN ('exact_path', 'pattern')),
                enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
                created_at TEXT NOT NULL,
                description TEXT,
                UNIQUE (exclusion_type, value)
            );
            CREATE INDEX idx_scan_exclusions_enabled ON scan_exclusions(enabled);
        "#,
    },
    Migration {
        version: 7,
        name: "create_hash_cache_and_analysis_indexes",
        sql: r#"
            CREATE TABLE hash_cache (
                path TEXT NOT NULL,
                algorithm TEXT NOT NULL CHECK (algorithm IN ('blake3')),
                size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
                modified_at TEXT,
                file_identity TEXT,
                content_hash TEXT NOT NULL,
                cached_at TEXT NOT NULL,
                PRIMARY KEY (path, algorithm)
            );
            CREATE INDEX idx_hash_cache_size_hash ON hash_cache(size_bytes, content_hash);
            CREATE INDEX idx_file_entries_scan_type_size ON file_entries(scan_id, entry_type, size_bytes DESC);
        "#,
    },
    Migration {
        version: 8,
        name: "expand_cleanup_journal_and_quarantine_roots",
        sql: r#"
            CREATE TABLE cleanup_records_v8 (
                id TEXT PRIMARY KEY NOT NULL,
                file_entry_id TEXT REFERENCES file_entries(id) ON DELETE SET NULL,
                original_path TEXT NOT NULL,
                destination_path TEXT,
                size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
                modified_at TEXT,
                file_identity TEXT,
                volume_root TEXT,
                operation_type TEXT NOT NULL CHECK (operation_type IN ('move_to_quarantine', 'move_to_trash', 'permanent_delete')),
                status TEXT NOT NULL CHECK (status IN ('pending', 'previewed', 'validating', 'executing', 'completed', 'failed', 'interrupted', 'restoring', 'restored', 'requires_attention')),
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                completed_at TEXT,
                error_message TEXT,
                recovery_note TEXT
            );

            INSERT INTO cleanup_records_v8 (
                id, file_entry_id, original_path, destination_path, size_bytes,
                modified_at, file_identity, volume_root, operation_type, status,
                created_at, updated_at, completed_at, error_message, recovery_note
            )
            SELECT
                id, file_entry_id, original_path, destination_path, size_bytes,
                NULL, NULL, NULL, operation_type, status,
                created_at, COALESCE(completed_at, created_at), completed_at, error_message, NULL
            FROM cleanup_records;

            DROP TABLE cleanup_records;
            ALTER TABLE cleanup_records_v8 RENAME TO cleanup_records;

            CREATE INDEX idx_cleanup_records_status ON cleanup_records(status);
            CREATE INDEX idx_cleanup_records_created_at ON cleanup_records(created_at DESC);

            CREATE TABLE quarantine_roots (
                volume_root TEXT PRIMARY KEY NOT NULL,
                quarantine_dir TEXT NOT NULL,
                approved_at TEXT NOT NULL
            );
        "#,
    },
    Migration {
        version: 9,
        name: "add_restore_target_path_to_cleanup_records",
        sql: r#"
            ALTER TABLE cleanup_records ADD COLUMN restore_target_path TEXT;
        "#,
    },
];

/// Apply any pending versioned migrations inside transactions.
pub fn run_migrations(conn: &mut Connection) -> DbResult<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY NOT NULL,
            name TEXT NOT NULL,
            applied_at TEXT NOT NULL
        );
        "#,
    )
    .map_err(|err| DbError::Migration {
        version: 0,
        reason: err.to_string(),
    })?;

    let current_version = current_schema_version(conn)?;

    for migration in MIGRATIONS {
        if migration.version <= current_version {
            continue;
        }

        let tx = conn.transaction().map_err(|err| DbError::Migration {
            version: migration.version,
            reason: format!("failed to begin transaction: {err}"),
        })?;

        tx.execute_batch(migration.sql)
            .map_err(|err| DbError::Migration {
                version: migration.version,
                reason: err.to_string(),
            })?;

        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
            rusqlite::params![migration.version, migration.name, now],
        )
        .map_err(|err| DbError::Migration {
            version: migration.version,
            reason: format!("failed to record migration: {err}"),
        })?;

        tx.commit().map_err(|err| DbError::Migration {
            version: migration.version,
            reason: format!("failed to commit transaction: {err}"),
        })?;
    }

    Ok(())
}

/// Return the highest applied schema version, or `0` if none have been applied.
pub fn current_schema_version(conn: &Connection) -> DbResult<u32> {
    let version: Option<u32> = conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
            row.get(0)
        })
        .map_err(|err| DbError::Migration {
            version: 0,
            reason: format!("failed to query schema_migrations: {err}"),
        })?;

    Ok(version.unwrap_or(0))
}

/// Highest migration version defined in code.
pub const LATEST_SCHEMA_VERSION: u32 = 9;
