use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use bytesize::ByteSize;
use chrono::{DateTime, Utc};
use eframe::egui;

use crate::cleanup::{CleanupCandidate, RestoreDestinationMode};
use crate::core::events::AppCommand;
use crate::core::state::{AppState, CleanupTab, QuarantineTab};
use crate::domain::cleanup::{CleanupOperationType, CleanupRecord, CleanupStatus};
use crate::ui::components::empty_state;
use crate::ui::theme::Palette;

/// Derive a display category label from a `CleanupCandidate`'s discovery reason.
pub fn candidate_category(reason: &str) -> &'static str {
    if reason.starts_with("Temporary") {
        "Temporary"
    } else if reason.starts_with("Old file") {
        "Old"
    } else if reason.starts_with("Large file") {
        "Large"
    } else if reason.starts_with("Duplicate") {
        "Duplicate"
    } else {
        "Manual"
    }
}

/// Summary totals for Cleanup Center candidate review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CleanupSelectionSummary {
    pub candidate_count: usize,
    pub selected_count: usize,
    pub selected_bytes: u64,
}

/// Compute exact candidate count, selected count, and selected bytes from review candidates.
pub fn compute_cleanup_selection_summary(
    candidates: &[CleanupCandidate],
    selected_paths: &HashSet<PathBuf>,
) -> CleanupSelectionSummary {
    let mut selected_count = 0usize;
    let mut selected_bytes = 0u64;
    for c in candidates {
        if selected_paths.contains(&c.path) {
            selected_count += 1;
            selected_bytes = selected_bytes.saturating_add(c.expected_size_bytes.unwrap_or(0));
        }
    }
    CleanupSelectionSummary {
        candidate_count: candidates.len(),
        selected_count,
        selected_bytes,
    }
}

/// Overview statistics for DiskPilot Quarantine & Operation History.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuarantineOverviewStats {
    pub quarantined_count: usize,
    pub quarantined_bytes: u64,
    pub restorable_count: usize,
    pub succeeded_count: usize,
    pub failed_or_attention_count: usize,
    pub last_operation_at: Option<DateTime<Utc>>,
}

/// Determine whether a cleanup record is eligible for DiskPilot-managed restoration.
pub fn is_record_restorable(rec: &CleanupRecord) -> bool {
    rec.operation_type == CleanupOperationType::MoveToQuarantine
        && rec.status == CleanupStatus::Completed
        && rec.destination_path.is_some()
}

/// Compute persisted overview metrics for Quarantine & History.
pub fn compute_quarantine_overview(
    quarantined: &[CleanupRecord],
    history: &[CleanupRecord],
) -> QuarantineOverviewStats {
    let quarantined_bytes = quarantined
        .iter()
        .fold(0u64, |acc, r| acc.saturating_add(r.size_bytes));
    let restorable_count = quarantined
        .iter()
        .filter(|r| is_record_restorable(r))
        .count();
    let mut succeeded_count = 0usize;
    let mut failed_or_attention_count = 0usize;
    let mut last_operation_at: Option<DateTime<Utc>> = None;

    for rec in history {
        match rec.status {
            CleanupStatus::Completed | CleanupStatus::Restored => succeeded_count += 1,
            CleanupStatus::Failed
            | CleanupStatus::Interrupted
            | CleanupStatus::RequiresAttention => failed_or_attention_count += 1,
            _ => {}
        }
        let ts = rec.completed_at.unwrap_or(rec.created_at);
        if last_operation_at.is_none_or(|prev| ts > prev) {
            last_operation_at = Some(ts);
        }
    }

    QuarantineOverviewStats {
        quarantined_count: quarantined.len(),
        quarantined_bytes,
        restorable_count,
        succeeded_count,
        failed_or_attention_count,
        last_operation_at,
    }
}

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

