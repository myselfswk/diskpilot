use std::path::PathBuf;
use std::sync::Arc;

use chrono::{Duration, Utc};
use uuid::Uuid;

use diskpilot::analysis::{FileCategory, analyze_scan, layout_children};
use diskpilot::app::{resolve_global_shortcut, validate_reveal_path};
use diskpilot::cleanup::CleanupCandidate;
use diskpilot::config::{
    AppConfig, ConfigLoadOutcome, ExplorerSortColumn, WorkspaceConfig, load_config, save_config,
};
use diskpilot::core::events::AppCommand;
use diskpilot::core::state::{
    AppState, DuplicateSortBy, ExplorerSortBy, ExplorerTreeIndex, NavSection,
};
use diskpilot::db::Database;
use diskpilot::discovery::{DiscoveryConfig, run_discovery};
use diskpilot::domain::cleanup::{CleanupOperationType, CleanupRecord, CleanupStatus};
use diskpilot::domain::duplicate::{DuplicateGroup, DuplicateGroupStatus, HashAlgorithm};
use diskpilot::domain::file_entry::{EntryType, FileEntry};
use diskpilot::domain::scan::{ScanSession, ScanStatus};
use diskpilot::duplicates::{DuplicateDetectionReport, DuplicateGroupSummary};
use diskpilot::platform::{PlatformInfo, VolumeDescriptor};
use diskpilot::ui::analysis_view::treemap_breadcrumbs;
use diskpilot::ui::cleanup_view::{
    candidate_category, collect_review_candidates, compute_cleanup_selection_summary,
    compute_quarantine_overview, is_record_restorable,
};
use diskpilot::ui::dashboard::{ActivityKind, collect_recent_activity, compute_dashboard_storage};
use diskpilot::ui::discovery_view::compute_discovery_summary;
use diskpilot::ui::disks_view::{find_volume_scan, volume_presentation};
use diskpilot::ui::duplicates_view::{compute_duplicate_summary, filter_and_sort_duplicate_groups};
use diskpilot::ui::explorer_view::{
    apply_row_selection, filter_and_sort_entries, filter_and_sort_entries_ex, handle_explorer_key,
};
use diskpilot::ui::shell::{available_palette_commands, filter_palette_commands, shortcut_label};

fn mk_file(scan_id: Uuid, path: &str, size: u64, age_days: i64) -> FileEntry {
    let p = PathBuf::from(path);
    FileEntry {
        id: Uuid::new_v4(),
        scan_id,
        path: p.clone(),
        file_name: p.file_name().unwrap().to_string_lossy().into_owned(),
        extension: p.extension().map(|e| e.to_string_lossy().into_owned()),
        size_bytes: size,
        entry_type: EntryType::RegularFile,
        created_at: None,
        modified_at: Some(Utc::now() - Duration::days(age_days)),
        accessed_at: None,
        content_hash: None,
        is_hidden: false,
        is_symlink: false,
    }
}

#[test]
fn volume_presentation_handles_known_and_unknown_capacities() {
    let vol = VolumeDescriptor {
        id: Some("C:\\".to_owned()),
        mount_point: PathBuf::from("C:\\"),
        display_name: Some("System".to_owned()),
        total_bytes: Some(1000),
        available_bytes: Some(250),
        filesystem_type: Some("NTFS".to_owned()),
        is_read_only: Some(false),
        is_removable: Some(false),
    };
    let pres = volume_presentation(&vol);
    assert_eq!(pres.used_bytes, Some(750));
    assert!((pres.usage_fraction.unwrap() - 0.75).abs() < 0.001);
    assert_eq!(pres.kind_label, "Fixed");

    let unknown = VolumeDescriptor {
        id: Some("E:\\".to_owned()),
        mount_point: PathBuf::from("E:\\"),
        display_name: None,
        total_bytes: None,
        available_bytes: None,
        filesystem_type: None,
        is_read_only: Some(true),
        is_removable: Some(true),
    };
    let pres_u = volume_presentation(&unknown);
    assert_eq!(pres_u.used_bytes, None);
    assert_eq!(pres_u.usage_fraction, None);
    assert_eq!(pres_u.kind_label, "Removable • Read-Only");
}

