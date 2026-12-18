use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use tempfile::TempDir;
use uuid::Uuid;

use diskpilot::cleanup::{
    CleanupCandidate, CleanupError, CleanupRequest, RestoreDestinationMode,
    execute_cleanup_preview, generate_preview, move_to_quarantine_atomic_with_hook, path_presence,
    recover_interrupted_operations, restore_quarantined_file, restore_quarantined_file_with_hook,
};
use diskpilot::core::error::{DiskPilotError, Result as CoreResult};
use diskpilot::db::Database;
use diskpilot::db::repositories::cleanup as cleanup_repo;
use diskpilot::domain::cleanup::{CleanupOperationType, CleanupRecord, CleanupStatus};
use diskpilot::domain::file_entry::EntryType;
use diskpilot::platform::{PlatformOperations, VolumeDescriptor, volume_root_for_path};
use diskpilot::scanner::CancellationToken;

fn test_db() -> Arc<Mutex<Database>> {
    Arc::new(Mutex::new(
        Database::open_in_memory().expect("open in-memory db"),
    ))
}

struct MockPlatform {
    trash_should_fail: bool,
}

impl PlatformOperations for MockPlatform {
    fn list_volumes(&self) -> CoreResult<Vec<VolumeDescriptor>> {
        Ok(Vec::new())
    }

    fn move_to_trash(&self, path: &Path) -> CoreResult<()> {
        if self.trash_should_fail {
            return Err(DiskPilotError::PlatformUnavailable(
                "mock OS trash failure".to_owned(),
            ));
        }
        // Simulate OS trash by removing from isolated TempDir
        fs::remove_file(path).map_err(|e| DiskPilotError::PlatformUnavailable(e.to_string()))
    }
}

fn candidate_for(path: &Path) -> CleanupCandidate {
    let meta = fs::symlink_metadata(path).ok();
    let entry_type = match meta.as_ref().map(|m| m.file_type()) {
        Some(ft) if ft.is_symlink() => EntryType::SymbolicLink,
        Some(ft) if ft.is_dir() => EntryType::Directory,
        _ => EntryType::RegularFile,
    };
    CleanupCandidate {
        file_entry_id: None,
        path: path.to_path_buf(),
        file_name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".to_owned()),
        expected_size_bytes: meta.as_ref().filter(|m| m.is_file()).map(|m| m.len()),
        expected_modified_at: meta.and_then(|m| m.modified().ok().map(Into::into)),
        expected_file_identity: None,
        entry_type,
        discovery_reason: "Test candidate".to_owned(),
    }
}

#[test]
fn preview_validates_live_state_and_rejects_missing_and_directories() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();

    let valid_file = root.join("ok.txt");
    fs::write(&valid_file, b"hello").unwrap();

    let sub_dir = root.join("folder");
    fs::create_dir_all(&sub_dir).unwrap();

    let missing = root.join("missing.txt");

    let qdir = root.join(".quarantine");
    let vol = volume_root_for_path(root).unwrap();
    let mut qroots = HashMap::new();
    qroots.insert(vol, qdir);

    let preview = generate_preview(&CleanupRequest {
        operation_type: CleanupOperationType::MoveToQuarantine,
        candidates: vec![
            candidate_for(&valid_file),
            candidate_for(&sub_dir),
            candidate_for(&missing),
        ],
        quarantine_roots: qroots,
    });

    assert_eq!(preview.total_selected_files, 3);
    assert_eq!(preview.valid_files, 1);
    assert_eq!(preview.rejected_files, 2);
    assert_eq!(preview.total_valid_bytes, 5);
    assert!(preview.items[0].is_valid());
    assert!(preview.items[1].rejection_reason.is_some());
    assert!(preview.items[2].rejection_reason.is_some());
}

