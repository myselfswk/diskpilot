use std::path::Path;

use rusqlite::{OptionalExtension, Row, params};
use uuid::Uuid;

use crate::db::connection::Database;
use crate::db::error::{DbError, DbResult, map_sqlite_err};
use crate::db::repositories::{
    from_sql_u64, parse_enum, parse_opt_datetime, parse_uuid, path_to_str, str_to_path, to_sql_i64,
};
use crate::domain::file_entry::FileEntry;

/// Insert a batch of `FileEntry` records in a single SQLite transaction.
pub fn insert_batch(db: &mut Database, entries: &[FileEntry]) -> DbResult<()> {
    if entries.is_empty() {
        return Ok(());
    }

    for entry in entries {
        entry.validate()?;
    }

    let tx = db
        .conn_mut()
        .transaction()
        .map_err(|err| DbError::Transaction(err.to_string()))?;

    {
        let mut stmt = tx
            .prepare_cached(
                r#"
                INSERT INTO file_entries (
                    id, scan_id, path, file_name, extension, size_bytes,
                    entry_type, created_at, modified_at, accessed_at,
                    content_hash, is_hidden, is_symlink
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                "#,
            )
            .map_err(map_sqlite_err)?;

        for entry in entries {
            stmt.execute(params![
                entry.id.to_string(),
                entry.scan_id.to_string(),
                path_to_str(&entry.path),
                entry.file_name,
                entry.extension.as_deref(),
                to_sql_i64(entry.size_bytes, "size_bytes")?,
                entry.entry_type.as_str(),
                entry.created_at.map(|dt| dt.to_rfc3339()),
                entry.modified_at.map(|dt| dt.to_rfc3339()),
                entry.accessed_at.map(|dt| dt.to_rfc3339()),
                entry.content_hash.as_deref(),
                i64::from(entry.is_hidden),
                i64::from(entry.is_symlink),
            ])
            .map_err(map_sqlite_err)?;
        }
    }

    tx.commit()
        .map_err(|err| DbError::Transaction(err.to_string()))?;
    Ok(())
}

pub fn get_by_id(db: &Database, id: Uuid) -> DbResult<Option<FileEntry>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, scan_id, path, file_name, extension, size_bytes,
                   entry_type, created_at, modified_at, accessed_at,
                   content_hash, is_hidden, is_symlink
            FROM file_entries
            WHERE id = ?1
            "#,
        )
        .map_err(map_sqlite_err)?;

    stmt.query_row([id.to_string()], row_to_file_entry)
        .optional()
        .map_err(map_sqlite_err)?
        .transpose()
}

pub fn list_by_scan(
    db: &Database,
    scan_id: Uuid,
    limit: usize,
    offset: usize,
) -> DbResult<Vec<FileEntry>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, scan_id, path, file_name, extension, size_bytes,
                   entry_type, created_at, modified_at, accessed_at,
                   content_hash, is_hidden, is_symlink
            FROM file_entries
            WHERE scan_id = ?1
            ORDER BY size_bytes DESC, path ASC
            LIMIT ?2 OFFSET ?3
            "#,
        )
        .map_err(map_sqlite_err)?;

    let rows = stmt
        .query_map(
            params![
                scan_id.to_string(),
                to_sql_i64(limit as u64, "limit")?,
                to_sql_i64(offset as u64, "offset")?,
            ],
            row_to_file_entry,
        )
        .map_err(map_sqlite_err)?;

    collect_rows(rows)
}

pub fn find_by_path(db: &Database, scan_id: Uuid, path: &Path) -> DbResult<Option<FileEntry>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, scan_id, path, file_name, extension, size_bytes,
                   entry_type, created_at, modified_at, accessed_at,
                   content_hash, is_hidden, is_symlink
            FROM file_entries
            WHERE scan_id = ?1 AND path = ?2
            "#,
        )
        .map_err(map_sqlite_err)?;

    stmt.query_row(
        params![scan_id.to_string(), path_to_str(path)],
        row_to_file_entry,
    )
    .optional()
    .map_err(map_sqlite_err)?
    .transpose()
}

pub fn find_by_extension(
    db: &Database,
    scan_id: Uuid,
    extension: &str,
    limit: usize,
) -> DbResult<Vec<FileEntry>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, scan_id, path, file_name, extension, size_bytes,
                   entry_type, created_at, modified_at, accessed_at,
                   content_hash, is_hidden, is_symlink
            FROM file_entries
            WHERE scan_id = ?1 AND extension = ?2
            ORDER BY size_bytes DESC
            LIMIT ?3
            "#,
        )
        .map_err(map_sqlite_err)?;

    let rows = stmt
        .query_map(
            params![
                scan_id.to_string(),
                extension,
                to_sql_i64(limit as u64, "limit")?,
            ],
            row_to_file_entry,
        )
        .map_err(map_sqlite_err)?;

    collect_rows(rows)
}

