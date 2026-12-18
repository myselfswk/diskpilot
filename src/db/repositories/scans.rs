use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, Row, params};
use uuid::Uuid;

use crate::db::connection::Database;
use crate::db::error::{DbError, DbResult, map_sqlite_err};
use crate::db::repositories::{
    from_sql_u64, parse_datetime, parse_enum, parse_opt_datetime, parse_uuid, path_to_str,
    str_to_path, to_sql_i64,
};
use crate::domain::scan::{ScanSession, ScanStatus};

pub fn create(db: &Database, session: &ScanSession) -> DbResult<()> {
    session.validate()?;
    db.conn()
        .execute(
            r#"
            INSERT INTO scan_sessions (
                id, root_path, status, started_at, completed_at,
                files_processed, directories_processed, total_bytes,
                error_count, error_summary
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            "#,
            params![
                session.id.to_string(),
                path_to_str(&session.root_path),
                session.status.as_str(),
                session.started_at.to_rfc3339(),
                session.completed_at.map(|dt| dt.to_rfc3339()),
                to_sql_i64(session.files_processed, "files_processed")?,
                to_sql_i64(session.directories_processed, "directories_processed")?,
                to_sql_i64(session.total_bytes, "total_bytes")?,
                to_sql_i64(session.error_count, "error_count")?,
                session.error_summary.as_deref(),
            ],
        )
        .map_err(map_sqlite_err)?;
    Ok(())
}

pub fn get_by_id(db: &Database, id: Uuid) -> DbResult<Option<ScanSession>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, root_path, status, started_at, completed_at,
                   files_processed, directories_processed, total_bytes,
                   error_count, error_summary
            FROM scan_sessions
            WHERE id = ?1
            "#,
        )
        .map_err(map_sqlite_err)?;

    let row = stmt
        .query_row([id.to_string()], row_to_scan_session)
        .optional()
        .map_err(map_sqlite_err)?;

    row.transpose()
}

pub fn list_recent(db: &Database, limit: usize) -> DbResult<Vec<ScanSession>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, root_path, status, started_at, completed_at,
                   files_processed, directories_processed, total_bytes,
                   error_count, error_summary
            FROM scan_sessions
            ORDER BY started_at DESC
            LIMIT ?1
            "#,
        )
        .map_err(map_sqlite_err)?;

    let rows = stmt
        .query_map([to_sql_i64(limit as u64, "limit")?], row_to_scan_session)
        .map_err(map_sqlite_err)?;

    let mut sessions = Vec::new();
    for item in rows {
        sessions.push(item.map_err(map_sqlite_err)??);
    }
    Ok(sessions)
}

pub fn update_status(
    db: &Database,
    id: Uuid,
    status: ScanStatus,
    completed_at: Option<DateTime<Utc>>,
    error_summary: Option<&str>,
) -> DbResult<()> {
    let affected = db
        .conn()
        .execute(
            r#"
            UPDATE scan_sessions
            SET status = ?2, completed_at = ?3, error_summary = ?4
            WHERE id = ?1
            "#,
            params![
                id.to_string(),
                status.as_str(),
                completed_at.map(|dt| dt.to_rfc3339()),
                error_summary,
            ],
        )
        .map_err(map_sqlite_err)?;

    if affected == 0 {
        return Err(DbError::NotFound {
            entity: "scan_session",
            id: id.to_string(),
        });
    }
    Ok(())
}

pub fn update_stats(
    db: &Database,
    id: Uuid,
    files_processed: u64,
    directories_processed: u64,
    total_bytes: u64,
    error_count: u64,
) -> DbResult<()> {
    let affected = db
        .conn()
        .execute(
            r#"
            UPDATE scan_sessions
            SET files_processed = ?2,
                directories_processed = ?3,
                total_bytes = ?4,
                error_count = ?5
            WHERE id = ?1
            "#,
            params![
                id.to_string(),
                to_sql_i64(files_processed, "files_processed")?,
                to_sql_i64(directories_processed, "directories_processed")?,
                to_sql_i64(total_bytes, "total_bytes")?,
                to_sql_i64(error_count, "error_count")?,
            ],
        )
        .map_err(map_sqlite_err)?;

    if affected == 0 {
        return Err(DbError::NotFound {
            entity: "scan_session",
            id: id.to_string(),
        });
    }
    Ok(())
}

/// Delete a scan session only if it is in a terminal state (`completed`, `cancelled`, `failed`).
pub fn delete_eligible(db: &Database, id: Uuid) -> DbResult<()> {
    let existing = get_by_id(db, id)?.ok_or_else(|| DbError::NotFound {
        entity: "scan_session",
        id: id.to_string(),
    })?;

    if matches!(existing.status, ScanStatus::Pending | ScanStatus::Running) {
        return Err(DbError::ConstraintViolation(
            "cannot delete an active or pending scan session".to_owned(),
        ));
    }

    db.conn()
        .execute("DELETE FROM scan_sessions WHERE id = ?1", [id.to_string()])
        .map_err(map_sqlite_err)?;
    Ok(())
}

fn row_to_scan_session(row: &Row<'_>) -> rusqlite::Result<DbResult<ScanSession>> {
    let id_str: String = row.get(0)?;
    let root_path: String = row.get(1)?;
    let status_str: String = row.get(2)?;
    let started_str: String = row.get(3)?;
    let completed_str: Option<String> = row.get(4)?;
    let files_processed: i64 = row.get(5)?;
    let directories_processed: i64 = row.get(6)?;
    let total_bytes: i64 = row.get(7)?;
    let error_count: i64 = row.get(8)?;
    let error_summary: Option<String> = row.get(9)?;

    Ok((|| {
        Ok(ScanSession {
            id: parse_uuid(&id_str, "scan_sessions.id")?,
            root_path: str_to_path(root_path),
            status: parse_enum(&status_str)?,
            started_at: parse_datetime(&started_str, "scan_sessions.started_at")?,
            completed_at: parse_opt_datetime(completed_str, "scan_sessions.completed_at")?,
            files_processed: from_sql_u64(files_processed, "files_processed")?,
            directories_processed: from_sql_u64(directories_processed, "directories_processed")?,
            total_bytes: from_sql_u64(total_bytes, "total_bytes")?,
            error_count: from_sql_u64(error_count, "error_count")?,
            error_summary,
        })
    })())
}
