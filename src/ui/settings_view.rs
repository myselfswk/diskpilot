use eframe::egui;

use crate::config::ThemePreference;
use crate::core::events::AppCommand;
use crate::core::state::{AppState, SettingsTab};
use crate::ui::components::primary_button;
use crate::ui::theme::Palette;

/// Render the desktop-native, responsive Settings workspace.
pub fn render_settings_view(
    ui: &mut egui::Ui,
    state: &mut AppState,
    new_pattern_buf: &mut String,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;
    let wide = ui.available_width() >= 640.0;

    if wide {
        ui.horizontal_top(|ui| {
            // Left category navigation pane
            egui::Frame::new()
                .fill(palette.card_bg)
                .stroke(egui::Stroke::new(1.0, palette.card_border))
                .corner_radius(4.0)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(176.0);
                        ui.label(
                            egui::RichText::new("PREFERENCES")
                                .size(10.5)
                                .strong()
                                .color(palette.muted_text),
                        );
                        ui.add_space(4.0);
                        for tab in SettingsTab::ALL {
                            let selected = state.settings_tab == tab;
                            if ui
                                .add_sized(
                                    [172.0, 26.0],
                                    egui::Button::selectable(
                                        selected,
                                        egui::RichText::new(tab.label()).small(),
                                    ),
                                )
                                .clicked()
                                && !selected
                            {
                                state.settings_tab = tab;
                            }
                        }
                    });
                });

            ui.add_space(10.0);

            ui.vertical(|ui| {
                if let Some(cmd) = render_settings_content(ui, state, new_pattern_buf, palette) {
                    command = Some(cmd);
                }
            });
        });
    } else {
        // Narrow viewport: compact horizontal category strip
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, palette.card_border))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for tab in SettingsTab::ALL {
                        let selected = state.settings_tab == tab;
                        if ui
                            .selectable_label(selected, egui::RichText::new(tab.label()).small())
                            .clicked()
                            && !selected
                        {
                            state.settings_tab = tab;
                        }
                    }
                });
            });
        ui.add_space(8.0);
        if let Some(cmd) = render_settings_content(ui, state, new_pattern_buf, palette) {
            command = Some(cmd);
        }
    }

    command
}

