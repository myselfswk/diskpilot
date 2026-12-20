use bytesize::ByteSize;
use chrono::{DateTime, Utc};
use eframe::egui;

use crate::core::events::{AppCommand, StatusLevel};
use crate::core::state::{AppState, NavSection};
use crate::domain::cleanup::{CleanupOperationType, CleanupRecord};
use crate::domain::scan::{ScanSession, ScanStatus};
use crate::platform::VolumeDescriptor;
use crate::ui::analysis_view::render_analysis_results;
use crate::ui::cleanup_view::{render_cleanup_center, render_quarantine_and_history};
use crate::ui::components::{card_with_border, empty_state, primary_button, storage_bar};
use crate::ui::discovery_view::render_file_discovery;
use crate::ui::disks_view::{render_disks_view, volume_presentation};
use crate::ui::duplicates_view::render_duplicate_finder;
use crate::ui::explorer_view::render_file_explorer;
use crate::ui::settings_view::render_settings_view;
use crate::ui::theme::Palette;

/// Render the active page inside the main content area.
pub fn render_main_content(
    ui: &mut egui::Ui,
    state: &mut AppState,
    new_pattern_buf: &mut String,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    // Explicit config load error banner (never silent-overwrites corrupt config)
    if let Some(err_msg) = &state.config_load_error {
        card_with_border(ui, palette, palette.error, |ui| {
            ui.label(
                egui::RichText::new("[ERR] Configuration Load Failed")
                    .strong()
                    .color(palette.error),
            );
            ui.label(err_msg);
            ui.label(
                egui::RichText::new(
                    "Your existing configuration file was preserved untouched. You can back it up and reset to safe defaults.",
                )
                .small()
                .color(palette.muted_text),
            );
            ui.add_space(6.0);
            if ui
                .button("Back up existing file & reset to defaults")
                .clicked()
            {
                command = Some(AppCommand::BackupAndResetConfig);
            }
        });
        ui.add_space(10.0);
    }

    // Explicit database initialization error banner
    if let Some(err_msg) = &state.db_init_error {
        card_with_border(ui, palette, palette.error, |ui| {
            ui.label(
                egui::RichText::new("[ERR] Local Database Initialization Failed")
                    .strong()
                    .color(palette.error),
            );
            ui.label(err_msg);
            ui.label(
                egui::RichText::new(
                    "Any existing database file was preserved untouched. Persistence is unavailable until resolved.",
                )
                .small()
                .color(palette.muted_text),
            );
        });
        ui.add_space(10.0);
    }

    // Transient status feedback banner (wrap-safe, never crowds Dismiss at narrow widths)
    if let Some(banner) = &state.status_banner {
        let (accent, prefix) = match banner.level {
            StatusLevel::Info => (palette.info, "[INFO]"),
            StatusLevel::Success => (palette.success, "[OK]"),
            StatusLevel::Warning => (palette.warning, "[WARN]"),
            StatusLevel::Error => (palette.error, "[ERR]"),
        };
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, accent))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Dismiss").clicked() {
                            command = Some(AppCommand::DismissStatus);
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!("{prefix} {}", banner.message))
                                        .small()
                                        .color(accent),
                                )
                                .wrap(),
                            );
                        });
                    });
                });
            });
        ui.add_space(6.0);
    }

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| match state.active_section {
            NavSection::Dashboard => {
                if let Some(cmd) = render_dashboard(ui, state, palette) {
                    command = Some(cmd);
                }
            }
            NavSection::Disks => {
                if let Some(cmd) = render_disks_view(ui, state, palette) {
                    command = Some(cmd);
                }
            }
            NavSection::DiskAnalyzer => {
                if let Some(cmd) = render_disk_analyzer(ui, state, palette) {
                    command = Some(cmd);
                }
            }
            NavSection::FileExplorer => {
                if let Some(cmd) = render_file_explorer(ui, state, palette) {
                    command = Some(cmd);
                }
            }
            NavSection::DuplicateFinder => {
                if let Some(cmd) = render_duplicate_finder(ui, state, palette) {
                    command = Some(cmd);
                }
            }
            NavSection::FileDiscovery => {
                if let Some(cmd) = render_file_discovery(ui, state, palette) {
                    command = Some(cmd);
                }
            }
            NavSection::CleanupCenter => {
                if let Some(cmd) = render_cleanup_center(ui, state, palette) {
                    command = Some(cmd);
                }
            }
            NavSection::QuarantineHistory => {
                if let Some(cmd) = render_quarantine_and_history(ui, state, palette) {
                    command = Some(cmd);
                }
            }
            NavSection::Settings => {
                if let Some(cmd) = render_settings_view(ui, state, new_pattern_buf, palette) {
                    command = Some(cmd);
                }
            }
        });

    command
}

