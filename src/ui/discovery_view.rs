use bytesize::ByteSize;
use eframe::egui;

use crate::core::events::AppCommand;
use crate::core::state::{AppState, DiscoveryTab};
use crate::discovery::AGE_PRESETS_DAYS;
use crate::ui::theme::Palette;

/// Render the Phase 4 File Discovery views (Large, Old, Temporary, Empty Dirs, Broken Links).
pub fn render_file_discovery(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    render_card(ui, palette, palette.accent, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Scan & Threshold Controls").strong());
            if state.active_analysis.is_some() {
                ui.spinner();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(scan_id) = state.selected_scan_id
                    && ui
                        .add_enabled(
                            state.active_analysis.is_none(),
                            egui::Button::new("Refresh Discovery"),
                        )
                        .clicked()
                {
                    command = Some(AppCommand::RunDiscovery(scan_id));
                }
            });
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Large >= (MiB):");
            ui.add(
                egui::TextEdit::singleline(&mut state.discovery_large_mb_input).desired_width(60.0),
            );

            ui.label("Old >= (days):");
            ui.add(
                egui::TextEdit::singleline(&mut state.discovery_old_days_input).desired_width(50.0),
            );
            for preset in AGE_PRESETS_DAYS {
                if ui.small_button(format!("{preset}d")).clicked() {
                    state.discovery_old_days_input = preset.to_string();
                    if let Some(scan_id) = state.selected_scan_id {
                        command = Some(AppCommand::RunDiscovery(scan_id));
                    }
                }
            }

            ui.label("Ext:");
            ui.add(
                egui::TextEdit::singleline(&mut state.discovery_ext_filter)
                    .desired_width(70.0)
                    .hint_text("e.g. log"),
            );
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for tab in DiscoveryTab::ALL {
                let selected = state.discovery_tab == tab;
                if ui.selectable_label(selected, tab.label()).clicked() && !selected {
                    command = Some(AppCommand::SetDiscoveryTab(tab));
                }
            }
        });
    });

    ui.add_space(10.0);

    let Some(report) = &state.discovery_report else {
        render_card(ui, palette, palette.card_border, |ui| {
            ui.label(
                egui::RichText::new(
                    "No discovery results loaded yet. Select a scan and click 'Refresh Discovery'.",
                )
                .color(palette.muted_text),
            );
        });
        return command;
    };

    render_card(ui, palette, palette.card_border, |ui| {
        match state.discovery_tab {
            DiscoveryTab::LargeFiles => {
                ui.label(
                    egui::RichText::new(format!("Large Files ({})", report.large_files.len()))
                        .strong(),
                );
                ui.add_space(6.0);
                if report.large_files.is_empty() {
                    ui.label(
                        egui::RichText::new("No files exceed the configured size threshold.")
                            .color(palette.muted_text),
                    );
                } else {
                    egui::Grid::new("large_files_grid")
                        .num_columns(4)
                        .spacing([12.0, 4.0])
                        .striped(true)
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("Size").small().strong());
                            ui.label(egui::RichText::new("Name").small().strong());
                            ui.label(egui::RichText::new("Path").small().strong());
                            ui.label(egui::RichText::new("Review").small().strong());
                            ui.end_row();
                            for f in &report.large_files {
                                ui.label(ByteSize(f.size_bytes).to_string());
                                ui.label(&f.file_name);
                                ui.monospace(f.path.display().to_string());
                                let queued = state.cleanup_selected_paths.contains(&f.path);
                                if ui
                                    .small_button(if queued { "Queued" } else { "Select" })
                                    .clicked()
                                {
                                    command =
                                        Some(AppCommand::ToggleCleanupSelection(f.path.clone()));
                                }
                                ui.end_row();
                            }
                        });
                }
            }
            DiscoveryTab::OldFiles => {
                ui.label(
                    egui::RichText::new(format!(
                        "Old Files ({}) — Basis: UTC modified_at",
                        report.old_files.findings.len()
                    ))
                    .strong(),
                );
                if report.old_files.missing_timestamp_count > 0 {
                    ui.label(
                    egui::RichText::new(format!(
                        "{} file(s) with missing modification timestamps were excluded (never assumed old).",
                        report.old_files.missing_timestamp_count
                    ))
                    .small()
                    .color(palette.muted_text),
                );
                }
                ui.add_space(6.0);
                if report.old_files.findings.is_empty() {
                    ui.label(
                        egui::RichText::new("No files exceed the configured age threshold.")
                            .color(palette.muted_text),
                    );
                } else {
                    egui::Grid::new("old_files_grid")
                        .num_columns(5)
                        .spacing([12.0, 4.0])
                        .striped(true)
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("Age (Days)").small().strong());
                            ui.label(egui::RichText::new("Modified (UTC)").small().strong());
                            ui.label(egui::RichText::new("Size").small().strong());
                            ui.label(egui::RichText::new("Path").small().strong());
                            ui.label(egui::RichText::new("Review").small().strong());
                            ui.end_row();
                            for item in &report.old_files.findings {
                                ui.label(format!("{}d", item.age_days));
                                ui.label(item.modified_at.format("%Y-%m-%d").to_string());
                                ui.label(ByteSize(item.entry.size_bytes).to_string());
                                ui.monospace(item.entry.path.display().to_string());
                                let queued =
                                    state.cleanup_selected_paths.contains(&item.entry.path);
                                if ui
                                    .small_button(if queued { "Queued" } else { "Select" })
                                    .clicked()
                                {
                                    command = Some(AppCommand::ToggleCleanupSelection(
                                        item.entry.path.clone(),
                                    ));
                                }
                                ui.end_row();
                            }
                        });
                }
            }
            DiscoveryTab::TemporaryFiles => {
                ui.label(
                    egui::RichText::new(format!(
                        "Temporary Files ({}) — Informational Only",
                        report.temporary_files.len()
                    ))
                    .strong(),
                );
                ui.add_space(6.0);
                if report.temporary_files.is_empty() {
                    ui.label(
                        egui::RichText::new("No temporary files classified in this scan.")
                            .color(palette.muted_text),
                    );
                } else {
                    egui::Grid::new("temp_files_grid")
                        .num_columns(5)
                        .spacing([12.0, 4.0])
                        .striped(true)
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("Confidence").small().strong());
                            ui.label(egui::RichText::new("Size").small().strong());
                            ui.label(egui::RichText::new("Reason").small().strong());
                            ui.label(egui::RichText::new("Path").small().strong());
                            ui.label(egui::RichText::new("Review").small().strong());
                            ui.end_row();
                            for item in &report.temporary_files {
                                ui.label(item.confidence.label());
                                ui.label(ByteSize(item.entry.size_bytes).to_string());
                                ui.label(&item.reason);
                                ui.monospace(item.entry.path.display().to_string());
                                let queued =
                                    state.cleanup_selected_paths.contains(&item.entry.path);
                                if ui
                                    .small_button(if queued { "Queued" } else { "Select" })
                                    .clicked()
                                {
                                    command = Some(AppCommand::ToggleCleanupSelection(
                                        item.entry.path.clone(),
                                    ));
                                }
                                ui.end_row();
                            }
                        });
                }
            }
            DiscoveryTab::EmptyDirectories => {
                ui.label(
                    egui::RichText::new(format!(
                        "Empty Directories ({})",
                        report.empty_directories.len()
                    ))
                    .strong(),
                );
                ui.add_space(6.0);
                if report.empty_directories.is_empty() {
                    ui.label(
                        egui::RichText::new("No empty directories detected.")
                            .color(palette.muted_text),
                    );
                } else {
                    egui::Grid::new("empty_dirs_grid")
                        .num_columns(3)
                        .spacing([12.0, 4.0])
                        .striped(true)
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("Completeness").small().strong());
                            ui.label(egui::RichText::new("Note").small().strong());
                            ui.label(egui::RichText::new("Path").small().strong());
                            ui.end_row();
                            for item in &report.empty_directories {
                                ui.label(if item.scan_complete {
                                    "Verified"
                                } else {
                                    "Incomplete"
                                });
                                ui.label(&item.note);
                                ui.monospace(item.path.display().to_string());
                                ui.end_row();
                            }
                        });
                }
            }
            DiscoveryTab::BrokenLinks => {
                ui.label(
                    egui::RichText::new(format!(
                        "Broken Symbolic Links ({})",
                        report.broken_links.len()
                    ))
                    .strong(),
                );
                ui.add_space(6.0);
                if report.broken_links.is_empty() {
                    ui.label(
                        egui::RichText::new("No broken symbolic links detected.")
                            .color(palette.muted_text),
                    );
                } else {
                    egui::Grid::new("broken_links_grid")
                        .num_columns(3)
                        .spacing([12.0, 4.0])
                        .striped(true)
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("Status").small().strong());
                            ui.label(egui::RichText::new("Target").small().strong());
                            ui.label(egui::RichText::new("Link Path").small().strong());
                            ui.end_row();
                            for item in &report.broken_links {
                                ui.label(item.status.label());
                                let target = item
                                    .target_path
                                    .as_ref()
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_else(|| "Unavailable".to_owned());
                                ui.monospace(target);
                                ui.monospace(item.link_path.display().to_string());
                                ui.end_row();
                            }
                        });
                }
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
