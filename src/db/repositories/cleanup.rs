use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, Row, params};
use uuid::Uuid;

use crate::db::connection::Database;
use crate::db::error::{DbError, DbResult, map_sqlite_err};
use crate::db::repositories::{
    from_sql_u64, parse_datetime, parse_enum, parse_opt_datetime, parse_uuid, path_to_str,
    str_to_path, to_sql_i64,
};
use crate::domain::cleanup::{CleanupRecord, CleanupStatus};

pub fn create(db: &Database, record: &CleanupRecord) -> DbResult<()> {
    record.validate()?;
    db.conn()
        .execute(
            r#"
            INSERT INTO cleanup_records (
                id, file_entry_id, original_path, destination_path, restore_target_path,
                size_bytes, modified_at, file_identity, volume_root,
                operation_type, status, created_at, updated_at,
                completed_at, error_message, recovery_note
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
            "#,
            params![
                record.id.to_string(),
                record.file_entry_id.map(|id| id.to_string()),
                path_to_str(&record.original_path),
                record.destination_path.as_deref().map(path_to_str),
                record.restore_target_path.as_deref().map(path_to_str),
                to_sql_i64(record.size_bytes, "size_bytes")?,
                record.modified_at.map(|dt| dt.to_rfc3339()),
                record.file_identity.as_deref(),
                record.volume_root.as_deref().map(path_to_str),
                record.operation_type.as_str(),
                record.status.as_str(),
                record.created_at.to_rfc3339(),
                record.updated_at.to_rfc3339(),
                record.completed_at.map(|dt| dt.to_rfc3339()),
                record.error_message.as_deref(),
                record.recovery_note.as_deref(),
            ],
        )
        .map_err(map_sqlite_err)?;
    Ok(())
}

pub fn update_status(
    db: &Database,
    id: Uuid,
    status: CleanupStatus,
    destination_path: Option<&Path>,
    completed_at: Option<DateTime<Utc>>,
    error_message: Option<&str>,
) -> DbResult<()> {
    update_journal(
        db,
        id,
        status,
        destination_path,
        completed_at,
        error_message,
        None,
    )
}

pub fn update_journal(
    db: &Database,
    id: Uuid,
    status: CleanupStatus,
    destination_path: Option<&Path>,
    completed_at: Option<DateTime<Utc>>,
    error_message: Option<&str>,
    recovery_note: Option<&str>,
) -> DbResult<()> {
    let now = Utc::now().to_rfc3339();
    let affected = db
        .conn()
        .execute(
            r#"
            UPDATE cleanup_records
            SET status = ?2,
                destination_path = COALESCE(?3, destination_path),
                updated_at = ?4,
                completed_at = COALESCE(?5, completed_at),
                error_message = ?6,
                recovery_note = COALESCE(?7, recovery_note)
            WHERE id = ?1
            "#,
            params![
                id.to_string(),
                status.as_str(),
                destination_path.map(path_to_str),
                now,
                completed_at.map(|dt| dt.to_rfc3339()),
                error_message,
                recovery_note,
            ],
        )
        .map_err(map_sqlite_err)?;

    if affected == 0 {
        return Err(DbError::NotFound {
            entity: "cleanup_record",
            id: id.to_string(),
        });
    }
    Ok(())
}

/// Persist `restore_target_path` and transition to `Restoring` before moving a quarantined file.
pub fn begin_restoration(db: &Database, id: Uuid, restore_target_path: &Path) -> DbResult<()> {
    let now = Utc::now().to_rfc3339();
    let affected = db
        .conn()
        .execute(
            r#"
            UPDATE cleanup_records
            SET status = ?2,
                restore_target_path = ?3,
                updated_at = ?4,
                error_message = NULL
            WHERE id = ?1
            "#,
            params![
                id.to_string(),
                CleanupStatus::Restoring.as_str(),
                path_to_str(restore_target_path),
                now,
            ],
        )
        .map_err(map_sqlite_err)?;

    if affected == 0 {
        return Err(DbError::NotFound {
            entity: "cleanup_record",
            id: id.to_string(),
        });
    }
    Ok(())
}

pub fn get_by_id(db: &Database, id: Uuid) -> DbResult<Option<CleanupRecord>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, file_entry_id, original_path, destination_path, restore_target_path,
                   size_bytes, modified_at, file_identity, volume_root,
                   operation_type, status, created_at, updated_at,
                   completed_at, error_message, recovery_note
            FROM cleanup_records
            WHERE id = ?1
            "#,
        )
        .map_err(map_sqlite_err)?;

    stmt.query_row([id.to_string()], row_to_cleanup_record)
        .optional()
        .map_err(map_sqlite_err)?
        .transpose()
}

