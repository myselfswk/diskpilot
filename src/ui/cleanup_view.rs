use std::collections::HashSet;
use std::path::PathBuf;

use bytesize::ByteSize;
use eframe::egui;

use crate::cleanup::{CleanupCandidate, RestoreDestinationMode};
use crate::core::events::AppCommand;
use crate::core::state::{AppState, CleanupTab, QuarantineTab};
use crate::domain::cleanup::{CleanupOperationType, CleanupStatus};
use crate::ui::theme::Palette;

/// Build a deduplicated list of discovered cleanup candidates for user review.
///
/// Never auto-selects any file.
pub fn collect_review_candidates(state: &AppState) -> Vec<CleanupCandidate> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut out = Vec::new();

    if let Some(discovery) = &state.discovery_report {
        for item in &discovery.temporary_files {
            if seen.insert(item.entry.path.clone()) {
                out.push(CleanupCandidate::from_entry(
                    &item.entry,
                    format!("Temporary ({}): {}", item.confidence.label(), item.reason),
                ));
            }
        }
        for entry in &discovery.large_files {
            if seen.insert(entry.path.clone()) {
                out.push(CleanupCandidate::from_entry(
                    entry,
                    format!("Large file ({})", ByteSize(entry.size_bytes)),
                ));
            }
        }
        for item in &discovery.old_files.findings {
            if seen.insert(item.entry.path.clone()) {
                out.push(CleanupCandidate::from_entry(
                    &item.entry,
                    format!("Old file ({} days since modified)", item.age_days),
                ));
            }
        }
    }

    if let Some(dups) = &state.duplicate_report {
        for group in &dups.groups {
            for entry in &group.entries {
                if seen.insert(entry.path.clone()) {
                    out.push(CleanupCandidate::from_entry(
                        entry,
                        format!(
                            "Duplicate ({} copies, {} each)",
                            group.copies,
                            ByteSize(group.group.file_size)
                        ),
                    ));
                }
            }
        }
    }

    out
}

/// Render the Phase 5 Cleanup Center view.
pub fn render_cleanup_center(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    render_card(ui, palette, palette.accent, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Cleanup Center").strong());
            if state.active_cleanup.is_some() {
                ui.spinner();
                ui.label(
                    egui::RichText::new("Executing...")
                        .small()
                        .color(palette.accent),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Refresh History").clicked() {
                    command = Some(AppCommand::RefreshCleanupData);
                }
            });
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for tab in CleanupTab::ALL {
                let selected = state.cleanup_tab == tab;
                if ui.selectable_label(selected, tab.label()).clicked() && !selected {
                    command = Some(AppCommand::SetCleanupTab(tab));
                }
            }
        });
    });

    ui.add_space(10.0);

    // Show batch progress if running or recently finished.
    if let Some(prog) = &state.last_cleanup_progress
        && (state.active_cleanup.is_some() || prog.processed_items > 0)
    {
        render_card(ui, palette, palette.accent, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "Batch Progress: {}/{} processed ({} succeeded, {} failed{})",
                        prog.processed_items,
                        prog.total_items,
                        prog.succeeded_items,
                        prog.failed_items,
                        if prog.cancelled { ", cancelled" } else { "" }
                    ))
                    .strong(),
                );
                if state.active_cleanup.is_some() && ui.button("Cancel Batch").clicked() {
                    command = Some(AppCommand::CancelCleanup);
                }
            });
            if let Some(cur) = &prog.current_file {
                ui.monospace(cur.display().to_string());
            }
        });
        ui.add_space(10.0);
    }

    match state.cleanup_tab {
        CleanupTab::Review => {
            if let Some(cmd) = render_review_tab(ui, state, palette) {
                command = Some(cmd);
            }
        }
        CleanupTab::Preview => {
            if let Some(cmd) = render_preview_tab(ui, state, palette) {
                command = Some(cmd);
            }
        }
    }

    command
}

