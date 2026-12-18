use bytesize::ByteSize;
use eframe::egui;

use crate::config::ThemePreference;
use crate::core::events::{AppCommand, StatusLevel};
use crate::core::state::{AppState, NavSection};
use crate::domain::SUBSYSTEM_STATUS;
use crate::domain::scan::ScanStatus;
use crate::ui::theme::Palette;

/// Render the active page inside the main content area.
pub fn render_main_content(
    ui: &mut egui::Ui,
    state: &mut AppState,
    new_pattern_buf: &mut String,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    ui.heading(state.active_section.label());
    ui.label(egui::RichText::new(state.active_section.subtitle()).color(palette.muted_text));
    ui.add_space(10.0);
    ui.separator();
    ui.add_space(10.0);

    // Explicit config load error banner (never silent-overwrites corrupt config)
    if let Some(err_msg) = &state.config_load_error {
        render_card(ui, palette, palette.error, |ui| {
            ui.label(
                egui::RichText::new("Configuration Load Failed")
                    .strong()
                    .color(palette.error),
            );
            ui.label(err_msg);
            ui.label(
                egui::RichText::new(
                    "Your existing configuration file was preserved untouched. \
                     You can back it up and reset to safe defaults below.",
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

    // Explicit database initialization error banner (never silently replaces a corrupt DB)
    if let Some(err_msg) = &state.db_init_error {
        render_card(ui, palette, palette.error, |ui| {
            ui.label(
                egui::RichText::new("Local Database Initialization Failed")
                    .strong()
                    .color(palette.error),
            );
            ui.label(err_msg);
            ui.label(
                egui::RichText::new(
                    "Any existing database file was preserved untouched. \
                     Persistence features are unavailable until the issue is resolved.",
                )
                .small()
                .color(palette.muted_text),
            );
        });
        ui.add_space(10.0);
    }

    // Transient status feedback banner
    if let Some(banner) = &state.status_banner {
        let accent = match banner.level {
            StatusLevel::Info => palette.accent,
            StatusLevel::Success => palette.success,
            StatusLevel::Warning => palette.warning,
            StatusLevel::Error => palette.error,
        };
        render_card(ui, palette, accent, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&banner.message).color(accent));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Dismiss").clicked() {
                        command = Some(AppCommand::DismissStatus);
                    }
                });
            });
        });
        ui.add_space(10.0);
    }

    egui::ScrollArea::vertical().show(ui, |ui| match state.active_section {
        NavSection::Overview => render_overview(ui, state, palette),
        NavSection::DiskAnalyzer => {
            if let Some(cmd) = render_disk_analyzer(ui, state, palette) {
                command = Some(cmd);
            }
        }
        NavSection::DuplicateFinder => render_planned_page(
            ui,
            palette,
            "Duplicate Finder",
            "Phase 4",
            "Exact duplicate detection using size pre-filtering and parallel BLAKE3 hashing will appear here.",
        ),
        NavSection::CleanupCenter => render_planned_page(
            ui,
            palette,
            "Cleanup Center",
            "Phase 5",
            "Dry-run cleanup previews, OS trash integration, recoverable quarantine, and file restoration will appear here.",
        ),
        NavSection::Settings => {
            if let Some(cmd) = render_settings(ui, state, new_pattern_buf, palette) {
                command = Some(cmd);
            }
        }
    });

    command
}

fn render_overview(ui: &mut egui::Ui, state: &AppState, palette: &Palette) {
    render_card(ui, palette, palette.accent, |ui| {
        ui.label(egui::RichText::new("Environment & Privacy Status").strong());
        ui.add_space(4.0);
        egui::Grid::new("overview_env_grid")
            .num_columns(2)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                ui.label(egui::RichText::new("Platform").color(palette.muted_text));
                ui.label(format!(
                    "{} ({})",
                    state.platform.kind.display_name(),
                    state.platform.arch
                ));
                ui.end_row();

                ui.label(egui::RichText::new("Mode").color(palette.muted_text));
                ui.label("Local-first, offline-first (no telemetry, no network calls)");
                ui.end_row();

                ui.label(egui::RichText::new("Active Theme").color(palette.muted_text));
                ui.label(state.config.theme.label());
                ui.end_row();

                ui.label(egui::RichText::new("Config File").color(palette.muted_text));
                let cfg_label = state
                    .config_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "Unavailable".to_owned());
                ui.label(cfg_label);
                ui.end_row();

                ui.label(egui::RichText::new("Local Database").color(palette.muted_text));
                let db_label = match (&state.db, state.db_schema_version, &state.db_path) {
                    (Some(_), Some(ver), Some(path)) => {
                        format!("Ready (schema v{ver}) at {}", path.display())
                    }
                    (Some(_), None, Some(path)) => format!("Ready at {}", path.display()),
                    _ => "Unavailable (see diagnostic banner)".to_owned(),
                };
                ui.label(db_label);
                ui.end_row();
            });
    });

    ui.add_space(12.0);
    ui.label(egui::RichText::new("Subsystem Readiness").strong());
    ui.add_space(6.0);

    for module in SUBSYSTEM_STATUS {
        let border = if module.ready {
            palette.success
        } else {
            palette.card_border
        };
        render_card(ui, palette, border, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(module.name).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (badge, color) = if module.ready {
                        ("Ready", palette.success)
                    } else {
                        (module.phase, palette.muted_text)
                    };
                    ui.label(egui::RichText::new(badge).small().color(color));
                });
            });
            ui.label(
                egui::RichText::new(module.summary)
                    .small()
                    .color(palette.muted_text),
            );
        });
        ui.add_space(6.0);
    }
}

