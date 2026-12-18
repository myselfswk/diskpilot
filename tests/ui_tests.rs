use std::path::PathBuf;
use std::sync::Arc;

use chrono::{Duration, Utc};
use uuid::Uuid;

use diskpilot::analysis::{FileCategory, analyze_scan, layout_children};
use diskpilot::app::validate_reveal_path;
use diskpilot::config::{
    AppConfig, ConfigLoadOutcome, ExplorerSortColumn, WorkspaceConfig, load_config, save_config,
};
use diskpilot::core::events::AppCommand;
use diskpilot::core::state::{AppState, ExplorerSortBy, ExplorerTreeIndex, NavSection};
use diskpilot::db::Database;
use diskpilot::discovery::{DiscoveryConfig, run_discovery};
use diskpilot::domain::file_entry::{EntryType, FileEntry};
use diskpilot::domain::scan::{ScanSession, ScanStatus};
use diskpilot::platform::{PlatformInfo, VolumeDescriptor};
use diskpilot::ui::cleanup_view::collect_review_candidates;
use diskpilot::ui::disks_view::volume_presentation;
use diskpilot::ui::explorer_view::{
    apply_row_selection, filter_and_sort_entries, filter_and_sort_entries_ex, handle_explorer_key,
};
use diskpilot::ui::shell::{available_palette_commands, filter_palette_commands};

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
