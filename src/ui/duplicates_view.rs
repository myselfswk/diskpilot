use bytesize::ByteSize;
use eframe::egui;

use crate::analysis::{FileCategory, classify_entry};
use crate::core::events::AppCommand;
use crate::core::state::{AppState, DuplicateSortBy};
use crate::duplicates::{DuplicateDetectionReport, DuplicateGroupSummary, DuplicateStatus};
use crate::ui::components::empty_state;
use crate::ui::theme::Palette;

/// Aggregate summary metrics computed directly from a `DuplicateDetectionReport`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DuplicateSummaryStats {
    pub group_count: usize,
    pub total_files: usize,
    pub total_occupied_bytes: u64,
    pub theoretical_reclaimable_bytes: u64,
}

/// Compute aggregate counts and byte totals from real duplicate detection results.
pub fn compute_duplicate_summary(report: &DuplicateDetectionReport) -> DuplicateSummaryStats {
    let mut total_files = 0usize;
    let mut total_occupied_bytes = 0u64;
    for g in &report.groups {
        total_files = total_files.saturating_add(g.copies);
        let group_bytes = g.group.file_size.saturating_mul(g.copies as u64);
        total_occupied_bytes = total_occupied_bytes.saturating_add(group_bytes);
    }
    DuplicateSummaryStats {
        group_count: report.groups.len(),
        total_files,
        total_occupied_bytes,
        theoretical_reclaimable_bytes: report.total_reclaimable_bytes,
    }
}

/// Filter and sort duplicate groups using pure presentation logic.
pub fn filter_and_sort_duplicate_groups<'a>(
    groups: &'a [DuplicateGroupSummary],
    search: &str,
    category: Option<FileCategory>,
    sort: DuplicateSortBy,
) -> Vec<&'a DuplicateGroupSummary> {
    let filter_lower = search.trim().to_ascii_lowercase();
    let mut filtered: Vec<&DuplicateGroupSummary> = groups
        .iter()
        .filter(|group| {
            let matches_text = filter_lower.is_empty()
                || group.entries.iter().any(|e| {
                    e.path
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .contains(&filter_lower)
                });
            let matches_cat =
                category.is_none_or(|cat| group.entries.iter().any(|e| classify_entry(e) == cat));
            matches_text && matches_cat
        })
        .collect();

    let first_name = |g: &DuplicateGroupSummary| {
        g.entries
            .first()
            .map(|e| e.file_name.to_ascii_lowercase())
            .unwrap_or_default()
    };
    let first_loc = |g: &DuplicateGroupSummary| {
        g.entries
            .first()
            .and_then(|e| e.path.parent())
            .map(|p| p.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default()
    };

    filtered.sort_by(|a, b| match sort {
        DuplicateSortBy::ReclaimableDesc => b
            .reclaimable_bytes
            .cmp(&a.reclaimable_bytes)
            .then_with(|| b.group.file_size.cmp(&a.group.file_size)),
        DuplicateSortBy::FileSizeDesc => b
            .group
            .file_size
            .cmp(&a.group.file_size)
            .then_with(|| b.copies.cmp(&a.copies)),
        DuplicateSortBy::CopiesDesc => b
            .copies
            .cmp(&a.copies)
            .then_with(|| b.reclaimable_bytes.cmp(&a.reclaimable_bytes)),
        DuplicateSortBy::NameAsc => first_name(a)
            .cmp(&first_name(b))
            .then_with(|| b.reclaimable_bytes.cmp(&a.reclaimable_bytes)),
        DuplicateSortBy::LocationAsc => first_loc(a)
            .cmp(&first_loc(b))
            .then_with(|| first_name(a).cmp(&first_name(b))),
    });

    filtered
}

