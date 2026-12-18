pub mod cleanup;
pub mod duplicates;
pub mod exclusions;
pub mod files;
pub mod hash_cache;
pub mod scans;
pub mod settings;

use std::path::{Path, PathBuf};
use std::str::FromStr;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::db::error::{DbError, DbResult};

pub(crate) fn parse_uuid(raw: &str, field: &'static str) -> DbResult<Uuid> {
    Uuid::parse_str(raw)
        .map_err(|err| DbError::InvalidData(format!("invalid UUID for {field}: {err}")))
}

pub(crate) fn parse_datetime(raw: &str, field: &'static str) -> DbResult<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|err| {
            DbError::InvalidData(format!("invalid RFC3339 timestamp for {field}: {err}"))
        })
}

pub(crate) fn parse_opt_datetime(
    raw: Option<String>,
    field: &'static str,
) -> DbResult<Option<DateTime<Utc>>> {
    raw.map(|s| parse_datetime(&s, field)).transpose()
}

pub(crate) fn parse_enum<T: FromStr<Err = crate::core::error::DiskPilotError>>(
    raw: &str,
) -> DbResult<T> {
    raw.parse::<T>().map_err(DbError::from)
}

pub(crate) fn to_sql_i64(value: u64, field: &'static str) -> DbResult<i64> {
    i64::try_from(value)
        .map_err(|_| DbError::InvalidData(format!("{field} exceeds SQLite INTEGER range")))
}

pub(crate) fn from_sql_u64(value: i64, field: &'static str) -> DbResult<u64> {
    u64::try_from(value)
        .map_err(|_| DbError::InvalidData(format!("{field} cannot be negative in database")))
}

pub(crate) fn path_to_str(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub(crate) fn str_to_path(raw: String) -> PathBuf {
    PathBuf::from(raw)
}
