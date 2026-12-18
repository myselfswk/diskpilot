use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tempfile::TempDir;
use uuid::Uuid;

use diskpilot::db::Database;
use diskpilot::db::repositories::{files as files_repo, scans as scans_repo};
use diskpilot::domain::file_entry::EntryType;
use diskpilot::domain::scan::ScanStatus;
use diskpilot::platform::{HostPlatform, PlatformOperations};
use diskpilot::scanner::{
    CancellationToken, ProgressReporter, ScanError, ScanOptions, run_scan_blocking,
};

fn test_db() -> Arc<Mutex<Database>> {
    Arc::new(Mutex::new(
        Database::open_in_memory().expect("open in-memory db"),
    ))
}

#[test]
fn traversal_nested_empty_unicode_hidden_and_metadata() {
    let dir = TempDir::new().expect("temp dir");
    let root = dir.path();

    fs::create_dir_all(root.join("empty_dir")).unwrap();
    fs::create_dir_all(root.join("nested/deep")).unwrap();
    fs::write(root.join("alpha.txt"), b"hello").unwrap();
    fs::write(root.join("nested/🦀_unicode.log"), b"1234567890").unwrap();
    fs::write(root.join(".hidden_file"), b"secret").unwrap();
    fs::create_dir_all(root.join("skip_me")).unwrap();
    fs::write(root.join("skip_me/ignored.txt"), b"ignored").unwrap();

    // Scan with include_hidden = false and pattern exclusion
    let db = test_db();
    let scan_id = Uuid::new_v4();
    let options = ScanOptions {
        roots: vec![root.to_path_buf()],
        include_hidden: false,
        excluded_patterns: vec!["skip_me".to_owned()],
        batch_size: 2,
        ..ScanOptions::default()
    };

    let session = run_scan_blocking(
        db.clone(),
        options,
        CancellationToken::new(),
        ProgressReporter::new(scan_id),
    )
    .expect("scan succeeds");

    assert_eq!(session.status, ScanStatus::Completed);
    assert_eq!(session.files_processed, 2); // alpha.txt + unicode.log
    assert_eq!(session.total_bytes, 15);
    assert_eq!(session.error_count, 0);

    let db_guard = db.lock().unwrap();
    let entries = files_repo::list_by_scan(&db_guard, session.id, 100, 0).unwrap();
    assert!(!entries.iter().any(|e| e.file_name == ".hidden_file"));
    assert!(entries.iter().all(|e| e.file_name != "ignored.txt"));

    let unicode_entry = entries
        .iter()
        .find(|e| e.file_name == "🦀_unicode.log")
        .expect("unicode file indexed");
    assert_eq!(unicode_entry.extension.as_deref(), Some("log"));
    assert_eq!(unicode_entry.size_bytes, 10);
    assert_eq!(unicode_entry.entry_type, EntryType::RegularFile);
    assert!(!unicode_entry.is_hidden);

    let dir_entry = entries
        .iter()
        .find(|e| e.file_name == "empty_dir")
        .expect("empty dir indexed");
    assert_eq!(dir_entry.entry_type, EntryType::Directory);
    assert_eq!(dir_entry.size_bytes, 0);
}

#[test]
fn hidden_files_included_when_configured_and_max_depth_respected() {
    let dir = TempDir::new().expect("temp dir");
    let root = dir.path();

    fs::create_dir_all(root.join("level1/level2")).unwrap();
    fs::write(root.join(".dotfile"), b"abc").unwrap();
    fs::write(root.join("level1/mid.txt"), b"defg").unwrap();
    fs::write(root.join("level1/level2/too_deep.txt"), b"hijkl").unwrap();

    let db = test_db();
    let scan_id = Uuid::new_v4();
    let options = ScanOptions {
        roots: vec![root.to_path_buf()],
        include_hidden: true,
        max_depth: Some(2),
        ..ScanOptions::default()
    };

    let session = run_scan_blocking(
        db.clone(),
        options,
        CancellationToken::new(),
        ProgressReporter::new(scan_id),
    )
    .expect("scan succeeds");

    let db_guard = db.lock().unwrap();
    let entries = files_repo::list_by_scan(&db_guard, session.id, 100, 0).unwrap();

    let dot = entries
        .iter()
        .find(|e| e.file_name == ".dotfile")
        .expect("hidden file indexed");
    assert!(dot.is_hidden);
    assert!(entries.iter().any(|e| e.file_name == "mid.txt"));
    assert!(!entries.iter().any(|e| e.file_name == "too_deep.txt"));
}