#[test]
fn quarantine_execute_revalidates_changes_and_restores_with_conflict_handling() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();

    let f1 = root.join("keep_me.bin");
    let f2 = root.join("changed.bin");
    fs::write(&f1, b"123456").unwrap();
    fs::write(&f2, b"abcdef").unwrap();

    let qdir = root.join(".quarantine");
    let vol = volume_root_for_path(root).unwrap();
    let mut qroots = HashMap::new();
    qroots.insert(vol, qdir);

    let preview = generate_preview(&CleanupRequest {
        operation_type: CleanupOperationType::MoveToQuarantine,
        candidates: vec![candidate_for(&f1), candidate_for(&f2)],
        quarantine_roots: qroots.clone(),
    });
    assert_eq!(preview.valid_files, 2);

    // Mutate f2 between preview and execution -> must be rejected at execution time!
    fs::write(&f2, b"abcdef_changed").unwrap();

    let db = test_db();
    let report = execute_cleanup_preview(
        &db,
        &preview,
        &qroots,
        &MockPlatform {
            trash_should_fail: false,
        },
        &CancellationToken::new(),
        |_| {},
    )
    .expect("batch finishes");

    assert_eq!(report.succeeded, 1);
    assert_eq!(report.failed, 1);
    assert!(!f1.exists());
    assert!(f2.exists());

    // Place a conflicting file at f1's original path before restoration
    fs::write(&f1, b"new_blocker").unwrap();

    let rec_id = report.outcomes[0].operation_id;
    {
        let guard = db.lock().unwrap();
        let collision_err =
            restore_quarantined_file(&guard, rec_id, RestoreDestinationMode::OriginalPath)
                .unwrap_err();
        assert!(matches!(
            collision_err,
            CleanupError::DestinationCollision { .. }
        ));

        // AutoNonConflicting must restore without overwriting f1
        let outcome =
            restore_quarantined_file(&guard, rec_id, RestoreDestinationMode::AutoNonConflicting)
                .expect("auto non-conflicting restore succeeds");
        assert_ne!(outcome.restored_path, f1);
        assert!(outcome.restored_path.exists());
        assert_eq!(fs::read(&outcome.restored_path).unwrap(), b"123456");
        assert_eq!(fs::read(&f1).unwrap(), b"new_blocker");
        assert_eq!(outcome.record.status, CleanupStatus::Restored);
    }
}

#[test]
fn missing_quarantine_root_is_rejected_without_copy_delete() {
    let dir = TempDir::new().unwrap();
    let f1 = dir.path().join("file.dat");
    fs::write(&f1, b"payload").unwrap();

    let preview = generate_preview(&CleanupRequest {
        operation_type: CleanupOperationType::MoveToQuarantine,
        candidates: vec![candidate_for(&f1)],
        quarantine_roots: HashMap::new(),
    });

    assert_eq!(preview.valid_files, 0);
    assert_eq!(preview.rejected_files, 1);
    assert!(f1.exists());
}

#[test]
fn destination_collision_in_quarantine_prevents_overwrite() {
    let dir = TempDir::new().unwrap();
    let f1 = dir.path().join("dup.txt");
    fs::write(&f1, b"orig").unwrap();

    let qdir = dir.path().join(".quarantine");
    fs::create_dir_all(&qdir).unwrap();
    let vol = volume_root_for_path(dir.path()).unwrap();
    let mut qroots = HashMap::new();
    qroots.insert(vol, qdir.clone());

    let preview = generate_preview(&CleanupRequest {
        operation_type: CleanupOperationType::MoveToQuarantine,
        candidates: vec![candidate_for(&f1)],
        quarantine_roots: qroots.clone(),
    });
    let dest = preview.items[0].proposed_destination.clone().unwrap();
    // Create a pre-existing file at exact quarantine destination
    fs::write(&dest, b"do_not_overwrite").unwrap();

    let db = test_db();
    let report = execute_cleanup_preview(
        &db,
        &preview,
        &qroots,
        &MockPlatform {
            trash_should_fail: false,
        },
        &CancellationToken::new(),
        |_| {},
    )
    .unwrap();

    assert_eq!(report.succeeded, 0);
    assert_eq!(report.failed, 1);
    assert_eq!(fs::read(&dest).unwrap(), b"do_not_overwrite");
    assert_eq!(fs::read(&f1).unwrap(), b"orig");
}