#[test]
fn file_explorer_filtering_searching_and_sorting() {
    let scan_id = Uuid::new_v4();
    let entries = vec![
        mk_file(scan_id, "/root/alpha.txt", 100, 10),
        mk_file(scan_id, "/root/beta.png", 5000, 1),
        mk_file(scan_id, "/root/sub/gamma.log", 2000, 50),
    ];

    // Directory-scoped (only /root)
    let root_only = filter_and_sort_entries(
        &entries,
        Some(PathBuf::from("/root").as_path()),
        "",
        None,
        None,
        None,
        ExplorerSortBy::SizeDesc,
    );
    assert_eq!(root_only, vec![1, 0]);

    // Global search across subdirectories
    let search = filter_and_sort_entries(
        &entries,
        Some(PathBuf::from("/root").as_path()),
        "gamma",
        None,
        None,
        None,
        ExplorerSortBy::NameAsc,
    );
    assert_eq!(search, vec![2]);

    // Category + min_bytes filter
    let images = filter_and_sort_entries(
        &entries,
        Some(PathBuf::from("/root").as_path()),
        "",
        Some(FileCategory::Images),
        Some(1024),
        None,
        ExplorerSortBy::NameAsc,
    );
    assert_eq!(images, vec![1]);
}

#[test]
fn treemap_layout_is_deterministic() {
    let mut scan = ScanSession::new(PathBuf::from("/root")).unwrap();
    scan.status = ScanStatus::Completed;
    let entries = vec![
        mk_file(scan.id, "/root/a.bin", 300, 1),
        mk_file(scan.id, "/root/b.bin", 100, 1),
    ];
    let report = analyze_scan(&scan, &entries);
    let tree = report.treemap.expect("treemap exists");
    let r1 = layout_children(&tree, tree.root, 0.0, 0.0, 400.0, 200.0);
    let r2 = layout_children(&tree, tree.root, 0.0, 0.0, 400.0, 200.0);
    assert_eq!(r1, r2);
    assert_eq!(r1.len(), 2);
}

#[test]
fn app_state_defaults_and_review_candidates_never_auto_select() {
    let db = Database::open_in_memory().unwrap();
    let mut state = AppState::new(
        PlatformInfo::detect(),
        None,
        ConfigLoadOutcome::NotFoundUseDefaults(Default::default()),
        None,
        Ok(db),
        None,
        Vec::new(),
    );

    assert_eq!(state.active_section, NavSection::Dashboard);
    assert!(state.cleanup_selected_paths.is_empty());
    assert_eq!(NavSection::ALL.len(), 9);
    assert!(NavSection::ALL.iter().all(|s| s.is_implemented()));

    let mut scan = ScanSession::new(PathBuf::from("/root")).unwrap();
    scan.status = ScanStatus::Completed;
    let entries = vec![mk_file(scan.id, "/root/temp.tmp", 1024, 1)];
    let analysis = analyze_scan(&scan, &entries);
    let discovery = run_discovery(
        &scan,
        &entries,
        &analysis.directories,
        &DiscoveryConfig::default(),
    );
    state.discovery_report = Some(Arc::new(discovery));

    let candidates = collect_review_candidates(&state);
    assert_eq!(candidates.len(), 1);
    assert!(state.cleanup_selected_paths.is_empty());
}

#[test]
fn command_palette_lists_real_commands_and_filters_accurately() {
    let db = Database::open_in_memory().unwrap();
    let state = AppState::new(
        PlatformInfo::detect(),
        None,
        ConfigLoadOutcome::NotFoundUseDefaults(Default::default()),
        None,
        Ok(db),
        None,
        Vec::new(),
    );

    let all = available_palette_commands(&state);
    assert!(all.len() >= 12);

    let explorer = filter_palette_commands(&all, "explorer");
    assert!(explorer.iter().any(|c| c.label.contains("File Explorer")));

    let none = filter_palette_commands(&all, "nonexistent_command_xyz");
    assert!(none.is_empty());
}

#[test]
fn workspace_preferences_persist_in_app_config() {
    let dir = tempfile::TempDir::new().unwrap();
    let cfg_path = dir.path().join("config.json");

    let cfg = AppConfig {
        workspace: WorkspaceConfig {
            show_nav_pane: false,
            show_inspector: false,
            nav_pane_width: 245.0,
            inspector_width: 310.0,
            ..WorkspaceConfig::default()
        },
        ..AppConfig::default()
    };

    save_config(&cfg_path, &cfg).unwrap();
    match load_config(&cfg_path) {
        ConfigLoadOutcome::Loaded(loaded) => {
            assert!(!loaded.workspace.show_nav_pane);
            assert!(!loaded.workspace.show_inspector);
            assert!((loaded.workspace.nav_pane_width - 245.0).abs() < 0.01);
            assert!((loaded.workspace.inspector_width - 310.0).abs() < 0.01);
        }
        other => panic!("expected Loaded, got {other:?}"),
    }
}