pub fn count_by_scan(db: &Database, scan_id: Uuid) -> DbResult<u64> {
    let count: i64 = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM file_entries WHERE scan_id = ?1",
            [scan_id.to_string()],
            |row| row.get(0),
        )
        .map_err(map_sqlite_err)?;
    from_sql_u64(count, "file_entries.count")
}

/// Explicitly delete indexed file entries for a scan session (retention policy).
pub fn delete_by_scan(db: &Database, scan_id: Uuid) -> DbResult<usize> {
    let affected = db
        .conn()
        .execute(
            "DELETE FROM file_entries WHERE scan_id = ?1",
            [scan_id.to_string()],
        )
        .map_err(map_sqlite_err)?;
    Ok(affected)
}

/// Load all indexed entries for a scan session ordered by path.
pub fn list_all_by_scan(db: &Database, scan_id: Uuid) -> DbResult<Vec<FileEntry>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, scan_id, path, file_name, extension, size_bytes,
                   entry_type, created_at, modified_at, accessed_at,
                   content_hash, is_hidden, is_symlink
            FROM file_entries
            WHERE scan_id = ?1
            ORDER BY path ASC
            "#,
        )
        .map_err(map_sqlite_err)?;

    let rows = stmt
        .query_map([scan_id.to_string()], row_to_file_entry)
        .map_err(map_sqlite_err)?;

    collect_rows(rows)
}

/// Load regular files for a scan session whose size is at least `min_size_bytes`, ordered by size descending.
pub fn list_regular_files_by_scan(
    db: &Database,
    scan_id: Uuid,
    min_size_bytes: u64,
) -> DbResult<Vec<FileEntry>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, scan_id, path, file_name, extension, size_bytes,
                   entry_type, created_at, modified_at, accessed_at,
                   content_hash, is_hidden, is_symlink
            FROM file_entries
            WHERE scan_id = ?1
              AND entry_type = 'regular_file'
              AND size_bytes >= ?2
            ORDER BY size_bytes DESC, path ASC
            "#,
        )
        .map_err(map_sqlite_err)?;

    let rows = stmt
        .query_map(
            params![
                scan_id.to_string(),
                to_sql_i64(min_size_bytes, "min_size_bytes")?
            ],
            row_to_file_entry,
        )
        .map_err(map_sqlite_err)?;

    collect_rows(rows)
}

/// Persist computed `content_hash` values for a batch of file entry IDs in a single transaction.
pub fn update_content_hashes_batch(db: &mut Database, updates: &[(Uuid, String)]) -> DbResult<()> {
    if updates.is_empty() {
        return Ok(());
    }

    let tx = db
        .conn_mut()
        .transaction()
        .map_err(|err| DbError::Transaction(err.to_string()))?;

    {
        let mut stmt = tx
            .prepare_cached("UPDATE file_entries SET content_hash = ?2 WHERE id = ?1")
            .map_err(map_sqlite_err)?;

        for (id, hash) in updates {
            stmt.execute(params![id.to_string(), hash])
                .map_err(map_sqlite_err)?;
        }
    }

    tx.commit()
        .map_err(|err| DbError::Transaction(err.to_string()))?;
    Ok(())
}

fn collect_rows<'a, I>(rows: I) -> DbResult<Vec<FileEntry>>
where
    I: Iterator<Item = rusqlite::Result<DbResult<FileEntry>>> + 'a,
{
    let mut entries = Vec::new();
    for item in rows {
        entries.push(item.map_err(map_sqlite_err)??);
    }
    Ok(entries)
}

fn row_to_file_entry(row: &Row<'_>) -> rusqlite::Result<DbResult<FileEntry>> {
    let id_str: String = row.get(0)?;
    let scan_id_str: String = row.get(1)?;
    let path_str: String = row.get(2)?;
    let file_name: String = row.get(3)?;
    let extension: Option<String> = row.get(4)?;
    let size_bytes: i64 = row.get(5)?;
    let entry_type_str: String = row.get(6)?;
    let created_str: Option<String> = row.get(7)?;
    let modified_str: Option<String> = row.get(8)?;
    let accessed_str: Option<String> = row.get(9)?;
    let content_hash: Option<String> = row.get(10)?;
    let is_hidden: i64 = row.get(11)?;
    let is_symlink: i64 = row.get(12)?;

    Ok((|| {
        Ok(FileEntry {
            id: parse_uuid(&id_str, "file_entries.id")?,
            scan_id: parse_uuid(&scan_id_str, "file_entries.scan_id")?,
            path: str_to_path(path_str),
            file_name,
            extension,
            size_bytes: from_sql_u64(size_bytes, "size_bytes")?,
            entry_type: parse_enum(&entry_type_str)?,
            created_at: parse_opt_datetime(created_str, "file_entries.created_at")?,
            modified_at: parse_opt_datetime(modified_str, "file_entries.modified_at")?,
            accessed_at: parse_opt_datetime(accessed_str, "file_entries.accessed_at")?,
            content_hash,
            is_hidden: is_hidden != 0,
            is_symlink: is_symlink != 0,
        })
    })())
}