/// Render the desktop-native Duplicate Finder view with real BLAKE3 results.
pub fn render_duplicate_finder(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;
    let is_running = state.active_duplicate_scan.is_some();

    // Compact header & execution strip
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.accent))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Duplicates (BLAKE3)")
                        .size(15.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.separator();

                let current_label = state
                    .selected_scan_id
                    .and_then(|id| state.recent_scans.iter().find(|s| s.id == id))
                    .map(|s| format!("{} ({})", s.root_path.display(), s.status))
                    .unwrap_or_else(|| "Select scan...".to_owned());

                egui::ComboBox::from_id_salt("dup_scan_picker")
                    .selected_text(current_label)
                    .width(220.0)
                    .show_ui(ui, |ui| {
                        for scan in &state.recent_scans {
                            let label = format!(
                                "{} — {} ({} files)",
                                scan.root_path.display(),
                                scan.status,
                                scan.files_processed
                            );
                            if ui
                                .selectable_label(state.selected_scan_id == Some(scan.id), label)
                                .clicked()
                            {
                                command = Some(AppCommand::SelectScan(scan.id));
                            }
                        }
                    });

                ui.label(egui::RichText::new("Min KiB:").small().color(palette.muted_text));
                ui.add_enabled(
                    !is_running,
                    egui::TextEdit::singleline(&mut state.dup_min_size_kb_input)
                        .desired_width(52.0)
                        .hint_text("0"),
                );

                if is_running {
                    if ui.small_button("Cancel").clicked() {
                        command = Some(AppCommand::CancelDuplicateDetection);
                    }
                } else if let Some(scan_id) = state.selected_scan_id
                    && ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Find Duplicates")
                                    .small()
                                    .strong()
                                    .color(palette.accent_text),
                            )
                            .fill(palette.accent),
                        )
                        .clicked()
                {
                    command = Some(AppCommand::StartDuplicateDetection(scan_id));
                }
            });

            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "Read-only: size pre-filter + verified streaming BLAKE3 hashing. No file is labeled as 'original' or auto-selected for removal.",
                )
                .small()
                .color(palette.muted_text),
            );
        });

    ui.add_space(8.0);

    // Compact Live / Last Progress Strip
    if let Some(progress) = &state.last_duplicate_progress {
        let active = matches!(
            progress.status,
            DuplicateStatus::Pending
                | DuplicateStatus::Filtering
                | DuplicateStatus::Hashing
                | DuplicateStatus::Grouping
        );
        let border = match progress.status {
            DuplicateStatus::Completed => palette.success,
            DuplicateStatus::Cancelled => palette.warning,
            DuplicateStatus::Failed => palette.error,
            _ => palette.accent,
        };
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, border))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(format!("Status: {}", progress.status.label()))
                            .small()
                            .strong()
                            .color(border),
                    );
                    if active {
                        ui.spinner();
                    }
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!(
                            "Eval: {} • Cand: {} • Hashed: {} ({} cache) • {} • Groups: {} • {:.1}s • {} err",
                            progress.files_processed,
                            progress.candidate_files,
                            progress.files_hashed,
                            progress.cache_hits,
                            ByteSize(progress.bytes_processed),
                            progress.duplicate_groups_discovered,
                            progress.elapsed.as_secs_f64(),
                            progress.errors_encountered
                        ))
                        .small()
                        .color(palette.text_secondary),
                    );
                });
                if active {
                    ui.add_space(4.0);
                    ui.add(egui::ProgressBar::new(1.0).animate(true).desired_height(4.0));
                }
            });
        ui.add_space(8.0);
    }

    let Some(report) = state.duplicate_report.clone() else {
        let _ = empty_state(
            ui,
            palette,
            "No Duplicate Analysis Loaded",
            "Select a completed scan session above and click Find Duplicates to detect exact duplicate files with BLAKE3.",
            None,
        );
        return command;
    };

    let stats = compute_duplicate_summary(&report);

    // Compact Summary Strip
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (label, val, color) in [
                    ("Groups", stats.group_count.to_string(), palette.accent),
                    ("Duplicate Files", stats.total_files.to_string(), palette.info),
                    (
                        "Occupied",
                        ByteSize(stats.total_occupied_bytes).to_string(),
                        palette.text_primary,
                    ),
                    (
                        "Theoretical Reclaimable",
                        ByteSize(stats.theoretical_reclaimable_bytes).to_string(),
                        palette.warning,
                    ),
                ] {
                    ui.label(
                        egui::RichText::new(format!("{label}:"))
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.label(egui::RichText::new(val).small().strong().color(color));
                    ui.separator();
                }
                let last_ts = report
                    .groups
                    .iter()
                    .map(|g| g.group.detected_at)
                    .max()
                    .map(|dt| dt.format("%Y-%m-%d %H:%M UTC").to_string())
                    .unwrap_or_else(|| "Just now".to_owned());
                ui.label(
                    egui::RichText::new(format!("Detected: {last_ts}"))
                        .small()
                        .color(palette.muted_text),
                );
            });
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(
                    "Theoretical reclaimable space is (N − 1) × file size; actual recoverable space depends on which copies you choose to keep.",
                )
                .small()
                .color(palette.muted_text),
            );
            if !report.revalidation_required.is_empty() {
                ui.add_space(3.0);
                ui.label(
                    egui::RichText::new(format!(
                        "{} file(s) changed during hashing and were excluded pending revalidation.",
                        report.revalidation_required.len()
                    ))
                    .small()
                    .color(palette.warning),
                );
            }
        });

    ui.add_space(8.0);

    // Filter & Sort Toolbar
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Search:")
                        .small()
                        .color(palette.muted_text),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut state.dup_filter_text)
                        .desired_width(170.0)
                        .hint_text("Filename or path..."),
                );

                let cat_label = state
                    .dup_category_filter
                    .map(|c| c.label())
                    .unwrap_or("All Types");
                egui::ComboBox::from_id_salt("dup_cat_filter")
                    .selected_text(cat_label)
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(state.dup_category_filter.is_none(), "All Types")
                            .clicked()
                        {
                            state.dup_category_filter = None;
                        }
                        for cat in FileCategory::ALL {
                            if ui
                                .selectable_label(
                                    state.dup_category_filter == Some(cat),
                                    cat.label(),
                                )
                                .clicked()
                            {
                                state.dup_category_filter = Some(cat);
                            }
                        }
                    });

                ui.label(
                    egui::RichText::new("Sort:")
                        .small()
                        .color(palette.muted_text),
                );
                egui::ComboBox::from_id_salt("dup_sort_combo")
                    .selected_text(state.dup_sort.label())
                    .show_ui(ui, |ui| {
                        for sort in DuplicateSortBy::ALL {
                            ui.selectable_value(&mut state.dup_sort, sort, sort.label());
                        }
                    });

                if (!state.dup_filter_text.is_empty() || state.dup_category_filter.is_some())
                    && ui.small_button("Clear").clicked()
                {
                    state.dup_filter_text.clear();
                    state.dup_category_filter = None;
                }
            });
        });

    ui.add_space(6.0);

    // Structured Expandable Duplicate Groups
    let sorted_groups = filter_and_sort_duplicate_groups(
        &report.groups,
        &state.dup_filter_text,
        state.dup_category_filter,
        state.dup_sort,
    );

    if sorted_groups.is_empty() {
        let _ = empty_state(
            ui,
            palette,
            "No Matching Duplicate Groups",
            if report.groups.is_empty() {
                "No exact duplicate groups were detected in the selected scan scope."
            } else {
                "No duplicate groups match your current search or file type filters."
            },
            None,
        );
        return command;
    }

    for group in sorted_groups {
        let gid = group.group.id;
        let is_open = state.dup_expanded_groups.contains(&gid);
        let short_hash = &group.group.content_hash[..group.group.content_hash.len().min(12)];
        let rep_name = group
            .entries
            .first()
            .map(|e| e.file_name.as_str())
            .unwrap_or("Unknown");
        let rep_cat = group
            .entries
            .first()
            .map(|e| classify_entry(e).label())
            .unwrap_or("Other");

        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(
                1.0,
                if is_open {
                    palette.accent
                } else {
                    palette.card_border
                },
            ))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let arrow = if is_open { "▾" } else { "▸" };
                    if ui
                        .add(egui::Button::new(egui::RichText::new(arrow).small()).frame(false))
                        .clicked()
                    {
                        if is_open {
                            state.dup_expanded_groups.remove(&gid);
                        } else {
                            state.dup_expanded_groups.insert(gid);
                        }
                    }
                    if ui
                        .selectable_label(is_open, egui::RichText::new(rep_name).small().strong())
                        .clicked()
                    {
                        if is_open {
                            state.dup_expanded_groups.remove(&gid);
                        } else {
                            state.dup_expanded_groups.insert(gid);
                        }
                    }
                    ui.label(
                        egui::RichText::new(rep_cat)
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!(
                            "{} copies × {}",
                            group.copies,
                            ByteSize(group.group.file_size)
                        ))
                        .small(),
                    );
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!(
                            "Reclaimable (theoretical): {}",
                            ByteSize(group.reclaimable_bytes)
                        ))
                        .small()
                        .strong()
                        .color(palette.warning),
                    );
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!("{} {}…", group.group.algorithm, short_hash))
                            .small()
                            .monospace()
                            .color(palette.success),
                    )
                    .on_hover_text(&group.group.content_hash);
                });

                if is_open {
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "Verified {} Hash:",
                                group.group.algorithm
                            ))
                            .small()
                            .color(palette.muted_text),
                        );
                        ui.label(
                            egui::RichText::new(&group.group.content_hash)
                                .small()
                                .monospace(),
                        );
                        if ui.small_button("Copy Hash").clicked() {
                            ui.ctx().copy_text(group.group.content_hash.clone());
                        }
                    });
                    ui.add_space(4.0);

                    egui::ScrollArea::horizontal()
                        .id_salt(format!("dup_group_scroll_{gid}"))
                        .show(ui, |ui| {
                            egui::Grid::new(format!("dup_group_grid_{gid}"))
                                .num_columns(5)
                                .striped(true)
                                .spacing([12.0, 4.0])
                                .show(ui, |ui| {
                                    for h in ["Copy", "Filename", "Modified (UTC)", "Full Path", "Actions"] {
                                        ui.label(
                                            egui::RichText::new(h)
                                                .small()
                                                .strong()
                                                .color(palette.muted_text),
                                        );
                                    }
                                    ui.end_row();

                                    for (i, entry) in group.entries.iter().enumerate() {
                                        ui.label(egui::RichText::new(format!("#{}", i + 1)).small());
                                        ui.label(egui::RichText::new(&entry.file_name).small());
                                        let mtime = entry
                                            .modified_at
                                            .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
                                            .unwrap_or_else(|| "Unknown".to_owned());
                                        ui.label(
                                            egui::RichText::new(mtime)
                                                .small()
                                                .color(palette.muted_text),
                                        );
                                        ui.label(
                                            egui::RichText::new(entry.path.display().to_string())
                                                .small()
                                                .monospace(),
                                        );
                                        ui.horizontal(|ui| {
                                            if ui.small_button("Copy").clicked() {
                                                ui.ctx()
                                                    .copy_text(entry.path.display().to_string());
                                            }
                                            if ui.small_button("Reveal").clicked() {
                                                command = Some(AppCommand::RevealInFileManager(
                                                    entry.path.clone(),
                                                ));
                                            }
                                            let queued =
                                                state.cleanup_selected_paths.contains(&entry.path);
                                            if ui
                                                .small_button(if queued {
                                                    "Queued"
                                                } else {
                                                    "Review"
                                                })
                                                .on_hover_text(
                                                    "Queue for Cleanup Review (preview & confirmation required)",
                                                )
                                                .clicked()
                                            {
                                                command = Some(AppCommand::ToggleCleanupSelection(
                                                    entry.path.clone(),
                                                ));
                                            }
                                        });
                                        ui.end_row();
                                    }
                                });
                        });
                }
            });
        ui.add_space(4.0);
    }

    command
}