/// Render the dedicated Quarantine & Cleanup History screen.
pub fn render_quarantine_and_history(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    render_card(ui, palette, palette.accent, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Quarantine & Cleanup History").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Refresh").clicked() {
                    command = Some(AppCommand::RefreshCleanupData);
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for tab in QuarantineTab::ALL {
                let selected = state.quarantine_tab == tab;
                if ui.selectable_label(selected, tab.label()).clicked() && !selected {
                    command = Some(AppCommand::SetQuarantineTab(tab));
                }
            }
        });
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(
                "DiskPilot Quarantine supports in-app restoration. OS Trash operations are managed by your operating system.",
            )
            .small()
            .color(palette.muted_text),
        );
    });

    ui.add_space(10.0);

    match state.quarantine_tab {
        QuarantineTab::Quarantine => {
            if let Some(cmd) = render_quarantine_tab(ui, state, palette) {
                command = Some(cmd);
            }
        }
        QuarantineTab::History => render_history_tab(ui, state, palette),
    }

    command
}

fn render_review_tab(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;
    let candidates = collect_review_candidates(state);

    // Volume quarantine setup card
    render_card(ui, palette, palette.card_border, |ui| {
        ui.label(egui::RichText::new("Operation Mode & Approved Quarantine Folders").strong());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Operation:");
            ui.radio_value(
                &mut state.cleanup_operation_type,
                CleanupOperationType::MoveToQuarantine,
                "DiskPilot Quarantine (Recoverable via DiskPilot)",
            );
            ui.radio_value(
                &mut state.cleanup_operation_type,
                CleanupOperationType::MoveToTrash,
                "System Trash (OS-managed)",
            );
        });

        if state.cleanup_operation_type == CleanupOperationType::MoveToQuarantine {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(
                    "Same-filesystem quarantine requires an approved folder on each volume:",
                )
                .small()
                .color(palette.muted_text),
            );
            for vol in &state.volumes {
                let configured = state.quarantine_roots.get(&vol.mount_point);
                ui.horizontal(|ui| {
                    ui.monospace(vol.mount_point.display().to_string());
                    if let Some(dir) = configured {
                        ui.label(
                            egui::RichText::new(format!("Approved: {}", dir.display()))
                                .small()
                                .color(palette.success),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new("Not configured")
                                .small()
                                .color(palette.warning),
                        );
                    }
                    if ui.small_button("Use .diskpilot_quarantine").clicked() {
                        command = Some(AppCommand::UseDefaultQuarantineFolder(
                            vol.mount_point.clone(),
                        ));
                    }
                    if ui.small_button("Choose Folder...").clicked() {
                        command =
                            Some(AppCommand::ApproveQuarantineFolder(vol.mount_point.clone()));
                    }
                });
            }
        }
    });

    ui.add_space(10.0);

    // Candidate review table
    render_card(ui, palette, palette.card_border, |ui| {
        let mut selected_bytes = 0u64;
        let mut selected_count = 0usize;
        for c in &candidates {
            if state.cleanup_selected_paths.contains(&c.path) {
                selected_count += 1;
                selected_bytes = selected_bytes.saturating_add(c.expected_size_bytes.unwrap_or(0));
            }
        }

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!(
                    "Discovered Candidates ({}) — Selected: {} ({})",
                    candidates.len(),
                    selected_count,
                    ByteSize(selected_bytes)
                ))
                .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        selected_count > 0 && state.active_cleanup.is_none(),
                        egui::Button::new("Preview Selected Operations"),
                    )
                    .clicked()
                {
                    command = Some(AppCommand::GenerateCleanupPreview);
                }
                if selected_count > 0 && ui.small_button("Clear Selection").clicked() {
                    state.cleanup_selected_paths.clear();
                }
            });
        });

        ui.add_space(6.0);
        if candidates.is_empty() {
            ui.label(
                egui::RichText::new(
                    "No discovered candidates loaded yet. Run a scan / discovery or duplicate detection first.",
                )
                .color(palette.muted_text),
            );
            return;
        }

        egui::Grid::new("cleanup_review_grid")
            .num_columns(4)
            .spacing([12.0, 4.0])
            .striped(true)
            .show(ui, |ui| {
                ui.label(egui::RichText::new("Select").small().strong());
                ui.label(egui::RichText::new("Size").small().strong());
                ui.label(egui::RichText::new("Discovery Reason").small().strong());
                ui.label(egui::RichText::new("Path").small().strong());
                ui.end_row();

                for c in candidates.iter().take(300) {
                    let mut checked = state.cleanup_selected_paths.contains(&c.path);
                    if ui.checkbox(&mut checked, "").changed() {
                        if checked {
                            state.cleanup_selected_paths.insert(c.path.clone());
                        } else {
                            state.cleanup_selected_paths.remove(&c.path);
                        }
                    }
                    ui.label(
                        c.expected_size_bytes
                            .map(|b| ByteSize(b).to_string())
                            .unwrap_or_else(|| "—".to_owned()),
                    );
                    ui.label(&c.discovery_reason);
                    ui.monospace(c.path.display().to_string());
                    ui.end_row();
                }
            });
    });

    command
}

