//! Local SQLite persistence subsystem using `rusqlite` (bundled).

pub mod connection;
pub mod error;
pub mod migrations;
pub mod repositories;

pub use connection::Database;
pub use error::{DbError, DbResult};