fn collect_all_review_candidates(state: &AppState) -> Vec<CleanupCandidate> {
    let mut out = collect_review_candidates(state);
    let mut seen: HashSet<PathBuf> = out.iter().map(|c| c.path.clone()).collect();
    for path in &state.cleanup_selected_paths {
        if seen.insert(path.clone()) {
            if let Some(entry) = state.indexed_entries.iter().find(|e| &e.path == path) {
                out.push(CleanupCandidate::from_entry(
                    entry,
                    "Selected from File Explorer".to_owned(),
                ));
            } else {
                let file_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                out.push(CleanupCandidate {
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
    out
}

/// Render the desktop-native Cleanup Center view.
pub fn render_cleanup_center(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    // Compact Header & Tabs
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.accent))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Cleanup Center")
                        .size(15.0)
                        .strong()
                        .color(palette.text_primary),
                );
                if state.active_cleanup.is_some() {
                    ui.spinner();
                    ui.label(
                        egui::RichText::new("Executing...")
                            .small()
                            .color(palette.accent),
                    );
                }
                ui.separator();
                for tab in CleanupTab::ALL {
                    let selected = state.cleanup_tab == tab;
                    if ui
                        .selectable_label(selected, egui::RichText::new(tab.label()).small())
                        .clicked()
                        && !selected
                    {
                        command = Some(AppCommand::SetCleanupTab(tab));
                    }
                }
                ui.separator();
                if ui.small_button("Refresh History").clicked() {
                    command = Some(AppCommand::RefreshCleanupData);
                }
            });
        });

    ui.add_space(8.0);

    // Batch progress strip if running or recently finished
    if let Some(prog) = &state.last_cleanup_progress
        && (state.active_cleanup.is_some() || prog.processed_items > 0)
    {
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, palette.accent))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "Batch: {}/{} processed ({} succeeded, {} failed{})",
                            prog.processed_items,
                            prog.total_items,
                            prog.succeeded_items,
                            prog.failed_items,
                            if prog.cancelled { ", cancelled" } else { "" }
                        ))
                        .small()
                        .strong(),
                    );
                    if state.active_cleanup.is_some() && ui.small_button("Cancel Batch").clicked() {
                        command = Some(AppCommand::CancelCleanup);
                    }
                });
                if let Some(cur) = &prog.current_file {
                    ui.label(
                        egui::RichText::new(cur.display().to_string())
                            .small()
                            .monospace()
                            .color(palette.muted_text),
                    );
                }
            });
        ui.add_space(8.0);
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

/// Render the dedicated Quarantine & Cleanup History workspace.
pub fn render_quarantine_and_history(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;
    let stats = compute_quarantine_overview(&state.quarantined_records, &state.cleanup_history);

    // Compact Header & Overview Strip
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.accent))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Quarantine & History")
                        .size(15.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.separator();
                for tab in QuarantineTab::ALL {
                    let selected = state.quarantine_tab == tab;
                    if ui
                        .selectable_label(selected, egui::RichText::new(tab.label()).small())
                        .clicked()
                        && !selected
                    {
                        command = Some(AppCommand::SetQuarantineTab(tab));
                    }
                }
                ui.separator();
                if ui.small_button("Refresh").clicked() {
                    command = Some(AppCommand::RefreshCleanupData);
                }
            });

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            ui.horizontal_wrapped(|ui| {
                let last_ts = stats
                    .last_operation_at
                    .map(|dt| dt.format("%Y-%m-%d %H:%M UTC").to_string())
                    .unwrap_or_else(|| "None".to_owned());
                for (label, val, color) in [
                    ("In Quarantine", stats.quarantined_count.to_string(), palette.accent),
                    (
                        "Quarantined Bytes",
                        ByteSize(stats.quarantined_bytes).to_string(),
                        palette.info,
                    ),
                    ("Restorable", stats.restorable_count.to_string(), palette.success),
                    ("Succeeded", stats.succeeded_count.to_string(), palette.success),
                    (
                        "Failed / Attention",
                        stats.failed_or_attention_count.to_string(),
                        if stats.failed_or_attention_count > 0 {
                            palette.warning
                        } else {
                            palette.muted_text
                        },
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
                ui.label(
                    egui::RichText::new(format!("Last Op: {last_ts}"))
                        .small()
                        .color(palette.muted_text),
                );
            });
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(
                    "DiskPilot Quarantine supports in-app restoration. Files sent to OS Trash are managed by your operating system.",
                )
                .small()
                .color(palette.muted_text),
            );
        });

    ui.add_space(8.0);

    match state.quarantine_tab {
        QuarantineTab::Quarantine => {
            if let Some(cmd) = render_quarantine_tab(ui, state, palette) {
                command = Some(cmd);
            }
        }
        QuarantineTab::History => {
            if let Some(cmd) = render_history_tab(ui, state, palette) {
                command = Some(cmd);
            }
        }
    }

    command
}

