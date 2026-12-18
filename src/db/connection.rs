use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::Connection;

use crate::db::error::{DbError, DbResult};
use crate::db::migrations;

/// Single-user SQLite database handle with WAL mode and foreign key enforcement.
///
/// DiskPilot is a single-user desktop utility, so it intentionally uses a single
/// managed `rusqlite::Connection` rather than a multi-connection pool.
#[derive(Debug)]
pub struct Database {
    conn: Connection,
    path: Option<PathBuf>,
}

impl Database {
    /// Open or create the SQLite database at `path`, configure pragmas, and run migrations.
    pub fn open(path: &Path) -> DbResult<Self> {
        let parent = path.parent().ok_or_else(|| {
            DbError::Initialization("database path has no parent directory".to_owned())
        })?;

        fs::create_dir_all(parent).map_err(|err| {
            DbError::Initialization(format!("failed to create database directory: {err}"))
        })?;

        let mut conn = Connection::open(path).map_err(DbError::Connection)?;
        configure_connection(&conn, true)?;
        migrations::run_migrations(&mut conn)?;

        let db = Self {
            conn,
            path: Some(path.to_path_buf()),
        };
        db.check_health()?;
        Ok(db)
    }

    /// Open an isolated in-memory SQLite database (primarily for fast unit tests).
    pub fn open_in_memory() -> DbResult<Self> {
        let mut conn = Connection::open_in_memory().map_err(DbError::Connection)?;
        configure_connection(&conn, false)?;
        migrations::run_migrations(&mut conn)?;

        let db = Self { conn, path: None };
        db.check_health()?;
        Ok(db)
    }

    /// Verify the database connection is responsive.
    pub fn check_health(&self) -> DbResult<()> {
        let ok: i64 = self
            .conn
            .query_row("SELECT 1", [], |row| row.get(0))
            .map_err(DbError::Connection)?;
        if ok != 1 {
            return Err(DbError::Initialization(
                "unexpected SQLite health check response".to_owned(),
            ));
        }
        Ok(())
    }

    /// Return the path on disk if this is a file-backed database.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Return the current applied schema version.
    pub fn schema_version(&self) -> DbResult<u32> {
        migrations::current_schema_version(&self.conn)
    }

    /// Borrow the underlying SQLite connection for repository operations.
    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Mutably borrow the underlying SQLite connection for transactional operations.
    pub(crate) fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
}

fn configure_connection(conn: &Connection, enable_wal: bool) -> DbResult<()> {
    conn.busy_timeout(Duration::from_millis(5000))
        .map_err(DbError::Connection)?;

    conn.execute_batch("PRAGMA foreign_keys = ON;")
        .map_err(DbError::Connection)?;

    if enable_wal {
        conn.execute_batch("PRAGMA journal_mode = WAL;\nPRAGMA synchronous = NORMAL;")
            .map_err(DbError::Connection)?;
    }

    Ok(())
}
