use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use chrono::Utc;
use tokio::sync::mpsc;

use crate::db::Database;
use crate::db::repositories::{files as files_repo, scans as scans_repo};
use crate::domain::file_entry::{EntryType, FileEntry};
use crate::domain::scan::{ScanSession, ScanStatus};
use crate::scanner::cancellation::CancellationToken;
use crate::scanner::errors::ScanError;
use crate::scanner::metadata::extract_entry;
use crate::scanner::options::ScanOptions;
use crate::scanner::progress::ProgressReporter;
use crate::scanner::walker::{WalkItem, traverse_root};

enum WorkerMessage {
    Batch(Vec<FileEntry>),
    RecoverableError(String),
}

/// Execute a full scan using a bounded producer-consumer pipeline:
/// `walkdir` traversal + metadata extraction -> bounded `mpsc` channel -> batched SQLite writes.
///
/// Cancellation is checked before startup, during traversal, during batching,
/// and before every SQLite transaction. Cancelled scans persist as `ScanStatus::Cancelled`
/// while preserving any already-committed batches.
pub fn run_scan_blocking(
    db: Arc<Mutex<Database>>,
    options: ScanOptions,
    cancellation: CancellationToken,
    progress: ProgressReporter,
) -> Result<ScanSession, ScanError> {
    options.validate()?;

    let mut session = ScanSession::new(options.roots[0].clone())
        .map_err(|err| ScanError::InvalidOptions(err.to_string()))?;
    // Align session ID with the progress reporter's scan_id.
    session.id = progress.snapshot().scan_id;

    {
        let db_guard = db.lock().expect("database mutex poisoned");
        scans_repo::create(&db_guard, &session)?;
    }

    if cancellation.is_cancelled() {
        return finalize_cancelled(&db, &mut session, &progress);
    }

    {
        let db_guard = db.lock().expect("database mutex poisoned");
        scans_repo::update_status(&db_guard, session.id, ScanStatus::Running, None, None)?;
    }
    session.status = ScanStatus::Running;
    progress.set_status(ScanStatus::Running);

    tracing::info!(
        scan_id = %session.id,
        roots = options.roots.len(),
        follow_symlinks = options.follow_symlinks,
        "Scan started"
    );

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_time()
        .build()
        .map_err(|err| ScanError::Traversal(format!("failed to create Tokio runtime: {err}")))?;

    let result = rt.block_on(execute_pipeline(
        db.clone(),
        &mut session,
        options,
        cancellation.clone(),
        progress.clone(),
    ));

    match result {
        Ok(()) => {
            if cancellation.is_cancelled() {
                finalize_cancelled(&db, &mut session, &progress)
            } else {
                let completed_at = Utc::now();
                let summary = (session.error_count > 0).then(|| {
                    format!(
                        "Completed with {} recoverable error(s)",
                        session.error_count
                    )
                });
                {
                    let db_guard = db.lock().expect("database mutex poisoned");
                    scans_repo::update_stats(
                        &db_guard,
                        session.id,
                        session.files_processed,
                        session.directories_processed,
                        session.total_bytes,
                        session.error_count,
                    )?;
                    scans_repo::update_status(
                        &db_guard,
                        session.id,
                        ScanStatus::Completed,
                        Some(completed_at),
                        summary.as_deref(),
                    )?;
                }
                session.status = ScanStatus::Completed;
                session.completed_at = Some(completed_at);
                session.error_summary = summary;
                progress.set_status(ScanStatus::Completed);
                tracing::info!(
                    scan_id = %session.id,
                    files = session.files_processed,
                    dirs = session.directories_processed,
                    bytes = session.total_bytes,
                    errors = session.error_count,
                    "Scan completed"
                );
                Ok(session)
            }
        }
        Err(ScanError::Cancelled) => finalize_cancelled(&db, &mut session, &progress),
        Err(err) => {
            let completed_at = Utc::now();
            let err_text = err.to_string();
            if let Ok(db_guard) = db.lock() {
                let _ = scans_repo::update_stats(
                    &db_guard,
                    session.id,
                    session.files_processed,
                    session.directories_processed,
                    session.total_bytes,
                    session.error_count,
                );
                let _ = scans_repo::update_status(
                    &db_guard,
                    session.id,
                    ScanStatus::Failed,
                    Some(completed_at),
                    Some(&err_text),
                );
            }
            progress.set_status(ScanStatus::Failed);
            tracing::error!(scan_id = %session.id, error = %err_text, "Scan failed");
            Err(err)
        }
    }
}