fn render_preview_tab(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    let Some(preview) = &state.cleanup_preview else {
        render_card(ui, palette, palette.card_border, |ui| {
            ui.label(
                egui::RichText::new(
                    "No operation preview generated yet. Select files in Cleanup Review and click 'Preview Selected Operations'.",
                )
                .color(palette.muted_text),
            );
        });
        return None;
    };

    render_card(ui, palette, palette.accent, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!(
                    "Dry-Run Preview ({}) — {} valid ({}), {} rejected",
                    preview.operation_type,
                    preview.valid_files,
                    ByteSize(preview.total_valid_bytes),
                    preview.rejected_files
                ))
                .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_execute = preview.valid_files > 0 && state.active_cleanup.is_none();
                if ui
                    .add_enabled(can_execute, egui::Button::new("Confirm & Execute Cleanup"))
                    .clicked()
                {
                    command = Some(AppCommand::ExecuteCleanupPreview);
                }
            });
        });

        ui.add_space(6.0);
        egui::Grid::new("cleanup_preview_grid")
            .num_columns(5)
            .spacing([12.0, 4.0])
            .striped(true)
            .show(ui, |ui| {
                ui.label(egui::RichText::new("Status").small().strong());
                ui.label(egui::RichText::new("Size").small().strong());
                ui.label(egui::RichText::new("Original Path").small().strong());
                ui.label(egui::RichText::new("Proposed Destination").small().strong());
                ui.label(egui::RichText::new("Notes / Rejection").small().strong());
                ui.end_row();

                for item in &preview.items {
                    if let Some(reason) = &item.rejection_reason {
                        ui.label(egui::RichText::new("Rejected").color(palette.error));
                        ui.label("—");
                        ui.monospace(item.candidate.path.display().to_string());
                        ui.label("—");
                        ui.label(egui::RichText::new(reason).small().color(palette.error));
                    } else {
                        ui.label(egui::RichText::new("Ready").color(palette.success));
                        ui.label(
                            item.live_size_bytes
                                .map(|b| ByteSize(b).to_string())
                                .unwrap_or_else(|| "—".to_owned()),
                        );
                        ui.monospace(item.candidate.path.display().to_string());
                        let dest = item
                            .proposed_destination
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|| "OS Trash (system-managed)".to_owned());
                        ui.monospace(dest);
                        let warn = if item.warnings.is_empty() {
                            "Validated".to_owned()
                        } else {
                            item.warnings.join("; ")
                        };
                        ui.label(egui::RichText::new(warn).small().color(palette.muted_text));
                    }
                    ui.end_row();
                }
            });
    });

    command
}

