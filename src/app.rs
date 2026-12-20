use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use eframe::egui;
use uuid::Uuid;

use crate::analysis::{analyze_scan, classify_entry};
use crate::cleanup::{
    CleanupBatchProgress, CleanupRequest, RestoreDestinationMode, execute_cleanup_preview,
    generate_preview, restore_quarantined_file,
};
use crate::config::{AppConfig, backup_corrupt_config, save_config};
use crate::core::events::{AppCommand, StatusLevel};
use crate::core::state::{
    ActiveAnalysisHandle, ActiveCleanupHandle, ActiveDuplicateHandle, ActiveScanHandle, AppState,
    CleanupTab, NavSection, StatusBanner,
};
use crate::db::repositories::{
    cleanup as cleanup_repo, exclusions as exclusions_repo, files as files_repo,
    scans as scans_repo, settings as settings_repo,
};
use crate::discovery::run_discovery;
use crate::domain::scan::ScanStatus;
use crate::duplicates::{
    DuplicateProgressReporter, DuplicateScanOptions, run_duplicate_detection_blocking,
};
use crate::platform::{HostPlatform, PlatformOperations, same_filesystem};
use crate::scanner::{CancellationToken, ProgressReporter, ScanOptions, run_scan_blocking};
use crate::ui::cleanup_view::collect_review_candidates;
use crate::ui::dashboard::render_main_content;
use crate::ui::shell::{
    render_command_palette, render_contextual_toolbar, render_help_dialogs, render_menu_bar,
    render_status_bar,
};
use crate::ui::sidebar::render_sidebar;
use crate::ui::theme::{Palette, apply_theme};

/// Top-level `eframe` application shell for DiskPilot.
pub struct DiskPilotApp {
    state: AppState,
    new_pattern_buf: String,
    theme_applied: bool,
    initial_analysis_triggered: bool,
}

impl DiskPilotApp {
    /// Create a new `DiskPilotApp` from initialized application state.
    pub fn new(state: AppState) -> Self {
        Self {
            state,
            new_pattern_buf: String::new(),
            theme_applied: false,
            initial_analysis_triggered: false,
        }
    }

