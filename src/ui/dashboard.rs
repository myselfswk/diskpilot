use bytesize::ByteSize;
use eframe::egui;

use crate::core::events::{AppCommand, StatusLevel};
use crate::core::state::{AppState, NavSection};
use crate::domain::scan::ScanStatus;
use crate::ui::analysis_view::render_analysis_results;
use crate::ui::cleanup_view::{render_cleanup_center, render_quarantine_and_history};
use crate::ui::components::{
    card, card_with_border, empty_state, metric_card, primary_button, section_header, storage_bar,
};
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

    // Transient status feedback banner
    if let Some(banner) = &state.status_banner {
        let (accent, prefix) = match banner.level {
            StatusLevel::Info => (palette.info, "[INFO]"),
            StatusLevel::Success => (palette.success, "[OK]"),
            StatusLevel::Warning => (palette.warning, "[WARN]"),
            StatusLevel::Error => (palette.error, "[ERR]"),
        };
        card_with_border(ui, palette, accent, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(format!("{prefix} {}", banner.message)).color(accent));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Dismiss").clicked() {
                        command = Some(AppCommand::DismissStatus);
                    }
                });
            });
        });
        ui.add_space(10.0);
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

fn render_dashboard(ui: &mut egui::Ui, state: &AppState, palette: &Palette) -> Option<AppCommand> {
    let mut command = None;

    // Compact desktop header + action row (wraps cleanly at narrow widths)
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new("Storage Overview")
                .size(16.0)
                .strong()
                .color(palette.text_primary),
        );
        ui.separator();
        if ui.button("Refresh Volumes").clicked() {
            command = Some(AppCommand::RefreshVolumes);
        }
        if primary_button(ui, palette, "New Scan").clicked() {
            command = Some(AppCommand::Navigate(NavSection::DiskAnalyzer));
        }
    });
    ui.add_space(6.0);

    // 1. Compact physical storage summary strip
    let mut total_cap = 0u64;
    let mut total_avail = 0u64;
    let mut known_vols = 0usize;
    for vol in &state.volumes {
        if let (Some(t), Some(a)) = (vol.total_bytes, vol.available_bytes) {
            total_cap = total_cap.saturating_add(t);
            total_avail = total_avail.saturating_add(a);
            known_vols += 1;
        }
    }
    let total_used = total_cap.saturating_sub(total_avail);
    let cap_str = if known_vols > 0 {
        ByteSize(total_cap).to_string()
    } else {
        "Unavailable".to_owned()
    };
    let used_str = if known_vols > 0 {
        ByteSize(total_used).to_string()
    } else {
        "Unavailable".to_owned()
    };
    let avail_str = if known_vols > 0 {
        ByteSize(total_avail).to_string()
    } else {
        "Unavailable".to_owned()
    };

    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let items = [
                    ("Total Capacity", cap_str.as_str(), palette.accent),
                    ("Used", used_str.as_str(), palette.warning),
                    ("Free", avail_str.as_str(), palette.success),
                ];
                for (label, value, color) in items {
                    ui.label(
                        egui::RichText::new(format!("{label}:"))
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.label(egui::RichText::new(value).small().strong().color(color));
                    ui.separator();
                }
                ui.label(
                    egui::RichText::new("Volumes:")
                        .small()
                        .color(palette.muted_text),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "{} ({known_vols} reporting)",
                        state.volumes.len()
                    ))
                    .small()
                    .strong()
                    .color(palette.text_primary),
                );
            });
        });

    ui.add_space(10.0);

    // 2. Compact Mounted Volumes table
    ui.horizontal(|ui| {
        section_header(ui, palette, "Mounted Volumes", None);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("View All Disks").clicked() {
                command = Some(AppCommand::Navigate(NavSection::Disks));
            }
        });
    });
    ui.add_space(4.0);

    if state.volumes.is_empty() {
        let _ = empty_state(
            ui,
            palette,
            "No Mounted Volumes Reported",
            "Click Refresh Volumes or choose a specific folder in Scanner & Treemap.",
            None,
        );
    } else {
        let is_scanning = state.active_scan.is_some();
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, palette.card_border))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("dash_volumes_hscroll")
                    .show(ui, |ui| {
                        egui::Grid::new("dash_volumes_table")
                            .num_columns(7)
                            .striped(true)
                            .spacing([12.0, 6.0])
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

                                for vol in state.volumes.iter().take(8) {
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
                                        ui.allocate_ui(egui::vec2(72.0, 10.0), |ui| {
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
                                    ui.horizontal(|ui| {
                                        let scan_btn = ui.add_enabled(
                                            !is_scanning,
                                            egui::Button::new(if is_selected {
                                                "Target"
                                            } else {
                                                "Scan"
                                            })
                                            .small(),
                                        );
                                        if scan_btn.clicked() {
                                            command = Some(AppCommand::SetScanRoot(
                                                vol.mount_point.clone(),
                                            ));
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                    });
            });
    }

    ui.add_space(10.0);

    // 3. Scan Activity & Discovery Summary (responsive 2-col or 1-col)
    let render_scan_box = |ui: &mut egui::Ui, cmd: &mut Option<AppCommand>| {
        card(ui, palette, |ui| {
            ui.horizontal(|ui| {
                section_header(ui, palette, "Recent Scan Activity", None);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Open Scanner").clicked() {
                        *cmd = Some(AppCommand::Navigate(NavSection::DiskAnalyzer));
                    }
                });
            });
            ui.add_space(6.0);

            if let Some(scan) = state.recent_scans.first() {
                let duration_text = scan
                    .completed_at
                    .map(|end| format!("{}s", (end - scan.started_at).num_seconds().max(0)))
                    .unwrap_or_else(|| "In progress".to_owned());

                egui::Grid::new("dash_scan_grid")
                    .num_columns(2)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("Root Path")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(
                            egui::RichText::new(scan.root_path.display().to_string())
                                .small()
                                .monospace(),
                        );
                        ui.end_row();
                        ui.label(
                            egui::RichText::new("Status")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(egui::RichText::new(scan.status.as_str()).small());
                        ui.end_row();
                        ui.label(
                            egui::RichText::new("Duration")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(egui::RichText::new(duration_text).small());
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
                        ui.label(
                            egui::RichText::new("Indexed Bytes")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(
                            egui::RichText::new(ByteSize(scan.total_bytes).to_string()).small(),
                        );
                        ui.end_row();
                        ui.label(
                            egui::RichText::new("Errors")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(egui::RichText::new(scan.error_count.to_string()).small());
                        ui.end_row();
                    });
            } else if empty_state(
                ui,
                palette,
                "No Scans Yet",
                "Run your first read-only scan to index files and discover duplicates.",
                Some("Start First Scan"),
            ) {
                *cmd = Some(AppCommand::Navigate(NavSection::DiskAnalyzer));
            }
        });
    };

    let render_discovery_box = |ui: &mut egui::Ui, cmd: &mut Option<AppCommand>| {
        card(ui, palette, |ui| {
            ui.horizontal(|ui| {
                section_header(ui, palette, "Discovery & Duplicates", None);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Open Discovery").clicked() {
                        *cmd = Some(AppCommand::Navigate(NavSection::FileDiscovery));
                    }
                });
            });
            ui.add_space(6.0);

            egui::Grid::new("dash_disc_grid")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Duplicate Groups")
                            .small()
                            .color(palette.muted_text),
                    );
                    if let Some(dups) = &state.duplicate_report {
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
                            egui::RichText::new("Not run yet")
                                .small()
                                .color(palette.muted_text),
                        );
                    }
                    ui.end_row();

                    if let Some(disc) = &state.discovery_report {
                        ui.label(
                            egui::RichText::new("Large Files")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(egui::RichText::new(disc.large_files.len().to_string()).small());
                        ui.end_row();
                        ui.label(
                            egui::RichText::new("Old Files")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(
                            egui::RichText::new(disc.old_files.findings.len().to_string()).small(),
                        );
                        ui.end_row();
                        ui.label(
                            egui::RichText::new("Temporary Candidates")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(
                            egui::RichText::new(disc.temporary_files.len().to_string()).small(),
                        );
                        ui.end_row();
                        ui.label(
                            egui::RichText::new("Empty Directories")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(
                            egui::RichText::new(disc.empty_directories.len().to_string()).small(),
                        );
                        ui.end_row();
                        ui.label(
                            egui::RichText::new("Broken Links")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(egui::RichText::new(disc.broken_links.len().to_string()).small());
                        ui.end_row();
                    } else {
                        ui.label(
                            egui::RichText::new("Discovery Findings")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(
                            egui::RichText::new("Available after first scan")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.end_row();
                    }
                });
        });
    };

    if ui.available_width() >= 640.0 {
        ui.columns(2, |cols| {
            render_scan_box(&mut cols[0], &mut command);
            render_discovery_box(&mut cols[1], &mut command);
        });
    } else {
        render_scan_box(ui, &mut command);
        ui.add_space(8.0);
        render_discovery_box(ui, &mut command);
    }

    command
}

fn render_disk_analyzer(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;
    let is_scanning = state.active_scan.is_some();

    // Scan Target & Controls card
    card_with_border(ui, palette, palette.accent, |ui| {
        section_header(
            ui,
            palette,
            "Scan Scope & Execution",
            Some("Read-only traversal • Symlinks skipped by default"),
        );
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Selected root:").color(palette.muted_text));
            let root_text = state
                .selected_scan_root
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "None selected — choose a folder or drive".to_owned());
            ui.monospace(root_text);
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!is_scanning, egui::Button::new("Choose Folder..."))
                .clicked()
            {
                command = Some(AppCommand::BrowseScanRoot);
            }

            ui.label("Max depth:");
            ui.add_enabled(
                !is_scanning,
                egui::TextEdit::singleline(&mut state.max_scan_depth_input)
                    .desired_width(60.0)
                    .hint_text("All"),
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if is_scanning {
                    if ui.button("Cancel Scan (Esc)").clicked() {
                        command = Some(AppCommand::CancelScan);
                    }
                } else if ui
                    .add_enabled(
                        state.selected_scan_root.is_some(),
                        egui::Button::new(
                            egui::RichText::new("Start Scan")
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
        });
    });

    ui.add_space(10.0);

    // Live / Last Scan Progress card
    if let Some(progress) = &state.last_scan_progress {
        let border = match progress.status {
            ScanStatus::Running | ScanStatus::Pending => palette.accent,
            ScanStatus::Completed => palette.success,
            ScanStatus::Cancelled => palette.warning,
            ScanStatus::Failed => palette.error,
        };

        card_with_border(ui, palette, border, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("Scan Progress — {}", progress.status))
                        .strong()
                        .color(border),
                );
                if matches!(progress.status, ScanStatus::Pending | ScanStatus::Running) {
                    ui.spinner();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!("{:.1}s", progress.elapsed.as_secs_f64()))
                            .small()
                            .color(palette.muted_text),
                    );
                });
            });
            ui.add_space(8.0);
            ui.columns(4, |cols| {
                metric_card(
                    &mut cols[0],
                    palette,
                    "Files",
                    &progress.files_processed.to_string(),
                    "Indexed",
                    palette.accent,
                );
                metric_card(
                    &mut cols[1],
                    palette,
                    "Directories",
                    &progress.directories_processed.to_string(),
                    "Traversed",
                    palette.info,
                );
                metric_card(
                    &mut cols[2],
                    palette,
                    "Discovered Bytes",
                    &ByteSize(progress.total_bytes).to_string(),
                    "Regular files",
                    palette.success,
                );
                metric_card(
                    &mut cols[3],
                    palette,
                    "Errors",
                    &progress.errors_encountered.to_string(),
                    "Recoverable",
                    palette.warning,
                );
            });

            if let Some(dir) = &progress.current_directory {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Current:")
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.monospace(dir.display().to_string());
                });
            }

            if !progress.recent_errors.is_empty() {
                ui.add_space(6.0);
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

        ui.add_space(10.0);
    }

    // Analysis & Treemap
    if let Some(cmd) = render_analysis_results(ui, state, palette) {
        command = Some(cmd);
    }

    ui.add_space(12.0);

    // Recent Scans from SQLite
    card(ui, palette, |ui| {
        section_header(
            ui,
            palette,
            "Recent Scan Sessions",
            Some("Persisted in SQLite"),
        );
        ui.add_space(8.0);
        if state.recent_scans.is_empty() {
            ui.label(
                egui::RichText::new(
                    "No scan sessions recorded yet. Select a folder and click Start Scan.",
                )
                .color(palette.muted_text),
            );
        } else {
            egui::Grid::new("recent_scans_grid")
                .num_columns(6)
                .spacing([16.0, 6.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("Root").small().strong());
                    ui.label(egui::RichText::new("Status").small().strong());
                    ui.label(egui::RichText::new("Files").small().strong());
                    ui.label(egui::RichText::new("Dirs").small().strong());
                    ui.label(egui::RichText::new("Bytes").small().strong());
                    ui.label(egui::RichText::new("Action").small().strong());
                    ui.end_row();

                    for scan in &state.recent_scans {
                        ui.monospace(scan.root_path.display().to_string());
                        ui.label(scan.status.as_str());
                        ui.label(scan.files_processed.to_string());
                        ui.label(scan.directories_processed.to_string());
                        ui.label(ByteSize(scan.total_bytes).to_string());
                        let is_selected = state.selected_scan_id == Some(scan.id);
                        if ui
                            .small_button(if is_selected { "Active" } else { "Inspect" })
                            .clicked()
                        {
                            command = Some(AppCommand::SelectScan(scan.id));
                        }
                        ui.end_row();
                    }
                });
        }
    });

    command
}