fn mk_dir(scan_id: Uuid, path: &str) -> FileEntry {
    let p = PathBuf::from(path);
    FileEntry {
        id: Uuid::new_v4(),
        scan_id,
        path: p.clone(),
        file_name: p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_owned()),
        extension: None,
        size_bytes: 0,
        entry_type: EntryType::Directory,
        created_at: None,
        modified_at: Some(Utc::now()),
        accessed_at: None,
        content_hash: None,
        is_hidden: false,
        is_symlink: false,
    }
}

#[test]
fn explorer_tree_index_builds_sorted_hierarchy() {
    let scan_id = Uuid::new_v4();
    let root = PathBuf::from("/scan_root");
    let entries = vec![
        mk_dir(scan_id, "/scan_root/zeta"),
        mk_dir(scan_id, "/scan_root/alpha"),
        mk_dir(scan_id, "/scan_root/alpha/nested"),
        mk_file(scan_id, "/scan_root/alpha/readme.txt", 128, 1),
    ];

    let tree = ExplorerTreeIndex::build(root.clone(), &entries);
    let root_children = tree.children_by_parent.get(&root).unwrap();
    assert_eq!(root_children.len(), 2);
    // Case-insensitive alphabetical order: alpha before zeta
    assert_eq!(entries[root_children[0]].file_name, "alpha");
    assert_eq!(entries[root_children[1]].file_name, "zeta");

    let alpha_children = tree
        .children_by_parent
        .get(&PathBuf::from("/scan_root/alpha"))
        .unwrap();
    assert_eq!(alpha_children.len(), 1);
    assert_eq!(entries[alpha_children[0]].file_name, "nested");
}

#[test]
fn explorer_selection_ctrl_shift_and_keyboard_navigation() {
    let dir = tempfile::TempDir::new().unwrap();
    let db = Database::open_in_memory().unwrap();
    let mut state = AppState::new(
        PlatformInfo::detect(),
        None,
        ConfigLoadOutcome::NotFoundUseDefaults(Default::default()),
        None,
        Ok(db),
        None,
        Vec::new(),
    );

    let scan_id = Uuid::new_v4();
    let entries = vec![
        mk_dir(scan_id, "/root/docs"),
        mk_file(scan_id, "/root/a.txt", 100, 1),
        mk_file(scan_id, "/root/b.txt", 200, 2),
        mk_file(scan_id, "/root/c.txt", 300, 3),
    ];
    state.indexed_entries = Arc::new(entries);
    state.explorer_cached_indices = vec![0, 1, 2, 3];

    // Single click row 1 (a.txt)
    apply_row_selection(&mut state, 1, false, false);
    assert_eq!(state.explorer_selected_entry, Some(1));
    assert_eq!(state.explorer_selected_paths.len(), 1);

    // Shift+click row 3 -> selects rows 1..=3
    apply_row_selection(&mut state, 3, false, true);
    assert_eq!(state.explorer_selected_paths.len(), 3);

    // Ctrl+click row 2 -> toggles row 2 off
    apply_row_selection(&mut state, 2, true, false);
    assert_eq!(state.explorer_selected_paths.len(), 2);
    assert!(
        !state
            .explorer_selected_paths
            .contains(&PathBuf::from("/root/b.txt"))
    );

    // Keyboard: ArrowUp from row 2 -> row 1, ArrowUp -> row 0 (docs dir), Enter -> navigates
    let _ = handle_explorer_key(&mut state, eframe::egui::Key::ArrowUp);
    let _ = handle_explorer_key(&mut state, eframe::egui::Key::ArrowUp);
    assert_eq!(state.explorer_selected_entry, Some(0));
    let cmd = handle_explorer_key(&mut state, eframe::egui::Key::Enter);
    assert!(matches!(
        cmd,
        Some(AppCommand::ExplorerNavigateTo(p)) if p == std::path::Path::new("/root/docs")
    ));

    // Escape clears selection
    let _ = handle_explorer_key(&mut state, eframe::egui::Key::Escape);
    assert!(state.explorer_selected_paths.is_empty());
    assert_eq!(state.explorer_selected_entry, None);
    drop(dir);
}