fn render_disk_analyzer(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;
    let is_scanning = state.active_scan.is_some();

    // Mounted Volumes card
    render_card(ui, palette, palette.card_border, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Mounted Storage Volumes").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Refresh Volumes").clicked() {
                    command = Some(AppCommand::RefreshVolumes);
                }
            });
        });
        ui.add_space(6.0);

        if state.volumes.is_empty() {
            ui.label(
                egui::RichText::new("No mounted volumes reported by the OS.")
                    .color(palette.muted_text),
            );
        } else {
            egui::Grid::new("volumes_grid")
                .num_columns(5)
                .spacing([14.0, 6.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("Mount Point").small().strong());
                    ui.label(egui::RichText::new("Name").small().strong());
                    ui.label(egui::RichText::new("Filesystem").small().strong());
                    ui.label(egui::RichText::new("Free / Total").small().strong());
                    ui.label(egui::RichText::new("Action").small().strong());
                    ui.end_row();

                    for vol in &state.volumes {
                        ui.monospace(vol.mount_point.display().to_string());
                        ui.label(vol.display_name.as_deref().unwrap_or("—"));
                        ui.label(vol.filesystem_type.as_deref().unwrap_or("—"));

                        let cap_text = match (vol.available_bytes, vol.total_bytes) {
                            (Some(avail), Some(total)) => {
                                format!("{} / {}", ByteSize(avail), ByteSize(total))
                            }
                            _ => "Unavailable".to_owned(),
                        };
                        ui.label(cap_text);

                        let is_selected =
                            state.selected_scan_root.as_ref() == Some(&vol.mount_point);
                        if ui
                            .add_enabled(
                                !is_scanning,
                                egui::Button::new(if is_selected { "Selected" } else { "Select" }),
                            )
                            .clicked()
                        {
                            command = Some(AppCommand::SetScanRoot(vol.mount_point.clone()));
                        }
                        ui.end_row();
                    }
                });
        }
    });

    ui.add_space(10.0);

    // Scan Target & Controls card
    render_card(ui, palette, palette.accent, |ui| {
        ui.label(egui::RichText::new("Scan Scope & Controls").strong());
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Selected root:").color(palette.muted_text));
            let root_text = state
                .selected_scan_root
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "None selected".to_owned());
            ui.monospace(root_text);
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!is_scanning, egui::Button::new("Choose Folder..."))
                .clicked()
            {
                command = Some(AppCommand::BrowseScanRoot);
            }

            ui.label("Max depth (optional):");
            ui.add_enabled(
                !is_scanning,
                egui::TextEdit::singleline(&mut state.max_scan_depth_input)
                    .desired_width(60.0)
                    .hint_text("All"),
            );

            if is_scanning {
                if ui.button("Cancel Scan").clicked() {
                    command = Some(AppCommand::CancelScan);
                }
            } else if ui
                .add_enabled(
                    state.selected_scan_root.is_some(),
                    egui::Button::new("Start Scan"),
                )
                .clicked()
            {
                command = Some(AppCommand::StartScan);
            }
        });

        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(format!(
                "Read-only scan • Follow symlinks: {} • Include hidden: {}",
                if state.settings.follow_symlinks {
                    "Yes"
                } else {
                    "No"
                },
                if state.settings.include_hidden {
                    "Yes"
                } else {
                    "No"
                }
            ))
            .small()
            .color(palette.muted_text),
        );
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

        render_card(ui, palette, border, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("Scan Progress — {}", progress.status))
                        .strong()
                        .color(border),
                );
                if matches!(progress.status, ScanStatus::Pending | ScanStatus::Running) {
                    ui.spinner();
                }
            });
            ui.add_space(6.0);

            egui::Grid::new("scan_progress_grid")
                .num_columns(2)
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("Files Processed").color(palette.muted_text));
                    ui.label(progress.files_processed.to_string());
                    ui.end_row();

                    ui.label(
                        egui::RichText::new("Directories Processed").color(palette.muted_text),
                    );
                    ui.label(progress.directories_processed.to_string());
                    ui.end_row();

                    ui.label(egui::RichText::new("Bytes Discovered").color(palette.muted_text));
                    ui.label(ByteSize(progress.total_bytes).to_string());
                    ui.end_row();

                    ui.label(egui::RichText::new("Elapsed").color(palette.muted_text));
                    ui.label(format!("{:.1}s", progress.elapsed.as_secs_f64()));
                    ui.end_row();

                    ui.label(egui::RichText::new("Recoverable Errors").color(palette.muted_text));
                    ui.label(progress.errors_encountered.to_string());
                    ui.end_row();

                    if let Some(dir) = &progress.current_directory {
                        ui.label(
                            egui::RichText::new("Current Directory").color(palette.muted_text),
                        );
                        ui.monospace(dir.display().to_string());
                        ui.end_row();
                    }
                });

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

    // Recent Scans from SQLite
    render_card(ui, palette, palette.card_border, |ui| {
        ui.label(egui::RichText::new("Recent Scan Sessions (SQLite)").strong());
        ui.add_space(6.0);
        if state.recent_scans.is_empty() {
            ui.label(
                egui::RichText::new(
                    "No scan sessions recorded yet. Select a folder and click Start Scan.",
                )
                .color(palette.muted_text),
            );
        } else {
            egui::Grid::new("recent_scans_grid")
                .num_columns(5)
                .spacing([14.0, 6.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("Root").small().strong());
                    ui.label(egui::RichText::new("Status").small().strong());
                    ui.label(egui::RichText::new("Files").small().strong());
                    ui.label(egui::RichText::new("Dirs").small().strong());
                    ui.label(egui::RichText::new("Bytes").small().strong());
                    ui.end_row();

                    for scan in &state.recent_scans {
                        ui.monospace(scan.root_path.display().to_string());
                        ui.label(scan.status.as_str());
                        ui.label(scan.files_processed.to_string());
                        ui.label(scan.directories_processed.to_string());
                        ui.label(ByteSize(scan.total_bytes).to_string());
                        ui.end_row();
                    }
                });
        }
    });

    command
}