pub fn list_history(db: &Database, limit: usize, offset: usize) -> DbResult<Vec<CleanupRecord>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, file_entry_id, original_path, destination_path, restore_target_path,
                   size_bytes, modified_at, file_identity, volume_root,
                   operation_type, status, created_at, updated_at,
                   completed_at, error_message, recovery_note
            FROM cleanup_records
            ORDER BY created_at DESC
            LIMIT ?1 OFFSET ?2
            "#,
        )
        .map_err(map_sqlite_err)?;

    let rows = stmt
        .query_map(
            params![
                to_sql_i64(limit as u64, "limit")?,
                to_sql_i64(offset as u64, "offset")?,
            ],
            row_to_cleanup_record,
        )
        .map_err(map_sqlite_err)?;

    collect_rows(rows)
}

pub fn list_recoverable(db: &Database, limit: usize) -> DbResult<Vec<CleanupRecord>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, file_entry_id, original_path, destination_path, restore_target_path,
                   size_bytes, modified_at, file_identity, volume_root,
                   operation_type, status, created_at, updated_at,
                   completed_at, error_message, recovery_note
            FROM cleanup_records
            WHERE status = 'completed'
              AND operation_type IN ('move_to_quarantine', 'move_to_trash')
            ORDER BY completed_at DESC, created_at DESC
            LIMIT ?1
            "#,
        )
        .map_err(map_sqlite_err)?;

    let rows = stmt
        .query_map([to_sql_i64(limit as u64, "limit")?], row_to_cleanup_record)
        .map_err(map_sqlite_err)?;

    collect_rows(rows)
}

/// List quarantined items managed by DiskPilot that are eligible for restoration.
pub fn list_quarantined(db: &Database, limit: usize) -> DbResult<Vec<CleanupRecord>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, file_entry_id, original_path, destination_path, restore_target_path,
                   size_bytes, modified_at, file_identity, volume_root,
                   operation_type, status, created_at, updated_at,
                   completed_at, error_message, recovery_note
            FROM cleanup_records
            WHERE status = 'completed'
              AND operation_type = 'move_to_quarantine'
              AND destination_path IS NOT NULL
            ORDER BY completed_at DESC, created_at DESC
            LIMIT ?1
            "#,
        )
        .map_err(map_sqlite_err)?;

    let rows = stmt
        .query_map([to_sql_i64(limit as u64, "limit")?], row_to_cleanup_record)
        .map_err(map_sqlite_err)?;

    collect_rows(rows)
}

/// List records left in intermediate journal states (`validating`, `executing`, `restoring`).
pub fn list_intermediate_for_recovery(db: &Database) -> DbResult<Vec<CleanupRecord>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, file_entry_id, original_path, destination_path, restore_target_path,
                   size_bytes, modified_at, file_identity, volume_root,
                   operation_type, status, created_at, updated_at,
                   completed_at, error_message, recovery_note
            FROM cleanup_records
            WHERE status IN ('validating', 'executing', 'restoring')
            ORDER BY created_at ASC
            "#,
        )
        .map_err(map_sqlite_err)?;

    let rows = stmt
        .query_map([], row_to_cleanup_record)
        .map_err(map_sqlite_err)?;

    collect_rows(rows)
}