/// Aggregate OS-reported physical storage metrics for the Dashboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DashboardStorageSummary {
    pub total_volumes: usize,
    pub reporting_volumes: usize,
    pub total_bytes: Option<u64>,
    pub used_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
}

/// Compute aggregate physical storage capacity from OS-reported volumes.
///
/// Returns `None` for capacity fields when no mounted volume reports capacity.
pub fn compute_dashboard_storage(volumes: &[VolumeDescriptor]) -> DashboardStorageSummary {
    let mut total_cap = 0u64;
    let mut total_avail = 0u64;
    let mut reporting_volumes = 0usize;
    for vol in volumes {
        if let (Some(t), Some(a)) = (vol.total_bytes, vol.available_bytes) {
            total_cap = total_cap.saturating_add(t);
            total_avail = total_avail.saturating_add(a);
            reporting_volumes += 1;
        }
    }
    if reporting_volumes > 0 {
        DashboardStorageSummary {
            total_volumes: volumes.len(),
            reporting_volumes,
            total_bytes: Some(total_cap),
            used_bytes: Some(total_cap.saturating_sub(total_avail)),
            available_bytes: Some(total_avail),
        }
    } else {
        DashboardStorageSummary {
            total_volumes: volumes.len(),
            reporting_volumes: 0,
            total_bytes: None,
            used_bytes: None,
            available_bytes: None,
        }
    }
}

/// Category of a persisted activity entry shown on the Dashboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityKind {
    Scan,
    Cleanup,
}

impl ActivityKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Scan => "Scan",
            Self::Cleanup => "Cleanup",
        }
    }
}

/// A real persisted event from scan sessions or cleanup/quarantine history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentActivityItem {
    pub timestamp: DateTime<Utc>,
    pub kind: ActivityKind,
    pub title: String,
    pub status: String,
    pub detail: String,
}

/// Merge persisted scan sessions and cleanup/quarantine records into newest-first order.
pub fn collect_recent_activity(
    scans: &[ScanSession],
    cleanup_history: &[CleanupRecord],
    limit: usize,
) -> Vec<RecentActivityItem> {
    let mut items = Vec::with_capacity(scans.len() + cleanup_history.len());

    for s in scans {
        let ts = s.completed_at.unwrap_or(s.started_at);
        items.push(RecentActivityItem {
            timestamp: ts,
            kind: ActivityKind::Scan,
            title: s.root_path.display().to_string(),
            status: s.status.as_str().to_owned(),
            detail: format!(
                "{} files, {} dirs ({})",
                s.files_processed,
                s.directories_processed,
                ByteSize(s.total_bytes)
            ),
        });
    }

    for rec in cleanup_history {
        let ts = rec.completed_at.unwrap_or(rec.created_at);
        let op = match rec.operation_type {
            CleanupOperationType::MoveToQuarantine => "Quarantine",
            CleanupOperationType::MoveToTrash => "OS Trash",
            CleanupOperationType::PermanentDelete => "Permanent Delete",
        };
        items.push(RecentActivityItem {
            timestamp: ts,
            kind: ActivityKind::Cleanup,
            title: rec.original_path.display().to_string(),
            status: rec.status.as_str().to_owned(),
            detail: format!("{op} • {}", ByteSize(rec.size_bytes)),
        });
    }

    items.sort_by_key(|a| std::cmp::Reverse(a.timestamp));
    items.truncate(limit);
    items
}

