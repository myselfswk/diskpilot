use std::path::PathBuf;

use chrono::{TimeZone, Utc};
use uuid::Uuid;

use diskpilot::config::ThemePreference;
use diskpilot::domain::cleanup::{CleanupOperationType, CleanupRecord, CleanupStatus};
use diskpilot::domain::duplicate::{DuplicateGroup, DuplicateGroupStatus, HashAlgorithm};
use diskpilot::domain::exclusion::{ExclusionType, ScanExclusion};
use diskpilot::domain::file_entry::{EntryType, FileEntry};
use diskpilot::domain::scan::{ScanSession, ScanStatus};
use diskpilot::domain::settings::ApplicationSettings;

#[test]
fn scan_status_serialization_round_trip() {
    let statuses = [
        ScanStatus::Pending,
        ScanStatus::Running,
        ScanStatus::Completed,
        ScanStatus::Cancelled,
        ScanStatus::Failed,
    ];
    for status in statuses {
        let json = serde_json::to_string(&status).expect("serialize ScanStatus");
        let parsed: ScanStatus = serde_json::from_str(&json).expect("deserialize ScanStatus");
        assert_eq!(parsed, status);
        assert_eq!(status.as_str().parse::<ScanStatus>().unwrap(), status);
    }
}

#[test]
fn file_entry_serialization_and_optional_metadata() {
    let entry = FileEntry {
        id: Uuid::new_v4(),
        scan_id: Uuid::new_v4(),
        path: PathBuf::from("/tmp/example.txt"),
        file_name: "example.txt".to_owned(),
        extension: Some("txt".to_owned()),
        size_bytes: 4096,
        entry_type: EntryType::RegularFile,
        created_at: None,
        modified_at: Some(Utc.with_ymd_and_hms(2026, 12, 1, 10, 0, 0).unwrap()),
        accessed_at: None,
        content_hash: None,
        is_hidden: false,
        is_symlink: false,
    };

    let json = serde_json::to_string(&entry).expect("serialize FileEntry");
    let decoded: FileEntry = serde_json::from_str(&json).expect("deserialize FileEntry");
    assert_eq!(decoded, entry);
    assert!(decoded.created_at.is_none());
    assert!(decoded.content_hash.is_none());
}

#[test]
fn scan_session_validation_and_uuid_generation() {
    assert!(ScanSession::new(PathBuf::new()).is_err());

    let s1 = ScanSession::new(PathBuf::from("/Users/test")).expect("valid scan");
    let s2 = ScanSession::new(PathBuf::from("/Users/test")).expect("valid scan");
    assert_ne!(s1.id, s2.id);
    assert_eq!(s1.status, ScanStatus::Pending);
    assert!(s1.validate().is_ok());

    let mut invalid_ts = s1;
    invalid_ts.completed_at = Some(invalid_ts.started_at - chrono::Duration::seconds(10));
    assert!(invalid_ts.validate().is_err());
}

#[test]
fn settings_defaults_are_conservative_and_validated() {
    let defaults = ApplicationSettings::default();
    assert_eq!(defaults.theme, ThemePreference::System);
    assert!(!defaults.follow_symlinks);
    assert!(!defaults.include_hidden);
    assert_eq!(
        defaults.default_cleanup_mode,
        CleanupOperationType::MoveToTrash
    );
    assert!(defaults.validate().is_ok());

    let unsafe_cleanup = ApplicationSettings {
        default_cleanup_mode: CleanupOperationType::PermanentDelete,
        ..defaults.clone()
    };
    assert!(unsafe_cleanup.validate().is_err());

    let zero_concurrency = ApplicationSettings {
        max_scan_concurrency: 0,
        ..defaults
    };
    assert!(zero_concurrency.validate().is_err());
}

#[test]
fn exclusion_and_duplicate_and_cleanup_validation() {
    assert!(ScanExclusion::new("   ".to_owned(), ExclusionType::Pattern, true, None).is_err());
    let excl = ScanExclusion::new(
        "node_modules".to_owned(),
        ExclusionType::Pattern,
        true,
        Some("Skip JS dependencies".to_owned()),
    )
    .expect("valid exclusion");
    assert!(excl.validate().is_ok());

    let bad_group = DuplicateGroup {
        id: Uuid::new_v4(),
        scan_id: Uuid::new_v4(),
        algorithm: HashAlgorithm::Blake3,
        content_hash: "abc".to_owned(),
        file_size: 100,
        entry_ids: vec![Uuid::new_v4()], // fewer than 2 entries
        detected_at: Utc::now(),
        status: DuplicateGroupStatus::Detected,
    };
    assert!(bad_group.validate().is_err());

    let bad_cleanup = CleanupRecord {
        id: Uuid::new_v4(),
        file_entry_id: None,
        original_path: PathBuf::new(),
        destination_path: None,
        restore_target_path: None,
        size_bytes: 0,
        modified_at: None,
        file_identity: None,
        volume_root: None,
        operation_type: CleanupOperationType::MoveToQuarantine,
        status: CleanupStatus::Pending,
        created_at: Utc::now(),
        updated_at: Utc::now(),
        completed_at: None,
        error_message: None,
        recovery_note: None,
    };
    assert!(bad_cleanup.validate().is_err());
}