/// Save a user-approved quarantine directory for a volume root.
pub fn upsert_quarantine_root(
    db: &Database,
    volume_root: &Path,
    quarantine_dir: &Path,
) -> DbResult<()> {
    let now = Utc::now().to_rfc3339();
    db.conn()
        .execute(
            r#"
            INSERT INTO quarantine_roots (volume_root, quarantine_dir, approved_at)
            VALUES (?1, ?2, ?3)
            ON CONFLICT(volume_root) DO UPDATE SET
                quarantine_dir = excluded.quarantine_dir,
                approved_at = excluded.approved_at
            "#,
            params![path_to_str(volume_root), path_to_str(quarantine_dir), now],
        )
        .map_err(map_sqlite_err)?;
    Ok(())
}

/// Load all user-approved per-volume quarantine directories.
pub fn list_quarantine_roots(db: &Database) -> DbResult<HashMap<PathBuf, PathBuf>> {
    let mut stmt = db
        .conn()
        .prepare_cached("SELECT volume_root, quarantine_dir FROM quarantine_roots")
        .map_err(map_sqlite_err)?;

    let rows = stmt
        .query_map([], |row| {
            let vol: String = row.get(0)?;
            let qdir: String = row.get(1)?;
            Ok((str_to_path(vol), str_to_path(qdir)))
        })
        .map_err(map_sqlite_err)?;

    let mut map = HashMap::new();
    for item in rows {
        let (vol, qdir) = item.map_err(map_sqlite_err)?;
        map.insert(vol, qdir);
    }
    Ok(map)
}

fn collect_rows<'a, I>(rows: I) -> DbResult<Vec<CleanupRecord>>
where
    I: Iterator<Item = rusqlite::Result<DbResult<CleanupRecord>>> + 'a,
{
    let mut records = Vec::new();
    for item in rows {
        records.push(item.map_err(map_sqlite_err)??);
    }
    Ok(records)
}

fn row_to_cleanup_record(row: &Row<'_>) -> rusqlite::Result<DbResult<CleanupRecord>> {
    let id_str: String = row.get(0)?;
    let entry_id_str: Option<String> = row.get(1)?;
    let original_path: String = row.get(2)?;
    let destination_path: Option<String> = row.get(3)?;
    let restore_target_path: Option<String> = row.get(4)?;
    let size_bytes: i64 = row.get(5)?;
    let modified_str: Option<String> = row.get(6)?;
    let file_identity: Option<String> = row.get(7)?;
    let volume_root: Option<String> = row.get(8)?;
    let op_type_str: String = row.get(9)?;
    let status_str: String = row.get(10)?;
    let created_str: String = row.get(11)?;
    let updated_str: String = row.get(12)?;
    let completed_str: Option<String> = row.get(13)?;
    let error_message: Option<String> = row.get(14)?;
    let recovery_note: Option<String> = row.get(15)?;

    Ok((|| {
        Ok(CleanupRecord {
            id: parse_uuid(&id_str, "cleanup_records.id")?,
            file_entry_id: entry_id_str
                .map(|s| parse_uuid(&s, "cleanup_records.file_entry_id"))
                .transpose()?,
            original_path: str_to_path(original_path),
            destination_path: destination_path.map(str_to_path),
            restore_target_path: restore_target_path.map(str_to_path),
            size_bytes: from_sql_u64(size_bytes, "size_bytes")?,
            modified_at: parse_opt_datetime(modified_str, "cleanup_records.modified_at")?,
            file_identity,
            volume_root: volume_root.map(str_to_path),
            operation_type: parse_enum(&op_type_str)?,
            status: parse_enum(&status_str)?,
            created_at: parse_datetime(&created_str, "cleanup_records.created_at")?,
            updated_at: parse_datetime(&updated_str, "cleanup_records.updated_at")?,
            completed_at: parse_opt_datetime(completed_str, "cleanup_records.completed_at")?,
            error_message,
            recovery_note,
        })
    })())
}
