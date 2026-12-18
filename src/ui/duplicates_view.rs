use bytesize::ByteSize;
use eframe::egui;

use crate::core::events::AppCommand;
use crate::core::state::{AppState, DuplicateSortBy};
use crate::duplicates::DuplicateStatus;
use crate::ui::theme::Palette;

/// Render the Duplicate Finder view with real BLAKE3 duplicate detection results.
pub fn render_duplicate_finder(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;
    let is_running = state.active_duplicate_scan.is_some();

    render_card(ui, palette, palette.accent, |ui| {
        ui.label(egui::RichText::new("Exact Duplicate Detection (BLAKE3)").strong());
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Target scan:").color(palette.muted_text));
            let current_label = state
                .selected_scan_id
                .and_then(|id| state.recent_scans.iter().find(|s| s.id == id))
                .map(|s| format!("{} ({})", s.root_path.display(), s.status))
                .unwrap_or_else(|| "None selected".to_owned());

            egui::ComboBox::from_id_salt("dup_scan_picker")
                .selected_text(current_label)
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

            ui.label("Min size (KiB):");
            ui.add_enabled(
                !is_running,
                egui::TextEdit::singleline(&mut state.dup_min_size_kb_input)
                    .desired_width(60.0)
                    .hint_text("0 = 1 B"),
            );

            if is_running {
                if ui.button("Cancel").clicked() {
                    command = Some(AppCommand::CancelDuplicateDetection);
                }
            } else if let Some(scan_id) = state.selected_scan_id
                && ui.button("Find Duplicates").clicked()
            {
                command = Some(AppCommand::StartDuplicateDetection(scan_id));
            }
        });

        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(
                "Read-only: pre-filters by size, verifies metadata before/after streaming BLAKE3 hashing, and never auto-selects files for deletion.",
            )
            .small()
            .color(palette.muted_text),
        );
    });

    ui.add_space(10.0);

    // Live / Last Progress Card
    if let Some(progress) = &state.last_duplicate_progress {
        let border = match progress.status {
            DuplicateStatus::Completed => palette.success,
            DuplicateStatus::Cancelled => palette.warning,
            DuplicateStatus::Failed => palette.error,
            _ => palette.accent,
        };
        render_card(ui, palette, border, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("Status: {}", progress.status.label()))
                        .strong()
                        .color(border),
                );
                if matches!(
                    progress.status,
                    DuplicateStatus::Pending
                        | DuplicateStatus::Filtering
                        | DuplicateStatus::Hashing
                        | DuplicateStatus::Grouping
                ) {
                    ui.spinner();
                }
                ui.label(
                    egui::RichText::new(&progress.current_operation)
                        .small()
                        .color(palette.muted_text),
                );
            });
            ui.add_space(6.0);
            egui::Grid::new("dup_progress_grid")
                .num_columns(4)
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("Files Evaluated").color(palette.muted_text));
                    ui.label(progress.files_processed.to_string());
                    ui.label(egui::RichText::new("Candidates").color(palette.muted_text));
                    ui.label(progress.candidate_files.to_string());
                    ui.end_row();

                    ui.label(egui::RichText::new("Files Hashed").color(palette.muted_text));
                    ui.label(format!(
                        "{} ({} cache hits)",
                        progress.files_hashed, progress.cache_hits
                    ));
                    ui.label(egui::RichText::new("Bytes Hashed").color(palette.muted_text));
                    ui.label(ByteSize(progress.bytes_processed).to_string());
                    ui.end_row();

                    ui.label(egui::RichText::new("Groups Found").color(palette.muted_text));
                    ui.label(progress.duplicate_groups_discovered.to_string());
                    ui.label(egui::RichText::new("Elapsed / Errors").color(palette.muted_text));
                    ui.label(format!(
                        "{:.1}s / {}",
                        progress.elapsed.as_secs_f64(),
                        progress.errors_encountered
                    ));
                    ui.end_row();
                });
        });
        ui.add_space(10.0);
    }

    // Duplicate Groups Results
    let Some(report) = &state.duplicate_report else {
        render_card(ui, palette, palette.card_border, |ui| {
            ui.label(
                egui::RichText::new("Select a scan session and click 'Find Duplicates' to inspect exact duplicate groups.")
                    .color(palette.muted_text),
            );
        });
        return command;
    };

    render_card(ui, palette, palette.card_border, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!(
                    "Duplicate Groups ({}) — Theoretical Reclaimable: {}",
                    report.groups.len(),
                    ByteSize(report.total_reclaimable_bytes)
                ))
                .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::ComboBox::from_id_salt("dup_sort_combo")
                    .selected_text(state.dup_sort.label())
                    .show_ui(ui, |ui| {
                        for sort in DuplicateSortBy::ALL {
                            ui.selectable_value(&mut state.dup_sort, sort, sort.label());
                        }
                    });
                ui.add(
                    egui::TextEdit::singleline(&mut state.dup_filter_text)
                        .desired_width(180.0)
                        .hint_text("Filter by filename or path..."),
                );
            });
        });

        ui.label(
            egui::RichText::new(
                "Note: Reclaimable space is theoretical ((N - 1) × file size) and depends on which copies you choose to keep. No files are auto-selected.",
            )
            .small()
            .color(palette.muted_text),
        );

        if !report.revalidation_required.is_empty() {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!(
                    "[WARN] {} file(s) changed during hashing and were excluded pending revalidation.",
                    report.revalidation_required.len()
                ))
                .small()
                .color(palette.warning),
            );
        }

        ui.add_space(6.0);
        if report.groups.is_empty() {
            ui.label(
                egui::RichText::new("No exact duplicate groups detected for the selected scope.")
                    .color(palette.muted_text),
            );
        } else {
            let filter_lower = state.dup_filter_text.trim().to_ascii_lowercase();
            let mut sorted_groups: Vec<_> = report
                .groups
                .iter()
                .filter(|group| {
                    filter_lower.is_empty()
                        || group.entries.iter().any(|e| {
                            e.path
                                .to_string_lossy()
                                .to_ascii_lowercase()
                                .contains(&filter_lower)
                        })
                })
                .collect();

            sorted_groups.sort_by(|a, b| match state.dup_sort {
                DuplicateSortBy::ReclaimableDesc => b.reclaimable_bytes.cmp(&a.reclaimable_bytes),
                DuplicateSortBy::FileSizeDesc => b.group.file_size.cmp(&a.group.file_size),
                DuplicateSortBy::CopiesDesc => b.copies.cmp(&a.copies),
            });

            for group in sorted_groups {
                let short_hash =
                    &group.group.content_hash[..group.group.content_hash.len().min(12)];
                let header = format!(
                    "{} copies × {} (Theoretical Reclaimable: {}) — {} {}…",
                    group.copies,
                    ByteSize(group.group.file_size),
                    ByteSize(group.reclaimable_bytes),
                    group.group.algorithm,
                    short_hash
                );
                egui::CollapsingHeader::new(header)
                    .default_open(false)
                    .show(ui, |ui| {
                        for entry in &group.entries {
                            let queued = state.cleanup_selected_paths.contains(&entry.path);
                            ui.horizontal(|ui| {
                                if ui
                                    .small_button(if queued {
                                        "Queued"
                                    } else {
                                        "Review in Cleanup"
                                    })
                                    .clicked()
                                {
                                    command = Some(AppCommand::ToggleCleanupSelection(
                                        entry.path.clone(),
                                    ));
                                }
                                ui.label(&entry.file_name);
                                ui.monospace(entry.path.display().to_string());
                            });
                        }
                    });
            }
        }
    });

    command
}

fn render_card(
    ui: &mut egui::Ui,
    palette: &Palette,
    border_color: egui::Color32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    crate::ui::components::card_with_border(ui, palette, border_color, add_contents);
}
