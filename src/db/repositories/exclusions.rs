use rusqlite::{Row, params};
use uuid::Uuid;

use crate::db::connection::Database;
use crate::db::error::{DbError, DbResult, map_sqlite_err};
use crate::db::repositories::{parse_datetime, parse_enum, parse_uuid};
use crate::domain::exclusion::ScanExclusion;

pub fn create(db: &Database, exclusion: &ScanExclusion) -> DbResult<()> {
    exclusion.validate()?;
    db.conn()
        .execute(
            r#"
            INSERT INTO scan_exclusions (
                id, value, exclusion_type, enabled, created_at, description
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            "#,
            params![
                exclusion.id.to_string(),
                exclusion.value,
                exclusion.exclusion_type.as_str(),
                i64::from(exclusion.enabled),
                exclusion.created_at.to_rfc3339(),
                exclusion.description.as_deref(),
            ],
        )
        .map_err(map_sqlite_err)?;
    Ok(())
}

pub fn list_all(db: &Database) -> DbResult<Vec<ScanExclusion>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT id, value, exclusion_type, enabled, created_at, description
            FROM scan_exclusions
            ORDER BY created_at ASC
            "#,
        )
        .map_err(map_sqlite_err)?;

    let rows = stmt
        .query_map([], row_to_exclusion)
        .map_err(map_sqlite_err)?;

    let mut exclusions = Vec::new();
    for item in rows {
        exclusions.push(item.map_err(map_sqlite_err)??);
    }
    Ok(exclusions)
}

pub fn update(db: &Database, exclusion: &ScanExclusion) -> DbResult<()> {
    exclusion.validate()?;
    let affected = db
        .conn()
        .execute(
            r#"
            UPDATE scan_exclusions
            SET value = ?2,
                exclusion_type = ?3,
                enabled = ?4,
                description = ?5
            WHERE id = ?1
            "#,
            params![
                exclusion.id.to_string(),
                exclusion.value,
                exclusion.exclusion_type.as_str(),
                i64::from(exclusion.enabled),
                exclusion.description.as_deref(),
            ],
        )
        .map_err(map_sqlite_err)?;

    if affected == 0 {
        return Err(DbError::NotFound {
            entity: "scan_exclusion",
            id: exclusion.id.to_string(),
        });
    }
    Ok(())
}

pub fn delete(db: &Database, id: Uuid) -> DbResult<()> {
    let affected = db
        .conn()
        .execute(
            "DELETE FROM scan_exclusions WHERE id = ?1",
            [id.to_string()],
        )
        .map_err(map_sqlite_err)?;

    if affected == 0 {
        return Err(DbError::NotFound {
            entity: "scan_exclusion",
            id: id.to_string(),
        });
    }
    Ok(())
}

fn row_to_exclusion(row: &Row<'_>) -> rusqlite::Result<DbResult<ScanExclusion>> {
    let id_str: String = row.get(0)?;
    let value: String = row.get(1)?;
    let type_str: String = row.get(2)?;
    let enabled: i64 = row.get(3)?;
    let created_str: String = row.get(4)?;
    let description: Option<String> = row.get(5)?;

    Ok((|| {
        Ok(ScanExclusion {
            id: parse_uuid(&id_str, "scan_exclusions.id")?,
            value,
            exclusion_type: parse_enum(&type_str)?,
            enabled: enabled != 0,
            created_at: parse_datetime(&created_str, "scan_exclusions.created_at")?,
            description,
        })
    })())
}