async fn execute_pipeline(
    db: Arc<Mutex<Database>>,
    session: &mut ScanSession,
    options: ScanOptions,
    cancellation: CancellationToken,
    progress: ProgressReporter,
) -> Result<(), ScanError> {
    let (tx, mut rx) = mpsc::channel::<WorkerMessage>(options.channel_capacity);
    let scan_id = session.id;
    let producer_cancel = cancellation.clone();
    let producer_options = options.clone();

    let producer_handle = tokio::task::spawn_blocking(move || {
        produce_entries(scan_id, &producer_options, &producer_cancel, tx)
    });

    let mut last_progress_push = Instant::now();

    while let Some(msg) = rx.recv().await {
        if cancellation.is_cancelled() {
            break;
        }

        match msg {
            WorkerMessage::Batch(batch) => {
                if batch.is_empty() {
                    continue;
                }

                let mut batch_files = 0u64;
                let mut batch_dirs = 0u64;
                let mut batch_bytes = 0u64;
                let last_dir = batch
                    .iter()
                    .rev()
                    .find(|e| e.entry_type == EntryType::Directory)
                    .map(|e| e.path.clone())
                    .or_else(|| {
                        batch
                            .last()
                            .and_then(|e| e.path.parent().map(PathBuf::from))
                    });

                for entry in &batch {
                    match entry.entry_type {
                        EntryType::Directory => batch_dirs += 1,
                        EntryType::RegularFile => {
                            batch_files += 1;
                            batch_bytes = batch_bytes.saturating_add(entry.size_bytes);
                        }
                        _ => {
                            batch_files += 1;
                        }
                    }
                }

                {
                    let mut db_guard = db.lock().expect("database mutex poisoned");
                    files_repo::insert_batch(&mut db_guard, &batch)?;
                }

                session.files_processed += batch_files;
                session.directories_processed += batch_dirs;
                session.total_bytes = session.total_bytes.saturating_add(batch_bytes);

                if last_progress_push.elapsed() >= options.progress_interval {
                    {
                        let db_guard = db.lock().expect("database mutex poisoned");
                        scans_repo::update_stats(
                            &db_guard,
                            session.id,
                            session.files_processed,
                            session.directories_processed,
                            session.total_bytes,
                            session.error_count,
                        )?;
                    }
                    progress.update_counts(
                        last_dir,
                        session.files_processed,
                        session.directories_processed,
                        session.total_bytes,
                        session.error_count,
                    );
                    last_progress_push = Instant::now();
                } else {
                    progress.update_counts(
                        last_dir,
                        session.files_processed,
                        session.directories_processed,
                        session.total_bytes,
                        session.error_count,
                    );
                }
            }
            WorkerMessage::RecoverableError(err_msg) => {
                session.error_count += 1;
                progress.record_error(err_msg);
            }
        }
    }

    producer_handle
        .await
        .map_err(|err| ScanError::Traversal(format!("scanner worker panicked: {err}")))?
}

fn produce_entries(
    scan_id: uuid::Uuid,
    options: &ScanOptions,
    cancellation: &CancellationToken,
    tx: mpsc::Sender<WorkerMessage>,
) -> Result<(), ScanError> {
    let mut batch = Vec::with_capacity(options.batch_size);
    let mut seen_paths = HashSet::<PathBuf>::new();

    for root in &options.roots {
        if cancellation.is_cancelled() {
            return Err(ScanError::Cancelled);
        }

        traverse_root(root, options, cancellation, |item| {
            if cancellation.is_cancelled() {
                return Err(ScanError::Cancelled);
            }

            match item {
                WalkItem::Entry(dir_entry) => {
                    let path = dir_entry.path().to_path_buf();
                    if !seen_paths.insert(path.clone()) {
                        return Ok(());
                    }

                    let entry = match extract_entry(scan_id, &path, options.follow_symlinks) {
                        Ok(entry) => entry,
                        Err(scan_err) => {
                            if scan_err.is_recoverable() {
                                let _ = tx.blocking_send(WorkerMessage::RecoverableError(
                                    scan_err.to_string(),
                                ));
                                return Ok(());
                            }
                            return Err(scan_err);
                        }
                    };
                    batch.push(entry);

                    if batch.len() >= options.batch_size {
                        let to_send =
                            std::mem::replace(&mut batch, Vec::with_capacity(options.batch_size));
                        if tx.blocking_send(WorkerMessage::Batch(to_send)).is_err() {
                            return Err(ScanError::Cancelled);
                        }
                    }
                }
                WalkItem::Error(err) => {
                    if err.is_recoverable() {
                        tracing::debug!(error = %err, "Recoverable filesystem scan error");
                        let _ = tx.blocking_send(WorkerMessage::RecoverableError(err.to_string()));
                    } else {
                        return Err(err);
                    }
                }
            }

            Ok(())
        })?;
    }

    if !batch.is_empty() && !cancellation.is_cancelled() {
        let _ = tx.blocking_send(WorkerMessage::Batch(batch));
    }

    Ok(())
}

fn finalize_cancelled(
    db: &Arc<Mutex<Database>>,
    session: &mut ScanSession,
    progress: &ProgressReporter,
) -> Result<ScanSession, ScanError> {
    let completed_at = Utc::now();
    {
        let db_guard = db.lock().expect("database mutex poisoned");
        scans_repo::update_stats(
            &db_guard,
            session.id,
            session.files_processed,
            session.directories_processed,
            session.total_bytes,
            session.error_count,
        )?;
        scans_repo::update_status(
            &db_guard,
            session.id,
            ScanStatus::Cancelled,
            Some(completed_at),
            Some("Cancelled by user"),
        )?;
    }
    session.status = ScanStatus::Cancelled;
    session.completed_at = Some(completed_at);
    session.error_summary = Some("Cancelled by user".to_owned());
    progress.set_status(ScanStatus::Cancelled);
    tracing::info!(
        scan_id = %session.id,
        files = session.files_processed,
        dirs = session.directories_processed,
        "Scan cancelled; partial results preserved"
    );
    Ok(session.clone())
}
