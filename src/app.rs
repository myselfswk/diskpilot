use std::time::Duration;

use chrono::Utc;
use eframe::egui;
use uuid::Uuid;

use crate::config::{AppConfig, backup_corrupt_config, save_config};
use crate::core::events::{AppCommand, StatusLevel};
use crate::core::state::{ActiveScanHandle, AppState, StatusBanner};
use crate::db::repositories::{
    exclusions as exclusions_repo, scans as scans_repo, settings as settings_repo,
};
use crate::domain::scan::ScanStatus;
use crate::platform::{HostPlatform, PlatformOperations};
use crate::scanner::{CancellationToken, ProgressReporter, ScanOptions, run_scan_blocking};
use crate::ui::dashboard::render_main_content;
use crate::ui::sidebar::render_sidebar;
use crate::ui::theme::{Palette, apply_theme};

/// Top-level `eframe` application shell for DiskPilot.
pub struct DiskPilotApp {
    state: AppState,
    new_pattern_buf: String,
    theme_applied: bool,
}

impl DiskPilotApp {
    /// Create a new `DiskPilotApp` from initialized application state.
    pub fn new(state: AppState) -> Self {
        Self {
            state,
            new_pattern_buf: String::new(),
            theme_applied: false,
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
                    self.state.volumes = volumes;
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Info,
                        message: format!("Detected {count} mounted volume(s)."),
                    });
                }
                Err(err) => {
                    self.state.status_banner = Some(StatusBanner {
                        level: StatusLevel::Error,
                        message: format!("Failed to refresh volumes: {err}"),
                    });
                }
            },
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
        }
    }
}

impl eframe::App for DiskPilotApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.theme_applied {
            apply_theme(&ctx, self.state.config.theme);
            self.theme_applied = true;
        }

        self.poll_active_scan(&ctx);

        let palette = Palette::from_visuals(&ui.style().visuals);
        let mut pending_cmd = None;

        egui::Panel::left("diskpilot_sidebar")
            .resizable(false)
            .default_size(220.0)
            .min_size(190.0)
            .show(ui, |ui| {
                if let Some(cmd) = render_sidebar(
                    ui,
                    self.state.active_section,
                    self.state.config.theme,
                    &palette,
                ) {
                    pending_cmd = Some(cmd);
                }
            });

        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(cmd) =
                render_main_content(ui, &mut self.state, &mut self.new_pattern_buf, &palette)
            {
                pending_cmd = Some(cmd);
            }
        });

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
        tracing::info!("DiskPilot shutting down");
    }
}