#[test]
fn explorer_bidirectional_sorting_and_scoped_search() {
    let scan_id = Uuid::new_v4();
    let entries = vec![
        mk_file(scan_id, "/root/a.txt", 100, 10),
        mk_file(scan_id, "/root/b.png", 5000, 1),
        mk_file(scan_id, "/root/sub/c.txt", 2500, 5),
    ];

    // Name descending
    let name_desc = filter_and_sort_entries_ex(
        &entries,
        None,
        None,
        "",
        false,
        None,
        None,
        None,
        ExplorerSortColumn::Name,
        false,
    );
    assert_eq!(name_desc, vec![2, 1, 0]);

    // Size ascending
    let size_asc = filter_and_sort_entries_ex(
        &entries,
        None,
        None,
        "",
        false,
        None,
        None,
        None,
        ExplorerSortColumn::Size,
        true,
    );
    assert_eq!(size_asc, vec![0, 2, 1]);

    // Scoped search inside /root/sub only
    let scoped = filter_and_sort_entries_ex(
        &entries,
        None,
        Some(PathBuf::from("/root/sub").as_path()),
        ".txt",
        true,
        None,
        None,
        None,
        ExplorerSortColumn::Name,
        true,
    );
    assert_eq!(scoped, vec![2]);
}

#[test]
fn explorer_stale_path_validation_and_workspace_persistence() {
    let dir = tempfile::TempDir::new().unwrap();
    let existing = dir.path().join("present.txt");
    std::fs::write(&existing, b"ok").unwrap();
    let missing = dir.path().join("deleted.txt");

    assert!(validate_reveal_path(&existing).is_ok());
    assert!(validate_reveal_path(&missing).is_err());

    let cfg_path = dir.path().join("config.json");
    let cfg = AppConfig {
        workspace: WorkspaceConfig {
            show_explorer_tree: false,
            explorer_tree_width: 280.0,
            explorer_sort_column: ExplorerSortColumn::Modified,
            explorer_sort_ascending: true,
            ..WorkspaceConfig::default()
        },
        ..AppConfig::default()
    };
    save_config(&cfg_path, &cfg).unwrap();
    match load_config(&cfg_path) {
        ConfigLoadOutcome::Loaded(loaded) => {
            assert!(!loaded.workspace.show_explorer_tree);
            assert!((loaded.workspace.explorer_tree_width - 280.0).abs() < 0.01);
            assert_eq!(
                loaded.workspace.explorer_sort_column,
                ExplorerSortColumn::Modified
            );
            assert!(loaded.workspace.explorer_sort_ascending);
        }
        other => panic!("expected Loaded, got {other:?}"),
    }
}

#[test]
fn explorer_large_directory_indexing_and_filtering_is_bounded() {
    let scan_id = Uuid::new_v4();
    let mut entries = Vec::with_capacity(5000);
    for i in 0..5000 {
        entries.push(mk_file(
            scan_id,
            &format!("/large_root/file_{i:04}.log"),
            (i as u64) * 10,
            1,
        ));
    }
    let tree = ExplorerTreeIndex::build(PathBuf::from("/large_root"), &entries);
    assert!(tree.dir_entries.is_empty());

    let sorted = filter_and_sort_entries_ex(
        &entries,
        None,
        Some(PathBuf::from("/large_root").as_path()),
        "file_499",
        true,
        None,
        None,
        None,
        ExplorerSortColumn::Size,
        false,
    );
    assert_eq!(sorted.len(), 10);
    assert_eq!(entries[sorted[0]].file_name, "file_4999.log");
}

#[test]
fn disks_find_volume_scan_matches_only_exact_mount_root() {
    let db = Database::open_in_memory().unwrap();
    let mut state = AppState::new(
        PlatformInfo::detect(),
        None,
        ConfigLoadOutcome::NotFoundUseDefaults(Default::default()),
        None,
        Ok(db),
        None,
        Vec::new(),
    );

    let mut scan = ScanSession::new(PathBuf::from("C:\\")).unwrap();
    scan.status = ScanStatus::Completed;
    scan.files_processed = 42;
    state.recent_scans.push(scan);

    assert!(find_volume_scan(&state, std::path::Path::new("C:\\")).is_some());
    assert!(find_volume_scan(&state, std::path::Path::new("D:\\")).is_none());
}

