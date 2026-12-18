//! Safe, bounded, cancellable filesystem scanning engine.

pub mod cancellation;
pub mod errors;
pub mod metadata;
pub mod options;
pub mod progress;
pub mod walker;
pub mod worker;

pub use cancellation::CancellationToken;
pub use errors::ScanError;
pub use options::ScanOptions;
pub use progress::{ProgressReporter, ScanProgress};
pub use worker::run_scan_blocking;