fn render_review_tab(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;
    let candidates = collect_all_review_candidates(state);
    let summary = compute_cleanup_selection_summary(&candidates, &state.cleanup_selected_paths);

    // Operation Mode & Approved Quarantine Folders
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Operation Mode:")
                        .small()
                        .strong()
                        .color(palette.text_primary),
                );
                ui.radio_value(
                    &mut state.cleanup_operation_type,
                    CleanupOperationType::MoveToQuarantine,
                    egui::RichText::new("DiskPilot Quarantine (Recoverable via DiskPilot)").small(),
                );
                ui.radio_value(
                    &mut state.cleanup_operation_type,
                    CleanupOperationType::MoveToTrash,
                    egui::RichText::new("System Trash (OS-managed)").small(),
                );
            });

            if state.cleanup_operation_type == CleanupOperationType::MoveToQuarantine {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(
                        "Same-filesystem quarantine requires an approved folder on each volume (no cross-volume copy-and-delete):",
                    )
                    .small()
                    .color(palette.muted_text),
                );
                for vol in &state.volumes {
                    let configured = state.quarantine_roots.get(&vol.mount_point);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(vol.mount_point.display().to_string())
                                .small()
                                .monospace(),
                        );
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

    ui.add_space(8.0);

    // Summary, Category Filter & Candidate Table
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (label, val, color) in [
                    ("Candidates", summary.candidate_count.to_string(), palette.accent),
                    ("Selected", summary.selected_count.to_string(), palette.info),
                    (
                        "Selected Bytes",
                        ByteSize(summary.selected_bytes).to_string(),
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

                if ui
                    .add_enabled(
                        summary.selected_count > 0 && state.active_cleanup.is_none(),
                        egui::Button::new(
                            egui::RichText::new("Preview Selected Operations")
                                .small()
                                .strong()
                                .color(palette.accent_text),
                        )
                        .fill(palette.accent),
                    )
                    .clicked()
                {
                    command = Some(AppCommand::GenerateCleanupPreview);
                }
                if summary.selected_count > 0 && ui.small_button("Clear Selection").clicked() {
                    state.cleanup_selected_paths.clear();
                }
            });

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            // Category chips + search + sort
            ui.horizontal_wrapped(|ui| {
                let all_sel = state.cleanup_category_tag.is_none();
                if ui
                    .selectable_label(all_sel, egui::RichText::new(format!("All ({})", candidates.len())).small())
                    .clicked()
                {
                    state.cleanup_category_tag = None;
                }
                for cat in ["Temporary", "Old", "Large", "Duplicate", "Manual"] {
                    let count = candidates
                        .iter()
                        .filter(|c| candidate_category(&c.discovery_reason) == cat)
                        .count();
                    if count == 0 {
                        continue;
                    }
                    let active = state.cleanup_category_tag.as_deref() == Some(cat);
                    if ui
                        .selectable_label(
                            active,
                            egui::RichText::new(format!("{cat} ({count})")).small(),
                        )
                        .clicked()
                    {
                        state.cleanup_category_tag = Some(cat.to_owned());
                    }
                }
                if let Some(cat) = state.cleanup_category_tag.clone()
                    && ui.small_button(format!("Select {cat}")).clicked()
                {
                    for c in &candidates {
                        if candidate_category(&c.discovery_reason) == cat {
                            state.cleanup_selected_paths.insert(c.path.clone());
                        }
                    }
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("Search:").small().color(palette.muted_text));
                ui.add(
                    egui::TextEdit::singleline(&mut state.cleanup_search_text)
                        .desired_width(170.0)
                        .hint_text("Filter path or reason..."),
                );
                let sort_label = if state.cleanup_sort_desc {
                    "Size: Largest"
                } else {
                    "Size: Smallest"
                };
                if ui.small_button(sort_label).clicked() {
                    state.cleanup_sort_desc = !state.cleanup_sort_desc;
                }
            });

            ui.add_space(6.0);
            if candidates.is_empty() {
                let _ = empty_state(
                    ui,
                    palette,
                    "No Cleanup Candidates Loaded",
                    "Run a scan / discovery or duplicate detection, or select files from File Explorer to review here.",
                    None,
                );
                return;
            }

            let search_lower = state.cleanup_search_text.trim().to_ascii_lowercase();
            let mut filtered: Vec<&CleanupCandidate> = candidates
                .iter()
                .filter(|c| {
                    let cat_ok = state
                        .cleanup_category_tag
                        .as_deref()
                        .is_none_or(|cat| candidate_category(&c.discovery_reason) == cat);
                    let text_ok = search_lower.is_empty()
                        || c.path
                            .to_string_lossy()
                            .to_ascii_lowercase()
                            .contains(&search_lower)
                        || c.discovery_reason.to_ascii_lowercase().contains(&search_lower);
                    cat_ok && text_ok
                })
                .collect();
            filtered.sort_by(|a, b| {
                let ord = a
                    .expected_size_bytes
                    .unwrap_or(0)
                    .cmp(&b.expected_size_bytes.unwrap_or(0));
                if state.cleanup_sort_desc {
                    ord.reverse()
                } else {
                    ord
                }
            });

            egui::ScrollArea::horizontal()
                .id_salt("cleanup_review_hscroll")
                .show(ui, |ui| {
                    egui::Grid::new("cleanup_review_grid")
                        .num_columns(7)
                        .spacing([12.0, 4.0])
                        .striped(true)
                        .show(ui, |ui| {
                            for h in [
                                "Select",
                                "Name",
                                "Category",
                                "Size",
                                "Modified (UTC)",
                                "Detection Reason",
                                "Path",
                            ] {
                                ui.label(
                                    egui::RichText::new(h)
                                        .small()
                                        .strong()
                                        .color(palette.muted_text),
                                );
                            }
                            ui.end_row();

                            for c in filtered.iter().take(300) {
                                let mut checked = state.cleanup_selected_paths.contains(&c.path);
                                if ui.checkbox(&mut checked, "").changed() {
                                    if checked {
                                        state.cleanup_selected_paths.insert(c.path.clone());
                                    } else {
                                        state.cleanup_selected_paths.remove(&c.path);
                                    }
                                }
                                let name = c
                                    .path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| c.path.display().to_string());
                                ui.label(egui::RichText::new(name).small());
                                ui.label(
                                    egui::RichText::new(candidate_category(&c.discovery_reason))
                                        .small()
                                        .color(palette.muted_text),
                                );
                                ui.label(
                                    egui::RichText::new(
                                        c.expected_size_bytes
                                            .map(|b| ByteSize(b).to_string())
                                            .unwrap_or_else(|| "—".to_owned()),
                                    )
                                    .small(),
                                );
                                let mtime = c
                                    .expected_modified_at
                                    .map(|dt| dt.format("%Y-%m-%d").to_string())
                                    .unwrap_or_else(|| "Unknown".to_owned());
                                ui.label(
                                    egui::RichText::new(mtime)
                                        .small()
                                        .color(palette.muted_text),
                                );
                                ui.label(egui::RichText::new(&c.discovery_reason).small());
                                ui.label(
                                    egui::RichText::new(c.path.display().to_string())
                                        .small()
                                        .monospace(),
                                );
                                ui.end_row();
                            }
                        });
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
        let _ = empty_state(
            ui,
            palette,
            "No Operation Preview Generated",
            "Select files in Candidate Review and click Preview Selected Operations to validate live filesystem state.",
            None,
        );
        return None;
    };

    let op_action_label = match preview.operation_type {
        CleanupOperationType::MoveToQuarantine => "Move selected items to Quarantine",
        CleanupOperationType::MoveToTrash => "Move selected items to System Trash",
        CleanupOperationType::PermanentDelete => "Permanently delete selected items",
    };

    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.accent))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "Dry-Run Preview ({}) — {} valid ({}), {} rejected",
                        preview.operation_type,
                        preview.valid_files,
                        ByteSize(preview.total_valid_bytes),
                        preview.rejected_files
                    ))
                    .small()
                    .strong(),
                );
                if ui.small_button("Revalidate Preview").clicked() {
                    command = Some(AppCommand::GenerateCleanupPreview);
                }
            });

            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(match preview.operation_type {
                    CleanupOperationType::MoveToQuarantine => {
                        "Items will be moved atomically on the same volume into DiskPilot-managed quarantine and can be restored from Quarantine & History."
                    }
                    CleanupOperationType::MoveToTrash => {
                        "Items will be sent to your operating system's native Trash/Recycle Bin. DiskPilot cannot restore items directly from OS Trash."
                    }
                    CleanupOperationType::PermanentDelete => {
                        "Permanent deletion cannot be undone."
                    }
                })
                .small()
                .color(palette.muted_text),
            );

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut state.cleanup_confirm_checked,
                    egui::RichText::new("I have reviewed the exact paths and destinations below and confirm execution.")
                        .small(),
                );
                let can_execute = preview.valid_files > 0
                    && state.cleanup_confirm_checked
                    && state.active_cleanup.is_none();
                if ui
                    .add_enabled(
                        can_execute,
                        egui::Button::new(
                            egui::RichText::new(op_action_label)
                                .small()
                                .strong()
                                .color(palette.accent_text),
                        )
                        .fill(palette.accent),
                    )
                    .clicked()
                {
                    command = Some(AppCommand::ExecuteCleanupPreview);
                }
            });

            ui.add_space(6.0);
            egui::ScrollArea::horizontal()
                .id_salt("cleanup_preview_hscroll")
                .show(ui, |ui| {
                    egui::Grid::new("cleanup_preview_grid")
                        .num_columns(5)
                        .spacing([12.0, 4.0])
                        .striped(true)
                        .show(ui, |ui| {
                            for h in [
                                "Status",
                                "Size",
                                "Original Path",
                                "Proposed Destination",
                                "Notes / Rejection",
                            ] {
                                ui.label(
                                    egui::RichText::new(h)
                                        .small()
                                        .strong()
                                        .color(palette.muted_text),
                                );
                            }
                            ui.end_row();

                            for item in &preview.items {
                                if let Some(reason) = &item.rejection_reason {
                                    ui.label(
                                        egui::RichText::new("Rejected")
                                            .small()
                                            .color(palette.error),
                                    );
                                    ui.label(egui::RichText::new("—").small());
                                    ui.label(
                                        egui::RichText::new(
                                            item.candidate.path.display().to_string(),
                                        )
                                        .small()
                                        .monospace(),
                                    );
                                    ui.label(egui::RichText::new("—").small());
                                    ui.label(
                                        egui::RichText::new(reason).small().color(palette.error),
                                    );
                                } else {
                                    ui.label(
                                        egui::RichText::new("Ready")
                                            .small()
                                            .color(palette.success),
                                    );
                                    ui.label(
                                        egui::RichText::new(
                                            item.live_size_bytes
                                                .map(|b| ByteSize(b).to_string())
                                                .unwrap_or_else(|| "—".to_owned()),
                                        )
                                        .small(),
                                    );
                                    ui.label(
                                        egui::RichText::new(
                                            item.candidate.path.display().to_string(),
                                        )
                                        .small()
                                        .monospace(),
                                    );
                                    let dest = item
                                        .proposed_destination
                                        .as_ref()
                                        .map(|p| p.display().to_string())
                                        .unwrap_or_else(|| "OS Trash (system-managed)".to_owned());
                                    ui.label(egui::RichText::new(dest).small().monospace());
                                    let warn = if item.warnings.is_empty() {
                                        "Validated".to_owned()
                                    } else {
                                        item.warnings.join("; ")
                                    };
                                    ui.label(
                                        egui::RichText::new(warn)
                                            .small()
                                            .color(palette.muted_text),
                                    );
                                }
                                ui.end_row();
                            }
                        });
                });
        });

    command
}