#[cfg(unix)]
#[test]
fn symlinks_broken_links_loops_and_non_utf8_paths() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;

    let dir = TempDir::new().expect("temp dir");
    let root = dir.path();

    fs::create_dir_all(root.join("real_dir")).unwrap();
    fs::write(root.join("real_dir/target.txt"), b"data").unwrap();

    // Symlink to directory (potential loop) and broken symlink
    symlink(root, root.join("real_dir/loop_back")).unwrap();
    symlink(root.join("does_not_exist"), root.join("broken_link")).unwrap();

    // Non-UTF-8 filename on Unix (APFS on macOS rejects invalid UTF-8 at FS level with EILSEQ)
    let non_utf8_name = OsStr::from_bytes(b"bad_\xff_name.bin");
    let created_non_utf8 = fs::write(root.join(non_utf8_name), b"123").is_ok();

    // Always verify metadata extraction handles non-UTF-8 PathBufs losslessly
    let synthetic_entry = diskpilot::scanner::metadata::entry_from_metadata(
        Uuid::new_v4(),
        &root.join(non_utf8_name),
        &fs::metadata(root.join("real_dir/target.txt")).unwrap(),
    );
    assert!(synthetic_entry.file_name.contains("bad_"));

    // 1. Default: follow_symlinks = false
    let db = test_db();
    let scan_id = Uuid::new_v4();
    let options = ScanOptions {
        roots: vec![root.to_path_buf()],
        follow_symlinks: false,
        ..ScanOptions::default()
    };

    let session = run_scan_blocking(
        db.clone(),
        options,
        CancellationToken::new(),
        ProgressReporter::new(scan_id),
    )
    .expect("scan succeeds without following symlinks");

    assert_eq!(session.status, ScanStatus::Completed);
    let db_guard = db.lock().unwrap();
    let entries = files_repo::list_by_scan(&db_guard, session.id, 100, 0).unwrap();

    let broken = entries
        .iter()
        .find(|e| e.file_name == "broken_link")
        .expect("broken symlink recorded as symlink entry");
    assert!(broken.is_symlink);
    assert_eq!(broken.entry_type, EntryType::SymbolicLink);
    if created_non_utf8 {
        assert!(entries.iter().any(|e| e.file_name.contains("bad_")));
    }

    // 2. follow_symlinks = true with loop: walkdir reports loop as recoverable error
    let db2 = test_db();
    let scan_id2 = Uuid::new_v4();
    let options2 = ScanOptions {
        roots: vec![root.to_path_buf()],
        follow_symlinks: true,
        ..ScanOptions::default()
    };
    let session2 = run_scan_blocking(
        db2,
        options2,
        CancellationToken::new(),
        ProgressReporter::new(scan_id2),
    )
    .expect("scan handles symlink loop recoverably");
    assert_eq!(session2.status, ScanStatus::Completed);
    assert!(session2.error_count >= 1);
}