    fn poll_active_scan(&mut self, ctx: &egui::Context) {
        let finished = self
            .state
            .active_scan
            .as_ref()
            .and_then(|h| h.join_handle.as_ref())
            .is_some_and(|jh| jh.is_finished());

        if let Some(handle) = &self.state.active_scan {
            self.state.last_scan_progress = Some(handle.progress.snapshot());
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        if !finished {
            return;
        }

        if let Some(mut handle) = self.state.active_scan.take() {
            let final_snapshot = handle.progress.snapshot();
            let finished_scan_id = final_snapshot.scan_id;
            self.state.last_scan_progress = Some(final_snapshot);

            if let Some(jh) = handle.join_handle.take() {
                match jh.join() {
                    Ok(Ok(session)) => {
                        let (level, msg) = match session.status {
                            ScanStatus::Completed => (
                                StatusLevel::Success,
                                format!(
                                    "Scan completed: {} files, {} directories indexed.",
                                    session.files_processed, session.directories_processed
                                ),
                            ),
                            ScanStatus::Cancelled => (
                                StatusLevel::Warning,
                                format!(
                                    "Scan cancelled: {} files, {} directories preserved.",
                                    session.files_processed, session.directories_processed
                                ),
                            ),
                            _ => (
                                StatusLevel::Info,
                                format!("Scan finished with status: {}", session.status),
                            ),
                        };
                        self.state.status_banner = Some(StatusBanner {
                            level,
                            message: msg,
                        });
                    }
                    Ok(Err(err)) => {
                        self.state.status_banner = Some(StatusBanner {
                            level: StatusLevel::Error,
                            message: format!("Scan failed: {err}"),
                        });
                    }
                    Err(_) => {
                        self.state.status_banner = Some(StatusBanner {
                            level: StatusLevel::Error,
                            message: "Scanner worker thread terminated unexpectedly.".to_owned(),
                        });
                    }
                }
            }

            if let Some(db) = &self.state.db
                && let Ok(db_guard) = db.lock()
            {
                self.state.recent_scans =
                    scans_repo::list_recent(&db_guard, 10).unwrap_or_default();
            }
            self.state.selected_scan_id = Some(finished_scan_id);
            self.spawn_analysis(finished_scan_id);
        }
    }

    fn poll_active_analysis(&mut self, ctx: &egui::Context) {
        let finished = self
            .state
            .active_analysis
            .as_ref()
            .and_then(|h| h.join_handle.as_ref())
            .is_some_and(|jh| jh.is_finished());

        if self.state.active_analysis.is_some() {
            ctx.request_repaint_after(Duration::from_millis(80));
        }

        if !finished {
            return;
        }

        if let Some(mut handle) = self.state.active_analysis.take()
            && let Some(jh) = handle.join_handle.take()
        {
            match jh.join() {
                Ok(Ok((analysis, discovery, entries))) => {
                    let matches_selected = self.state.selected_scan_id.is_none()
                        || self.state.selected_scan_id == Some(analysis.scan.id);
                    if matches_selected {
                        self.state.treemap_focus_node = analysis.treemap.as_ref().map(|t| t.root);
                        self.state.treemap_selected_node = None;
                        self.state.explorer_current_dir = Some(analysis.scan.root_path.clone());
                        self.state.explorer_back_stack.clear();
                        self.state.explorer_forward_stack.clear();
                        self.state.explorer_page = 0;
                        self.state.explorer_selected_entry = None;
                        self.state.explorer_selected_paths.clear();
                        self.state.explorer_selection_anchor = None;
                        self.state.explorer_focused_row = None;
                        self.state.explorer_tree_expanded.clear();
                        self.state
                            .explorer_tree_expanded
                            .insert(analysis.scan.root_path.clone());
                        self.state.explorer_tree_dirty = true;
                        self.state.explorer_cache_dirty = true;
                        self.state.dir_table_dirty = true;
                        self.state.analysis_report = Some(Arc::new(analysis));
                        self.state.discovery_report = Some(Arc::new(discovery));
                        self.state.indexed_entries = Arc::new(entries);
                    }
                }
                Ok(Err(err)) => {
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Error,
                        message: format!("Analysis failed: {err}"),
                    });
                }
                Err(_) => {
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Error,
                        message: "Analysis worker thread panicked.".to_owned(),
                    });
                }
            }
        }
    }

    fn poll_active_duplicate_scan(&mut self, ctx: &egui::Context) {
        let finished = self
            .state
            .active_duplicate_scan
            .as_ref()
            .and_then(|h| h.join_handle.as_ref())
            .is_some_and(|jh| jh.is_finished());

        if let Some(handle) = &self.state.active_duplicate_scan {
            self.state.last_duplicate_progress = Some(handle.progress.snapshot());
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        if !finished {
            return;
        }

        if let Some(mut handle) = self.state.active_duplicate_scan.take() {
            self.state.last_duplicate_progress = Some(handle.progress.snapshot());
            if let Some(jh) = handle.join_handle.take() {
                match jh.join() {
                    Ok(Ok(report)) => {
                        let (level, msg) = if report.cancelled {
                            (
                                StatusLevel::Warning,
                                "Duplicate detection cancelled.".to_owned(),
                            )
                        } else {
                            (
                                StatusLevel::Success,
                                format!(
                                    "Duplicate detection complete: {} group(s) found ({} candidate(s) hashed).",
                                    report.groups.len(),
                                    report.files_hashed
                                ),
                            )
                        };
                        if self.state.selected_scan_id.is_none()
                            || self.state.selected_scan_id == Some(report.scan_id)
                        {
                            self.state.duplicate_report = Some(report);
                            self.state.status_banner = Some(StatusBanner {
                                level,
                                message: msg,
                            });
                        }
                    }
                    Ok(Err(err)) => {
                        self.state.status_banner = Some(StatusBanner {
                            level: StatusLevel::Error,
                            message: format!("Duplicate detection failed: {err}"),
                        });
                    }
                    Err(_) => {
                        self.state.status_banner = Some(StatusBanner {
                            level: StatusLevel::Error,
                            message: "Duplicate worker thread panicked.".to_owned(),
                        });
                    }
                }
            }
        }
    }

    fn spawn_analysis(&mut self, scan_id: Uuid) {
        if self.state.active_analysis.is_some() {
            return;
        }
        let Some(db) = self.state.db.clone() else {
            return;
        };

        // Sync discovery config from UI inputs.
        if let Ok(mb) = self.state.discovery_large_mb_input.trim().parse::<u64>() {
            self.state.discovery_config.large_file_min_bytes = mb.saturating_mul(1024 * 1024);
        }
        if let Ok(days) = self.state.discovery_old_days_input.trim().parse::<u64>() {
            self.state.discovery_config.old_file_min_age_days = days;
        }
        let ext_trimmed = self.state.discovery_ext_filter.trim().to_owned();
        self.state.discovery_config.extension_filter =
            (!ext_trimmed.is_empty()).then_some(ext_trimmed);
        let config = self.state.discovery_config.clone();

        let join_handle = std::thread::spawn(move || {
            let (scan, entries) = {
                let guard = db
                    .lock()
                    .map_err(|_| "database mutex poisoned".to_owned())?;
                let scan = scans_repo::get_by_id(&guard, scan_id)
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| "Selected scan session not found".to_owned())?;
                let entries =
                    files_repo::list_all_by_scan(&guard, scan_id).map_err(|e| e.to_string())?;
                (scan, entries)
            };

            let analysis = analyze_scan(&scan, &entries);
            let discovery = run_discovery(&scan, &entries, &analysis.directories, &config);
            Ok((analysis, discovery, entries))
        });

        self.state.active_analysis = Some(ActiveAnalysisHandle {
            join_handle: Some(join_handle),
        });
    }

    fn refresh_cleanup_lists(&mut self) {
        if let Some(db) = &self.state.db
            && let Ok(guard) = db.lock()
        {
            self.state.quarantine_roots =
                cleanup_repo::list_quarantine_roots(&guard).unwrap_or_default();
            self.state.quarantined_records =
                cleanup_repo::list_quarantined(&guard, 200).unwrap_or_default();
            self.state.cleanup_history =
                cleanup_repo::list_history(&guard, 200, 0).unwrap_or_default();
        }
    }

    fn poll_active_cleanup(&mut self, ctx: &egui::Context) {
        let finished = self
            .state
            .active_cleanup
            .as_ref()
            .and_then(|h| h.join_handle.as_ref())
            .is_some_and(|jh| jh.is_finished());

        if let Some(handle) = &self.state.active_cleanup {
            if let Ok(prog) = handle.progress.lock() {
                self.state.last_cleanup_progress = Some(prog.clone());
            }
            ctx.request_repaint_after(Duration::from_millis(80));
        }

        if !finished {
            return;
        }

        if let Some(mut handle) = self.state.active_cleanup.take() {
            if let Ok(prog) = handle.progress.lock() {
                self.state.last_cleanup_progress = Some(prog.clone());
            }
            if let Some(jh) = handle.join_handle.take() {
                match jh.join() {
                    Ok(Ok(report)) => {
                        let level = if report.cancelled || report.failed > 0 {
                            StatusLevel::Warning
                        } else {
                            StatusLevel::Success
                        };
                        let msg = format!(
                            "Cleanup finished: {} succeeded, {} failed{}.",
                            report.succeeded,
                            report.failed,
                            if report.cancelled { " (cancelled)" } else { "" }
                        );
                        self.state.cleanup_selected_paths.clear();
                        self.state.cleanup_preview = None;
                        self.state.last_cleanup_report = Some(report);
                        self.state.status_banner = Some(StatusBanner {
                            level,
                            message: msg,
                        });
                    }
                    Ok(Err(err)) => {
                        self.state.status_banner = Some(StatusBanner {
                            level: StatusLevel::Error,
                            message: format!("Cleanup failed: {err}"),
                        });
                    }
                    Err(_) => {
                        self.state.status_banner = Some(StatusBanner {
                            level: StatusLevel::Error,
                            message: "Cleanup worker thread panicked.".to_owned(),
                        });
                    }
                }
            }
            self.refresh_cleanup_lists();
        }
    }

    fn handle_command(&mut self, ctx: &egui::Context, cmd: AppCommand) {
        match cmd {
            AppCommand::Navigate(section) => {
                self.state.active_section = section;
            }
            AppCommand::SetTheme(pref) => {
                self.state.config.theme = pref;
                self.state.settings.theme = pref;
                apply_theme(ctx, pref);
            }
            AppCommand::SaveConfig => {
                let large_ok = self
                    .state
                    .discovery_large_mb_input
                    .trim()
                    .parse::<u64>()
                    .is_ok_and(|v| v > 0);
                let old_ok = self
                    .state
                    .discovery_old_days_input
                    .trim()
                    .parse::<i64>()
                    .is_ok_and(|v| v > 0);
                let dup_ok = self
                    .state
                    .dup_min_size_kb_input
                    .trim()
                    .parse::<u64>()
                    .is_ok();
                if !large_ok || !old_ok || !dup_ok {
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Error,
                        message: "Invalid threshold input: Large (MiB) and Old (days) must be positive integers, and Duplicate min size (KiB) must be a non-negative integer.".to_owned(),
                    });
                    return;
                }

                self.state.settings.theme = self.state.config.theme;
                self.state.settings.include_hidden = self.state.config.exclusions.include_hidden;
                self.state.settings.follow_symlinks = self.state.config.exclusions.follow_symlinks;
                self.state.settings.enable_file_logging = self.state.config.enable_file_logging;
                self.state.settings.updated_at = Utc::now();

                if let Some(db) = &self.state.db
                    && let Ok(db_guard) = db.lock()
                    && let Err(err) = settings_repo::save(&db_guard, &self.state.settings)
                {
                    tracing::error!(error = %err, "Failed to persist settings to SQLite");
                }

                if let Some(path) = self.state.config_path.as_deref() {
                    match save_config(path, &self.state.config) {
                        Ok(()) => {
                            tracing::info!("Saved configuration");
                            self.state.status_banner = Some(StatusBanner {
                                level: StatusLevel::Success,
                                message: "Settings saved.".to_owned(),
                            });
                        }
                        Err(err) => {
                            tracing::error!(error = %err, "Failed to save configuration");
                            self.state.status_banner = Some(StatusBanner {
                                level: StatusLevel::Error,
                                message: format!("Failed to save settings: {err}"),
                            });
                        }
                    }
                } else {
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Error,
                        message: "Cannot save settings: OS config directory is unavailable."
                            .to_owned(),
                    });
                }
            }
            AppCommand::BackupAndResetConfig => {
                if let Some(path) = self.state.config_path.clone() {
                    match backup_corrupt_config(&path) {
                        Ok(backup_path) => {
                            let defaults = AppConfig::default();
                            match save_config(&path, &defaults) {
                                Ok(()) => {
                                    tracing::warn!(
                                        backup = ?backup_path.file_name(),
                                        "Backed up malformed config and reset to defaults"
                                    );
                                    self.state.config = defaults;
                                    self.state.config_load_error = None;
                                    apply_theme(ctx, self.state.config.theme);
                                    self.state.status_banner = Some(StatusBanner {
                                        level: StatusLevel::Success,
                                        message: format!(
                                            "Previous config backed up to {} and reset to defaults.",
                                            backup_path.display()
                                        ),
                                    });
                                }
                                Err(err) => {
                                    self.state.status_banner = Some(StatusBanner {
                                        level: StatusLevel::Error,
                                        message: format!(
                                            "Backup succeeded, but saving defaults failed: {err}"
                                        ),
                                    });
                                }
                            }
                        }
                        Err(err) => {
                            tracing::error!(error = %err, "Failed to back up malformed configuration");
                            self.state.status_banner = Some(StatusBanner {
                                level: StatusLevel::Error,
                                message: format!("Failed to back up configuration: {err}"),
                            });
                        }
                    }
                }
            }
            AppCommand::DismissStatus => {
                self.state.status_banner = None;
            }
            AppCommand::RefreshVolumes => match HostPlatform.list_volumes() {
                Ok(volumes) => {
                    let count = volumes.len();
                    self.state.volume_error = None;
                    if let Some(sel) = &self.state.selected_volume
                        && !volumes.iter().any(|v| &v.mount_point == sel)
                    {
                        self.state.selected_volume = None;
                    }
                    self.state.volumes = volumes;
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Info,
                        message: format!("Detected {count} mounted volume(s)."),
                    });
                }
                Err(err) => {
                    let msg = format!("Failed to refresh volumes: {err}");
                    self.state.volume_error = Some(msg.clone());
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Error,
                        message: msg,
                    });
                }
            },
            AppCommand::SelectVolume(mount) => {
                self.state.selected_volume = Some(mount);
            }
            AppCommand::OpenVolumeInScanner(mount) => {
                self.state.selected_volume = Some(mount.clone());
                self.state.selected_scan_root = Some(mount);
                self.state.active_section = NavSection::DiskAnalyzer;
            }
            AppCommand::ScanVolume(mount) => {
                self.state.selected_volume = Some(mount.clone());
                self.state.selected_scan_root = Some(mount);
                self.state.active_section = NavSection::DiskAnalyzer;
                if self.state.active_scan.is_none() {
                    self.handle_command(ctx, AppCommand::StartScan);
                }
            }
            AppCommand::OpenVolumeInExplorer(mount) => {
                self.state.selected_volume = Some(mount.clone());
                if let Some(scan_id) = self
                    .state
                    .recent_scans
                    .iter()
                    .find(|s| s.root_path == mount)
                    .map(|s| s.id)
                {
                    if self.state.selected_scan_id != Some(scan_id) {
                        self.state.selected_scan_id = Some(scan_id);
                        self.spawn_analysis(scan_id);
                    }
                    self.state.active_section = NavSection::FileExplorer;
                } else {
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Info,
                        message: format!(
                            "No indexed scan found for '{}'. Run a scan first to browse in File Explorer.",
                            mount.display()
                        ),
                    });
                }
            }
            AppCommand::OpenScanInExplorer(scan_id) => {
                if self.state.selected_scan_id != Some(scan_id) {
                    self.state.selected_scan_id = Some(scan_id);
                    self.spawn_analysis(scan_id);
                }
                self.state.active_section = NavSection::FileExplorer;
            }
            AppCommand::SelectTreemapNode(node_id) => {
                self.state.treemap_selected_node = Some(node_id);
            }
            AppCommand::BrowseScanRoot => {
                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    self.state.selected_scan_root = Some(folder);
                }
            }
            AppCommand::SetScanRoot(path) => {
                self.state.selected_scan_root = Some(path);
            }
            AppCommand::StartScan => {
                if self.state.active_scan.is_some() {
                    return;
                }

                let Some(root) = self.state.selected_scan_root.clone() else {
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Warning,
                        message: "Please select a directory or volume to scan first.".to_owned(),
                    });
                    return;
                };

                let Some(db) = self.state.db.clone() else {
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Error,
                        message: "Cannot start scan: local SQLite database is unavailable."
                            .to_owned(),
                    });
                    return;
                };

                let max_depth = {
                    let trimmed = self.state.max_scan_depth_input.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        match trimmed.parse::<usize>() {
                            Ok(d) if d > 0 => Some(d),
                            _ => {
                                self.state.status_banner = Some(StatusBanner {
                                    level: StatusLevel::Warning,
                                    message: "Max depth must be a positive integer or left blank."
                                        .to_owned(),
                                });
                                return;
                            }
                        }
                    }
                };

                let db_exclusions = db
                    .lock()
                    .ok()
                    .and_then(|guard| exclusions_repo::list_all(&guard).ok())
                    .unwrap_or_default();

                let mut options = ScanOptions::from_app_state(
                    vec![root],
                    &self.state.config,
                    &self.state.settings,
                    &db_exclusions,
                );
                options.max_depth = max_depth;

                if let Err(err) = options.validate() {
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Error,
                        message: err.to_string(),
                    });
                    return;
                }

                let scan_id = Uuid::new_v4();
                let cancellation = CancellationToken::new();
                let progress = ProgressReporter::new(scan_id);
                self.state.last_scan_progress = Some(progress.snapshot());

                let worker_cancel = cancellation.clone();
                let worker_progress = progress.clone();
                let join_handle = std::thread::spawn(move || {
                    run_scan_blocking(db, options, worker_cancel, worker_progress)
                });

                self.state.active_scan = Some(ActiveScanHandle {
                    cancellation,
                    progress,
                    join_handle: Some(join_handle),
                });
            }
            AppCommand::CancelScan => {
                if let Some(handle) = &self.state.active_scan {
                    handle.cancellation.cancel();
                }
            }
            AppCommand::SelectScan(scan_id) => {
                self.state.selected_scan_id = Some(scan_id);
                if self
                    .state
                    .duplicate_report
                    .as_ref()
                    .is_some_and(|r| r.scan_id != scan_id)
                {
                    self.state.duplicate_report = None;
                    self.state.last_duplicate_progress = None;
                }
                self.spawn_analysis(scan_id);
            }
            AppCommand::RunAnalysis(scan_id) | AppCommand::RunDiscovery(scan_id) => {
                self.state.selected_scan_id = Some(scan_id);
                self.spawn_analysis(scan_id);
            }
            AppCommand::StartDuplicateDetection(scan_id) => {
                if self.state.active_duplicate_scan.is_some() {
                    return;
                }
                let Some(db) = self.state.db.clone() else {
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Error,
                        message: "Cannot run duplicate detection: database is unavailable."
                            .to_owned(),
                    });
                    return;
                };

                let min_kb = self
                    .state
                    .dup_min_size_kb_input
                    .trim()
                    .parse::<u64>()
                    .unwrap_or(0);
                let min_size_bytes = if min_kb == 0 {
                    1
                } else {
                    min_kb.saturating_mul(1024)
                };

                let options = DuplicateScanOptions {
                    min_size_bytes,
                    include_hidden: self.state.config.exclusions.include_hidden,
                    scope_prefix: None,
                    max_concurrency: usize::from(
                        self.state.settings.max_scan_concurrency.clamp(1, 64),
                    ),
                };

                let cancellation = CancellationToken::new();
                let progress = DuplicateProgressReporter::new(scan_id);
                self.state.last_duplicate_progress = Some(progress.snapshot());
                let worker_cancel = cancellation.clone();
                let worker_progress = progress.clone();

                let join_handle = std::thread::spawn(move || {
                    run_duplicate_detection_blocking(
                        db,
                        scan_id,
                        options,
                        worker_cancel,
                        worker_progress,
                    )
                });

                self.state.active_duplicate_scan = Some(ActiveDuplicateHandle {
                    cancellation,
                    progress,
                    join_handle: Some(join_handle),
                });
            }
            AppCommand::CancelDuplicateDetection => {
                if let Some(handle) = &self.state.active_duplicate_scan {
                    handle.cancellation.cancel();
                }
            }
            AppCommand::SetDiscoveryTab(tab) => {
                self.state.discovery_tab = tab;
            }
            AppCommand::SetCleanupTab(tab) => {
                self.state.cleanup_tab = tab;
            }
            AppCommand::SetQuarantineTab(tab) => {
                self.state.quarantine_tab = tab;
            }
            AppCommand::GlobalSearch(query) => {
                self.state.explorer_search = query;
                self.state.explorer_page = 0;
                self.state.explorer_cache_dirty = true;
                self.state.active_section = NavSection::FileExplorer;
            }
            AppCommand::ToggleCleanupSelection(path) => {
                if !self.state.cleanup_selected_paths.remove(&path) {
                    self.state.cleanup_selected_paths.insert(path);
                }
            }
            AppCommand::ToggleNavPane => {
                self.state.config.workspace.show_nav_pane =
                    !self.state.config.workspace.show_nav_pane;
            }
            AppCommand::ToggleInspector => {
                self.state.config.workspace.show_inspector =
                    !self.state.config.workspace.show_inspector;
            }
            AppCommand::ToggleCommandPalette => {
                self.state.command_palette_open = !self.state.command_palette_open;
                self.state.command_palette_query.clear();
                self.state.command_palette_selected = 0;
            }
            AppCommand::ShowShortcutsDialog(show) => {
                self.state.show_shortcuts_dialog = show;
            }
            AppCommand::ShowAboutDialog(show) => {
                self.state.show_about_dialog = show;
            }
            AppCommand::ExplorerBack => {
                if let Some(prev) = self.state.explorer_back_stack.pop() {
                    if let Some(cur) = self.state.explorer_current_dir.replace(prev.clone()) {
                        self.state.explorer_forward_stack.push(cur);
                    }
                    expand_tree_ancestors(&mut self.state, &prev);
                    clear_explorer_selection(&mut self.state);
                    self.state.explorer_page = 0;
                    self.state.explorer_cache_dirty = true;
                }
            }
            AppCommand::ExplorerForward => {
                if let Some(next) = self.state.explorer_forward_stack.pop() {
                    if let Some(cur) = self.state.explorer_current_dir.replace(next.clone()) {
                        self.state.explorer_back_stack.push(cur);
                    }
                    expand_tree_ancestors(&mut self.state, &next);
                    clear_explorer_selection(&mut self.state);
                    self.state.explorer_page = 0;
                    self.state.explorer_cache_dirty = true;
                }
            }
            AppCommand::ExplorerUp => {
                if let Some(cur) = self.state.explorer_current_dir.clone()
                    && let Some(parent) = cur.parent()
                {
                    let parent_buf = parent.to_path_buf();
                    let within_root = self
                        .state
                        .analysis_report
                        .as_ref()
                        .is_none_or(|rep| cur != rep.scan.root_path);
                    if parent_buf != cur && within_root {
                        self.state.explorer_back_stack.push(cur);
                        self.state.explorer_forward_stack.clear();
                        self.state.explorer_current_dir = Some(parent_buf.clone());
                        expand_tree_ancestors(&mut self.state, &parent_buf);
                        clear_explorer_selection(&mut self.state);
                        self.state.explorer_page = 0;
                        self.state.explorer_cache_dirty = true;
                    }
                }
            }
            AppCommand::ExplorerNavigateTo(target) => {
                if self.state.explorer_current_dir.as_ref() != Some(&target) {
                    if let Some(cur) = self.state.explorer_current_dir.replace(target.clone()) {
                        self.state.explorer_back_stack.push(cur);
                    }
                    self.state.explorer_forward_stack.clear();
                    expand_tree_ancestors(&mut self.state, &target);
                    clear_explorer_selection(&mut self.state);
                    self.state.explorer_page = 0;
                    self.state.explorer_cache_dirty = true;
                }
            }
            AppCommand::ExplorerToggleTree => {
                self.state.config.workspace.show_explorer_tree =
                    !self.state.config.workspace.show_explorer_tree;
            }
            AppCommand::ExplorerSetSort(col) => {
                if self.state.config.workspace.explorer_sort_column == col {
                    self.state.config.workspace.explorer_sort_ascending =
                        !self.state.config.workspace.explorer_sort_ascending;
                } else {
                    self.state.config.workspace.explorer_sort_column = col;
                    self.state.config.workspace.explorer_sort_ascending = matches!(
                        col,
                        crate::config::ExplorerSortColumn::Name
                            | crate::config::ExplorerSortColumn::Type
                            | crate::config::ExplorerSortColumn::Location
                    );
                }
                self.state.explorer_page = 0;
                self.state.explorer_cache_dirty = true;
            }
            AppCommand::RevealInFileManager(path) => match reveal_in_file_manager(&path) {
                Ok(()) => {}
                Err(msg) => {
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Warning,
                        message: msg,
                    });
                }
            },
            AppCommand::QueueCleanupPaths(paths) => {
                let mut added = 0usize;
                for p in paths {
                    if self.state.cleanup_selected_paths.insert(p) {
                        added += 1;
                    }
                }
                self.state.status_banner = Some(StatusBanner {
                    level: StatusLevel::Info,
                    message: format!(
                        "Queued {added} file(s) for Cleanup Review ({} total). Open Cleanup Center to preview and confirm.",
                        self.state.cleanup_selected_paths.len()
                    ),
                });
            }
            AppCommand::ExitApp => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            AppCommand::UseDefaultQuarantineFolder(vol_root) => {
                let qdir = vol_root.join(".diskpilot_quarantine");
                if let Some(db) = &self.state.db
                    && let Ok(guard) = db.lock()
                    && let Err(err) = cleanup_repo::upsert_quarantine_root(&guard, &vol_root, &qdir)
                {
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Error,
                        message: format!("Failed to save quarantine folder: {err}"),
                    });
                    return;
                }
                self.state.quarantine_roots.insert(vol_root, qdir.clone());
                self.state.status_banner = Some(StatusBanner {
                    level: StatusLevel::Success,
                    message: format!("Approved quarantine folder: {}", qdir.display()),
                });
            }
            AppCommand::ApproveQuarantineFolder(vol_root) => {
                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    if !same_filesystem(&vol_root, &folder).unwrap_or(false) {
                        self.state.status_banner = Some(StatusBanner {
                            level: StatusLevel::Error,
                            message: format!(
                                "Selected folder {} is not on volume {}. Choose a folder on the same volume.",
                                folder.display(),
                                vol_root.display()
                            ),
                        });
                        return;
                    }
                    if let Some(db) = &self.state.db
                        && let Ok(guard) = db.lock()
                        && let Err(err) =
                            cleanup_repo::upsert_quarantine_root(&guard, &vol_root, &folder)
                    {
                        self.state.status_banner = Some(StatusBanner {
                            level: StatusLevel::Error,
                            message: format!("Failed to save quarantine folder: {err}"),
                        });
                        return;
                    }
                    self.state.quarantine_roots.insert(vol_root, folder.clone());
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Success,
                        message: format!("Approved quarantine folder: {}", folder.display()),
                    });
                }
            }
            AppCommand::GenerateCleanupPreview => {
                let all_candidates = collect_review_candidates(&self.state);
                let mut selected: Vec<_> = all_candidates
                    .into_iter()
                    .filter(|c| self.state.cleanup_selected_paths.contains(&c.path))
                    .collect();

                // Also preserve any items queued directly from File Explorer that were not in discovery/duplicates.
                let mut seen: std::collections::HashSet<_> =
                    selected.iter().map(|c| c.path.clone()).collect();
                for path in &self.state.cleanup_selected_paths {
                    if seen.insert(path.clone()) {
                        if let Some(entry) =
                            self.state.indexed_entries.iter().find(|e| &e.path == path)
                        {
                            selected.push(crate::cleanup::CleanupCandidate::from_entry(
                                entry,
                                "Selected from File Explorer".to_owned(),
                            ));
                        } else {
                            let file_name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| path.display().to_string());
                            selected.push(crate::cleanup::CleanupCandidate {
                                file_entry_id: None,
                                path: path.clone(),
                                file_name,
                                entry_type: crate::domain::file_entry::EntryType::RegularFile,
                                expected_size_bytes: None,
                                expected_modified_at: None,
                                expected_file_identity: None,
                                discovery_reason: "Selected manually".to_owned(),
                            });
                        }
                    }
                }

                if selected.is_empty() {
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Warning,
                        message: "Select at least one file before generating a preview.".to_owned(),
                    });
                    return;
                }

                let preview = generate_preview(&CleanupRequest {
                    operation_type: self.state.cleanup_operation_type,
                    candidates: selected,
                    quarantine_roots: self.state.quarantine_roots.clone(),
                });
                self.state.cleanup_preview = Some(preview);
                self.state.cleanup_confirm_checked = false;
                self.state.cleanup_tab = CleanupTab::Preview;
            }
            AppCommand::ExecuteCleanupPreview => {
                if self.state.active_cleanup.is_some() {
                    return;
                }
                self.state.cleanup_confirm_checked = false;
                let Some(preview) = self.state.cleanup_preview.clone() else {
                    return;
                };
                if preview.valid_files == 0 {
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Warning,
                        message: "No valid files in preview to execute.".to_owned(),
                    });
                    return;
                }
                let Some(db) = self.state.db.clone() else {
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Error,
                        message: "Cannot execute cleanup: local SQLite database is unavailable."
                            .to_owned(),
                    });
                    return;
                };

                let cancellation = CancellationToken::new();
                let progress = Arc::new(Mutex::new(CleanupBatchProgress {
                    total_items: preview.valid_files,
                    processed_items: 0,
                    succeeded_items: 0,
                    failed_items: 0,
                    current_file: None,
                    cancelled: false,
                }));
                let qroots = self.state.quarantine_roots.clone();
                let worker_cancel = cancellation.clone();
                let worker_prog = progress.clone();

                let join_handle = std::thread::spawn(move || {
                    execute_cleanup_preview(
                        &db,
                        &preview,
                        &qroots,
                        &HostPlatform,
                        &worker_cancel,
                        |snap| {
                            if let Ok(mut guard) = worker_prog.lock() {
                                *guard = snap;
                            }
                        },
                    )
                });

                self.state.active_cleanup = Some(ActiveCleanupHandle {
                    cancellation,
                    progress,
                    join_handle: Some(join_handle),
                });
            }
            AppCommand::CancelCleanup => {
                if let Some(handle) = &self.state.active_cleanup {
                    handle.cancellation.cancel();
                }
            }
            AppCommand::RestoreQuarantined { record_id, mode } => {
                let Some(db) = &self.state.db else {
                    return;
                };
                let result = {
                    let guard = db.lock().expect("database mutex poisoned");
                    restore_quarantined_file(&guard, record_id, mode)
                };
                match result {
                    Ok(outcome) => {
                        let extra = outcome
                            .metadata_note
                            .map(|n| format!(" ({n})"))
                            .unwrap_or_default();
                        self.state.status_banner = Some(StatusBanner {
                            level: StatusLevel::Success,
                            message: format!(
                                "Restored to {}{extra}",
                                outcome.restored_path.display()
                            ),
                        });
                    }
                    Err(err) => {
                        self.state.status_banner = Some(StatusBanner {
                            level: StatusLevel::Error,
                            message: format!("Restoration failed: {err}"),
                        });
                    }
                }
                self.refresh_cleanup_lists();
            }
            AppCommand::ChooseRestoreDestination(record_id) => {
                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    let file_name = self
                        .state
                        .quarantined_records
                        .iter()
                        .find(|r| r.id == record_id)
                        .and_then(|r| r.original_path.file_name().map(|n| n.to_os_string()));
                    if let Some(name) = file_name {
                        let target = folder.join(name);
                        self.handle_command(
                            ctx,
                            AppCommand::RestoreQuarantined {
                                record_id,
                                mode: RestoreDestinationMode::CustomPath(target),
                            },
                        );
                    }
                }
            }
            AppCommand::RefreshCleanupData => {
                self.refresh_cleanup_lists();
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) -> Option<AppCommand> {
        let wants_text = ctx.egui_wants_keyboard_input();
        let mut cmd = None;
        ctx.input(|i| {
            const SHORTCUT_KEYS: [egui::Key; 18] = [
                egui::Key::Num1,
                egui::Key::Num2,
                egui::Key::Num3,
                egui::Key::Num4,
                egui::Key::Num5,
                egui::Key::Num6,
                egui::Key::Num7,
                egui::Key::Num8,
                egui::Key::Num9,
                egui::Key::F,
                egui::Key::K,
                egui::Key::B,
                egui::Key::O,
                egui::Key::T,
                egui::Key::ArrowLeft,
                egui::Key::ArrowRight,
                egui::Key::F5,
                egui::Key::Backspace,
            ];
            for key in SHORTCUT_KEYS {
                if i.key_pressed(key)
                    && let Some(resolved) = resolve_global_shortcut(
                        i.modifiers,
                        key,
                        wants_text,
                        self.state.active_section,
                        self.state.config.theme,
                    )
                {
                    cmd = Some(resolved);
                }
            }

            if i.key_pressed(egui::Key::Escape) {
                if self.state.command_palette_open {
                    self.state.command_palette_open = false;
                } else if self.state.show_shortcuts_dialog || self.state.show_about_dialog {
                    self.state.show_shortcuts_dialog = false;
                    self.state.show_about_dialog = false;
                } else if self.state.active_scan.is_some() {
                    cmd = Some(AppCommand::CancelScan);
                }
            }
        });
        cmd
    }
}