fn check_destination_conflict(path: &Path) -> &'static str {
    match std::fs::symlink_metadata(path) {
        Ok(_) => "Occupied (existing file/entry at original path — use Safe Rename or Choose...)",
        Err(err) if err.kind() == ErrorKind::NotFound => "Available (original path is free)",
        Err(_) => "Inaccessible (check permissions or parent directory)",
    }
}

fn render_quarantine_tab(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    // Filter bar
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
                    egui::TextEdit::singleline(&mut state.quarantine_search_text)
                        .desired_width(180.0)
                        .hint_text("Filter original or quarantine path..."),
                );
                let sort_label = if state.quarantine_sort_desc {
                    "Date: Newest"
                } else {
                    "Date: Oldest"
                };
                if ui.small_button(sort_label).clicked() {
                    state.quarantine_sort_desc = !state.quarantine_sort_desc;
                }
            });
        });

    ui.add_space(6.0);

    if state.quarantined_records.is_empty() {
        let _ = empty_state(
            ui,
            palette,
            "No Quarantined Files",
            "Files moved to DiskPilot Quarantine will appear here with full restoration metadata.",
            None,
        );
        return command;
    }

    let search_lower = state.quarantine_search_text.trim().to_ascii_lowercase();
    let mut rows: Vec<&CleanupRecord> = state
        .quarantined_records
        .iter()
        .filter(|r| {
            search_lower.is_empty()
                || r.original_path
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains(&search_lower)
                || r.destination_path.as_ref().is_some_and(|p| {
                    p.to_string_lossy()
                        .to_ascii_lowercase()
                        .contains(&search_lower)
                })
        })
        .collect();
    rows.sort_by(|a, b| {
        let ta = a.completed_at.unwrap_or(a.created_at);
        let tb = b.completed_at.unwrap_or(b.created_at);
        if state.quarantine_sort_desc {
            tb.cmp(&ta)
        } else {
            ta.cmp(&tb)
        }
    });

    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            egui::ScrollArea::horizontal()
                .id_salt("quarantine_table_hscroll")
                .show(ui, |ui| {
                    egui::Grid::new("quarantine_grid")
                        .num_columns(6)
                        .spacing([12.0, 5.0])
                        .striped(true)
                        .show(ui, |ui| {
                            for h in [
                                "File",
                                "Size",
                                "Original Path",
                                "Quarantine Path",
                                "Quarantined At",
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

                            for rec in rows {
                                let selected = state.quarantine_selected_id == Some(rec.id);
                                let name = rec
                                    .original_path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| rec.original_path.display().to_string());
                                if ui
                                    .selectable_label(selected, egui::RichText::new(name).small())
                                    .clicked()
                                {
                                    state.quarantine_selected_id = Some(rec.id);
                                }
                                ui.label(
                                    egui::RichText::new(ByteSize(rec.size_bytes).to_string())
                                        .small(),
                                );
                                ui.label(
                                    egui::RichText::new(rec.original_path.display().to_string())
                                        .small()
                                        .monospace(),
                                );
                                ui.label(
                                    egui::RichText::new(
                                        rec.destination_path
                                            .as_ref()
                                            .map(|p| p.display().to_string())
                                            .unwrap_or_else(|| "—".to_owned()),
                                    )
                                    .small()
                                    .monospace(),
                                );
                                ui.label(
                                    egui::RichText::new(
                                        rec.completed_at
                                            .unwrap_or(rec.created_at)
                                            .format("%Y-%m-%d %H:%M")
                                            .to_string(),
                                    )
                                    .small()
                                    .color(palette.muted_text),
                                );
                                ui.horizontal(|ui| {
                                    if ui.small_button("Preview Restore").clicked() {
                                        state.quarantine_selected_id = Some(rec.id);
                                    }
                                    if let Some(parent) = rec.original_path.parent()
                                        && ui.small_button("Open Parent").clicked()
                                    {
                                        command = Some(AppCommand::RevealInFileManager(
                                            parent.to_path_buf(),
                                        ));
                                    }
                                });
                                ui.end_row();
                            }
                        });
                });
        });

    // Selected Quarantine Record & Restoration Preview
    if let Some(sel_id) = state.quarantine_selected_id
        && let Some(rec) = state
            .quarantined_records
            .iter()
            .find(|r| r.id == sel_id)
            .cloned()
    {
        ui.add_space(8.0);
        let dest_status = check_destination_conflict(&rec.original_path);
        let orig_free = dest_status.starts_with("Available");
        let restorable = is_record_restorable(&rec);

        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, palette.accent))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new("Restoration Preview & Details")
                        .small()
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add_space(4.0);
                egui::Grid::new("quarantine_detail_grid")
                    .num_columns(2)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("Operation ID")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(egui::RichText::new(rec.id.to_string()).small().monospace());
                        ui.end_row();

                        ui.label(
                            egui::RichText::new("Original Path")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(
                            egui::RichText::new(rec.original_path.display().to_string())
                                .small()
                                .monospace(),
                        );
                        ui.end_row();

                        ui.label(
                            egui::RichText::new("Quarantine Path")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(
                            egui::RichText::new(
                                rec.destination_path
                                    .as_ref()
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_else(|| "—".to_owned()),
                            )
                            .small()
                            .monospace(),
                        );
                        ui.end_row();

                        ui.label(
                            egui::RichText::new("Size")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(egui::RichText::new(ByteSize(rec.size_bytes).to_string()).small());
                        ui.end_row();

                        ui.label(
                            egui::RichText::new("Destination Check")
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.label(
                            egui::RichText::new(dest_status)
                                .small()
                                .color(if orig_free {
                                    palette.success
                                } else {
                                    palette.warning
                                }),
                        );
                        ui.end_row();
                    });

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            restorable && orig_free,
                            egui::Button::new("Restore to Original Path").small(),
                        )
                        .clicked()
                    {
                        command = Some(AppCommand::RestoreQuarantined {
                            record_id: rec.id,
                            mode: RestoreDestinationMode::OriginalPath,
                        });
                    }
                    if ui
                        .add_enabled(
                            restorable,
                            egui::Button::new("Restore with Safe Rename").small(),
                        )
                        .clicked()
                    {
                        command = Some(AppCommand::RestoreQuarantined {
                            record_id: rec.id,
                            mode: RestoreDestinationMode::AutoNonConflicting,
                        });
                    }
                    if ui
                        .add_enabled(
                            restorable,
                            egui::Button::new("Choose Alternative...").small(),
                        )
                        .clicked()
                    {
                        command = Some(AppCommand::ChooseRestoreDestination(rec.id));
                    }
                    if ui.small_button("Close Preview").clicked() {
                        state.quarantine_selected_id = None;
                    }
                });
            });
    }

    command
}