fn render_dashboard(ui: &mut egui::Ui, state: &AppState, palette: &Palette) -> Option<AppCommand> {
    let mut command = None;
    let is_scanning = state.active_scan.is_some();

    // Header & Quick Actions Strip
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.accent))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Dashboard")
                        .size(15.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.separator();
                if primary_button(ui, palette, "New Scan").clicked() {
                    command = Some(AppCommand::Navigate(NavSection::DiskAnalyzer));
                }
                if ui.small_button("Refresh Volumes").clicked() {
                    command = Some(AppCommand::RefreshVolumes);
                }
                if ui.small_button("Disks").clicked() {
                    command = Some(AppCommand::Navigate(NavSection::Disks));
                }
                if ui.small_button("Explorer").clicked() {
                    command = Some(AppCommand::Navigate(NavSection::FileExplorer));
                }
                if ui.small_button("Duplicates").clicked() {
                    command = Some(AppCommand::Navigate(NavSection::DuplicateFinder));
                }
                if ui.small_button("Discovery").clicked() {
                    command = Some(AppCommand::Navigate(NavSection::FileDiscovery));
                }
                if ui.small_button("Cleanup").clicked() {
                    command = Some(AppCommand::Navigate(NavSection::CleanupCenter));
                }
                if ui.small_button("Quarantine").clicked() {
                    command = Some(AppCommand::Navigate(NavSection::QuarantineHistory));
                }
            });
        });
    ui.add_space(8.0);

    // A. Physical Storage Overview (OS-reported capacity, distinct from indexed bytes)
    let storage = compute_dashboard_storage(&state.volumes);
    let cap_str = storage
        .total_bytes
        .map(|b| ByteSize(b).to_string())
        .unwrap_or_else(|| "Unavailable".to_owned());
    let used_str = storage
        .used_bytes
        .map(|b| ByteSize(b).to_string())
        .unwrap_or_else(|| "Unavailable".to_owned());
    let avail_str = storage
        .available_bytes
        .map(|b| ByteSize(b).to_string())
        .unwrap_or_else(|| "Unavailable".to_owned());

    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Physical Storage")
                        .small()
                        .strong()
                        .color(palette.text_primary),
                );
                ui.separator();
                for (label, value, color) in [
                    ("Total", cap_str.as_str(), palette.accent),
                    ("Used", used_str.as_str(), palette.warning),
                    ("Free", avail_str.as_str(), palette.success),
                ] {
                    ui.label(
                        egui::RichText::new(format!("{label}:"))
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.label(egui::RichText::new(value).small().strong().color(color));
                    ui.separator();
                }
                ui.label(
                    egui::RichText::new(format!(
                        "{} volume(s) ({} reporting) • OS-reported",
                        storage.total_volumes, storage.reporting_volumes
                    ))
                    .small()
                    .color(palette.muted_text),
                );
            });

            if let Some(err) = &state.volume_error {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(err).small().color(palette.error));
            } else if state.volumes.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("No mounted volumes reported by OS.")
                        .small()
                        .color(palette.muted_text),
                );
            } else {
                ui.add_space(6.0);
                egui::ScrollArea::horizontal()
                    .id_salt("dash_volumes_hscroll")
                    .show(ui, |ui| {
                        egui::Grid::new("dash_volumes_table")
                            .num_columns(7)
                            .striped(true)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                for h in [
                                    "Volume",
                                    "Mount",
                                    "FS / Type",
                                    "Used",
                                    "Free",
                                    "Usage",
                                    "Action",
                                ] {
                                    ui.label(
                                        egui::RichText::new(h)
                                            .small()
                                            .strong()
                                            .color(palette.muted_text),
                                    );
                                }
                                ui.end_row();

                                for vol in state.volumes.iter().take(6) {
                                    let pres = volume_presentation(vol);
                                    let is_selected =
                                        state.selected_scan_root.as_ref() == Some(&vol.mount_point);
                                    ui.label(
                                        egui::RichText::new(&pres.title)
                                            .small()
                                            .strong()
                                            .color(palette.text_primary),
                                    );
                                    ui.label(
                                        egui::RichText::new(&pres.mount_label)
                                            .small()
                                            .monospace()
                                            .color(palette.muted_text),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} • {}",
                                            pres.fs_label, pres.kind_label
                                        ))
                                        .small()
                                        .color(palette.muted_text),
                                    );
                                    ui.label(
                                        egui::RichText::new(
                                            pres.used_bytes
                                                .map(|b| ByteSize(b).to_string())
                                                .unwrap_or_else(|| "—".to_owned()),
                                        )
                                        .small(),
                                    );
                                    ui.label(
                                        egui::RichText::new(
                                            pres.available_bytes
                                                .map(|b| ByteSize(b).to_string())
                                                .unwrap_or_else(|| "—".to_owned()),
                                        )
                                        .small(),
                                    );
                                    ui.horizontal(|ui| {
                                        let frac = pres.usage_fraction.unwrap_or(0.0);
                                        let bar_color = if frac > 0.85 {
                                            palette.error
                                        } else if frac > 0.70 {
                                            palette.warning
                                        } else {
                                            palette.accent
                                        };
                                        ui.allocate_ui(egui::vec2(64.0, 8.0), |ui| {
                                            storage_bar(ui, palette, frac, bar_color);
                                        });
                                        if let Some(f) = pres.usage_fraction {
                                            ui.label(
                                                egui::RichText::new(format!("{:.0}%", f * 100.0))
                                                    .small()
                                                    .color(palette.muted_text),
                                            );
                                        }
                                    });
                                    if ui
                                        .add_enabled(
                                            !is_scanning,
                                            egui::Button::new(if is_selected {
                                                "Target"
                                            } else {
                                                "Scan"
                                            })
                                            .small(),
                                        )
                                        .clicked()
                                    {
                                        command = Some(AppCommand::OpenVolumeInScanner(
                                            vol.mount_point.clone(),
                                        ));
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            }
        });

    ui.add_space(8.0);

    // B. Scan Overview & C. Analysis Highlights (responsive 2-col or 1-col)
    let active_scan = state
        .selected_scan_id
        .and_then(|id| state.recent_scans.iter().find(|s| s.id == id))
        .or_else(|| state.recent_scans.first());

    let render_scan_box = |ui: &mut egui::Ui, cmd: &mut Option<AppCommand>| {
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, palette.card_border))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "Scan Overview ({} session(s))",
                            state.recent_scans.len()
                        ))
                        .small()
                        .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Open Scanner").clicked() {
                            *cmd = Some(AppCommand::Navigate(NavSection::DiskAnalyzer));
                        }
                    });
                });
                ui.add_space(6.0);

                if let Some(scan) = active_scan {
                    let ts = scan
                        .completed_at
                        .unwrap_or(scan.started_at)
                        .format("%Y-%m-%d %H:%M UTC")
                        .to_string();
                    let status_color = match scan.status {
                        ScanStatus::Completed => palette.success,
                        ScanStatus::Cancelled => palette.warning,
                        ScanStatus::Failed => palette.error,
                        _ => palette.accent,
                    };
                    egui::Grid::new("dash_scan_grid")
                        .num_columns(2)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("Target Root").small().color(palette.muted_text));
                            let root_str = scan.root_path.display().to_string();
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&root_str).small().monospace(),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&root_str);
                            ui.end_row();
                            ui.label(egui::RichText::new("Status").small().color(palette.muted_text));
                            ui.label(
                                egui::RichText::new(scan.status.as_str())
                                    .small()
                                    .strong()
                                    .color(status_color),
                            );
                            ui.end_row();
                            ui.label(egui::RichText::new("Timestamp").small().color(palette.muted_text));
                            ui.label(egui::RichText::new(ts).small());
                            ui.end_row();
                            ui.label(
                                egui::RichText::new("Indexed Files / Dirs")
                                    .small()
                                    .color(palette.muted_text),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} / {}",
                                    scan.files_processed, scan.directories_processed
                                ))
                                .small(),
                            );
                            ui.end_row();
                            ui.label(egui::RichText::new("Indexed Bytes").small().color(palette.muted_text));
                            ui.label(egui::RichText::new(ByteSize(scan.total_bytes).to_string()).small());
                            ui.end_row();
                            ui.label(egui::RichText::new("Errors").small().color(palette.muted_text));
                            ui.label(egui::RichText::new(scan.error_count.to_string()).small());
                            ui.end_row();
                        });
                } else if empty_state(
                    ui,
                    palette,
                    "No Scans Recorded",
                    "Run your first read-only scan to index files, build treemaps, and detect duplicates.",
                    Some("Start First Scan"),
                ) {
                    *cmd = Some(AppCommand::Navigate(NavSection::DiskAnalyzer));
                }
            });
    };

    let render_highlights_box = |ui: &mut egui::Ui, cmd: &mut Option<AppCommand>| {
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, palette.card_border))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Analysis Highlights").small().strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Open Discovery").clicked() {
                            *cmd = Some(AppCommand::Navigate(NavSection::FileDiscovery));
                        }
                    });
                });
                if let Some(rep) = &state.analysis_report {
                    ui.label(
                        egui::RichText::new(format!("Dataset: {}", rep.scan.root_path.display()))
                            .small()
                            .color(palette.muted_text),
                    );
                }
                ui.add_space(4.0);

                egui::Grid::new("dash_highlights_grid")
                    .num_columns(2)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        if let Some(rep) = &state.analysis_report {
                            ui.label(
                                egui::RichText::new("Largest File")
                                    .small()
                                    .color(palette.muted_text),
                            );
                            let lf_str = rep
                                .statistics
                                .largest_file
                                .as_ref()
                                .map(|f| format!("{} ({})", f.file_name, ByteSize(f.size_bytes)))
                                .unwrap_or_else(|| "None".to_owned());
                            ui.label(egui::RichText::new(lf_str).small());
                            ui.end_row();

                            ui.label(
                                egui::RichText::new("Largest Directory")
                                    .small()
                                    .color(palette.muted_text),
                            );
                            let ld_str = rep
                                .statistics
                                .largest_directories
                                .first()
                                .map(|d| format!("{} ({})", d.name, ByteSize(d.recursive_bytes)))
                                .unwrap_or_else(|| "None".to_owned());
                            ui.label(egui::RichText::new(ld_str).small());
                            ui.end_row();
                        }

                        ui.label(
                            egui::RichText::new("Duplicate Groups")
                                .small()
                                .color(palette.muted_text),
                        );
                        let dup_matches_scan = state.duplicate_report.as_ref().is_some_and(|d| {
                            state.selected_scan_id.is_none()
                                || state.selected_scan_id == Some(d.scan_id)
                        });
                        if dup_matches_scan && let Some(dups) = &state.duplicate_report {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} group(s) • {} theoretical",
                                    dups.groups.len(),
                                    ByteSize(dups.total_reclaimable_bytes)
                                ))
                                .small(),
                            );
                        } else {
                            ui.label(
                                egui::RichText::new("Not run for selected scan")
                                    .small()
                                    .color(palette.muted_text),
                            );
                        }
                        ui.end_row();

                        if let Some(disc) = &state.discovery_report {
                            ui.label(
                                egui::RichText::new("Large / Old Files")
                                    .small()
                                    .color(palette.muted_text),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} large • {} old",
                                    disc.large_files.len(),
                                    disc.old_files.findings.len()
                                ))
                                .small(),
                            );
                            ui.end_row();
                            ui.label(
                                egui::RichText::new("Temp / Empty Dirs")
                                    .small()
                                    .color(palette.muted_text),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} temp • {} empty",
                                    disc.temporary_files.len(),
                                    disc.empty_directories.len()
                                ))
                                .small(),
                            );
                            ui.end_row();
                        } else {
                            ui.label(
                                egui::RichText::new("Discovery Findings")
                                    .small()
                                    .color(palette.muted_text),
                            );
                            ui.label(
                                egui::RichText::new("Available after scan")
                                    .small()
                                    .color(palette.muted_text),
                            );
                            ui.end_row();
                        }
                    });
            });
    };

    if ui.available_width() >= 660.0 {
        ui.columns(2, |cols| {
            render_scan_box(&mut cols[0], &mut command);
            render_highlights_box(&mut cols[1], &mut command);
        });
    } else {
        render_scan_box(ui, &mut command);
        ui.add_space(8.0);
        render_highlights_box(ui, &mut command);
    }

    ui.add_space(8.0);

    // D. Recent Persisted Activity
    let activity = collect_recent_activity(&state.recent_scans, &state.cleanup_history, 8);
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(egui::RichText::new("Recent Activity").small().strong());
            ui.add_space(4.0);
            if activity.is_empty() {
                ui.label(
                    egui::RichText::new("No persisted scan or cleanup operations recorded yet.")
                        .small()
                        .color(palette.muted_text),
                );
            } else {
                egui::ScrollArea::horizontal()
                    .id_salt("dash_activity_hscroll")
                    .show(ui, |ui| {
                        egui::Grid::new("dash_activity_grid")
                            .num_columns(5)
                            .striped(true)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                for h in ["Timestamp (UTC)", "Kind", "Status", "Target", "Details"]
                                {
                                    ui.label(
                                        egui::RichText::new(h)
                                            .small()
                                            .strong()
                                            .color(palette.muted_text),
                                    );
                                }
                                ui.end_row();
                                for item in activity {
                                    ui.label(
                                        egui::RichText::new(
                                            item.timestamp.format("%Y-%m-%d %H:%M").to_string(),
                                        )
                                        .small()
                                        .color(palette.muted_text),
                                    );
                                    ui.label(egui::RichText::new(item.kind.label()).small());
                                    ui.label(egui::RichText::new(&item.status).small());
                                    ui.label(egui::RichText::new(&item.title).small().monospace());
                                    ui.label(
                                        egui::RichText::new(&item.detail)
                                            .small()
                                            .color(palette.muted_text),
                                    );
                                    ui.end_row();
                                }
                            });
                    });
            }
        });

    command
}