#[test]
fn treemap_breadcrumbs_and_empty_or_zero_size_entries() {
    let mut scan = ScanSession::new(PathBuf::from("/scan")).unwrap();
    scan.status = ScanStatus::Completed;
    let entries = vec![
        mk_dir(scan.id, "/scan/empty_dir"),
        mk_file(scan.id, "/scan/zero.bin", 0, 1),
        mk_dir(scan.id, "/scan/docs"),
        mk_file(scan.id, "/scan/docs/spec.pdf", 2048, 2),
    ];

    let report = analyze_scan(&scan, &entries);
    assert!(report.statistics.scan_complete);

    let tree = report.treemap.as_ref().unwrap();
    let docs_id = tree
        .nodes
        .iter()
        .find(|n| n.path == std::path::Path::new("/scan/docs"))
        .map(|n| n.id)
        .unwrap();
    let crumbs = treemap_breadcrumbs(tree, docs_id);
    assert_eq!(crumbs.len(), 2);
    assert_eq!(crumbs[0].0, tree.root);
    assert_eq!(crumbs[1].0, docs_id);

    // Empty directory has no visual treemap children
    let empty_id = tree
        .nodes
        .iter()
        .find(|n| n.path == std::path::Path::new("/scan/empty_dir"))
        .map(|n| n.id)
        .unwrap();
    assert!(layout_children(tree, empty_id, 0.0, 0.0, 200.0, 100.0).is_empty());

    // Zero-size file is excluded from visual treemap area while root total remains exact
    let root_rects = layout_children(tree, tree.root, 0.0, 0.0, 400.0, 200.0);
    assert!(
        root_rects
            .iter()
            .all(|r| tree.nodes[r.node_id].path != std::path::Path::new("/scan/zero.bin"))
    );
    assert_eq!(tree.nodes[tree.root].total_bytes, 2048);
}

#[test]
fn partial_scan_is_marked_incomplete_in_analysis() {
    let mut cancelled = ScanSession::new(PathBuf::from("/partial")).unwrap();
    cancelled.status = ScanStatus::Cancelled;
    let entries = vec![mk_file(cancelled.id, "/partial/a.bin", 100, 1)];

    let report = analyze_scan(&cancelled, &entries);
    assert!(!report.statistics.scan_complete);
    assert_eq!(report.statistics.total_indexed_bytes, 100);
}

#[test]
fn duplicate_summary_and_filtering_sorting() {
    let scan_id = Uuid::new_v4();
    let e1a = mk_file(scan_id, "/b_dir/zeta.txt", 1000, 1);
    let e1b = mk_file(scan_id, "/b_dir/zeta_copy.txt", 1000, 2);
    let g1 = DuplicateGroupSummary {
        group: DuplicateGroup {
            id: Uuid::new_v4(),
            scan_id,
            algorithm: HashAlgorithm::Blake3,
            content_hash: "aaaa1111".to_owned(),
            file_size: 1000,
            entry_ids: vec![e1a.id, e1b.id],
            detected_at: Utc::now(),
            status: DuplicateGroupStatus::Detected,
        },
        entries: vec![e1a, e1b],
        copies: 2,
        total_duplicated_bytes: 2000,
        reclaimable_bytes: 1000,
    };

    let e2a = mk_file(scan_id, "/a_dir/alpha.png", 500, 1);
    let e2b = mk_file(scan_id, "/a_dir/alpha_2.png", 500, 2);
    let e2c = mk_file(scan_id, "/a_dir/alpha_3.png", 500, 3);
    let g2 = DuplicateGroupSummary {
        group: DuplicateGroup {
            id: Uuid::new_v4(),
            scan_id,
            algorithm: HashAlgorithm::Blake3,
            content_hash: "bbbb2222".to_owned(),
            file_size: 500,
            entry_ids: vec![e2a.id, e2b.id, e2c.id],
            detected_at: Utc::now(),
            status: DuplicateGroupStatus::Detected,
        },
        entries: vec![e2a, e2b, e2c],
        copies: 3,
        total_duplicated_bytes: 1500,
        reclaimable_bytes: 1000,
    };

    let report = DuplicateDetectionReport {
        scan_id,
        groups: vec![g1, g2],
        files_processed: 5,
        candidate_files: 5,
        files_hashed: 5,
        cache_hits: 0,
        revalidation_required: Vec::new(),
        errors: Vec::new(),
        total_reclaimable_bytes: 2000,
        cancelled: false,
    };

    let summary = compute_duplicate_summary(&report);
    assert_eq!(summary.group_count, 2);
    assert_eq!(summary.total_files, 5);
    assert_eq!(summary.total_occupied_bytes, 3500);
    assert_eq!(summary.theoretical_reclaimable_bytes, 2000);

    let by_name =
        filter_and_sort_duplicate_groups(&report.groups, "", None, DuplicateSortBy::NameAsc);
    assert_eq!(by_name[0].entries[0].file_name, "alpha.png");
    assert_eq!(by_name[1].entries[0].file_name, "zeta.txt");

    let by_loc =
        filter_and_sort_duplicate_groups(&report.groups, "", None, DuplicateSortBy::LocationAsc);
    assert_eq!(by_loc[0].entries[0].file_name, "alpha.png");

    let only_images = filter_and_sort_duplicate_groups(
        &report.groups,
        "",
        Some(FileCategory::Images),
        DuplicateSortBy::ReclaimableDesc,
    );
    assert_eq!(only_images.len(), 1);
    assert_eq!(only_images[0].entries[0].file_name, "alpha.png");
}