/// Resolve a global application keyboard shortcut using egui's cross-platform
/// `modifiers.command` (`Cmd` on macOS, `Ctrl` on Windows/Linux).
pub fn resolve_global_shortcut(
    modifiers: egui::Modifiers,
    key: egui::Key,
    wants_text: bool,
    active_section: NavSection,
    current_theme: crate::config::ThemePreference,
) -> Option<AppCommand> {
    if modifiers.command && !modifiers.alt {
        let nav_idx = match key {
            egui::Key::Num1 => Some(0),
            egui::Key::Num2 => Some(1),
            egui::Key::Num3 => Some(2),
            egui::Key::Num4 => Some(3),
            egui::Key::Num5 => Some(4),
            egui::Key::Num6 => Some(5),
            egui::Key::Num7 => Some(6),
            egui::Key::Num8 => Some(7),
            egui::Key::Num9 => Some(8),
            _ => None,
        };
        if let Some(idx) = nav_idx {
            return NavSection::ALL.get(idx).copied().map(AppCommand::Navigate);
        }
        return match key {
            egui::Key::F => Some(AppCommand::Navigate(NavSection::FileExplorer)),
            egui::Key::K => Some(AppCommand::ToggleCommandPalette),
            egui::Key::B => Some(AppCommand::ToggleNavPane),
            egui::Key::O => Some(AppCommand::BrowseScanRoot),
            egui::Key::T => {
                let next = match current_theme {
                    crate::config::ThemePreference::System => crate::config::ThemePreference::Light,
                    crate::config::ThemePreference::Light => crate::config::ThemePreference::Dark,
                    crate::config::ThemePreference::Dark => crate::config::ThemePreference::System,
                };
                Some(AppCommand::SetTheme(next))
            }
            _ => None,
        };
    }

    if !modifiers.command && modifiers.alt && active_section == NavSection::FileExplorer {
        return match key {
            egui::Key::ArrowLeft => Some(AppCommand::ExplorerBack),
            egui::Key::ArrowRight => Some(AppCommand::ExplorerForward),
            _ => None,
        };
    }

    if !modifiers.command && !modifiers.alt && !wants_text {
        return match key {
            egui::Key::F5 => Some(AppCommand::RefreshVolumes),
            egui::Key::Backspace if active_section == NavSection::FileExplorer => {
                Some(AppCommand::ExplorerUp)
            }
            _ => None,
        };
    }

    None
}