fn render_disk_analyzer(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;
    let is_scanning = state.active_scan.is_some();

    // Compact Scan Setup Strip
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.accent))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Scan Setup")
                        .size(14.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.separator();
                if ui
                    .add_enabled(!is_scanning, egui::Button::new("Choose Folder...").small())
                    .clicked()
                {
                    command = Some(AppCommand::BrowseScanRoot);
                }

                ui.label(
                    egui::RichText::new("Depth:")
                        .small()
                        .color(palette.muted_text),
                );
                ui.add_enabled(
                    !is_scanning,
                    egui::TextEdit::singleline(&mut state.max_scan_depth_input)
                        .desired_width(48.0)
                        .hint_text("All"),
                );

                ui.add_enabled(
                    !is_scanning,
                    egui::Checkbox::new(
                        &mut state.config.exclusions.include_hidden,
                        egui::RichText::new("Include hidden").small(),
                    ),
                );

                ui.separator();
                if is_scanning {
                    if ui.small_button("Cancel Scan (Esc)").clicked() {
                        command = Some(AppCommand::CancelScan);
                    }
                } else if ui
                    .add_enabled(
                        state.selected_scan_root.is_some(),
                        egui::Button::new(
                            egui::RichText::new("Start Scan")
                                .small()
                                .strong()
                                .color(palette.accent_text),
                        )
                        .fill(palette.accent),
                    )
                    .clicked()
                {
                    command = Some(AppCommand::StartScan);
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Target:")
                        .small()
                        .color(palette.muted_text),
                );
                let root_text = state
                    .selected_scan_root
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "None selected — choose a folder or volume".to_owned());
                ui.add(
                    egui::Label::new(egui::RichText::new(&root_text).small().monospace())
                        .truncate(),
                )
                .on_hover_text(&root_text);

                ui.separator();
                let excl_count = state.config.exclusions.excluded_patterns.len()
                    + state.config.exclusions.excluded_paths.len();
                let sym_note = if state.config.exclusions.follow_symlinks {
                    "Following symlinks"
                } else {
                    "Symlinks skipped"
                };
                ui.label(
                    egui::RichText::new(format!(
                        "Read-only • {sym_note} • {excl_count} exclusion rule(s)"
                    ))
                    .small()
                    .color(palette.muted_text),
                );
            });
        });

    ui.add_space(8.0);

    // Live / Last Scan Progress Strip (indeterminate bar while running; never fabricates %)
    if let Some(progress) = &state.last_scan_progress {
        let border = match progress.status {
            ScanStatus::Running | ScanStatus::Pending => palette.accent,
            ScanStatus::Completed => palette.success,
            ScanStatus::Cancelled => palette.warning,
            ScanStatus::Failed => palette.error,
        };

        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, border))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                let active = matches!(progress.status, ScanStatus::Pending | ScanStatus::Running);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(format!("Scan: {}", progress.status))
                            .small()
                            .strong()
                            .color(border),
                    );
                    if active {
                        ui.spinner();
                    }
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!("{} files", progress.files_processed)).small(),
                    );
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!("{} dirs", progress.directories_processed))
                            .small(),
                    );
                    ui.separator();
                    ui.label(
                        egui::RichText::new(ByteSize(progress.total_bytes).to_string()).small(),
                    );
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!("{} errors", progress.errors_encountered))
                            .small()
                            .color(if progress.errors_encountered > 0 {
                                palette.warning
                            } else {
                                palette.muted_text
                            }),
                    );
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!("{:.1}s", progress.elapsed.as_secs_f64()))
                            .small()
                            .color(palette.muted_text),
                    );
                });

                if active {
                    ui.add_space(4.0);
                    ui.add(
                        egui::ProgressBar::new(1.0)
                            .animate(true)
                            .desired_height(4.0)
                            .show_percentage(),
                    );
                }

                if let Some(dir) = &progress.current_directory {
                    ui.add_space(3.0);
                    let dir_str = dir.display().to_string();
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Current:")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.add(
                            egui::Label::new(egui::RichText::new(&dir_str).small().monospace())
                                .truncate(),
                        )
                        .on_hover_text(&dir_str);
                    });
                }

                if !progress.recent_errors.is_empty() {
                    ui.add_space(4.0);
                    egui::CollapsingHeader::new(format!(
                        "Recent Scan Errors ({})",
                        progress.recent_errors.len()
                    ))
                    .show(ui, |ui| {
                        for err in &progress.recent_errors {
                            ui.label(egui::RichText::new(err).small().color(palette.warning));
                        }
                    });
                }
            });

        ui.add_space(8.0);
    }

    // Analysis & Treemap
    if let Some(cmd) = render_analysis_results(ui, state, palette) {
        command = Some(cmd);
    }

    ui.add_space(8.0);

    // Recent Scan Sessions from SQLite
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "Scan History ({})",
                        state.recent_scans.len()
                    ))
                    .small()
                    .strong()
                    .color(palette.text_primary),
                );
                ui.label(
                    egui::RichText::new("Persisted in SQLite")
                        .small()
                        .color(palette.muted_text),
                );
            });
            ui.add_space(6.0);
            if state.recent_scans.is_empty() {
                ui.label(
                    egui::RichText::new(
                        "No scan sessions recorded yet. Select a folder or volume and click Start Scan.",
                    )
                    .small()
                    .color(palette.muted_text),
                );
            } else {
                egui::ScrollArea::horizontal()
                    .id_salt("scan_history_hscroll")
                    .show(ui, |ui| {
                        egui::Grid::new("recent_scans_grid")
                            .num_columns(7)
                            .spacing([12.0, 4.0])
                            .striped(true)
                            .show(ui, |ui| {
                                for h in [
                                    "Root",
                                    "Status",
                                    "Files",
                                    "Dirs",
                                    "Bytes",
                                    "Errors",
                                    "Actions",
                                ] {
                                    ui.label(
                                        egui::RichText::new(h)
                                            .small()
                                            .strong()
                                            .color(palette.muted_text),
                                    );
                                }
                                ui.end_row();

                                for scan in &state.recent_scans {
                                    ui.label(
                                        egui::RichText::new(scan.root_path.display().to_string())
                                            .small()
                                            .monospace(),
                                    );
                                    let status_color = match scan.status {
                                        ScanStatus::Completed => palette.success,
                                        ScanStatus::Cancelled => palette.warning,
                                        ScanStatus::Failed => palette.error,
                                        _ => palette.accent,
                                    };
                                    ui.label(
                                        egui::RichText::new(scan.status.as_str())
                                            .small()
                                            .color(status_color),
                                    );
                                    ui.label(
                                        egui::RichText::new(scan.files_processed.to_string())
                                            .small(),
                                    );
                                    ui.label(
                                        egui::RichText::new(scan.directories_processed.to_string())
                                            .small(),
                                    );
                                    ui.label(
                                        egui::RichText::new(ByteSize(scan.total_bytes).to_string())
                                            .small(),
                                    );
                                    ui.label(
                                        egui::RichText::new(scan.error_count.to_string()).small(),
                                    );
                                    let is_selected = state.selected_scan_id == Some(scan.id);
                                    ui.horizontal(|ui| {
                                        if ui
                                            .small_button(if is_selected {
                                                "Active"
                                            } else {
                                                "Inspect"
                                            })
                                            .clicked()
                                        {
                                            command = Some(AppCommand::SelectScan(scan.id));
                                        }
                                        if ui.small_button("Explorer").clicked() {
                                            command = Some(AppCommand::OpenScanInExplorer(scan.id));
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                    });
            }
        });

    command
}
