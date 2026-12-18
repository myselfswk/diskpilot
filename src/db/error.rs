use thiserror::Error;

use crate::core::error::DiskPilotError;

/// Result alias for local SQLite database operations.
pub type DbResult<T> = std::result::Result<T, DbError>;

/// Errors originating from SQLite initialization, migrations, or repository queries.
#[derive(Debug, Error)]
pub enum DbError {
    #[error("database initialization failed: {0}")]
    Initialization(String),

    #[error("database connection failed: {0}")]
    Connection(#[source] rusqlite::Error),

    #[error("migration v{version} failed: {reason}")]
    Migration { version: u32, reason: String },

    #[error("{entity} not found (id={id})")]
    NotFound { entity: &'static str, id: String },

    #[error("database constraint violation: {0}")]
    ConstraintViolation(String),

    #[error("data serialization/deserialization failed: {0}")]
    Serialization(String),

    #[error("invalid persisted data: {0}")]
    InvalidData(String),

    #[error("database transaction failed: {0}")]
    Transaction(String),

    #[error("sqlite query error: {0}")]
    Sqlite(#[source] rusqlite::Error),
}

impl From<DiskPilotError> for DbError {
    fn from(err: DiskPilotError) -> Self {
        Self::InvalidData(err.to_string())
    }
}

/// Map `rusqlite::Error` into a semantic `DbError`, distinguishing constraint violations.
pub fn map_sqlite_err(err: rusqlite::Error) -> DbError {
    match &err {
        rusqlite::Error::SqliteFailure(ffi_err, msg)
            if ffi_err.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            DbError::ConstraintViolation(
                msg.clone()
                    .unwrap_or_else(|| "SQLite constraint violated".to_owned()),
            )
        }
        _ => DbError::Sqlite(err),
    }
}
