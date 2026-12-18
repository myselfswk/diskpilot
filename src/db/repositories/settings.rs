use rusqlite::{OptionalExtension, Row, params};

use crate::config::ThemePreference;
use crate::db::connection::Database;
use crate::db::error::{DbError, DbResult, map_sqlite_err};
use crate::db::repositories::{parse_datetime, parse_enum};
use crate::domain::settings::ApplicationSettings;

pub fn save(db: &Database, settings: &ApplicationSettings) -> DbResult<()> {
    settings.validate()?;
    db.conn()
        .execute(
            r#"
            INSERT INTO app_settings (
                id, theme, max_scan_concurrency, include_hidden,
                follow_symlinks, default_cleanup_mode, enable_file_logging,
                scan_history_retention_days, updated_at
            ) VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT(id) DO UPDATE SET
                theme = excluded.theme,
                max_scan_concurrency = excluded.max_scan_concurrency,
                include_hidden = excluded.include_hidden,
                follow_symlinks = excluded.follow_symlinks,
                default_cleanup_mode = excluded.default_cleanup_mode,
                enable_file_logging = excluded.enable_file_logging,
                scan_history_retention_days = excluded.scan_history_retention_days,
                updated_at = excluded.updated_at
            "#,
            params![
                theme_to_str(settings.theme),
                i64::from(settings.max_scan_concurrency),
                i64::from(settings.include_hidden),
                i64::from(settings.follow_symlinks),
                settings.default_cleanup_mode.as_str(),
                i64::from(settings.enable_file_logging),
                i64::from(settings.scan_history_retention_days),
                settings.updated_at.to_rfc3339(),
            ],
        )
        .map_err(map_sqlite_err)?;
    Ok(())
}

pub fn load(db: &Database) -> DbResult<Option<ApplicationSettings>> {
    let mut stmt = db
        .conn()
        .prepare_cached(
            r#"
            SELECT theme, max_scan_concurrency, include_hidden,
                   follow_symlinks, default_cleanup_mode, enable_file_logging,
                   scan_history_retention_days, updated_at
            FROM app_settings
            WHERE id = 1
            "#,
        )
        .map_err(map_sqlite_err)?;

    stmt.query_row([], row_to_settings)
        .optional()
        .map_err(map_sqlite_err)?
        .transpose()
}

/// Explicitly restore default settings in SQLite.
pub fn restore_defaults(db: &Database) -> DbResult<ApplicationSettings> {
    let defaults = ApplicationSettings::default();
    save(db, &defaults)?;
    Ok(defaults)
}

const fn theme_to_str(theme: ThemePreference) -> &'static str {
    match theme {
        ThemePreference::System => "system",
        ThemePreference::Light => "light",
        ThemePreference::Dark => "dark",
    }
}

fn str_to_theme(raw: &str) -> DbResult<ThemePreference> {
    match raw {
        "system" => Ok(ThemePreference::System),
        "light" => Ok(ThemePreference::Light),
        "dark" => Ok(ThemePreference::Dark),
        other => Err(DbError::InvalidData(format!(
            "invalid persisted theme: {other}"
        ))),
    }
}

fn row_to_settings(row: &Row<'_>) -> rusqlite::Result<DbResult<ApplicationSettings>> {
    let theme_str: String = row.get(0)?;
    let max_conc: i64 = row.get(1)?;
    let include_hidden: i64 = row.get(2)?;
    let follow_symlinks: i64 = row.get(3)?;
    let cleanup_mode_str: String = row.get(4)?;
    let enable_file_logging: i64 = row.get(5)?;
    let retention_days: i64 = row.get(6)?;
    let updated_at_str: String = row.get(7)?;

    Ok((|| {
        let max_scan_concurrency = u16::try_from(max_conc)
            .map_err(|_| DbError::InvalidData("invalid max_scan_concurrency".to_owned()))?;
        let scan_history_retention_days = u32::try_from(retention_days)
            .map_err(|_| DbError::InvalidData("invalid scan_history_retention_days".to_owned()))?;

        Ok(ApplicationSettings {
            theme: str_to_theme(&theme_str)?,
            max_scan_concurrency,
            include_hidden: include_hidden != 0,
            follow_symlinks: follow_symlinks != 0,
            default_cleanup_mode: parse_enum(&cleanup_mode_str)?,
            enable_file_logging: enable_file_logging != 0,
            scan_history_retention_days,
            updated_at: parse_datetime(&updated_at_str, "app_settings.updated_at")?,
        })
    })())
}
