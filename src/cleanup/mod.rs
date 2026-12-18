//! Safe, recoverable cleanup, quarantine, OS trash, crash recovery, and restoration subsystem.

pub mod errors;
pub mod journal;
pub mod models;
pub mod preview;
pub mod quarantine;
pub mod recovery;
pub mod restore;
pub mod service;
pub mod trash;
pub mod validation;

pub use errors::CleanupError;
pub use models::{
    CleanupBatchProgress, CleanupCandidate, CleanupExecutionReport, CleanupItemOutcome,
    CleanupPreview, CleanupPreviewItem, CleanupRequest, RecoveryItem, RecoveryReport,
    RestoreDestinationMode, RestoreOutcome,
};
pub use preview::generate_preview;
pub use quarantine::{move_to_quarantine_atomic, move_to_quarantine_atomic_with_hook};
pub use recovery::recover_interrupted_operations;
pub use restore::{restore_quarantined_file, restore_quarantined_file_with_hook};
pub use service::execute_cleanup_preview;
pub use validation::path_presence;