impl eframe::App for DiskPilotApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.theme_applied {
            apply_theme(&ctx, self.state.config.theme);
            self.theme_applied = true;
        }
        if !self.initial_analysis_triggered {
            self.initial_analysis_triggered = true;
            if let Some(scan_id) = self.state.selected_scan_id {
                self.spawn_analysis(scan_id);
            }
        }

        self.poll_active_scan(&ctx);
        self.poll_active_analysis(&ctx);
        self.poll_active_duplicate_scan(&ctx);
        self.poll_active_cleanup(&ctx);

        let palette = Palette::from_visuals(&ui.style().visuals);
        let mut pending_cmd = self.handle_shortcuts(&ctx);

        // Menu Bar + Contextual Toolbar
        egui::Panel::top("diskpilot_menu_bar")
            .frame(
                egui::Frame::new()
                    .fill(palette.bg_sidebar)
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .stroke(egui::Stroke::new(1.0, palette.card_border)),
            )
            .show(ui, |ui| {
                if let Some(cmd) = render_menu_bar(ui, &self.state) {
                    pending_cmd = Some(cmd);
                }
            });

        egui::Panel::top("diskpilot_toolbar")
            .frame(
                egui::Frame::new()
                    .fill(palette.bg_elevated)
                    .inner_margin(egui::Margin::symmetric(12, 6))
                    .stroke(egui::Stroke::new(1.0, palette.card_border)),
            )
            .show(ui, |ui| {
                if let Some(cmd) = render_contextual_toolbar(ui, &mut self.state, &palette) {
                    pending_cmd = Some(cmd);
                }
            });

        // Bottom status bar
        egui::Panel::bottom("diskpilot_status_bar")
            .frame(
                egui::Frame::new()
                    .fill(palette.bg_sidebar)
                    .inner_margin(egui::Margin::symmetric(12, 4))
                    .stroke(egui::Stroke::new(1.0, palette.card_border)),
            )
            .show(ui, |ui| {
                render_status_bar(ui, &self.state, &palette);
            });

        // Collapsible & Resizable Navigation Pane
        let avail_win_w = ctx.content_rect().width();
        let mut active_nav_w = 0.0_f32;
        if self.state.config.workspace.show_nav_pane {
            let safe_ws = self.state.config.workspace.sanitized();
            let nav_resp = egui::Panel::left("diskpilot_sidebar")
                .resizable(true)
                .default_size(safe_ws.nav_pane_width)
                .min_size(165.0)
                .max_size(300.0)
                .frame(
                    egui::Frame::new()
                        .fill(palette.bg_sidebar)
                        .inner_margin(egui::Margin::symmetric(8, 8))
                        .stroke(egui::Stroke::new(1.0, palette.card_border)),
                )
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if let Some(cmd) =
                                render_sidebar(ui, self.state.active_section, &palette)
                            {
                                pending_cmd = Some(cmd);
                            }
                        });
                });
            active_nav_w = nav_resp.response.rect.width();
            self.state.config.workspace.nav_pane_width = active_nav_w;
        }

        // Collapsible & Resizable Details Inspector (never leaves central workspace < 360 logical px)
        if self.state.config.workspace.show_inspector && (avail_win_w - active_nav_w) >= 580.0 {
            let safe_ws = self.state.config.workspace.sanitized();
            let max_insp = (avail_win_w - active_nav_w - 360.0).clamp(200.0, 420.0);
            let insp_resp = egui::Panel::right("diskpilot_inspector")
                .resizable(true)
                .default_size(safe_ws.inspector_width.min(max_insp))
                .min_size(200.0)
                .max_size(max_insp)
                .frame(
                    egui::Frame::new()
                        .fill(palette.bg_sidebar)
                        .inner_margin(egui::Margin::same(10))
                        .stroke(egui::Stroke::new(1.0, palette.card_border)),
                )
                .show(ui, |ui| {
                    render_inspector_shell(ui, &self.state, &palette);
                });
            self.state.config.workspace.inspector_width = insp_resp.response.rect.width();
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.bg_canvas)
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ui, |ui| {
                if let Some(cmd) =
                    render_main_content(ui, &mut self.state, &mut self.new_pattern_buf, &palette)
                {
                    pending_cmd = Some(cmd);
                }
            });

        if let Some(cmd) = render_command_palette(&ctx, &mut self.state, &palette) {
            pending_cmd = Some(cmd);
        }
        render_help_dialogs(&ctx, &mut self.state, &palette);

        if let Some(cmd) = pending_cmd {
            self.handle_command(&ctx, cmd);
        }
    }

    fn on_exit(&mut self) {
        if let Some(mut handle) = self.state.active_scan.take() {
            handle.cancellation.cancel();
            if let Some(jh) = handle.join_handle.take() {
                let _ = jh.join();
            }
        }
        if let Some(mut handle) = self.state.active_duplicate_scan.take() {
            handle.cancellation.cancel();
            if let Some(jh) = handle.join_handle.take() {
                let _ = jh.join();
            }
        }
        if let Some(mut handle) = self.state.active_cleanup.take() {
            handle.cancellation.cancel();
            if let Some(jh) = handle.join_handle.take() {
                let _ = jh.join();
            }
        }
        if let Some(mut handle) = self.state.active_analysis.take()
            && let Some(jh) = handle.join_handle.take()
        {
            let _ = jh.join();
        }
        if self.state.config_load_error.is_none()
            && let Some(path) = self.state.config_path.as_deref()
        {
            self.state.config.workspace = self.state.config.workspace.sanitized();
            if let Err(err) = save_config(path, &self.state.config) {
                tracing::error!(error = %err, path = %path.display(), "Failed to save workspace preferences on exit");
            }
        }
        tracing::info!("DiskPilot shutting down");
    }
}

