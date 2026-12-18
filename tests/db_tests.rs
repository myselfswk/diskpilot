use std::path::PathBuf;

use chrono::Utc;
use tempfile::TempDir;
use uuid::Uuid;

use diskpilot::config::ThemePreference;
use diskpilot::db::Database;
use diskpilot::db::error::DbError;
use diskpilot::db::migrations::LATEST_SCHEMA_VERSION;
use diskpilot::db::repositories::{cleanup, duplicates, exclusions, files, scans, settings};
use diskpilot::domain::cleanup::{CleanupOperationType, CleanupRecord, CleanupStatus};
use diskpilot::domain::duplicate::{DuplicateGroup, DuplicateGroupStatus, HashAlgorithm};
use diskpilot::domain::exclusion::{ExclusionType, ScanExclusion};
use diskpilot::domain::file_entry::{EntryType, FileEntry};
use diskpilot::domain::scan::{ScanSession, ScanStatus};
use diskpilot::domain::settings::ApplicationSettings;

fn sample_file(scan_id: Uuid, path: &str, size_bytes: u64, ext: Option<&str>) -> FileEntry {
    let p = PathBuf::from(path);
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_owned());

    FileEntry {
        id: Uuid::new_v4(),
        scan_id,
        path: p,
        file_name: name,
        extension: ext.map(str::to_owned),
        size_bytes,
        entry_type: EntryType::RegularFile,
        created_at: None,
        modified_at: Some(Utc::now()),
        accessed_at: None,
        content_hash: None,
        is_hidden: false,
        is_symlink: false,
    }
}

#[test]
fn database_initialization_migrations_and_reopening() {
    let dir = TempDir::new().expect("temp dir");
    let db_path = dir.path().join("nested/diskpilot.db");

    {
        let db = Database::open(&db_path).expect("open database");
        assert!(db_path.exists());
        assert_eq!(db.schema_version().unwrap(), LATEST_SCHEMA_VERSION);
        db.check_health().expect("health check");
    }

    // Reopening should be idempotent and preserve schema version.
    {
        let db = Database::open(&db_path).expect("reopen database");
        assert_eq!(db.schema_version().unwrap(), LATEST_SCHEMA_VERSION);
    }
}

#[test]
fn scan_and_file_repositories_crud_and_foreign_keys() {
    let dir = TempDir::new().expect("temp dir");
    let db_path = dir.path().join("diskpilot.db");
    let mut db = Database::open(&db_path).expect("open database");

    let scan = ScanSession::new(PathBuf::from("/tmp/scan_root")).expect("valid scan");
    scans::create(&db, &scan).expect("create scan");

    let loaded_scan = scans::get_by_id(&db, scan.id)
        .expect("query scan")
        .expect("scan exists");
    assert_eq!(loaded_scan.id, scan.id);
    assert_eq!(loaded_scan.status, ScanStatus::Pending);

    scans::update_stats(&db, scan.id, 2, 1, 3072, 0).expect("update stats");
    scans::update_status(&db, scan.id, ScanStatus::Completed, Some(Utc::now()), None)
        .expect("update status");

    let recent = scans::list_recent(&db, 10).expect("list recent");
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].files_processed, 2);
    assert_eq!(recent[0].status, ScanStatus::Completed);

    // Batch insert files
    let f1 = sample_file(scan.id, "/tmp/scan_root/a.log", 1024, Some("log"));
    let f2 = sample_file(scan.id, "/tmp/scan_root/b.bin", 2048, Some("bin"));
    files::insert_batch(&mut db, &[f1.clone(), f2.clone()]).expect("insert batch");

    assert_eq!(files::count_by_scan(&db, scan.id).unwrap(), 2);
    assert_eq!(
        files::find_by_path(&db, scan.id, &f1.path)
            .unwrap()
            .unwrap()
            .id,
        f1.id
    );
    assert_eq!(
        files::find_by_extension(&db, scan.id, "bin", 10)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(files::list_by_scan(&db, scan.id, 1, 0).unwrap().len(), 1);

    // Foreign key enforcement: inserting file for nonexistent scan_id must fail.
    let orphan = sample_file(Uuid::new_v4(), "/tmp/orphan", 10, None);
    let fk_err = files::insert_batch(&mut db, &[orphan]).unwrap_err();
    assert!(matches!(fk_err, DbError::ConstraintViolation(_)));

    // Unique constraint on (scan_id, path) and transaction rollback on batch failure.
    let f3 = sample_file(scan.id, "/tmp/scan_root/c.txt", 500, Some("txt"));
    let dup_path = sample_file(scan.id, "/tmp/scan_root/a.log", 999, Some("log"));
    let tx_err = files::insert_batch(&mut db, &[f3.clone(), dup_path]).unwrap_err();
    assert!(matches!(tx_err, DbError::ConstraintViolation(_)));
    // Because the batch ran in a transaction, f3 must have been rolled back.
    assert_eq!(files::count_by_scan(&db, scan.id).unwrap(), 2);
    assert!(
        files::find_by_path(&db, scan.id, &f3.path)
            .unwrap()
            .is_none()
    );

    // Explicit deletion of file entries & eligible scan
    assert_eq!(files::delete_by_scan(&db, scan.id).unwrap(), 2);
    scans::delete_eligible(&db, scan.id).expect("delete completed scan");
    assert!(scans::get_by_id(&db, scan.id).unwrap().is_none());
}

