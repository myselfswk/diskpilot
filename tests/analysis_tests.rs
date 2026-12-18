use std::path::PathBuf;

use chrono::Utc;
use uuid::Uuid;

use diskpilot::analysis::{FileCategory, analyze_scan, classify_extension, layout_children};
use diskpilot::domain::file_entry::{EntryType, FileEntry};
use diskpilot::domain::scan::{ScanSession, ScanStatus};

fn make_dir(scan_id: Uuid, path: &str) -> FileEntry {
    let p = PathBuf::from(path);
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_owned());
    FileEntry {
        id: Uuid::new_v4(),
        scan_id,
        path: p,
        file_name: name,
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

fn make_file(scan_id: Uuid, path: &str, size_bytes: u64, hidden: bool) -> FileEntry {
    let p = PathBuf::from(path);
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_owned());
    let ext = p.extension().map(|e| e.to_string_lossy().into_owned());
    FileEntry {
        id: Uuid::new_v4(),
        scan_id,
        path: p,
        file_name: name,
        extension: ext,
        size_bytes,
        entry_type: EntryType::RegularFile,
        created_at: None,
        modified_at: Some(Utc::now()),
        accessed_at: None,
        content_hash: None,
        is_hidden: hidden,
        is_symlink: false,
    }
}

#[test]
fn nested_directory_aggregation_direct_vs_recursive_and_empty_dirs() {
    let mut scan = ScanSession::new(PathBuf::from("/root")).unwrap();
    scan.status = ScanStatus::Completed;

    let entries = vec![
        make_dir(scan.id, "/root"),
        make_dir(scan.id, "/root/sub"),
        make_dir(scan.id, "/root/sub/deep"),
        make_dir(scan.id, "/root/empty_dir"),
        make_file(scan.id, "/root/top.txt", 100, false),
        make_file(scan.id, "/root/sub/mid.png", 250, false),
        make_file(scan.id, "/root/sub/deep/leaf.rs", 500, true),
        make_file(scan.id, "/root/sub/deep/zero.tmp", 0, false),
    ];

    let report = analyze_scan(&scan, &entries);

    let root = report.directories.get(&PathBuf::from("/root")).unwrap();
    assert_eq!(root.direct_bytes, 100);
    assert_eq!(root.recursive_bytes, 850);
    assert_eq!(root.direct_files, 1);
    assert_eq!(root.recursive_files, 4);
    assert!(!root.is_empty);
    assert!(root.is_complete);

    let sub = report.directories.get(&PathBuf::from("/root/sub")).unwrap();
    assert_eq!(sub.direct_bytes, 250);
    assert_eq!(sub.recursive_bytes, 750);
    assert_eq!(sub.direct_files, 1);
    assert_eq!(sub.recursive_files, 3);

    let empty = report
        .directories
        .get(&PathBuf::from("/root/empty_dir"))
        .unwrap();
    assert!(empty.is_empty);
    assert_eq!(empty.recursive_bytes, 0);

    // Storage statistics
    let stats = &report.statistics;
    assert_eq!(stats.total_files, 4);
    assert_eq!(stats.total_directories, 4);
    assert_eq!(stats.total_indexed_bytes, 850);
    assert_eq!(stats.average_file_bytes, 850 / 4);
    assert_eq!(stats.hidden_file_count, 1);
    assert_eq!(stats.hidden_file_bytes, 500);
    assert_eq!(stats.empty_directory_count, 1);
    assert_eq!(stats.largest_file.as_ref().unwrap().size_bytes, 500);

    // Treemap excludes zero-size entries from visual layout while keeping underlying sizes.
    let tree = report.treemap.expect("treemap built");
    assert_eq!(tree.root_node().total_bytes, 850);
    let deep_id = tree
        .nodes
        .iter()
        .find(|n| n.path == std::path::Path::new("/root/sub/deep"))
        .unwrap()
        .id;
    let visual = tree.visual_children(deep_id);
    assert_eq!(visual.len(), 1); // zero.tmp excluded from visual layout
    let rects = layout_children(&tree, tree.root, 0.0, 0.0, 400.0, 200.0);
    assert_eq!(rects.len(), 2); // sub (750) and top.txt (100); empty_dir (0) excluded
}

#[test]
fn file_type_classification_and_incomplete_scan_handling() {
    assert_eq!(classify_extension(Some("pdf")), FileCategory::Documents);
    assert_eq!(classify_extension(Some("PNG")), FileCategory::Images);
    assert_eq!(classify_extension(Some("mp4")), FileCategory::Videos);
    assert_eq!(classify_extension(Some("flac")), FileCategory::Audio);
    assert_eq!(classify_extension(Some("zip")), FileCategory::Archives);
    assert_eq!(classify_extension(Some("exe")), FileCategory::Applications);
    assert_eq!(classify_extension(Some("rs")), FileCategory::Development);
    assert_eq!(classify_extension(Some("sqlite")), FileCategory::Databases);
    assert_eq!(classify_extension(Some("dll")), FileCategory::System);
    assert_eq!(
        classify_extension(Some("unknownext123")),
        FileCategory::Other
    );
    assert_eq!(classify_extension(None), FileCategory::Other);

    let mut incomplete = ScanSession::new(PathBuf::from("/partial")).unwrap();
    incomplete.status = ScanStatus::Cancelled;
    incomplete.error_count = 2;

    let entries = vec![
        make_dir(incomplete.id, "/partial"),
        make_file(incomplete.id, "/partial/a.bin", 1024, false),
    ];

    let report = analyze_scan(&incomplete, &entries);
    assert!(!report.statistics.scan_complete);
    assert_eq!(report.statistics.scan_error_count, 2);
    assert!(
        !report
            .directories
            .get(&PathBuf::from("/partial"))
            .unwrap()
            .is_complete
    );
}
