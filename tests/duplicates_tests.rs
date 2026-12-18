use std::fs;
use std::sync::{Arc, Mutex};

use tempfile::TempDir;
use uuid::Uuid;

use diskpilot::db::Database;
use diskpilot::duplicates::{
    DuplicateProgressReporter, DuplicateScanOptions, run_duplicate_detection_blocking,
};
use diskpilot::scanner::{CancellationToken, ProgressReporter, ScanOptions, run_scan_blocking};

fn test_db() -> Arc<Mutex<Database>> {
    Arc::new(Mutex::new(
        Database::open_in_memory().expect("open in-memory db"),
    ))
}

fn scan_dir(db: Arc<Mutex<Database>>, root: &std::path::Path) -> Uuid {
    let scan_id = Uuid::new_v4();
    let options = ScanOptions {
        roots: vec![root.to_path_buf()],
        include_hidden: true,
        ..ScanOptions::default()
    };
    let session = run_scan_blocking(
        db,
        options,
        CancellationToken::new(),
        ProgressReporter::new(scan_id),
    )
    .expect("scan succeeds");
    session.id
}

#[test]
fn exact_duplicates_same_size_different_content_and_unique_sizes() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();

    // Group 1: 3 identical files of 12 bytes -> reclaimable = 2 * 12 = 24
    let payload_a = b"hello world!";
    fs::write(root.join("a1.bin"), payload_a).unwrap();
    fs::write(root.join("a2.bin"), payload_a).unwrap();
    fs::write(root.join("a3.bin"), payload_a).unwrap();

    // Same size (12 bytes), different content -> must NOT be grouped with Group 1
    fs::write(root.join("diff_same_size.bin"), b"HELLO WORLD!").unwrap();

    // Group 2: 2 identical files of 8 bytes -> reclaimable = 8
    let payload_b = b"12345678";
    fs::write(root.join("b1.dat"), payload_b).unwrap();
    fs::write(root.join("b2.dat"), payload_b).unwrap();

    // Unique size (5 bytes) -> excluded before hashing
    fs::write(root.join("unique.txt"), b"12345").unwrap();

    // Empty files (0 bytes) -> excluded when min_size_bytes = 1
    fs::write(root.join("empty1.txt"), b"").unwrap();
    fs::write(root.join("empty2.txt"), b"").unwrap();

    let db = test_db();
    let scan_id = scan_dir(db.clone(), root);

    let report = run_duplicate_detection_blocking(
        db.clone(),
        scan_id,
        DuplicateScanOptions::default(),
        CancellationToken::new(),
        DuplicateProgressReporter::new(scan_id),
    )
    .expect("duplicate detection succeeds");

    assert!(!report.cancelled);
    assert_eq!(report.groups.len(), 2);
    assert_eq!(report.total_reclaimable_bytes, 32); // 24 + 8
    // 6 candidates (3 of 12B + 1 same-size 12B + 2 of 8B); unique.txt and empty files skipped
    assert_eq!(report.candidate_files, 6);
    assert_eq!(report.files_hashed, 6);

    // Now test with min_size_bytes = 0 so empty files are also grouped
    let report_with_empty = run_duplicate_detection_blocking(
        db,
        scan_id,
        DuplicateScanOptions {
            min_size_bytes: 0,
            ..DuplicateScanOptions::default()
        },
        CancellationToken::new(),
        DuplicateProgressReporter::new(scan_id),
    )
    .expect("duplicate detection with 0-byte files succeeds");
    assert_eq!(report_with_empty.groups.len(), 3);
}

#[test]
fn file_modification_after_scan_triggers_revalidation() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();

    fs::write(root.join("f1.bin"), b"abcdef").unwrap();
    fs::write(root.join("f2.bin"), b"abcdef").unwrap();

    let db = test_db();
    let scan_id = scan_dir(db.clone(), root);

    // Modify f2.bin after scan so size no longer matches indexed metadata
    fs::write(root.join("f2.bin"), b"abcdef_modified").unwrap();

    let report = run_duplicate_detection_blocking(
        db,
        scan_id,
        DuplicateScanOptions::default(),
        CancellationToken::new(),
        DuplicateProgressReporter::new(scan_id),
    )
    .expect("duplicate detection handles changed file safely");

    assert!(report.groups.is_empty());
    assert_eq!(report.revalidation_required.len(), 1);
    assert_eq!(report.revalidation_required[0], root.join("f2.bin"));
}

#[test]
fn duplicate_detection_cancellation_is_safe() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    fs::write(root.join("x1.bin"), b"same_content").unwrap();
    fs::write(root.join("x2.bin"), b"same_content").unwrap();

    let db = test_db();
    let scan_id = scan_dir(db.clone(), root);

    let cancel = CancellationToken::new();
    cancel.cancel();

    let report = run_duplicate_detection_blocking(
        db,
        scan_id,
        DuplicateScanOptions::default(),
        cancel,
        DuplicateProgressReporter::new(scan_id),
    )
    .expect("cancelled duplicate detection returns cleanly");

    assert!(report.cancelled);
    assert!(report.groups.is_empty());
}
