use std::fs;
use std::path::PathBuf;

use chrono::{Duration, Utc};
use uuid::Uuid;

use diskpilot::analysis::compute_directory_sizes;
use diskpilot::discovery::{
    DiscoveryConfig, LargeFileQuery, TempConfidence, find_empty_directories, find_large_files,
    find_old_files, find_temporary_files, run_discovery,
};
use diskpilot::domain::file_entry::{EntryType, FileEntry};
use diskpilot::domain::scan::{ScanSession, ScanStatus};

fn entry_file(
    scan_id: Uuid,
    path: &str,
    size_bytes: u64,
    modified_at: Option<chrono::DateTime<Utc>>,
) -> FileEntry {
    let p = PathBuf::from(path);
    let file_name = p.file_name().unwrap().to_string_lossy().into_owned();
    let extension = p.extension().map(|e| e.to_string_lossy().into_owned());
    FileEntry {
        id: Uuid::new_v4(),
        scan_id,
        path: p,
        file_name,
        extension,
        size_bytes,
        entry_type: EntryType::RegularFile,
        created_at: None,
        modified_at,
        accessed_at: None,
        content_hash: None,
        is_hidden: false,
        is_symlink: false,
    }
}

fn entry_dir(scan_id: Uuid, path: &str) -> FileEntry {
    let p = PathBuf::from(path);
    let file_name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_owned());
    FileEntry {
        id: Uuid::new_v4(),
        scan_id,
        path: p,
        file_name,
        extension: None,
        size_bytes: 0,
        entry_type: EntryType::Directory,
        created_at: None,
        modified_at: None,
        accessed_at: None,
        content_hash: None,
        is_hidden: false,
        is_symlink: false,
    }
}

#[test]
fn large_old_temporary_and_empty_directory_discovery() {
    let now = Utc::now();
    let mut scan = ScanSession::new(PathBuf::from("/workspace")).unwrap();
    scan.status = ScanStatus::Completed;

    let entries = vec![
        entry_dir(scan.id, "/workspace"),
        entry_dir(scan.id, "/workspace/empty"),
        entry_dir(scan.id, "/workspace/logs"),
        entry_file(
            scan.id,
            "/workspace/big.iso",
            100 * 1024 * 1024,
            Some(now - Duration::days(200)),
        ),
        entry_file(
            scan.id,
            "/workspace/small_old.txt",
            512,
            Some(now - Duration::days(400)),
        ),
        entry_file(scan.id, "/workspace/no_timestamp.dat", 1024, None),
        entry_file(scan.id, "/workspace/logs/app.tmp", 4096, Some(now)),
        entry_file(scan.id, "/workspace/logs/trace.log", 2048, Some(now)),
        entry_file(scan.id, "/workspace/logs/custom.cachex", 1024, Some(now)),
        // Protected system path must not be classified as temporary
        entry_file(scan.id, "C:/Windows/System32/kernel.tmp", 1024, Some(now)),
    ];

    // Large files
    let large = find_large_files(
        &entries,
        &LargeFileQuery {
            min_size_bytes: 50 * 1024 * 1024,
            ..LargeFileQuery::default()
        },
    );
    assert_eq!(large.len(), 1);
    assert_eq!(large[0].file_name, "big.iso");

    // Old files (missing timestamps excluded and counted)
    let old = find_old_files(&entries, 180, now, None, None, 100);
    assert_eq!(old.findings.len(), 2);
    assert_eq!(old.missing_timestamp_count, 1);
    assert_eq!(old.findings[0].entry.file_name, "small_old.txt");

    // Temporary files (Strong, Possible, UserDefined, excluding System32)
    let temps = find_temporary_files(&entries, &["*.cachex".to_owned()], 100);
    assert_eq!(temps.len(), 3);
    assert!(
        temps
            .iter()
            .any(|t| { t.entry.file_name == "app.tmp" && t.confidence == TempConfidence::Strong })
    );
    assert!(
        temps.iter().any(|t| {
            t.entry.file_name == "trace.log" && t.confidence == TempConfidence::Possible
        })
    );
    assert!(temps.iter().any(|t| {
        t.entry.file_name == "custom.cachex" && t.confidence == TempConfidence::UserDefined
    }));
    assert!(!temps.iter().any(|t| t.entry.file_name == "kernel.tmp"));

    // Empty directories
    let dir_stats = compute_directory_sizes(&scan, &entries);
    let empty_dirs = find_empty_directories(&scan, &dir_stats);
    assert_eq!(empty_dirs.len(), 1);
    assert_eq!(empty_dirs[0].path, PathBuf::from("/workspace/empty"));
    assert!(empty_dirs[0].scan_complete);

    // Combined discovery
    let combined = run_discovery(&scan, &entries, &dir_stats, &DiscoveryConfig::default());
    assert_eq!(combined.large_files.len(), 1);
    assert_eq!(combined.empty_directories.len(), 1);
}

#[cfg(unix)]
#[test]
fn broken_symbolic_links_and_loops_detected_without_following() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::TempDir::new().unwrap();
    let root = dir.path();

    fs::write(root.join("real.txt"), b"ok").unwrap();
    symlink(root.join("real.txt"), root.join("valid_link")).unwrap();
    symlink(root.join("missing.txt"), root.join("broken_link")).unwrap();
    symlink(root.join("loop_a"), root.join("loop_b")).unwrap();
    symlink(root.join("loop_b"), root.join("loop_a")).unwrap();

    let mut scan = ScanSession::new(root.to_path_buf()).unwrap();
    scan.status = ScanStatus::Completed;

    let mk_link = |name: &str| FileEntry {
        id: Uuid::new_v4(),
        scan_id: scan.id,
        path: root.join(name),
        file_name: name.to_owned(),
        extension: None,
        size_bytes: 0,
        entry_type: EntryType::SymbolicLink,
        created_at: None,
        modified_at: None,
        accessed_at: None,
        content_hash: None,
        is_hidden: false,
        is_symlink: true,
    };

    let entries = vec![
        mk_link("valid_link"),
        mk_link("broken_link"),
        mk_link("loop_a"),
    ];

    let broken = diskpilot::discovery::find_broken_links(&entries);
    assert_eq!(broken.len(), 2);
    assert!(
        broken
            .iter()
            .any(|b| b.link_path == root.join("broken_link"))
    );
    assert!(broken.iter().any(|b| b.link_path == root.join("loop_a")));
    assert!(
        !broken
            .iter()
            .any(|b| b.link_path == root.join("valid_link"))
    );
}

#[test]
fn broken_links_handles_nonexistent_link_path_gracefully() {
    let dir = tempfile::TempDir::new().unwrap();
    let missing = dir.path().join("nonexistent_link");
    let _ = fs::create_dir_all(dir.path());

    let entry = FileEntry {
        id: Uuid::new_v4(),
        scan_id: Uuid::new_v4(),
        path: missing.clone(),
        file_name: "nonexistent_link".to_owned(),
        extension: None,
        size_bytes: 0,
        entry_type: EntryType::SymbolicLink,
        created_at: None,
        modified_at: None,
        accessed_at: None,
        content_hash: None,
        is_hidden: false,
        is_symlink: true,
    };

    let broken = diskpilot::discovery::find_broken_links(&[entry]);
    assert_eq!(broken.len(), 1);
    assert_eq!(broken[0].link_path, missing);
}