fn render_history_tab(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let command = None;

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
                    egui::TextEdit::singleline(&mut state.quarantine_search_text)
                        .desired_width(170.0)
                        .hint_text("Path or note..."),
                );

                let op_label = match state.quarantine_op_filter {
                    None => "All Operations",
                    Some(CleanupOperationType::MoveToQuarantine) => "DiskPilot Quarantine",
                    Some(CleanupOperationType::MoveToTrash) => "OS Trash",
                    Some(CleanupOperationType::PermanentDelete) => "Permanent Delete",
                };
                egui::ComboBox::from_id_salt("hist_op_filter")
                    .selected_text(op_label)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(
                                state.quarantine_op_filter.is_none(),
                                "All Operations",
                            )
                            .clicked()
                        {
                            state.quarantine_op_filter = None;
                        }
                        for op in [
                            CleanupOperationType::MoveToQuarantine,
                            CleanupOperationType::MoveToTrash,
                        ] {
                            let lbl = match op {
                                CleanupOperationType::MoveToQuarantine => "DiskPilot Quarantine",
                                CleanupOperationType::MoveToTrash => "OS Trash",
                                CleanupOperationType::PermanentDelete => "Permanent Delete",
                            };
                            if ui
                                .selectable_label(state.quarantine_op_filter == Some(op), lbl)
                                .clicked()
                            {
                                state.quarantine_op_filter = Some(op);
                            }
                        }
                    });

                let st_label = state
                    .quarantine_status_filter
                    .map(|s| s.as_str())
                    .unwrap_or("All Statuses");
                egui::ComboBox::from_id_salt("hist_status_filter")
                    .selected_text(st_label)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(
                                state.quarantine_status_filter.is_none(),
                                "All Statuses",
                            )
                            .clicked()
                        {
                            state.quarantine_status_filter = None;
                        }
                        for st in [
                            CleanupStatus::Completed,
                            CleanupStatus::Restored,
                            CleanupStatus::Failed,
                            CleanupStatus::Interrupted,
                            CleanupStatus::RequiresAttention,
                        ] {
                            if ui
                                .selectable_label(
                                    state.quarantine_status_filter == Some(st),
                                    st.as_str(),
                                )
                                .clicked()
                            {
                                state.quarantine_status_filter = Some(st);
                            }
                        }
                    });
            });
        });

    ui.add_space(6.0);

    if state.cleanup_history.is_empty() {
        let _ = empty_state(
            ui,
            palette,
            "No Cleanup Operations Recorded",
            "Completed, failed, interrupted, and restored operations will appear here.",
            None,
        );
        return command;
    }

    let search_lower = state.quarantine_search_text.trim().to_ascii_lowercase();
    let rows: Vec<&CleanupRecord> = state
        .cleanup_history
        .iter()
        .filter(|r| {
            let op_ok = state
                .quarantine_op_filter
                .is_none_or(|op| r.operation_type == op);
            let st_ok = state
                .quarantine_status_filter
                .is_none_or(|st| r.status == st);
            let txt_ok = search_lower.is_empty()
                || r.original_path
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains(&search_lower)
                || r.error_message
                    .as_deref()
                    .is_some_and(|m| m.to_ascii_lowercase().contains(&search_lower))
                || r.recovery_note
                    .as_deref()
                    .is_some_and(|m| m.to_ascii_lowercase().contains(&search_lower));
            op_ok && st_ok && txt_ok
        })
        .collect();

    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            egui::ScrollArea::horizontal()
                .id_salt("history_table_hscroll")
                .show(ui, |ui| {
                    egui::Grid::new("cleanup_history_grid")
                        .num_columns(6)
                        .spacing([12.0, 4.0])
                        .striped(true)
                        .show(ui, |ui| {
                            for h in [
                                "Timestamp (UTC)",
                                "Operation",
                                "Status",
                                "Size",
                                "Original Path",
                                "Details / Recovery",
                            ] {
                                ui.label(
                                    egui::RichText::new(h)
                                        .small()
                                        .strong()
                                        .color(palette.muted_text),
                                );
                            }
                            ui.end_row();

                            for rec in rows {
                                let ts = rec
                                    .completed_at
                                    .unwrap_or(rec.created_at)
                                    .format("%Y-%m-%d %H:%M")
                                    .to_string();
                                ui.label(egui::RichText::new(ts).small().color(palette.muted_text));
                                let op_label = match rec.operation_type {
                                    CleanupOperationType::MoveToQuarantine => {
                                        "DiskPilot Quarantine"
                                    }
                                    CleanupOperationType::MoveToTrash => "OS Trash",
                                    CleanupOperationType::PermanentDelete => "Permanent Delete",
                                };
                                ui.label(egui::RichText::new(op_label).small());
                                let status_color = match rec.status {
                                    CleanupStatus::Completed | CleanupStatus::Restored => {
                                        palette.success
                                    }
                                    CleanupStatus::Failed => palette.error,
                                    CleanupStatus::Interrupted
                                    | CleanupStatus::RequiresAttention => palette.warning,
                                    _ => palette.muted_text,
                                };
                                ui.label(
                                    egui::RichText::new(rec.status.as_str())
                                        .small()
                                        .color(status_color),
                                );
                                ui.label(
                                    egui::RichText::new(ByteSize(rec.size_bytes).to_string())
                                        .small(),
                                );
                                ui.label(
                                    egui::RichText::new(rec.original_path.display().to_string())
                                        .small()
                                        .monospace(),
                                );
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
        });

    command
}