fn clear_explorer_selection(state: &mut AppState) {
    state.explorer_selected_entry = None;
    state.explorer_selected_paths.clear();
    state.explorer_selection_anchor = None;
    state.explorer_focused_row = None;
}

fn expand_tree_ancestors(state: &mut AppState, target: &Path) {
    let root = state
        .analysis_report
        .as_ref()
        .map(|r| r.scan.root_path.as_path());
    let mut cur = Some(target);
    while let Some(p) = cur {
        state.explorer_tree_expanded.insert(p.to_path_buf());
        if root == Some(p) {
            break;
        }
        cur = p.parent();
    }
}

/// Validate that an indexed path still exists on disk without following symlinks.
pub fn validate_reveal_path(path: &Path) -> Result<(), String> {
    std::fs::symlink_metadata(path).map(|_| ()).map_err(|err| {
        format!(
            "Cannot reveal '{}': indexed path is missing or inaccessible ({err}).",
            path.display()
        )
    })
}

fn reveal_in_file_manager(path: &Path) -> Result<(), String> {
    validate_reveal_path(path)?;

    #[cfg(target_os = "windows")]
    {
        let arg = format!("/select,{}", path.display());
        std::process::Command::new("explorer.exe")
            .arg(arg)
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("Failed to launch File Explorer: {err}"))
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("Failed to launch Finder: {err}"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        open::that_detached(target).map_err(|err| format!("Failed to open file manager: {err}"))
    }
}