#[test]
fn duplicate_groups_and_cleanup_history_integrity() {
    let dir = TempDir::new().expect("temp dir");
    let db_path = dir.path().join("diskpilot.db");
    let mut db = Database::open(&db_path).expect("open database");

    let scan = ScanSession::new(PathBuf::from("/tmp/dup_root")).expect("valid scan");
    scans::create(&db, &scan).unwrap();

    let f1 = sample_file(scan.id, "/tmp/dup_root/one.bin", 512, Some("bin"));
    let f2 = sample_file(scan.id, "/tmp/dup_root/two.bin", 512, Some("bin"));
    files::insert_batch(&mut db, &[f1.clone(), f2.clone()]).unwrap();

    let group = DuplicateGroup {
        id: Uuid::new_v4(),
        scan_id: scan.id,
        algorithm: HashAlgorithm::Blake3,
        content_hash: "deadbeef".repeat(8),
        file_size: 512,
        entry_ids: vec![f1.id, f2.id],
        detected_at: Utc::now(),
        status: DuplicateGroupStatus::Detected,
    };
    duplicates::insert_group(&mut db, &group).expect("insert duplicate group");

    let fetched = duplicates::get_by_id(&db, group.id)
        .unwrap()
        .expect("group exists");
    assert_eq!(fetched.entry_ids.len(), 2);
    assert!(fetched.entry_ids.contains(&f1.id));
    assert!(fetched.entry_ids.contains(&f2.id));
    assert_eq!(
        duplicates::list_by_scan(&db, scan.id, 10, 0).unwrap().len(),
        1
    );

    // Cleanup record referencing f1
    let record = CleanupRecord {
        id: Uuid::new_v4(),
        file_entry_id: Some(f1.id),
        original_path: f1.path.clone(),
        destination_path: Some(PathBuf::from("/tmp/quarantine/one.bin")),
        restore_target_path: None,
        size_bytes: 512,
        modified_at: None,
        file_identity: None,
        volume_root: Some(PathBuf::from("/tmp")),
        operation_type: CleanupOperationType::MoveToQuarantine,
        status: CleanupStatus::Completed,
        created_at: Utc::now(),
        updated_at: Utc::now(),
        completed_at: Some(Utc::now()),
        error_message: None,
        recovery_note: None,
    };
    cleanup::create(&db, &record).expect("create cleanup record");
    assert_eq!(cleanup::list_recoverable(&db, 10).unwrap().len(), 1);

    // Deleting file entries must NOT destroy cleanup history (ON DELETE SET NULL).
    files::delete_by_scan(&db, scan.id).unwrap();
    let preserved = cleanup::get_by_id(&db, record.id)
        .unwrap()
        .expect("cleanup record preserved");
    assert!(preserved.file_entry_id.is_none());

    // Mark restored and verify it is no longer listed as recoverable.
    cleanup::update_status(
        &db,
        record.id,
        CleanupStatus::Restored,
        None,
        Some(Utc::now()),
        None,
    )
    .expect("update cleanup status");
    assert_eq!(cleanup::list_recoverable(&db, 10).unwrap().len(), 0);
    assert_eq!(cleanup::list_history(&db, 10, 0).unwrap().len(), 1);
}