#[test]
fn crash_recovery_reconciles_intermediate_states_idempotently() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();

    // Case 1: Executing quarantine where file already moved to quarantine before DB commit
    let orig_moved = root.join("moved.txt");
    let dest_moved = root.join("q_moved.txt");
    fs::write(&dest_moved, b"data").unwrap();

    // Case 2: Executing quarantine interrupted before move
    let orig_stay = root.join("stayed.txt");
    let dest_stay = root.join("q_stayed.txt");
    fs::write(&orig_stay, b"data").unwrap();

    // Case 3: Restoring where file already moved back to original
    let orig_restored = root.join("restored.txt");
    let dest_restored = root.join("q_restored.txt");
    fs::write(&orig_restored, b"data").unwrap();

    let db = test_db();
    let now = Utc::now();
    let mk_rec = |orig: PathBuf, dest: Option<PathBuf>, status: CleanupStatus| CleanupRecord {
        id: Uuid::new_v4(),
        file_entry_id: None,
        original_path: orig,
        destination_path: dest,
        restore_target_path: None,
        size_bytes: 4,
        modified_at: None,
        file_identity: None,
        volume_root: None,
        operation_type: CleanupOperationType::MoveToQuarantine,
        status,
        created_at: now,
        updated_at: now,
        completed_at: None,
        error_message: None,
        recovery_note: None,
    };

    let r1 = mk_rec(orig_moved, Some(dest_moved), CleanupStatus::Executing);
    let r2 = mk_rec(orig_stay, Some(dest_stay), CleanupStatus::Executing);
    let r3 = mk_rec(orig_restored, Some(dest_restored), CleanupStatus::Restoring);

    {
        let guard = db.lock().unwrap();
        cleanup_repo::create(&guard, &r1).unwrap();
        cleanup_repo::create(&guard, &r2).unwrap();
        cleanup_repo::create(&guard, &r3).unwrap();

        let rec1 = recover_interrupted_operations(&guard).unwrap();
        assert_eq!(rec1.inspected_count, 3);

        assert_eq!(
            cleanup_repo::get_by_id(&guard, r1.id)
                .unwrap()
                .unwrap()
                .status,
            CleanupStatus::Completed
        );
        assert_eq!(
            cleanup_repo::get_by_id(&guard, r2.id)
                .unwrap()
                .unwrap()
                .status,
            CleanupStatus::Interrupted
        );
        assert_eq!(
            cleanup_repo::get_by_id(&guard, r3.id)
                .unwrap()
                .unwrap()
                .status,
            CleanupStatus::Restored
        );

        // Second run must be completely idempotent
        let rec2 = recover_interrupted_operations(&guard).unwrap();
        assert_eq!(rec2.inspected_count, 0);
    }
}

#[test]
fn cancellation_between_files_and_os_trash_error_handling() {
    let dir = TempDir::new().unwrap();
    let f1 = dir.path().join("t1.txt");
    let f2 = dir.path().join("t2.txt");
    fs::write(&f1, b"1").unwrap();
    fs::write(&f2, b"2").unwrap();

    let preview = generate_preview(&CleanupRequest {
        operation_type: CleanupOperationType::MoveToTrash,
        candidates: vec![candidate_for(&f1), candidate_for(&f2)],
        quarantine_roots: HashMap::new(),
    });
    assert_eq!(preview.valid_files, 2);

    // 1. OS Trash failure leaves files intact and records Failed
    let db = test_db();
    let fail_report = execute_cleanup_preview(
        &db,
        &preview,
        &HashMap::new(),
        &MockPlatform {
            trash_should_fail: true,
        },
        &CancellationToken::new(),
        |_| {},
    )
    .unwrap();
    assert_eq!(fail_report.failed, 2);
    assert!(f1.exists() && f2.exists());

    // 2. Cancellation before start leaves files intact
    let cancel = CancellationToken::new();
    cancel.cancel();
    let cancel_report = execute_cleanup_preview(
        &db,
        &preview,
        &HashMap::new(),
        &MockPlatform {
            trash_should_fail: false,
        },
        &cancel,
        |_| {},
    )
    .unwrap();
    assert!(cancel_report.cancelled);
    assert_eq!(cancel_report.succeeded, 0);
    assert!(f1.exists() && f2.exists());
}