fn render_inspector_shell(ui: &mut egui::Ui, state: &AppState, palette: &Palette) {
    ui.label(
        egui::RichText::new("Details Inspector")
            .size(13.5)
            .strong()
            .color(palette.text_primary),
    );
    ui.separator();
    ui.add_space(4.0);

    // Contextual Volume Inspector on Disks & Volumes
    if state.active_section == NavSection::Disks
        && let Some(mount) = &state.selected_volume
        && let Some(vol) = state.volumes.iter().find(|v| &v.mount_point == mount)
    {
        render_volume_inspector(ui, state, palette, vol);
        return;
    }

    // Contextual Treemap Node Inspector on Scanner & Treemap
    if state.active_section == NavSection::DiskAnalyzer
        && let Some(report) = &state.analysis_report
        && let Some(tree) = &report.treemap
        && let Some(node_id) = state.treemap_selected_node
        && let Some(node) = tree.get(node_id)
    {
        render_treemap_node_inspector(ui, palette, node, report.statistics.scan_complete);
        return;
    }

    let multi_count = state.explorer_selected_paths.len();
    if multi_count > 1 {
        let mut files = 0usize;
        let mut dirs = 0usize;
        let mut other = 0usize;
        let mut combined_file_bytes = 0u64;
        let mut common_ext: Option<Option<String>> = None;
        let mut common_parent: Option<Option<std::path::PathBuf>> = None;

        for entry in state.indexed_entries.iter() {
            if !state.explorer_selected_paths.contains(&entry.path) {
                continue;
            }
            match entry.entry_type {
                crate::domain::file_entry::EntryType::RegularFile => {
                    files += 1;
                    combined_file_bytes = combined_file_bytes.saturating_add(entry.size_bytes);
                }
                crate::domain::file_entry::EntryType::Directory => dirs += 1,
                _ => other += 1,
            }
            match &common_ext {
                None => common_ext = Some(entry.extension.clone()),
                Some(prev) if prev != &entry.extension => common_ext = Some(None),
                _ => {}
            }
            let parent = entry.path.parent().map(Path::to_path_buf);
            match &common_parent {
                None => common_parent = Some(parent),
                Some(prev) if prev != &parent => common_parent = Some(None),
                _ => {}
            }
        }

        ui.label(egui::RichText::new(format!("{multi_count} Items Selected")).strong());
        ui.add_space(4.0);
        egui::Grid::new("insp_multi_grid")
            .num_columns(2)
            .spacing([10.0, 4.0])
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new("Breakdown")
                        .small()
                        .color(palette.muted_text),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "{files} file(s), {dirs} folder(s), {other} other"
                    ))
                    .small(),
                );
                ui.end_row();
                ui.label(
                    egui::RichText::new("File Bytes")
                        .small()
                        .color(palette.muted_text),
                );
                ui.label(
                    egui::RichText::new(bytesize::ByteSize(combined_file_bytes).to_string())
                        .small()
                        .strong(),
                );
                ui.end_row();
                if let Some(Some(ext)) = common_ext {
                    ui.label(
                        egui::RichText::new("Shared Ext")
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.label(egui::RichText::new(format!(".{ext}")).small());
                    ui.end_row();
                }
                if let Some(Some(parent)) = common_parent {
                    ui.label(
                        egui::RichText::new("Parent")
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.label(
                        egui::RichText::new(parent.display().to_string())
                            .small()
                            .monospace(),
                    );
                    ui.end_row();
                }
            });
        if dirs > 0 {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "Note: Combined size sums selected files only to avoid double-counting nested folders.",
                )
                .small()
                .color(palette.muted_text),
            );
        }
    } else if let Some(sel_idx) = state.explorer_selected_entry
        && let Some(entry) = state.indexed_entries.get(sel_idx)
    {
        if entry.entry_type == crate::domain::file_entry::EntryType::Directory {
            render_directory_inspector(ui, state, palette, &entry.path, Some(entry));
        } else {
            ui.label(egui::RichText::new(&entry.file_name).strong());
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Copy Path").clicked() {
                    ui.ctx().copy_text(entry.path.display().to_string());
                }
            });
            ui.label(
                egui::RichText::new(entry.path.display().to_string())
                    .small()
                    .monospace()
                    .color(palette.muted_text),
            );
            ui.add_space(6.0);
            egui::Grid::new("insp_file_grid")
                .num_columns(2)
                .spacing([10.0, 4.0])
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Type")
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.label(egui::RichText::new(entry.entry_type.as_str()).small());
                    ui.end_row();

                    ui.label(
                        egui::RichText::new("Category")
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.label(egui::RichText::new(classify_entry(entry).label()).small());
                    ui.end_row();

                    ui.label(
                        egui::RichText::new("Extension")
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.label(
                        egui::RichText::new(entry.extension.as_deref().unwrap_or("—")).small(),
                    );
                    ui.end_row();

                    ui.label(
                        egui::RichText::new("Size")
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "{} ({} B)",
                            bytesize::ByteSize(entry.size_bytes),
                            entry.size_bytes
                        ))
                        .small(),
                    );
                    ui.end_row();

                    ui.label(
                        egui::RichText::new("Modified")
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.label(
                        egui::RichText::new(
                            entry
                                .modified_at
                                .map(|dt| dt.format("%Y-%m-%d %H:%M:%S UTC").to_string())
                                .unwrap_or_else(|| "Unknown".to_owned()),
                        )
                        .small(),
                    );
                    ui.end_row();

                    ui.label(
                        egui::RichText::new("Created")
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.label(
                        egui::RichText::new(
                            entry
                                .created_at
                                .map(|dt| dt.format("%Y-%m-%d %H:%M:%S UTC").to_string())
                                .unwrap_or_else(|| "Unavailable".to_owned()),
                        )
                        .small(),
                    );
                    ui.end_row();

                    ui.label(
                        egui::RichText::new("Flags")
                            .small()
                            .color(palette.muted_text),
                    );
                    let flags = match (entry.is_hidden, entry.is_symlink) {
                        (true, true) => "Hidden, Symlink",
                        (true, false) => "Hidden",
                        (false, true) => "Symlink",
                        (false, false) => "None",
                    };
                    ui.label(egui::RichText::new(flags).small());
                    ui.end_row();

                    ui.label(
                        egui::RichText::new("BLAKE3")
                            .small()
                            .color(palette.muted_text),
                    );
                    if let Some(hash) = &entry.content_hash {
                        ui.label(
                            egui::RichText::new(format!("{}…", &hash[..hash.len().min(16)]))
                                .small()
                                .monospace(),
                        )
                        .on_hover_text(hash);
                    } else {
                        ui.label(
                            egui::RichText::new("Not hashed yet")
                                .small()
                                .color(palette.muted_text),
                        );
                    }
                    ui.end_row();

                    if let Some(report) = &state.analysis_report {
                        ui.label(
                            egui::RichText::new("Scan")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(
                            egui::RichText::new(format!(
                                "{} ({})",
                                report.scan.status,
                                report.scan.started_at.format("%Y-%m-%d %H:%M")
                            ))
                            .small(),
                        );
                        ui.end_row();
                    }
                });
        }
    } else if state.active_section == NavSection::FileExplorer
        && let Some(dir) = &state.explorer_current_dir
    {
        render_directory_inspector(ui, state, palette, dir, None);
    } else if let Some(scan) = state.recent_scans.first() {
        ui.label(egui::RichText::new("Active Scan").strong());
        ui.monospace(scan.root_path.display().to_string());
        ui.label(format!("Status: {}", scan.status));
        ui.label(format!("Files: {}", scan.files_processed));
        ui.label(format!("Dirs: {}", scan.directories_processed));
        ui.label(format!("Size: {}", bytesize::ByteSize(scan.total_bytes)));
    } else {
        ui.label(
            egui::RichText::new("Select a file, folder, or volume to inspect its details.")
                .small()
                .color(palette.muted_text),
        );
    }
}

