use bytesize::ByteSize;
use eframe::egui;

use crate::analysis::classify_entry;
use crate::core::events::AppCommand;
use crate::core::state::{AppState, DiscoveryTab};
use crate::discovery::{AGE_PRESETS_DAYS, DiscoveryReport, LinkStatus, TempConfidence};
use crate::ui::components::empty_state;
use crate::ui::theme::Palette;

/// Real category counts and calculable byte totals for File Discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscoverySummaryStats {
    pub large_count: usize,
    pub large_bytes: u64,
    pub old_count: usize,
    pub old_bytes: u64,
    pub temp_count: usize,
    pub temp_bytes: u64,
    pub empty_dir_count: usize,
    pub broken_link_count: usize,
}

/// Compute real counts and supported byte totals from a `DiscoveryReport`.
///
/// Empty directories and broken links intentionally carry no invented storage estimate.
pub fn compute_discovery_summary(report: &DiscoveryReport) -> DiscoverySummaryStats {
    DiscoverySummaryStats {
        large_count: report.large_files.len(),
        large_bytes: report
            .large_files
            .iter()
            .fold(0u64, |acc, f| acc.saturating_add(f.size_bytes)),
        old_count: report.old_files.findings.len(),
        old_bytes: report
            .old_files
            .findings
            .iter()
            .fold(0u64, |acc, f| acc.saturating_add(f.entry.size_bytes)),
        temp_count: report.temporary_files.len(),
        temp_bytes: report
            .temporary_files
            .iter()
            .fold(0u64, |acc, f| acc.saturating_add(f.entry.size_bytes)),
        empty_dir_count: report.empty_directories.len(),
        broken_link_count: report.broken_links.len(),
    }
}