#[test]
fn discovery_summary_counts_and_supported_byte_totals() {
    let scan = ScanSession::new(PathBuf::from("/disc")).unwrap();
    let entries = vec![
        mk_dir(scan.id, "/disc/empty_folder"),
        mk_file(scan.id, "/disc/big.bin", 1024 * 1024 * 60, 1),
        mk_file(scan.id, "/disc/old.log", 4096, 400),
    ];
    let analysis = analyze_scan(&scan, &entries);
    let report = run_discovery(
        &scan,
        &entries,
        &analysis.directories,
        &DiscoveryConfig {
            large_file_min_bytes: 50 * 1024 * 1024,
            old_file_min_age_days: 180,
            ..DiscoveryConfig::default()
        },
    );

    let summary = compute_discovery_summary(&report);
    assert_eq!(summary.large_count, 1);
    assert_eq!(summary.large_bytes, 1024 * 1024 * 60);
    assert_eq!(summary.old_count, 1);
    assert_eq!(summary.old_bytes, 4096);
    assert_eq!(summary.empty_dir_count, 1);
}

#[test]
fn cleanup_candidate_categories_and_selection_summary() {
    let candidates = vec![
        CleanupCandidate {
            file_entry_id: None,
            path: PathBuf::from("/tmp/a.tmp"),
            file_name: "a.tmp".to_owned(),
            entry_type: EntryType::RegularFile,
            expected_size_bytes: Some(1000),
            expected_modified_at: None,
            expected_file_identity: None,
            discovery_reason: "Temporary (Strong): .tmp extension".to_owned(),
        },
        CleanupCandidate {
            file_entry_id: None,
            path: PathBuf::from("/tmp/big.iso"),
            file_name: "big.iso".to_owned(),
            entry_type: EntryType::RegularFile,
            expected_size_bytes: Some(5000),
            expected_modified_at: None,
            expected_file_identity: None,
            discovery_reason: "Large file (5.0 KB)".to_owned(),
        },
    ];
    assert_eq!(
        candidate_category(&candidates[0].discovery_reason),
        "Temporary"
    );
    assert_eq!(candidate_category(&candidates[1].discovery_reason), "Large");

    let mut selected = std::collections::HashSet::new();
    selected.insert(PathBuf::from("/tmp/a.tmp"));
    let summary = compute_cleanup_selection_summary(&candidates, &selected);
    assert_eq!(summary.candidate_count, 2);
    assert_eq!(summary.selected_count, 1);
    assert_eq!(summary.selected_bytes, 1000);
}

#[test]
fn quarantine_overview_and_restorable_distinction() {
    let now = Utc::now();
    let q_ok = CleanupRecord {
        id: Uuid::new_v4(),
        file_entry_id: None,
        original_path: PathBuf::from("/orig/a.txt"),
        destination_path: Some(PathBuf::from("/quarantine/a.txt")),
        restore_target_path: None,
        size_bytes: 2048,
        modified_at: None,
        file_identity: None,
        volume_root: None,
        operation_type: CleanupOperationType::MoveToQuarantine,
        status: CleanupStatus::Completed,
        created_at: now,
        updated_at: now,
        completed_at: Some(now),
        error_message: None,
        recovery_note: None,
    };
    let trash_ok = CleanupRecord {
        id: Uuid::new_v4(),
        file_entry_id: None,
        original_path: PathBuf::from("/orig/b.txt"),
        destination_path: None,
        restore_target_path: None,
        size_bytes: 1024,
        modified_at: None,
        file_identity: None,
        volume_root: None,
        operation_type: CleanupOperationType::MoveToTrash,
        status: CleanupStatus::Completed,
        created_at: now,
        updated_at: now,
        completed_at: Some(now),
        error_message: None,
        recovery_note: None,
    };
    let failed = CleanupRecord {
        id: Uuid::new_v4(),
        file_entry_id: None,
        original_path: PathBuf::from("/orig/c.txt"),
        destination_path: None,
        restore_target_path: None,
        size_bytes: 512,
        modified_at: None,
        file_identity: None,
        volume_root: None,
        operation_type: CleanupOperationType::MoveToQuarantine,
        status: CleanupStatus::Failed,
        created_at: now,
        updated_at: now,
        completed_at: Some(now),
        error_message: Some("Permission denied".to_owned()),
        recovery_note: None,
    };

    assert!(is_record_restorable(&q_ok));
    assert!(!is_record_restorable(&trash_ok));
    assert!(!is_record_restorable(&failed));

    let hist = [q_ok.clone(), trash_ok, failed];
    let stats = compute_quarantine_overview(std::slice::from_ref(&q_ok), &hist);
    assert_eq!(stats.quarantined_count, 1);
    assert_eq!(stats.quarantined_bytes, 2048);
    assert_eq!(stats.restorable_count, 1);
    assert_eq!(stats.succeeded_count, 2);
    assert_eq!(stats.failed_or_attention_count, 1);
    assert_eq!(stats.last_operation_at, Some(now));
}

