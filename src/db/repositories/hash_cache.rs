use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, Row, params};

use crate::db::connection::Database;
use crate::db::error::{DbError, DbResult, map_sqlite_err};
use crate::db::repositories::{
    from_sql_u64, parse_datetime, parse_enum, parse_opt_datetime, path_to_str, str_to_path,
    to_sql_i64,
};
use crate::domain::duplicate::HashAlgorithm;

/// A persisted cryptographic hash bound to observed file metadata for cache invalidation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedHashRecord {
    pub path: PathBuf,
    pub algorithm: HashAlgorithm,
    pub size_bytes: u64,
    pub modified_at: Option<DateTime<Utc>>,
    pub file_identity: Option<String>,
    pub content_hash: String,
    pub cached_at: DateTime<Utc>,
}

/// Look up a cached hash record for `(path, algorithm)`.
pub fn get(
    db: &Database,
    path: &Path,
    algorithm: HashAlgorithm,
) -> DbResult<Option<CachedHashRecord>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT path, algorithm, size_bytes, modified_at, file_identity, content_hash, cached_at
            FROM hash_cache
            WHERE path = ?1 AND algorithm = ?2
            "#,
        )
        .map_err(map_sqlite_err)?;

    stmt.query_row(
        params![path_to_str(path), algorithm.as_str()],
        row_to_cached_hash,
    )
    .optional()
    .map_err(map_sqlite_err)?
    .transpose()
}

/// Insert or update a batch of cached hash records inside a single transaction.
pub fn upsert_batch(db: &mut Database, records: &[CachedHashRecord]) -> DbResult<()> {
    if records.is_empty() {
        return Ok(());
    }

    let tx = db
        .conn_mut()
        .transaction()
        .map_err(|err| DbError::Transaction(err.to_string()))?;

    {
        let mut stmt = tx
            .prepare_cached(
                r#"
                INSERT INTO hash_cache (
                    path, algorithm, size_bytes, modified_at, file_identity, content_hash, cached_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                ON CONFLICT(path, algorithm) DO UPDATE SET
                    size_bytes = excluded.size_bytes,
                    modified_at = excluded.modified_at,
                    file_identity = excluded.file_identity,
                    content_hash = excluded.content_hash,
                    cached_at = excluded.cached_at
                "#,
            )
            .map_err(map_sqlite_err)?;

        for rec in records {
            stmt.execute(params![
                path_to_str(&rec.path),
                rec.algorithm.as_str(),
                to_sql_i64(rec.size_bytes, "hash_cache.size_bytes")?,
                rec.modified_at.map(|dt| dt.to_rfc3339()),
                rec.file_identity.as_deref(),
                rec.content_hash,
                rec.cached_at.to_rfc3339(),
            ])
            .map_err(map_sqlite_err)?;
        }
    }

    tx.commit()
        .map_err(|err| DbError::Transaction(err.to_string()))?;
    Ok(())
}

/// Remove a stale or invalidated cache entry for `(path, algorithm)`.
pub fn delete_by_path(db: &Database, path: &Path, algorithm: HashAlgorithm) -> DbResult<()> {
    db.conn()
        .execute(
            "DELETE FROM hash_cache WHERE path = ?1 AND algorithm = ?2",
            params![path_to_str(path), algorithm.as_str()],
        )
        .map_err(map_sqlite_err)?;
    Ok(())
}

fn row_to_cached_hash(row: &Row<'_>) -> rusqlite::Result<DbResult<CachedHashRecord>> {
    let path_str: String = row.get(0)?;
    let algo_str: String = row.get(1)?;
    let size_bytes: i64 = row.get(2)?;
    let modified_str: Option<String> = row.get(3)?;
    let file_identity: Option<String> = row.get(4)?;
    let content_hash: String = row.get(5)?;
    let cached_str: String = row.get(6)?;

    Ok((|| {
        Ok(CachedHashRecord {
            path: str_to_path(path_str),
            algorithm: parse_enum(&algo_str)?,
            size_bytes: from_sql_u64(size_bytes, "hash_cache.size_bytes")?,
            modified_at: parse_opt_datetime(modified_str, "hash_cache.modified_at")?,
            file_identity,
            content_hash,
            cached_at: parse_datetime(&cached_str, "hash_cache.cached_at")?,
        })
    })())
}