/// Render the desktop-native File Discovery workspace (Large, Old, Temp, Empty Dirs, Broken Links).
pub fn render_file_discovery(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    // Compact Header & Threshold Controls
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.accent))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("File Discovery")
                        .size(15.0)
                        .strong()
                        .color(palette.text_primary),
                );
                if state.active_analysis.is_some() {
                    ui.spinner();
                }
                ui.separator();

                ui.label(
                    egui::RichText::new("Large >= MiB:")
                        .small()
                        .color(palette.muted_text),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut state.discovery_large_mb_input)
                        .desired_width(48.0),
                );

                ui.label(
                    egui::RichText::new("Old >= days:")
                        .small()
                        .color(palette.muted_text),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut state.discovery_old_days_input)
                        .desired_width(44.0),
                );
                for preset in AGE_PRESETS_DAYS {
                    if ui.small_button(format!("{preset}d")).clicked() {
                        state.discovery_old_days_input = preset.to_string();
                        if let Some(scan_id) = state.selected_scan_id {
                            command = Some(AppCommand::RunDiscovery(scan_id));
                        }
                    }
                }

                ui.label(
                    egui::RichText::new("Ext:")
                        .small()
                        .color(palette.muted_text),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut state.discovery_ext_filter)
                        .desired_width(58.0)
                        .hint_text("log"),
                );

                if let Some(scan_id) = state.selected_scan_id
                    && ui
                        .add_enabled(
                            state.active_analysis.is_none(),
                            egui::Button::new("Refresh").small(),
                        )
                        .clicked()
                {
                    command = Some(AppCommand::RunDiscovery(scan_id));
                }
            });
        });

    ui.add_space(8.0);

    let Some(report) = state.discovery_report.clone() else {
        let _ = empty_state(
            ui,
            palette,
            "No Discovery Results Loaded",
            "Run or select a scan session and click Refresh to discover large, old, temporary, empty, or broken entries.",
            None,
        );
        return command;
    };

    let stats = compute_discovery_summary(&report);

    // Incomplete scan warning banner if applicable
    if let Some(analysis) = &state.analysis_report
        && !analysis.statistics.scan_complete
    {
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, palette.warning))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(10, 4))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "Partial scan snapshot ({}, {} error(s)) — discovery results may be incomplete.",
                        analysis.scan.status, analysis.statistics.scan_error_count
                    ))
                    .small()
                    .color(palette.warning),
                );
            });
        ui.add_space(6.0);
    }

    // Category Tabs with Real Counts & Supported Byte Totals
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for tab in DiscoveryTab::ALL {
                    let selected = state.discovery_tab == tab;
                    let label = match tab {
                        DiscoveryTab::LargeFiles => {
                            format!(
                                "Large Files ({} • {})",
                                stats.large_count,
                                ByteSize(stats.large_bytes)
                            )
                        }
                        DiscoveryTab::OldFiles => {
                            format!(
                                "Old Files ({} • {})",
                                stats.old_count,
                                ByteSize(stats.old_bytes)
                            )
                        }
                        DiscoveryTab::TemporaryFiles => {
                            format!(
                                "Temp Files ({} • {})",
                                stats.temp_count,
                                ByteSize(stats.temp_bytes)
                            )
                        }
                        DiscoveryTab::EmptyDirectories => {
                            format!("Empty Dirs ({})", stats.empty_dir_count)
                        }
                        DiscoveryTab::BrokenLinks => {
                            format!("Broken Links ({})", stats.broken_link_count)
                        }
                    };
                    if ui
                        .selectable_label(selected, egui::RichText::new(label).small())
                        .clicked()
                        && !selected
                    {
                        command = Some(AppCommand::SetDiscoveryTab(tab));
                    }
                }
            });

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Search:")
                        .small()
                        .color(palette.muted_text),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut state.discovery_search_text)
                        .desired_width(180.0)
                        .hint_text("Filter results by name or path..."),
                );
                let sort_label = if state.discovery_sort_desc {
                    "Order: Descending"
                } else {
                    "Order: Ascending"
                };
                if ui.small_button(sort_label).clicked() {
                    state.discovery_sort_desc = !state.discovery_sort_desc;
                }
                if !state.discovery_search_text.is_empty() && ui.small_button("Clear").clicked() {
                    state.discovery_search_text.clear();
                }
            });
        });

    ui.add_space(6.0);

    let search_lower = state.discovery_search_text.trim().to_ascii_lowercase();
    let desc = state.discovery_sort_desc;

    // Category-Specific Structured Results Table
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| match state.discovery_tab {
            DiscoveryTab::LargeFiles => {
                let mut rows: Vec<_> = report
                    .large_files
                    .iter()
                    .filter(|f| {
                        search_lower.is_empty()
                            || f.path
                                .to_string_lossy()
                                .to_ascii_lowercase()
                                .contains(&search_lower)
                    })
                    .collect();
                rows.sort_by(|a, b| {
                    let o = a.size_bytes.cmp(&b.size_bytes);
                    if desc { o.reverse() } else { o }
                });

                if rows.is_empty() {
                    ui.label(
                        egui::RichText::new("No large files match the threshold or search filter.")
                            .small()
                            .color(palette.muted_text),
                    );
                } else {
                    egui::ScrollArea::horizontal()
                        .id_salt("disc_large_hscroll")
                        .show(ui, |ui| {
                            egui::Grid::new("large_files_grid")
                                .num_columns(6)
                                .spacing([12.0, 4.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    for h in ["Size", "Name", "Type", "Modified (UTC)", "Path", "Actions"] {
                                        ui.label(
                                            egui::RichText::new(h)
                                                .small()
                                                .strong()
                                                .color(palette.muted_text),
                                        );
                                    }
                                    ui.end_row();
                                    for f in rows {
                                        ui.label(egui::RichText::new(ByteSize(f.size_bytes).to_string()).small());
                                        ui.label(egui::RichText::new(&f.file_name).small());
                                        ui.label(
                                            egui::RichText::new(classify_entry(f).label())
                                                .small()
                                                .color(palette.muted_text),
                                        );
                                        let mtime = f
                                            .modified_at
                                            .map(|dt| dt.format("%Y-%m-%d").to_string())
                                            .unwrap_or_else(|| "Unknown".to_owned());
                                        ui.label(egui::RichText::new(mtime).small().color(palette.muted_text));
                                        ui.label(
                                            egui::RichText::new(f.path.display().to_string())
                                                .small()
                                                .monospace(),
                                        );
                                        let queued = state.cleanup_selected_paths.contains(&f.path);
                                        ui.horizontal(|ui| {
                                            if ui.small_button("Copy").clicked() {
                                                ui.ctx().copy_text(f.path.display().to_string());
                                            }
                                            if ui
                                                .small_button(if queued { "Queued" } else { "Review" })
                                                .clicked()
                                            {
                                                command = Some(AppCommand::ToggleCleanupSelection(
                                                    f.path.clone(),
                                                ));
                                            }
                                        });
                                        ui.end_row();
                                    }
                                });
                        });
                }
            }
            DiscoveryTab::OldFiles => {
                if report.old_files.missing_timestamp_count > 0 {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} file(s) with missing modification timestamps were excluded (never assumed old).",
                            report.old_files.missing_timestamp_count
                        ))
                        .small()
                        .color(palette.muted_text),
                    );
                    ui.add_space(4.0);
                }

                let mut rows: Vec<_> = report
                    .old_files
                    .findings
                    .iter()
                    .filter(|item| {
                        search_lower.is_empty()
                            || item
                                .entry
                                .path
                                .to_string_lossy()
                                .to_ascii_lowercase()
                                .contains(&search_lower)
                    })
                    .collect();
                rows.sort_by(|a, b| {
                    let o = a.age_days.cmp(&b.age_days);
                    if desc { o.reverse() } else { o }
                });

                if rows.is_empty() {
                    ui.label(
                        egui::RichText::new("No old files match the threshold or search filter.")
                            .small()
                            .color(palette.muted_text),
                    );
                } else {
                    egui::ScrollArea::horizontal()
                        .id_salt("disc_old_hscroll")
                        .show(ui, |ui| {
                            egui::Grid::new("old_files_grid")
                                .num_columns(6)
                                .spacing([12.0, 4.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    for h in ["Age", "Modified (UTC)", "Size", "Name", "Path", "Actions"] {
                                        ui.label(
                                            egui::RichText::new(h)
                                                .small()
                                                .strong()
                                                .color(palette.muted_text),
                                        );
                                    }
                                    ui.end_row();
                                    for item in rows {
                                        ui.label(egui::RichText::new(format!("{}d", item.age_days)).small());
                                        ui.label(
                                            egui::RichText::new(
                                                item.modified_at.format("%Y-%m-%d").to_string(),
                                            )
                                            .small()
                                            .color(palette.muted_text),
                                        );
                                        ui.label(
                                            egui::RichText::new(
                                                ByteSize(item.entry.size_bytes).to_string(),
                                            )
                                            .small(),
                                        );
                                        ui.label(egui::RichText::new(&item.entry.file_name).small());
                                        ui.label(
                                            egui::RichText::new(
                                                item.entry.path.display().to_string(),
                                            )
                                            .small()
                                            .monospace(),
                                        );
                                        let queued =
                                            state.cleanup_selected_paths.contains(&item.entry.path);
                                        ui.horizontal(|ui| {
                                            if ui.small_button("Copy").clicked() {
                                                ui.ctx().copy_text(
                                                    item.entry.path.display().to_string(),
                                                );
                                            }
                                            if ui
                                                .small_button(if queued { "Queued" } else { "Review" })
                                                .clicked()
                                            {
                                                command = Some(AppCommand::ToggleCleanupSelection(
                                                    item.entry.path.clone(),
                                                ));
                                            }
                                        });
                                        ui.end_row();
                                    }
                                });
                        });
                }
            }
            DiscoveryTab::TemporaryFiles => {
                ui.label(
                    egui::RichText::new(
                        "Informational classification only — does not imply permission or safety to delete.",
                    )
                    .small()
                    .color(palette.muted_text),
                );
                ui.add_space(4.0);

                let mut rows: Vec<_> = report
                    .temporary_files
                    .iter()
                    .filter(|item| {
                        search_lower.is_empty()
                            || item
                                .entry
                                .path
                                .to_string_lossy()
                                .to_ascii_lowercase()
                                .contains(&search_lower)
                            || item.reason.to_ascii_lowercase().contains(&search_lower)
                    })
                    .collect();
                rows.sort_by(|a, b| {
                    let o = a.entry.size_bytes.cmp(&b.entry.size_bytes);
                    if desc { o.reverse() } else { o }
                });

                if rows.is_empty() {
                    ui.label(
                        egui::RichText::new("No temporary files classified for this filter.")
                            .small()
                            .color(palette.muted_text),
                    );
                } else {
                    egui::ScrollArea::horizontal()
                        .id_salt("disc_temp_hscroll")
                        .show(ui, |ui| {
                            egui::Grid::new("temp_files_grid")
                                .num_columns(5)
                                .spacing([12.0, 4.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    for h in ["Confidence", "Size", "Reason", "Path", "Actions"] {
                                        ui.label(
                                            egui::RichText::new(h)
                                                .small()
                                                .strong()
                                                .color(palette.muted_text),
                                        );
                                    }
                                    ui.end_row();
                                    for item in rows {
                                        let conf_color = match item.confidence {
                                            TempConfidence::Strong => palette.warning,
                                            TempConfidence::Possible => palette.info,
                                            TempConfidence::UserDefined => palette.accent,
                                        };
                                        ui.label(
                                            egui::RichText::new(item.confidence.label())
                                                .small()
                                                .strong()
                                                .color(conf_color),
                                        );
                                        ui.label(
                                            egui::RichText::new(
                                                ByteSize(item.entry.size_bytes).to_string(),
                                            )
                                            .small(),
                                        );
                                        ui.label(egui::RichText::new(&item.reason).small());
                                        ui.label(
                                            egui::RichText::new(
                                                item.entry.path.display().to_string(),
                                            )
                                            .small()
                                            .monospace(),
                                        );
                                        let queued =
                                            state.cleanup_selected_paths.contains(&item.entry.path);
                                        ui.horizontal(|ui| {
                                            if ui.small_button("Copy").clicked() {
                                                ui.ctx().copy_text(
                                                    item.entry.path.display().to_string(),
                                                );
                                            }
                                            if ui
                                                .small_button(if queued { "Queued" } else { "Review" })
                                                .clicked()
                                            {
                                                command = Some(AppCommand::ToggleCleanupSelection(
                                                    item.entry.path.clone(),
                                                ));
                                            }
                                        });
                                        ui.end_row();
                                    }
                                });
                        });
                }
            }
            DiscoveryTab::EmptyDirectories => {
                let rows: Vec<_> = report
                    .empty_directories
                    .iter()
                    .filter(|item| {
                        search_lower.is_empty()
                            || item
                                .path
                                .to_string_lossy()
                                .to_ascii_lowercase()
                                .contains(&search_lower)
                    })
                    .collect();

                if rows.is_empty() {
                    ui.label(
                        egui::RichText::new("No empty directories match the current filter.")
                            .small()
                            .color(palette.muted_text),
                    );
                } else {
                    egui::ScrollArea::horizontal()
                        .id_salt("disc_empty_hscroll")
                        .show(ui, |ui| {
                            egui::Grid::new("empty_dirs_grid")
                                .num_columns(4)
                                .spacing([12.0, 4.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    for h in ["Status", "Directory Path", "Parent", "Note"] {
                                        ui.label(
                                            egui::RichText::new(h)
                                                .small()
                                                .strong()
                                                .color(palette.muted_text),
                                        );
                                    }
                                    ui.end_row();
                                    for item in rows {
                                        ui.label(
                                            egui::RichText::new(if item.scan_complete {
                                                "Verified"
                                            } else {
                                                "Incomplete"
                                            })
                                            .small()
                                            .color(if item.scan_complete {
                                                palette.success
                                            } else {
                                                palette.warning
                                            }),
                                        );
                                        ui.label(
                                            egui::RichText::new(item.path.display().to_string())
                                                .small()
                                                .monospace(),
                                        );
                                        let parent = item
                                            .path
                                            .parent()
                                            .map(|p| p.display().to_string())
                                            .unwrap_or_else(|| "—".to_owned());
                                        ui.label(
                                            egui::RichText::new(parent)
                                                .small()
                                                .color(palette.muted_text),
                                        );
                                        ui.label(egui::RichText::new(&item.note).small());
                                        ui.end_row();
                                    }
                                });
                        });
                }
            }
            DiscoveryTab::BrokenLinks => {
                let rows: Vec<_> = report
                    .broken_links
                    .iter()
                    .filter(|item| {
                        search_lower.is_empty()
                            || item
                                .link_path
                                .to_string_lossy()
                                .to_ascii_lowercase()
                                .contains(&search_lower)
                    })
                    .collect();

                if rows.is_empty() {
                    ui.label(
                        egui::RichText::new("No broken or unresolvable symbolic links detected.")
                            .small()
                            .color(palette.muted_text),
                    );
                } else {
                    egui::ScrollArea::horizontal()
                        .id_salt("disc_links_hscroll")
                        .show(ui, |ui| {
                            egui::Grid::new("broken_links_grid")
                                .num_columns(3)
                                .spacing([12.0, 4.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    for h in ["Status", "Link Path", "Target"] {
                                        ui.label(
                                            egui::RichText::new(h)
                                                .small()
                                                .strong()
                                                .color(palette.muted_text),
                                        );
                                    }
                                    ui.end_row();
                                    for item in rows {
                                        let status_color = match item.status {
                                            LinkStatus::BrokenTargetNotFound => palette.error,
                                            LinkStatus::InaccessibleTarget(_) => palette.warning,
                                            LinkStatus::LoopOrUnresolvable(_) => palette.warning,
                                        };
                                        ui.label(
                                            egui::RichText::new(item.status.label())
                                                .small()
                                                .color(status_color),
                                        );
                                        ui.label(
                                            egui::RichText::new(item.link_path.display().to_string())
                                                .small()
                                                .monospace(),
                                        );
                                        let target = item
                                            .target_path
                                            .as_ref()
                                            .map(|p| p.display().to_string())
                                            .unwrap_or_else(|| "Unavailable".to_owned());
                                        ui.label(
                                            egui::RichText::new(target)
                                                .small()
                                                .monospace()
                                                .color(palette.muted_text),
                                        );
                                        ui.end_row();
                                    }
                                });
                        });
                }
            }
        });

    command
}