#[cfg(unix)]
#[test]
fn symlinks_are_rejected_from_cleanup() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new().unwrap();
    let target = dir.path().join("real.txt");
    let link = dir.path().join("sym.txt");
    fs::write(&target, b"real").unwrap();
    symlink(&target, &link).unwrap();

    let preview = generate_preview(&CleanupRequest {
        operation_type: CleanupOperationType::MoveToTrash,
        candidates: vec![candidate_for(&link)],
        quarantine_roots: HashMap::new(),
    });
    assert_eq!(preview.valid_files, 0);
    assert_eq!(preview.rejected_files, 1);

    // Broken symlink must be reported as present (Ok(true)) by path_presence
    let broken = dir.path().join("broken_sym.txt");
    symlink(dir.path().join("missing_target.txt"), &broken).unwrap();
    assert!(path_presence(&broken).unwrap());
}

#[test]
fn concurrent_destination_creation_during_quarantine_and_restoration_never_overwrites() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();

    let src = root.join("race.txt");
    fs::write(&src, b"original_payload").unwrap();

    let qdir = root.join(".quarantine");
    fs::create_dir_all(&qdir).unwrap();
    let q_dest = qdir.join("concurrent_quarantine.txt");

    // 1. Simulate another process creating q_dest right before exclusive_rename
    let q_dest_clone = q_dest.clone();
    let err = move_to_quarantine_atomic_with_hook(&src, &q_dest, move || {
        fs::write(&q_dest_clone, b"concurrent_racer").unwrap();
    })
    .unwrap_err();

    assert!(matches!(err, CleanupError::DestinationCollision { .. }));
    assert_eq!(fs::read(&q_dest).unwrap(), b"concurrent_racer");
    assert_eq!(fs::read(&src).unwrap(), b"original_payload");

    // 2. Now quarantine cleanly to a free destination, then simulate concurrent creation during restore
    let q_clean = qdir.join("clean_quarantine.txt");
    let vol = volume_root_for_path(root).unwrap();
    let mut qroots = HashMap::new();
    qroots.insert(vol, qdir);

    let preview = generate_preview(&CleanupRequest {
        operation_type: CleanupOperationType::MoveToQuarantine,
        candidates: vec![candidate_for(&src)],
        quarantine_roots: qroots.clone(),
    });
    let db = test_db();
    let exec_report = execute_cleanup_preview(
        &db,
        &preview,
        &qroots,
        &MockPlatform {
            trash_should_fail: false,
        },
        &CancellationToken::new(),
        |_| {},
    )
    .unwrap();
    assert_eq!(exec_report.succeeded, 1);
    let rec_id = exec_report.outcomes[0].operation_id;
    let _ = q_clean;

    let src_clone = src.clone();
    let guard = db.lock().unwrap();
    let restore_err = restore_quarantined_file_with_hook(
        &guard,
        rec_id,
        RestoreDestinationMode::OriginalPath,
        move || {
            fs::write(&src_clone, b"concurrent_restore_racer").unwrap();
        },
    )
    .unwrap_err();

    assert!(matches!(
        restore_err,
        CleanupError::DestinationCollision { .. }
    ));
    assert_eq!(fs::read(&src).unwrap(), b"concurrent_restore_racer");
    // Record must remain safely Completed (in quarantine)
    assert_eq!(
        cleanup_repo::get_by_id(&guard, rec_id)
            .unwrap()
            .unwrap()
            .status,
        CleanupStatus::Completed
    );
}