fn render_directory_inspector(
    ui: &mut egui::Ui,
    state: &AppState,
    palette: &Palette,
    dir: &Path,
    entry: Option<&crate::domain::file_entry::FileEntry>,
) {
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| dir.display().to_string());
    ui.label(egui::RichText::new(name).strong());
    ui.horizontal_wrapped(|ui| {
        if ui.small_button("Copy Path").clicked() {
            ui.ctx().copy_text(dir.display().to_string());
        }
    });
    ui.label(
        egui::RichText::new(dir.display().to_string())
            .small()
            .monospace()
            .color(palette.muted_text),
    );
    ui.add_space(6.0);

    let stats = state
        .analysis_report
        .as_ref()
        .and_then(|r| r.directories.get(dir));

    egui::Grid::new("insp_dir_grid")
        .num_columns(2)
        .spacing([10.0, 4.0])
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new("Type")
                    .small()
                    .color(palette.muted_text),
            );
            ui.label(egui::RichText::new("Directory").small());
            ui.end_row();

            if let Some(st) = stats {
                ui.label(
                    egui::RichText::new("Total Size")
                        .small()
                        .color(palette.muted_text),
                );
                ui.label(
                    egui::RichText::new(bytesize::ByteSize(st.recursive_bytes).to_string())
                        .small()
                        .strong(),
                );
                ui.end_row();

                ui.label(
                    egui::RichText::new("Direct Size")
                        .small()
                        .color(palette.muted_text),
                );
                ui.label(
                    egui::RichText::new(bytesize::ByteSize(st.direct_bytes).to_string()).small(),
                );
                ui.end_row();

                ui.label(
                    egui::RichText::new("Files")
                        .small()
                        .color(palette.muted_text),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "{} total ({} direct)",
                        st.recursive_files, st.direct_files
                    ))
                    .small(),
                );
                ui.end_row();

                ui.label(
                    egui::RichText::new("Subfolders")
                        .small()
                        .color(palette.muted_text),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "{} total ({} direct)",
                        st.recursive_dirs, st.direct_dirs
                    ))
                    .small(),
                );
                ui.end_row();

                ui.label(
                    egui::RichText::new("Snapshot")
                        .small()
                        .color(palette.muted_text),
                );
                ui.label(
                    egui::RichText::new(if st.is_complete {
                        "Complete"
                    } else {
                        "Partial / Incomplete"
                    })
                    .small()
                    .color(if st.is_complete {
                        palette.success
                    } else {
                        palette.warning
                    }),
                );
                ui.end_row();
            }

            if let Some(e) = entry {
                ui.label(
                    egui::RichText::new("Modified")
                        .small()
                        .color(palette.muted_text),
                );
                ui.label(
                    egui::RichText::new(
                        e.modified_at
                            .map(|dt| dt.format("%Y-%m-%d %H:%M:%S UTC").to_string())
                            .unwrap_or_else(|| "Unknown".to_owned()),
                    )
                    .small(),
                );
                ui.end_row();
            }
        });
}

