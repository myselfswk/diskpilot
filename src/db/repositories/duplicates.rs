use rusqlite::{OptionalExtension, Row, params};
use uuid::Uuid;

use crate::db::connection::Database;
use crate::db::error::{DbError, DbResult, map_sqlite_err};
use crate::db::repositories::{from_sql_u64, parse_datetime, parse_enum, parse_uuid, to_sql_i64};
use crate::domain::duplicate::DuplicateGroup;

pub fn insert_group(db: &mut Database, group: &DuplicateGroup) -> DbResult<()> {
    group.validate()?;

    let tx = db
        .conn_mut()
        .transaction()
        .map_err(|err| DbError::Transaction(err.to_string()))?;

    tx.execute(
        r#"
        INSERT INTO duplicate_groups (
            id, scan_id, algorithm, content_hash, file_size, detected_at, status
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
        "#,
        params![
            group.id.to_string(),
            group.scan_id.to_string(),
            group.algorithm.as_str(),
            group.content_hash,
            to_sql_i64(group.file_size, "file_size")?,
            group.detected_at.to_rfc3339(),
            group.status.as_str(),
        ],
    )
    .map_err(map_sqlite_err)?;

    {
        let mut member_stmt = tx
            .prepare_cached(
                "INSERT INTO duplicate_group_members (group_id, file_entry_id) VALUES (?1, ?2)",
            )
            .map_err(map_sqlite_err)?;

        for entry_id in &group.entry_ids {
            member_stmt
                .execute(params![group.id.to_string(), entry_id.to_string()])
                .map_err(map_sqlite_err)?;
        }
    }

    tx.commit()
        .map_err(|err| DbError::Transaction(err.to_string()))?;
    Ok(())
}

/// Delete all duplicate groups (and cascaded members) for a scan session.
pub fn delete_by_scan(db: &Database, scan_id: Uuid) -> DbResult<usize> {
    let affected = db
        .conn()
        .execute(
            "DELETE FROM duplicate_groups WHERE scan_id = ?1",
            [scan_id.to_string()],
        )
        .map_err(map_sqlite_err)?;
    Ok(affected)
}

/// Replace duplicate groups for `scan_id` with `groups` inside a single transaction.
pub fn replace_for_scan(
    db: &mut Database,
    scan_id: Uuid,
    groups: &[DuplicateGroup],
) -> DbResult<()> {
    for group in groups {
        group.validate()?;
    }

    let tx = db
        .conn_mut()
        .transaction()
        .map_err(|err| DbError::Transaction(err.to_string()))?;

    tx.execute(
        "DELETE FROM duplicate_groups WHERE scan_id = ?1",
        [scan_id.to_string()],
    )
    .map_err(map_sqlite_err)?;

    {
        let mut group_stmt = tx
            .prepare_cached(
                r#"
                INSERT INTO duplicate_groups (
                    id, scan_id, algorithm, content_hash, file_size, detected_at, status
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                "#,
            )
            .map_err(map_sqlite_err)?;

        let mut member_stmt = tx
            .prepare_cached(
                "INSERT INTO duplicate_group_members (group_id, file_entry_id) VALUES (?1, ?2)",
            )
            .map_err(map_sqlite_err)?;

        for group in groups {
            group_stmt
                .execute(params![
                    group.id.to_string(),
                    group.scan_id.to_string(),
                    group.algorithm.as_str(),
                    group.content_hash,
                    to_sql_i64(group.file_size, "file_size")?,
                    group.detected_at.to_rfc3339(),
                    group.status.as_str(),
                ])
                .map_err(map_sqlite_err)?;

            for entry_id in &group.entry_ids {
                member_stmt
                    .execute(params![group.id.to_string(), entry_id.to_string()])
                    .map_err(map_sqlite_err)?;
            }
        }
    }

    tx.commit()
        .map_err(|err| DbError::Transaction(err.to_string()))?;
    Ok(())
}

pub fn get_by_id(db: &Database, id: Uuid) -> DbResult<Option<DuplicateGroup>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, scan_id, algorithm, content_hash, file_size, detected_at, status
            FROM duplicate_groups
            WHERE id = ?1
            "#,
        )
        .map_err(map_sqlite_err)?;

    let group_opt = stmt
        .query_row([id.to_string()], row_to_group_base)
        .optional()
        .map_err(map_sqlite_err)?
        .transpose()?;

    match group_opt {
        Some(mut group) => {
            group.entry_ids = fetch_member_ids(db, group.id)?;
            Ok(Some(group))
        }
        None => Ok(None),
    }
}

pub fn list_by_scan(
    db: &Database,
    scan_id: Uuid,
    limit: usize,
    offset: usize,
) -> DbResult<Vec<DuplicateGroup>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, scan_id, algorithm, content_hash, file_size, detected_at, status
            FROM duplicate_groups
            WHERE scan_id = ?1
            ORDER BY file_size DESC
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
            row_to_group_base,
        )
        .map_err(map_sqlite_err)?;

    let mut groups = Vec::new();
    for item in rows {
        let mut group = item.map_err(map_sqlite_err)??;
        group.entry_ids = fetch_member_ids(db, group.id)?;
        groups.push(group);
    }
    Ok(groups)
}

fn fetch_member_ids(db: &Database, group_id: Uuid) -> DbResult<Vec<Uuid>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            "SELECT file_entry_id FROM duplicate_group_members WHERE group_id = ?1 ORDER BY file_entry_id",
        )
        .map_err(map_sqlite_err)?;

    let rows = stmt
        .query_map([group_id.to_string()], |row| row.get::<_, String>(0))
        .map_err(map_sqlite_err)?;

    let mut ids = Vec::new();
    for item in rows {
        let raw = item.map_err(map_sqlite_err)?;
        ids.push(parse_uuid(&raw, "duplicate_group_members.file_entry_id")?);
    }
    Ok(ids)
}

fn row_to_group_base(row: &Row<'_>) -> rusqlite::Result<DbResult<DuplicateGroup>> {
    let id_str: String = row.get(0)?;
    let scan_id_str: String = row.get(1)?;
    let algo_str: String = row.get(2)?;
    let content_hash: String = row.get(3)?;
    let file_size: i64 = row.get(4)?;
    let detected_str: String = row.get(5)?;
    let status_str: String = row.get(6)?;

    Ok((|| {
        Ok(DuplicateGroup {
            id: parse_uuid(&id_str, "duplicate_groups.id")?,
            scan_id: parse_uuid(&scan_id_str, "duplicate_groups.scan_id")?,
            algorithm: parse_enum(&algo_str)?,
            content_hash,
            file_size: from_sql_u64(file_size, "file_size")?,
            entry_ids: Vec::new(),
            detected_at: parse_datetime(&detected_str, "duplicate_groups.detected_at")?,
            status: parse_enum(&status_str)?,
        })
    })())
}