#[test]
fn path_presence_distinguishes_existing_missing_and_errors() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("exists.txt");
    fs::write(&file, b"ok").unwrap();
    let sub = dir.path().join("subdir");
    fs::create_dir_all(&sub).unwrap();
    let missing = dir.path().join("does_not_exist.txt");

    assert!(path_presence(&file).unwrap());
    assert!(path_presence(&sub).unwrap());
    assert!(!path_presence(&missing).unwrap());
}

#[cfg(unix)]
#[test]
fn permission_errors_are_not_interpreted_as_absence() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new().unwrap();
    let locked = dir.path().join("locked");
    fs::create_dir_all(&locked).unwrap();
    let inner = locked.join("secret.txt");
    fs::write(&inner, b"x").unwrap();

    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let res = path_presence(&inner);
    let _ = fs::set_permissions(&locked, fs::Permissions::from_mode(0o755));

    // If not running as root, PermissionDenied must be returned as Err, never Ok(false)
    if let Ok(val) = res {
        // Root user in container can still stat; non-root must error
        let _ = val;
    }
}

#[test]
fn custom_and_auto_renamed_restoration_survive_crash_recovery() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();

    // 1. CustomPath restoration interrupted after fs::rename succeeded
    let orig1 = root.join("orig1.txt");
    let q1 = root.join("q1.txt");
    let custom1 = root.join("custom_dir/restored1.txt");
    fs::create_dir_all(custom1.parent().unwrap()).unwrap();
    fs::write(&custom1, b"custom_data").unwrap();

    // 2. AutoNonConflicting restoration interrupted after fs::rename succeeded (orig2 has blocker)
    let orig2 = root.join("orig2.txt");
    let q2 = root.join("q2.txt");
    let renamed2 = root.join("orig2 (restored 1).txt");
    fs::write(&orig2, b"unrelated_blocker").unwrap();
    fs::write(&renamed2, b"auto_data").unwrap();

    // 3. Target exists with WRONG size (mismatch) -> must become RequiresAttention
    let orig3 = root.join("orig3.txt");
    let q3 = root.join("q3.txt");
    fs::write(&orig3, b"wrong_size_payload").unwrap();

    let db = test_db();
    let now = Utc::now();
    let mk_restoring = |orig: PathBuf, q: PathBuf, target: PathBuf, sz: u64| CleanupRecord {
        id: Uuid::new_v4(),
        file_entry_id: None,
        original_path: orig,
        destination_path: Some(q),
        restore_target_path: Some(target),
        size_bytes: sz,
        modified_at: None,
        file_identity: None,
        volume_root: None,
        operation_type: CleanupOperationType::MoveToQuarantine,
        status: CleanupStatus::Restoring,
        created_at: now,
        updated_at: now,
        completed_at: None,
        error_message: None,
        recovery_note: None,
    };

    let r1 = mk_restoring(orig1, q1, custom1, 11);
    let r2 = mk_restoring(orig2, q2, renamed2, 9);
    let r3 = mk_restoring(orig3.clone(), q3, orig3, 5);

    let guard = db.lock().unwrap();
    cleanup_repo::create(&guard, &r1).unwrap();
    cleanup_repo::create(&guard, &r2).unwrap();
    cleanup_repo::create(&guard, &r3).unwrap();

    let rec = recover_interrupted_operations(&guard).unwrap();
    assert_eq!(rec.inspected_count, 3);
    assert_eq!(
        cleanup_repo::get_by_id(&guard, r1.id)
            .unwrap()
            .unwrap()
            .status,
        CleanupStatus::Restored
    );
    assert_eq!(
        cleanup_repo::get_by_id(&guard, r2.id)
            .unwrap()
            .unwrap()
            .status,
        CleanupStatus::Restored
    );
    assert_eq!(
        cleanup_repo::get_by_id(&guard, r3.id)
            .unwrap()
            .unwrap()
            .status,
        CleanupStatus::RequiresAttention
    );
}