fn render_settings_content(
    ui: &mut egui::Ui,
    state: &mut AppState,
    new_pattern_buf: &mut String,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            match state.settings_tab {
                SettingsTab::Appearance => {
                    ui.label(egui::RichText::new("Appearance & Workspace").strong());
                    ui.label(
                        egui::RichText::new("Configure theme mode and default desktop panel visibility.")
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.add_space(8.0);

                    ui.label(egui::RichText::new("Theme Mode").small().strong());
                    ui.horizontal_wrapped(|ui| {
                        for pref in ThemePreference::ALL {
                            if ui
                                .radio_value(&mut state.config.theme, pref, pref.label())
                                .changed()
                            {
                                command = Some(AppCommand::SetTheme(pref));
                            }
                        }
                    });

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("Workspace Panels").small().strong());
                    ui.checkbox(
                        &mut state.config.workspace.show_nav_pane,
                        "Show left Navigation Pane",
                    );
                    ui.checkbox(
                        &mut state.config.workspace.show_inspector,
                        "Show right Details Inspector",
                    );
                    ui.checkbox(
                        &mut state.config.workspace.show_explorer_tree,
                        "Show File Explorer Folder Tree",
                    );
                }
                SettingsTab::Scanning => {
                    ui.label(egui::RichText::new("Scanning & Exclusions").strong());
                    ui.label(
                        egui::RichText::new("Control traversal safety, hidden files, and ignored patterns.")
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.add_space(8.0);

                    ui.checkbox(
                        &mut state.config.exclusions.include_hidden,
                        "Include hidden files and directories during scans",
                    );
                    ui.checkbox(
                        &mut state.config.enable_file_logging,
                        "Write diagnostic logs to OS log directory (takes effect on restart)",
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Symbolic link following: {} (disabled by default to avoid loops and external targets)",
                            if state.config.exclusions.follow_symlinks {
                                "Enabled"
                            } else {
                                "Disabled"
                            }
                        ))
                        .small()
                        .color(palette.muted_text),
                    );

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("Excluded Name Patterns").small().strong());
                    let mut remove_idx = None;
                    for (idx, pattern) in state
                        .config
                        .exclusions
                        .excluded_patterns
                        .iter()
                        .enumerate()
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

                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(new_pattern_buf)
                                .desired_width(190.0)
                                .hint_text("Add pattern (e.g. .DS_Store, *.tmp)"),
                        );
                        if ui.small_button("Add Pattern").clicked() {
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
                }
                SettingsTab::Analysis => {
                    ui.label(egui::RichText::new("Analysis & Duplicate Thresholds").strong());
                    ui.label(
                        egui::RichText::new("Validated thresholds used by File Discovery and BLAKE3 Duplicate Finder.")
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.add_space(8.0);

                    egui::Grid::new("settings_analysis_grid")
                        .num_columns(2)
                        .spacing([16.0, 8.0])
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("Large file threshold (MiB):").small());
                            ui.add(
                                egui::TextEdit::singleline(&mut state.discovery_large_mb_input)
                                    .desired_width(90.0),
                            );
                            ui.end_row();

                            ui.label(egui::RichText::new("Old file age threshold (days):").small());
                            ui.add(
                                egui::TextEdit::singleline(&mut state.discovery_old_days_input)
                                    .desired_width(90.0),
                            );
                            ui.end_row();

                            ui.label(
                                egui::RichText::new("Duplicate minimum size (KiB, 0 = 1 B):").small(),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut state.dup_min_size_kb_input)
                                    .desired_width(90.0),
                            );
                            ui.end_row();
                        });
                }
                SettingsTab::Storage => {
                    ui.label(egui::RichText::new("Storage, Database & Quarantine").strong());
                    ui.label(
                        egui::RichText::new("Local persistence locations and per-volume quarantine directories.")
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.add_space(8.0);

                    egui::Grid::new("settings_storage_grid")
                        .num_columns(3)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            let cfg_str = state
                                .config_path
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(|| "Unavailable".to_owned());
                            ui.label(egui::RichText::new("Config File").small().color(palette.muted_text));
                            ui.label(egui::RichText::new(&cfg_str).small().monospace());
                            if ui.small_button("Copy").clicked() {
                                ui.ctx().copy_text(cfg_str);
                            }
                            ui.end_row();

                            let db_str = state
                                .db_path
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(|| "Unavailable".to_owned());
                            ui.label(
                                egui::RichText::new(format!(
                                    "SQLite DB (v{})",
                                    state.db_schema_version.unwrap_or(0)
                                ))
                                .small()
                                .color(palette.muted_text),
                            );
                            ui.label(egui::RichText::new(&db_str).small().monospace());
                            if ui.small_button("Copy").clicked() {
                                ui.ctx().copy_text(db_str);
                            }
                            ui.end_row();

                            let log_str = state
                                .platform
                                .paths
                                .as_ref()
                                .map(|p| p.log_dir.display().to_string())
                                .unwrap_or_else(|| "Unavailable".to_owned());
                            ui.label(egui::RichText::new("Log Directory").small().color(palette.muted_text));
                            ui.label(egui::RichText::new(&log_str).small().monospace());
                            if ui.small_button("Copy").clicked() {
                                ui.ctx().copy_text(log_str);
                            }
                            ui.end_row();
                        });

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Approved Per-Volume Quarantine Locations")
                            .small()
                            .strong(),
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
                }
                SettingsTab::Privacy => {
                    ui.label(egui::RichText::new("About, Diagnostics & Privacy").strong());
                    ui.label(
                        egui::RichText::new(format!(
                            "DiskPilot v{} • {} ({})",
                            env!("CARGO_PKG_VERSION"),
                            state.platform.kind.display_name(),
                            state.platform.arch
                        ))
                        .small()
                        .color(palette.muted_text),
                    );
                    ui.add_space(8.0);
                    for (title, desc) in [
                        (
                            "100% Local & Offline Processing",
                            "All scanning, treemap aggregation, BLAKE3 hashing, and cleanup happen locally. Zero telemetry, zero accounts, zero network requests.",
                        ),
                        (
                            "Safe Cleanup & Crash Recovery",
                            "No files are ever deleted automatically. Explicit preview and confirmation are always required. Quarantine uses atomic same-volume moves with startup journal recovery.",
                        ),
                        (
                            "Local Documentation",
                            "Architecture and security documentation are bundled locally in README.md, SECURITY.md, and docs/ARCHITECTURE.md.",
                        ),
                    ] {
                        ui.label(egui::RichText::new(title).small().strong());
                        ui.label(
                            egui::RichText::new(desc)
                                .small()
                                .color(palette.muted_text),
                        );
                        ui.add_space(6.0);
                    }
                }
            }
        });

    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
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

    command
}