fn render_planned_page(
    ui: &mut egui::Ui,
    palette: &Palette,
    title: &str,
    phase: &str,
    description: &str,
) {
    render_card(ui, palette, palette.card_border, |ui| {
        ui.label(
            egui::RichText::new(format!("{title} — Not Implemented Yet ({phase})"))
                .strong()
                .color(palette.warning),
        );
        ui.add_space(6.0);
        ui.label(description);
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(
                "DiskPilot does not display fabricated statistics or simulated scan results.",
            )
            .small()
            .color(palette.muted_text),
        );
    });
}

fn render_settings(
    ui: &mut egui::Ui,
    state: &mut AppState,
    new_pattern_buf: &mut String,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    render_card(ui, palette, palette.card_border, |ui| {
        ui.label(egui::RichText::new("Appearance").strong());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Theme preference:");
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

    ui.add_space(10.0);

    render_card(ui, palette, palette.card_border, |ui| {
        ui.label(egui::RichText::new("Scan Safety & Exclusions").strong());
        ui.add_space(6.0);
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
                "Follow symbolic links: {} (disabled by default for filesystem safety)",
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
        ui.label("Excluded name patterns:");
        let mut remove_idx = None;
        for (idx, pattern) in state.config.exclusions.excluded_patterns.iter().enumerate() {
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
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(new_pattern_buf)
                    .hint_text("Add pattern (e.g. .DS_Store)"),
            );
            if ui.button("Add").clicked() {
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

    ui.add_space(10.0);

    ui.horizontal(|ui| {
        if ui.button("Save Settings").clicked() {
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

fn render_card(
    ui: &mut egui::Ui,
    palette: &Palette,
    border_color: egui::Color32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::NONE
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, border_color))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::same(12))
        .show(ui, add_contents);
}