fn render_volume_inspector(
    ui: &mut egui::Ui,
    state: &AppState,
    palette: &Palette,
    vol: &crate::platform::VolumeDescriptor,
) {
    let pres = crate::ui::disks_view::volume_presentation(vol);
    ui.label(egui::RichText::new(&pres.title).strong());
    ui.horizontal_wrapped(|ui| {
        if ui.small_button("Copy Mount Path").clicked() {
            ui.ctx().copy_text(pres.mount_label.clone());
        }
    });
    ui.label(
        egui::RichText::new(&pres.mount_label)
            .small()
            .monospace()
            .color(palette.muted_text),
    );
    ui.add_space(6.0);

    egui::Grid::new("insp_vol_grid")
        .num_columns(2)
        .spacing([10.0, 4.0])
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new("Filesystem")
                    .small()
                    .color(palette.muted_text),
            );
            ui.label(egui::RichText::new(&pres.fs_label).small());
            ui.end_row();

            ui.label(
                egui::RichText::new("Volume Type")
                    .small()
                    .color(palette.muted_text),
            );
            ui.label(egui::RichText::new(&pres.kind_label).small());
            ui.end_row();

            ui.label(
                egui::RichText::new("Read-Only")
                    .small()
                    .color(palette.muted_text),
            );
            let ro_text = match vol.is_read_only {
                Some(true) => "Yes",
                Some(false) => "No",
                None => "Unknown",
            };
            ui.label(egui::RichText::new(ro_text).small());
            ui.end_row();

            ui.label(
                egui::RichText::new("Total")
                    .small()
                    .color(palette.muted_text),
            );
            ui.label(
                egui::RichText::new(
                    pres.total_bytes
                        .map(|b| bytesize::ByteSize(b).to_string())
                        .unwrap_or_else(|| "Unavailable".to_owned()),
                )
                .small(),
            );
            ui.end_row();

            ui.label(
                egui::RichText::new("Used")
                    .small()
                    .color(palette.muted_text),
            );
            ui.label(
                egui::RichText::new(
                    pres.used_bytes
                        .map(|b| bytesize::ByteSize(b).to_string())
                        .unwrap_or_else(|| "Unavailable".to_owned()),
                )
                .small(),
            );
            ui.end_row();

            ui.label(
                egui::RichText::new("Free")
                    .small()
                    .color(palette.muted_text),
            );
            ui.label(
                egui::RichText::new(
                    pres.available_bytes
                        .map(|b| bytesize::ByteSize(b).to_string())
                        .unwrap_or_else(|| "Unavailable".to_owned()),
                )
                .small(),
            );
            ui.end_row();

            if let Some(frac) = pres.usage_fraction {
                ui.label(
                    egui::RichText::new("Usage")
                        .small()
                        .color(palette.muted_text),
                );
                ui.label(
                    egui::RichText::new(format!("{:.1}%", frac * 100.0))
                        .small()
                        .strong(),
                );
                ui.end_row();
            }
        });

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new("Associated Scan")
            .small()
            .strong()
            .color(palette.text_primary),
    );
    if let Some(scan) = state
        .recent_scans
        .iter()
        .find(|s| s.root_path == vol.mount_point)
    {
        ui.label(
            egui::RichText::new(format!(
                "Status: {} • {} files • {}",
                scan.status,
                scan.files_processed,
                bytesize::ByteSize(scan.total_bytes)
            ))
            .small()
            .color(palette.muted_text),
        );
    } else {
        ui.label(
            egui::RichText::new("Not scanned yet. Physical capacity is OS-reported.")
                .small()
                .color(palette.muted_text),
        );
    }
}

fn render_treemap_node_inspector(
    ui: &mut egui::Ui,
    palette: &Palette,
    node: &crate::analysis::TreemapNode,
    scan_complete: bool,
) {
    ui.label(egui::RichText::new(&node.name).strong());
    ui.horizontal_wrapped(|ui| {
        if ui.small_button("Copy Path").clicked() {
            ui.ctx().copy_text(node.path.display().to_string());
        }
    });
    ui.label(
        egui::RichText::new(node.path.display().to_string())
            .small()
            .monospace()
            .color(palette.muted_text),
    );
    ui.add_space(6.0);

    egui::Grid::new("insp_treemap_grid")
        .num_columns(2)
        .spacing([10.0, 4.0])
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new("Type")
                    .small()
                    .color(palette.muted_text),
            );
            ui.label(egui::RichText::new(if node.is_dir { "Directory" } else { "File" }).small());
            ui.end_row();

            if !node.is_dir {
                let ext = node.path.extension().and_then(|e| e.to_str());
                ui.label(
                    egui::RichText::new("Category")
                        .small()
                        .color(palette.muted_text),
                );
                ui.label(
                    egui::RichText::new(crate::analysis::classify_extension(ext).label()).small(),
                );
                ui.end_row();
            }

            ui.label(
                egui::RichText::new("Total Size")
                    .small()
                    .color(palette.muted_text),
            );
            ui.label(
                egui::RichText::new(format!(
                    "{} ({} B)",
                    bytesize::ByteSize(node.total_bytes),
                    node.total_bytes
                ))
                .small()
                .strong(),
            );
            ui.end_row();

            if node.is_dir {
                ui.label(
                    egui::RichText::new("Direct Size")
                        .small()
                        .color(palette.muted_text),
                );
                ui.label(
                    egui::RichText::new(bytesize::ByteSize(node.direct_bytes).to_string()).small(),
                );
                ui.end_row();

                ui.label(
                    egui::RichText::new("Files")
                        .small()
                        .color(palette.muted_text),
                );
                ui.label(egui::RichText::new(node.file_count.to_string()).small());
                ui.end_row();
            }

            ui.label(
                egui::RichText::new("Snapshot")
                    .small()
                    .color(palette.muted_text),
            );
            ui.label(
                egui::RichText::new(if scan_complete {
                    "Complete"
                } else {
                    "Partial / Incomplete"
                })
                .small()
                .color(if scan_complete {
                    palette.success
                } else {
                    palette.warning
                }),
            );
            ui.end_row();
        });
}