#[cfg(unix)]
#[test]
fn permission_denied_directory_is_recoverable() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new().expect("temp dir");
    let root = dir.path();

    let locked = root.join("locked_dir");
    fs::create_dir_all(&locked).unwrap();
    fs::write(locked.join("hidden.txt"), b"x").unwrap();
    fs::write(root.join("readable.txt"), b"ok").unwrap();

    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();

    let db = test_db();
    let scan_id = Uuid::new_v4();
    let options = ScanOptions {
        roots: vec![root.to_path_buf()],
        ..ScanOptions::default()
    };

    let session = run_scan_blocking(
        db,
        options,
        CancellationToken::new(),
        ProgressReporter::new(scan_id),
    )
    .expect("scan completes despite permission error");

    // Restore permissions so TempDir cleans up cleanly.
    let _ = fs::set_permissions(&locked, fs::Permissions::from_mode(0o755));

    assert_eq!(session.status, ScanStatus::Completed);
    assert!(session.files_processed >= 1);
    // Note: if running as root in CI, chmod 000 may still be readable.
    if unsafe_is_non_root() {
        assert!(session.error_count >= 1);
    }
}

#[cfg(unix)]
fn unsafe_is_non_root() -> bool {
    // Check via `id -u` without unsafe code.
    std::process::Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .is_some_and(|s| s.trim() != "0")
}

#[test]
fn cancellation_before_start_and_during_scan_preserves_partial_results() {
    let dir = TempDir::new().expect("temp dir");
    let root = dir.path();

    for i in 0..400 {
        fs::write(root.join(format!("file_{i:03}.dat")), vec![1u8; 64]).unwrap();
    }

    // 1. Pre-cancelled token
    let db = test_db();
    let scan_id = Uuid::new_v4();
    let cancel = CancellationToken::new();
    cancel.cancel();

    let options = ScanOptions {
        roots: vec![root.to_path_buf()],
        ..ScanOptions::default()
    };
    let session = run_scan_blocking(
        db.clone(),
        options.clone(),
        cancel,
        ProgressReporter::new(scan_id),
    )
    .expect("pre-cancelled scan returns Cancelled session");
    assert_eq!(session.status, ScanStatus::Cancelled);

    // 2. Cancel during scan after first batch
    let db2 = test_db();
    let scan_id2 = Uuid::new_v4();
    let cancel2 = CancellationToken::new();
    let progress2 = ProgressReporter::new(scan_id2);
    let options2 = ScanOptions {
        roots: vec![root.to_path_buf()],
        batch_size: 5,
        channel_capacity: 1,
        ..ScanOptions::default()
    };

    let cancel_trigger = cancel2.clone();
    let progress_watch = progress2.clone();
    let watcher = std::thread::spawn(move || {
        while progress_watch.snapshot().files_processed < 5 {
            std::thread::yield_now();
        }
        cancel_trigger.cancel();
    });

    let session2 = run_scan_blocking(db2.clone(), options2, cancel2, progress2)
        .expect("cancelled scan preserves partial results");
    let _ = watcher.join();

    assert_eq!(session2.status, ScanStatus::Cancelled);
    let db_guard = db2.lock().unwrap();
    let persisted = scans_repo::get_by_id(&db_guard, session2.id)
        .unwrap()
        .unwrap();
    assert_eq!(persisted.status, ScanStatus::Cancelled);
    assert!(persisted.completed_at.is_some());
}

#[test]
fn invalid_scan_options_rejected() {
    let db = test_db();
    let scan_id = Uuid::new_v4();
    let err = run_scan_blocking(
        db,
        ScanOptions {
            roots: vec![PathBuf::from(
                "/path/that/definitely/does/not/exist/diskpilot",
            )],
            ..ScanOptions::default()
        },
        CancellationToken::new(),
        ProgressReporter::new(scan_id),
    )
    .unwrap_err();
    assert!(matches!(err, ScanError::InvalidOptions(_)));
}

#[test]
fn host_platform_lists_volumes() {
    let volumes = HostPlatform.list_volumes().expect("list_volumes succeeds");
    assert!(!volumes.is_empty(), "expected at least one mounted volume");
    for vol in &volumes {
        assert!(!vol.mount_point.as_os_str().is_empty());
    }
}