fn render_quarantine_tab(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    render_card(ui, palette, palette.card_border, |ui| {
        ui.label(
            egui::RichText::new(format!(
                "DiskPilot-Managed Quarantine ({})",
                state.quarantined_records.len()
            ))
            .strong(),
        );
        ui.add_space(6.0);

        if state.quarantined_records.is_empty() {
            ui.label(
                egui::RichText::new("No files are currently in DiskPilot quarantine.")
                    .color(palette.muted_text),
            );
            return;
        }

        egui::Grid::new("quarantine_grid")
            .num_columns(5)
            .spacing([12.0, 6.0])
            .striped(true)
            .show(ui, |ui| {
                ui.label(egui::RichText::new("Size").small().strong());
                ui.label(egui::RichText::new("Original Path").small().strong());
                ui.label(egui::RichText::new("Quarantine Path").small().strong());
                ui.label(egui::RichText::new("Quarantined At").small().strong());
                ui.label(egui::RichText::new("Restore").small().strong());
                ui.end_row();

                for rec in &state.quarantined_records {
                    ui.label(ByteSize(rec.size_bytes).to_string());
                    ui.monospace(rec.original_path.display().to_string());
                    ui.monospace(
                        rec.destination_path
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|| "—".to_owned()),
                    );
                    ui.label(
                        rec.completed_at
                            .unwrap_or(rec.created_at)
                            .format("%Y-%m-%d %H:%M")
                            .to_string(),
                    );
                    ui.horizontal(|ui| {
                        if ui.small_button("Restore").clicked() {
                            command = Some(AppCommand::RestoreQuarantined {
                                record_id: rec.id,
                                mode: RestoreDestinationMode::OriginalPath,
                            });
                        }
                        if ui.small_button("Safe Rename").clicked() {
                            command = Some(AppCommand::RestoreQuarantined {
                                record_id: rec.id,
                                mode: RestoreDestinationMode::AutoNonConflicting,
                            });
                        }
                        if ui.small_button("Choose...").clicked() {
                            command = Some(AppCommand::ChooseRestoreDestination(rec.id));
                        }
                    });
                    ui.end_row();
                }
            });
    });

    command
}

fn render_history_tab(ui: &mut egui::Ui, state: &AppState, palette: &Palette) {
    render_card(ui, palette, palette.card_border, |ui| {
        ui.label(
            egui::RichText::new(format!(
                "Cleanup & Recovery Journal ({})",
                state.cleanup_history.len()
            ))
            .strong(),
        );
        ui.add_space(6.0);

        if state.cleanup_history.is_empty() {
            ui.label(
                egui::RichText::new("No cleanup operations recorded yet.")
                    .color(palette.muted_text),
            );
            return;
        }

        egui::Grid::new("cleanup_history_grid")
            .num_columns(5)
            .spacing([12.0, 4.0])
            .striped(true)
            .show(ui, |ui| {
                ui.label(egui::RichText::new("Operation").small().strong());
                ui.label(egui::RichText::new("Status").small().strong());
                ui.label(egui::RichText::new("Size").small().strong());
                ui.label(egui::RichText::new("Original Path").small().strong());
                ui.label(egui::RichText::new("Details / Recovery").small().strong());
                ui.end_row();

                for rec in &state.cleanup_history {
                    let op_label = match rec.operation_type {
                        CleanupOperationType::MoveToQuarantine => "DiskPilot Quarantine",
                        CleanupOperationType::MoveToTrash => "OS Trash",
                        CleanupOperationType::PermanentDelete => "Permanent Delete",
                    };
                    let status_color = match rec.status {
                        CleanupStatus::Completed | CleanupStatus::Restored => palette.success,
                        CleanupStatus::Failed => palette.error,
                        CleanupStatus::Interrupted | CleanupStatus::RequiresAttention => {
                            palette.warning
                        }
                        _ => palette.muted_text,
                    };
                    ui.label(op_label);
                    ui.label(egui::RichText::new(rec.status.as_str()).color(status_color));
                    ui.label(ByteSize(rec.size_bytes).to_string());
                    ui.monospace(rec.original_path.display().to_string());
                    let detail = rec
                        .error_message
                        .as_deref()
                        .or(rec.recovery_note.as_deref())
                        .unwrap_or("—");
                    ui.label(
                        egui::RichText::new(detail)
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.end_row();
                }
            });
    });
}

fn render_card(
    ui: &mut egui::Ui,
    palette: &Palette,
    border_color: egui::Color32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    crate::ui::components::card_with_border(ui, palette, border_color, add_contents);
}