#[test]
fn settings_and_exclusions_persist_across_reopen() {
    let dir = TempDir::new().expect("temp dir");
    let db_path = dir.path().join("diskpilot.db");

    let excl = ScanExclusion::new(
        ".git".to_owned(),
        ExclusionType::Pattern,
        true,
        Some("Git metadata".to_owned()),
    )
    .unwrap();

    {
        let db = Database::open(&db_path).expect("open db");
        let custom = ApplicationSettings {
            theme: ThemePreference::Dark,
            max_scan_concurrency: 8,
            include_hidden: true,
            ..ApplicationSettings::default()
        };
        settings::save(&db, &custom).expect("save settings");
        exclusions::create(&db, &excl).expect("create exclusion");

        // Duplicate exclusion must trigger ConstraintViolation.
        let dup_excl =
            ScanExclusion::new(".git".to_owned(), ExclusionType::Pattern, true, None).unwrap();
        assert!(matches!(
            exclusions::create(&db, &dup_excl).unwrap_err(),
            DbError::ConstraintViolation(_)
        ));
    }

    // Reopen and verify persistence
    {
        let db = Database::open(&db_path).expect("reopen db");
        let loaded_settings = settings::load(&db).unwrap().expect("settings persisted");
        assert_eq!(loaded_settings.theme, ThemePreference::Dark);
        assert_eq!(loaded_settings.max_scan_concurrency, 8);
        assert!(loaded_settings.include_hidden);

        let mut list = exclusions::list_all(&db).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].value, ".git");

        list[0].enabled = false;
        exclusions::update(&db, &list[0]).expect("update exclusion");
        assert!(!exclusions::list_all(&db).unwrap()[0].enabled);

        exclusions::delete(&db, list[0].id).expect("delete exclusion");
        assert!(exclusions::list_all(&db).unwrap().is_empty());

        let restored = settings::restore_defaults(&db).expect("restore defaults");
        assert_eq!(restored.theme, ThemePreference::System);
        assert!(!restored.follow_symlinks);
    }
}

#[test]
fn recovery_handles_legacy_records_without_restore_target_path() {
    let dir = TempDir::new().expect("temp dir");
    let db_path = dir.path().join("legacy_recovery.db");
    let db = Database::open(&db_path).expect("open db");

    let orig = dir.path().join("legacy_restored.txt");
    let qpath = dir.path().join("legacy_q.txt");
    std::fs::write(&orig, b"data").unwrap();

    let now = Utc::now();
    let rec = CleanupRecord {
        id: Uuid::new_v4(),
        file_entry_id: None,
        original_path: orig,
        destination_path: Some(qpath),
        restore_target_path: None,
        size_bytes: 4,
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
    cleanup::create(&db, &rec).unwrap();

    let report = diskpilot::cleanup::recover_interrupted_operations(&db).unwrap();
    assert_eq!(report.inspected_count, 1);
    assert_eq!(
        cleanup::get_by_id(&db, rec.id).unwrap().unwrap().status,
        CleanupStatus::Restored
    );
}
