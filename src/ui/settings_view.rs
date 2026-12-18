use eframe::egui;

use crate::config::ThemePreference;
use crate::core::events::AppCommand;
use crate::core::state::{AppState, SettingsTab};
use crate::ui::components::{card, primary_button, section_header};
use crate::ui::theme::Palette;

/// Render the redesigned split-pane Settings screen.
pub fn render_settings_view(
    ui: &mut egui::Ui,
    state: &mut AppState,
    new_pattern_buf: &mut String,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    ui.horizontal_top(|ui| {
        // Left category list
        egui::Frame::NONE
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, palette.card_border))
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(190.0);
                    ui.label(
                        egui::RichText::new("CATEGORIES")
                            .size(10.5)
                            .strong()
                            .color(palette.muted_text),
                    );
                    ui.add_space(6.0);
                    for tab in SettingsTab::ALL {
                        let selected = state.settings_tab == tab;
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(190.0, 30.0),
                            egui::Sense::click(),
                        );
                        if selected {
                            ui.painter().rect_filled(rect, 6.0, palette.bg_selected);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, 6.0, palette.bg_hover);
                        }
                        ui.painter().text(
                            egui::pos2(rect.left() + 10.0, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            tab.label(),
                            egui::FontId::proportional(13.5),
                            if selected {
                                palette.text_primary
                            } else {
                                palette.text_secondary
                            },
                        );
                        if resp.clicked() && !selected {
                            state.settings_tab = tab;
                        }
                    }
                });
            });

        ui.add_space(12.0);

        // Right settings content (fills remaining horizontal space)
        ui.vertical(|ui| {
            match state.settings_tab {
                SettingsTab::Appearance => {
                    card(ui, palette, |ui| {
                        section_header(
                            ui,
                            palette,
                            "Appearance",
                            Some("Choose how DiskPilot adapts to your desktop theme"),
                        );
                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new("Theme Mode")
                                .strong()
                                .color(palette.text_primary),
                        );
                        ui.label(
                            egui::RichText::new(
                                "Select Dark, Light, or follow your operating system preference.",
                            )
                            .small()
                            .color(palette.muted_text),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            for pref in ThemePreference::ALL {
                                if ui
                                    .radio_value(&mut state.config.theme, pref, pref.label())
                                    .changed()
                                {
                                    command = Some(AppCommand::SetTheme(pref));
                                }
                            }
                        });
                    });
                }
                SettingsTab::Scanning => {
                    card(ui, palette, |ui| {
                        section_header(
                            ui,
                            palette,
                            "Scanning & Exclusions",
                            Some("Control traversal safety and ignored patterns"),
                        );
                        ui.add_space(10.0);
                        ui.checkbox(
                            &mut state.config.exclusions.include_hidden,
                            "Include hidden files and directories during scans",
                        );
                        ui.checkbox(
                            &mut state.config.enable_file_logging,
                            "Write diagnostic logs to OS log directory (takes effect on restart)",
                        );
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "Symbolic link following: {} (disabled by default for filesystem safety)",
                                if state.config.exclusions.follow_symlinks {
                                    "Enabled"
                                } else {
                                    "Disabled"
                                }
                            ))
                            .small()
                            .color(palette.muted_text),
                        );

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new("Excluded Name Patterns").strong());
                        ui.label(
                            egui::RichText::new(
                                "Directories or files matching these names are skipped during scans.",
                            )
                            .small()
                            .color(palette.muted_text),
                        );
                        ui.add_space(6.0);

                        let mut remove_idx = None;
                        for (idx, pattern) in
                            state.config.exclusions.excluded_patterns.iter().enumerate()
                        {
                            ui.horizontal(|ui| {
                                ui.monospace(pattern);
                                if ui.small_button("Remove").clicked() {
                                    remove_idx = Some(idx);
                                }
                            });
                        }
                        if let Some(idx) = remove_idx {
                            state.config.exclusions.excluded_patterns.remove(idx);
                        }

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(new_pattern_buf)
                                    .desired_width(220.0)
                                    .hint_text("Add pattern (e.g. .DS_Store, *.tmp)"),
                            );
                            if ui.button("Add Pattern").clicked() {
                                let trimmed = new_pattern_buf.trim();
                                if !trimmed.is_empty()
                                    && !state
                                        .config
                                        .exclusions
                                        .excluded_patterns
                                        .iter()
                                        .any(|p| p == trimmed)
                                {
                                    state
                                        .config
                                        .exclusions
                                        .excluded_patterns
                                        .push(trimmed.to_owned());
                                    new_pattern_buf.clear();
                                }
                            }
                        });
                    });
                }
                SettingsTab::Analysis => {
                    card(ui, palette, |ui| {
                        section_header(
                            ui,
                            palette,
                            "Analysis & Discovery Thresholds",
                            Some("Default filters used by Discovery and Duplicate Finder"),
                        );
                        ui.add_space(10.0);
                        egui::Grid::new("settings_analysis_grid")
                            .num_columns(2)
                            .spacing([20.0, 10.0])
                            .show(ui, |ui| {
                                ui.label("Large file threshold (MiB):");
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.discovery_large_mb_input)
                                        .desired_width(100.0),
                                );
                                ui.end_row();

                                ui.label("Old file age threshold (days):");
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.discovery_old_days_input)
                                        .desired_width(100.0),
                                );
                                ui.end_row();

                                ui.label("Duplicate minimum size (KiB, 0 = 1 B):");
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.dup_min_size_kb_input)
                                        .desired_width(100.0),
                                );
                                ui.end_row();
                            });
                    });
                }
                SettingsTab::Storage => {
                    card(ui, palette, |ui| {
                        section_header(
                            ui,
                            palette,
                            "Storage, Database & Quarantine",
                            Some("Local persistence paths and approved quarantine directories"),
                        );
                        ui.add_space(10.0);
                        egui::Grid::new("settings_storage_grid")
                            .num_columns(2)
                            .spacing([18.0, 8.0])
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new("Config File").color(palette.muted_text));
                                ui.monospace(
                                    state
                                        .config_path
                                        .as_ref()
                                        .map(|p| p.display().to_string())
                                        .unwrap_or_else(|| "Unavailable".to_owned()),
                                );
                                ui.end_row();

                                ui.label(
                                    egui::RichText::new("SQLite Database").color(palette.muted_text),
                                );
                                ui.monospace(
                                    state
                                        .db_path
                                        .as_ref()
                                        .map(|p| {
                                            format!(
                                                "{} (schema v{})",
                                                p.display(),
                                                state.db_schema_version.unwrap_or(0)
                                            )
                                        })
                                        .unwrap_or_else(|| "Unavailable".to_owned()),
                                );
                                ui.end_row();

                                ui.label(egui::RichText::new("Log Directory").color(palette.muted_text));
                                ui.monospace(
                                    state
                                        .platform
                                        .paths
                                        .as_ref()
                                        .map(|p| p.log_dir.display().to_string())
                                        .unwrap_or_else(|| "Unavailable".to_owned()),
                                );
                                ui.end_row();
                            });

                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new("Approved Per-Volume Quarantine Locations").strong(),
                        );
                        ui.add_space(4.0);
                        for vol in &state.volumes {
                            let configured = state.quarantine_roots.get(&vol.mount_point);
                            ui.horizontal(|ui| {
                                ui.monospace(vol.mount_point.display().to_string());
                                if let Some(dir) = configured {
                                    ui.label(
                                        egui::RichText::new(dir.display().to_string())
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
                                if ui.small_button("Choose...").clicked() {
                                    command = Some(AppCommand::ApproveQuarantineFolder(
                                        vol.mount_point.clone(),
                                    ));
                                }
                            });
                        }
                    });
                }
                SettingsTab::Privacy => {
                    card(ui, palette, |ui| {
                        section_header(
                            ui,
                            palette,
                            "Privacy & Safety Guarantees",
                            Some("Offline-first desktop architecture"),
                        );
                        ui.add_space(10.0);
                        for (title, desc) in [
                            (
                                "100% Local Processing",
                                "All scanning, treemap aggregation, BLAKE3 hashing, and cleanup happen locally on your machine.",
                            ),
                            (
                                "Zero Telemetry & Zero Cloud Uploads",
                                "DiskPilot makes no external network requests and never transmits filenames, paths, or hashes.",
                            ),
                            (
                                "Safe Cleanup & Crash Recovery",
                                "No files are ever deleted automatically. Quarantine uses atomic same-volume moves with startup journal recovery.",
                            ),
                        ] {
                            ui.label(egui::RichText::new(title).strong());
                            ui.label(
                                egui::RichText::new(desc)
                                    .small()
                                    .color(palette.muted_text),
                            );
                            ui.add_space(8.0);
                        }
                    });
                }
            }

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if primary_button(ui, palette, "Save Settings").clicked() {
                    command = Some(AppCommand::SaveConfig);
                }
                if let Some(path) = &state.config_path {
                    ui.label(
                        egui::RichText::new(format!("Target: {}", path.display()))
                            .small()
                            .color(palette.muted_text),
                    );
                }
            });
        });
    });

    command
}