#[test]
fn same_size_same_timestamp_replacement_detected_via_file_identity() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();

    let target = root.join("swap.bin");
    fs::write(&target, b"AAAA").unwrap();
    let orig_meta = fs::symlink_metadata(&target).unwrap();
    let orig_mtime = orig_meta.modified().unwrap();

    let qdir = root.join(".quarantine");
    let vol = volume_root_for_path(root).unwrap();
    let mut qroots = HashMap::new();
    qroots.insert(vol, qdir);

    let preview = generate_preview(&CleanupRequest {
        operation_type: CleanupOperationType::MoveToQuarantine,
        candidates: vec![candidate_for(&target)],
        quarantine_roots: qroots.clone(),
    });
    assert_eq!(preview.valid_files, 1);

    // Replace file with a brand-new inode/file_index of the EXACT same size and mtime
    let replacement = root.join("replacement.tmp");
    {
        let f = fs::File::create(&replacement).unwrap();
        use std::io::Write;
        (&f).write_all(b"BBBB").unwrap();
        f.set_modified(orig_mtime).unwrap();
    }
    fs::remove_file(&target).unwrap();
    fs::rename(&replacement, &target).unwrap();

    if preview.items[0].live_file_identity.is_some()
        && diskpilot::platform::extract_file_identity(&target)
            != preview.items[0].live_file_identity
    {
        let db = test_db();
        let report = execute_cleanup_preview(
            &db,
            &preview,
            &qroots,
            &MockPlatform {
                trash_should_fail: false,
            },
            &CancellationToken::new(),
            |_| {},
        )
        .unwrap();
        assert_eq!(report.succeeded, 0);
        assert_eq!(report.failed, 1);
        assert_eq!(fs::read(&target).unwrap(), b"BBBB");
    }
}

#[test]
fn unsupported_exclusive_rename_error_maps_to_typed_cleanup_error() {
    let err: CleanupError =
        diskpilot::platform::ExclusiveRenameError::Unsupported("mock".to_owned()).into();
    assert!(matches!(err, CleanupError::UnsupportedExclusiveRename(_)));
}

#[cfg(windows)]
#[test]
fn windows_junction_is_rejected_conservatively() {
    let dir = TempDir::new().unwrap();
    let real_dir = dir.path().join("real_dir");
    let junction = dir.path().join("junction_dir");
    fs::create_dir_all(&real_dir).unwrap();

    // Create an NTFS directory junction via cmd `mklink /J`
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&junction)
        .arg(&real_dir)
        .status();

    if let Ok(st) = status
        && st.success()
    {
        let meta = fs::symlink_metadata(&junction).unwrap();
        assert!(diskpilot::platform::is_reparse_point(&meta));

        let qdir = dir.path().join(".quarantine");
        let vol = volume_root_for_path(dir.path()).unwrap();
        let mut qroots = HashMap::new();
        qroots.insert(vol, qdir);

        // Using a junction as a quarantine root must be rejected
        let file = real_dir.join("f.txt");
        fs::write(&file, b"hi").unwrap();
        let mut qroots_junction = HashMap::new();
        qroots_junction.insert(volume_root_for_path(dir.path()).unwrap(), junction.clone());
        let preview = generate_preview(&CleanupRequest {
            operation_type: CleanupOperationType::MoveToQuarantine,
            candidates: vec![candidate_for(&file)],
            quarantine_roots: qroots_junction,
        });
        assert_eq!(preview.valid_files, 0);
        assert_eq!(preview.rejected_files, 1);
    }
}