#[test]
fn shortcut_label_matches_host_platform() {
    let label = shortcut_label("K");
    if cfg!(target_os = "macos") {
        assert_eq!(label, "Cmd+K");
    } else {
        assert_eq!(label, "Ctrl+K");
    }
}

#[test]
fn dashboard_storage_summary_distinguishes_unknown_capacities() {
    let unknown_only = vec![VolumeDescriptor {
        id: Some("E:\\".to_owned()),
        mount_point: PathBuf::from("E:\\"),
        display_name: None,
        total_bytes: None,
        available_bytes: None,
        filesystem_type: None,
        is_read_only: None,
        is_removable: Some(true),
    }];
    let empty_summary = compute_dashboard_storage(&unknown_only);
    assert_eq!(empty_summary.total_volumes, 1);
    assert_eq!(empty_summary.reporting_volumes, 0);
    assert_eq!(empty_summary.total_bytes, None);

    let mixed = vec![
        unknown_only[0].clone(),
        VolumeDescriptor {
            id: Some("C:\\".to_owned()),
            mount_point: PathBuf::from("C:\\"),
            display_name: Some("OS".to_owned()),
            total_bytes: Some(1000),
            available_bytes: Some(400),
            filesystem_type: Some("NTFS".to_owned()),
            is_read_only: Some(false),
            is_removable: Some(false),
        },
    ];
    let s = compute_dashboard_storage(&mixed);
    assert_eq!(s.total_volumes, 2);
    assert_eq!(s.reporting_volumes, 1);
    assert_eq!(s.total_bytes, Some(1000));
    assert_eq!(s.used_bytes, Some(600));
    assert_eq!(s.available_bytes, Some(400));
}

#[test]
fn dashboard_recent_activity_merges_and_sorts_newest_first() {
    let t1 = Utc::now() - Duration::minutes(10);
    let t2 = Utc::now() - Duration::minutes(5);
    let t3 = Utc::now();

    let mut scan_old = ScanSession::new(PathBuf::from("/scan_old")).unwrap();
    scan_old.started_at = t1;
    scan_old.completed_at = Some(t1);
    scan_old.status = ScanStatus::Completed;

    let mut scan_new = ScanSession::new(PathBuf::from("/scan_new")).unwrap();
    scan_new.started_at = t3;
    scan_new.completed_at = Some(t3);
    scan_new.status = ScanStatus::Cancelled;

    let cleanup_mid = CleanupRecord {
        id: Uuid::new_v4(),
        file_entry_id: None,
        original_path: PathBuf::from("/orig/mid.tmp"),
        destination_path: None,
        restore_target_path: None,
        size_bytes: 512,
        modified_at: None,
        file_identity: None,
        volume_root: None,
        operation_type: CleanupOperationType::MoveToTrash,
        status: CleanupStatus::Completed,
        created_at: t2,
        updated_at: t2,
        completed_at: Some(t2),
        error_message: None,
        recovery_note: None,
    };

    let items = collect_recent_activity(&[scan_old, scan_new], &[cleanup_mid], 5);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].kind, ActivityKind::Scan);
    assert_eq!(items[0].status, "cancelled");
    assert_eq!(items[1].kind, ActivityKind::Cleanup);
    assert_eq!(items[2].kind, ActivityKind::Scan);
    assert_eq!(items[2].status, "completed");
}

#[test]
fn global_shortcuts_respect_command_modifier_and_text_focus() {
    use diskpilot::config::ThemePreference;
    use eframe::egui::{Key, Modifiers};

    let macos_cmd = Modifiers {
        command: true,
        mac_cmd: true,
        ctrl: false,
        ..Modifiers::NONE
    };
    let win_linux_ctrl = Modifiers {
        command: true,
        ctrl: true,
        mac_cmd: false,
        ..Modifiers::NONE
    };
    let raw_ctrl_without_command = Modifiers {
        command: false,
        ctrl: true,
        mac_cmd: false,
        ..Modifiers::NONE
    };

    // macOS Cmd+K / Cmd+1..9 / Cmd+F / Cmd+B / Cmd+O / Cmd+T work
    assert!(matches!(
        resolve_global_shortcut(
            macos_cmd,
            Key::K,
            false,
            NavSection::Dashboard,
            ThemePreference::System
        ),
        Some(AppCommand::ToggleCommandPalette)
    ));
    assert!(matches!(
        resolve_global_shortcut(
            macos_cmd,
            Key::Num4,
            false,
            NavSection::Dashboard,
            ThemePreference::System
        ),
        Some(AppCommand::Navigate(NavSection::FileExplorer))
    ));
    assert!(matches!(
        resolve_global_shortcut(
            macos_cmd,
            Key::T,
            false,
            NavSection::Dashboard,
            ThemePreference::System
        ),
        Some(AppCommand::SetTheme(ThemePreference::Light))
    ));

    // Windows/Linux Ctrl+K / Ctrl+O / Ctrl+B work
    assert!(matches!(
        resolve_global_shortcut(
            win_linux_ctrl,
            Key::K,
            false,
            NavSection::Dashboard,
            ThemePreference::System
        ),
        Some(AppCommand::ToggleCommandPalette)
    ));
    assert!(matches!(
        resolve_global_shortcut(
            win_linux_ctrl,
            Key::O,
            false,
            NavSection::Dashboard,
            ThemePreference::System
        ),
        Some(AppCommand::BrowseScanRoot)
    ));
    assert!(matches!(
        resolve_global_shortcut(
            win_linux_ctrl,
            Key::B,
            false,
            NavSection::Dashboard,
            ThemePreference::System
        ),
        Some(AppCommand::ToggleNavPane)
    ));

    // Incorrect modifier (raw Ctrl when egui command modifier is false) is rejected
    assert!(
        resolve_global_shortcut(
            raw_ctrl_without_command,
            Key::K,
            false,
            NavSection::Dashboard,
            ThemePreference::System
        )
        .is_none()
    );
    assert!(
        resolve_global_shortcut(
            raw_ctrl_without_command,
            Key::Num1,
            false,
            NavSection::Dashboard,
            ThemePreference::System
        )
        .is_none()
    );

    // Text input focus suppresses F5 and Backspace, but still allows Cmd/Ctrl+K
    assert!(
        resolve_global_shortcut(
            Modifiers::NONE,
            Key::F5,
            true,
            NavSection::FileExplorer,
            ThemePreference::System
        )
        .is_none()
    );
    assert!(
        resolve_global_shortcut(
            Modifiers::NONE,
            Key::Backspace,
            true,
            NavSection::FileExplorer,
            ThemePreference::System
        )
        .is_none()
    );
    assert!(matches!(
        resolve_global_shortcut(
            macos_cmd,
            Key::K,
            true,
            NavSection::FileExplorer,
            ThemePreference::System
        ),
        Some(AppCommand::ToggleCommandPalette)
    ));

    // Unfocused F5 / Backspace and Alt+Arrow navigation in FileExplorer
    assert!(matches!(
        resolve_global_shortcut(
            Modifiers::NONE,
            Key::F5,
            false,
            NavSection::Dashboard,
            ThemePreference::System
        ),
        Some(AppCommand::RefreshVolumes)
    ));
    assert!(matches!(
        resolve_global_shortcut(
            Modifiers::NONE,
            Key::Backspace,
            false,
            NavSection::FileExplorer,
            ThemePreference::System
        ),
        Some(AppCommand::ExplorerUp)
    ));
    assert!(matches!(
        resolve_global_shortcut(
            Modifiers::ALT,
            Key::ArrowLeft,
            false,
            NavSection::FileExplorer,
            ThemePreference::System
        ),
        Some(AppCommand::ExplorerBack)
    ));
    assert!(
        resolve_global_shortcut(
            Modifiers::ALT,
            Key::ArrowLeft,
            false,
            NavSection::Dashboard,
            ThemePreference::System
        )
        .is_none()
    );
}
