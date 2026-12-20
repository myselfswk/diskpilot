use bytesize::ByteSize;
use eframe::egui;

use crate::config::ThemePreference;
use crate::core::events::AppCommand;
use crate::core::state::{AppState, NavSection};
use crate::ui::theme::Palette;

/// Platform-aware modifier shortcut label (`Cmd+...` on macOS, `Ctrl+...` on Windows/Linux).
pub fn shortcut_label(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("Cmd+{key}")
    } else {
        format!("Ctrl+{key}")
    }
}

/// A single actionable entry in the Command Palette.
#[derive(Debug, Clone)]
pub struct PaletteCommand {
    pub label: String,
    pub shortcut: String,
    pub category: &'static str,
    pub command: AppCommand,
}

/// Build the list of currently available real commands for the Command Palette.
pub fn available_palette_commands(state: &AppState) -> Vec<PaletteCommand> {
    let mut cmds = Vec::new();

    for (idx, &section) in NavSection::ALL.iter().enumerate() {
        let shortcut = if idx < 9 {
            shortcut_label(&(idx + 1).to_string())
        } else {
            String::new()
        };
        cmds.push(PaletteCommand {
            label: format!("Go to {}", section.label()),
            shortcut,
            category: "Navigation",
            command: AppCommand::Navigate(section),
        });
    }

    cmds.push(PaletteCommand {
        label: "Open Folder for Scan...".to_owned(),
        shortcut: shortcut_label("O"),
        category: "File",
        command: AppCommand::BrowseScanRoot,
    });
    if state.active_scan.is_some() {
        cmds.push(PaletteCommand {
            label: "Cancel Active Scan".to_owned(),
            shortcut: "Esc".to_owned(),
            category: "Scan",
            command: AppCommand::CancelScan,
        });
    } else if state.selected_scan_root.is_some() {
        cmds.push(PaletteCommand {
            label: "Start Scan".to_owned(),
            shortcut: String::new(),
            category: "Scan",
            command: AppCommand::StartScan,
        });
    }

    if let Some(scan_id) = state.selected_scan_id {
        cmds.push(PaletteCommand {
            label: "Re-analyze Selected Scan".to_owned(),
            shortcut: String::new(),
            category: "Scan",
            command: AppCommand::RunAnalysis(scan_id),
        });
        if state.active_duplicate_scan.is_none() {
            cmds.push(PaletteCommand {
                label: "Find Duplicates in Selected Scan".to_owned(),
                shortcut: String::new(),
                category: "Tools",
                command: AppCommand::StartDuplicateDetection(scan_id),
            });
        }
    }

    cmds.push(PaletteCommand {
        label: "Refresh Volumes".to_owned(),
        shortcut: "F5".to_owned(),
        category: "System",
        command: AppCommand::RefreshVolumes,
    });
    cmds.push(PaletteCommand {
        label: "Toggle Navigation Pane".to_owned(),
        shortcut: shortcut_label("B"),
        category: "View",
        command: AppCommand::ToggleNavPane,
    });
    cmds.push(PaletteCommand {
        label: "Toggle Details Inspector".to_owned(),
        shortcut: String::new(),
        category: "View",
        command: AppCommand::ToggleInspector,
    });
    cmds.push(PaletteCommand {
        label: "Toggle Explorer Folder Tree".to_owned(),
        shortcut: String::new(),
        category: "View",
        command: AppCommand::ExplorerToggleTree,
    });

    for pref in ThemePreference::ALL {
        cmds.push(PaletteCommand {
            label: format!("Theme: {}", pref.label()),
            shortcut: if pref == ThemePreference::System {
                shortcut_label("T")
            } else {
                String::new()
            },
            category: "Appearance",
            command: AppCommand::SetTheme(pref),
        });
    }

    cmds.push(PaletteCommand {
        label: "Keyboard Shortcuts".to_owned(),
        shortcut: String::new(),
        category: "Help",
        command: AppCommand::ShowShortcutsDialog(true),
    });
    cmds.push(PaletteCommand {
        label: "About DiskPilot".to_owned(),
        shortcut: String::new(),
        category: "Help",
        command: AppCommand::ShowAboutDialog(true),
    });

    cmds
}

/// Filter `PaletteCommand` items case-insensitively by `query`.
pub fn filter_palette_commands<'a>(
    commands: &'a [PaletteCommand],
    query: &str,
) -> Vec<&'a PaletteCommand> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return commands.iter().collect();
    }
    commands
        .iter()
        .filter(|c| {
            c.label.to_ascii_lowercase().contains(&q)
                || c.category.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

/// Render the top desktop menu bar (`File | View | Scan | Tools | Help`).
pub fn render_menu_bar(ui: &mut egui::Ui, state: &AppState) -> Option<AppCommand> {
    let mut cmd = None;

    egui::MenuBar::new().ui(ui, |ui| {
        ui.menu_button("File", |ui| {
            if ui.button("Open Folder...  (Ctrl+O)").clicked() {
                cmd = Some(AppCommand::BrowseScanRoot);
                ui.close();
            }
            if ui
                .add_enabled(
                    state.active_scan.is_none() && state.selected_scan_root.is_some(),
                    egui::Button::new("Start Scan"),
                )
                .clicked()
            {
                cmd = Some(AppCommand::StartScan);
                ui.close();
            }
            if ui.button("Refresh Volumes  (F5)").clicked() {
                cmd = Some(AppCommand::RefreshVolumes);
                ui.close();
            }
            ui.separator();
            if ui.button("Exit").clicked() {
                cmd = Some(AppCommand::ExitApp);
                ui.close();
            }
        });

        ui.menu_button("View", |ui| {
            for (idx, &section) in NavSection::ALL.iter().enumerate() {
                let selected = state.active_section == section;
                if ui
                    .selectable_label(selected, format!("{}  (Ctrl+{})", section.label(), idx + 1))
                    .clicked()
                {
                    cmd = Some(AppCommand::Navigate(section));
                    ui.close();
                }
            }
            ui.separator();
            if ui
                .checkbox(
                    &mut state.config.workspace.show_nav_pane.clone(),
                    "Navigation Pane  (Ctrl+B)",
                )
                .clicked()
            {
                cmd = Some(AppCommand::ToggleNavPane);
                ui.close();
            }
            if ui
                .checkbox(
                    &mut state.config.workspace.show_inspector.clone(),
                    "Details Inspector",
                )
                .clicked()
            {
                cmd = Some(AppCommand::ToggleInspector);
                ui.close();
            }
            ui.separator();
            ui.menu_button("Theme  (Ctrl+T)", |ui| {
                for pref in ThemePreference::ALL {
                    if ui
                        .selectable_label(state.config.theme == pref, pref.label())
                        .clicked()
                    {
                        cmd = Some(AppCommand::SetTheme(pref));
                        ui.close();
                    }
                }
            });
        });

        ui.menu_button("Scan", |ui| {
            if ui
                .add_enabled(
                    state.active_scan.is_none() && state.selected_scan_root.is_some(),
                    egui::Button::new("Start Scan"),
                )
                .clicked()
            {
                cmd = Some(AppCommand::StartScan);
                ui.close();
            }
            if ui
                .add_enabled(
                    state.active_scan.is_some(),
                    egui::Button::new("Cancel Scan  (Esc)"),
                )
                .clicked()
            {
                cmd = Some(AppCommand::CancelScan);
                ui.close();
            }
            ui.separator();
            if let Some(scan_id) = state.selected_scan_id
                && ui.button("Re-analyze Selected Scan").clicked()
            {
                cmd = Some(AppCommand::RunAnalysis(scan_id));
                ui.close();
            }
        });

        ui.menu_button("Tools", |ui| {
            if ui.button("Find Duplicates").clicked() {
                cmd = Some(AppCommand::Navigate(NavSection::DuplicateFinder));
                ui.close();
            }
            if ui.button("File Discovery").clicked() {
                cmd = Some(AppCommand::Navigate(NavSection::FileDiscovery));
                ui.close();
            }
            if ui.button("Cleanup Center").clicked() {
                cmd = Some(AppCommand::Navigate(NavSection::CleanupCenter));
                ui.close();
            }
            if ui.button("Quarantine & History").clicked() {
                cmd = Some(AppCommand::Navigate(NavSection::QuarantineHistory));
                ui.close();
            }
            ui.separator();
            if ui.button("Command Palette...  (Ctrl+K)").clicked() {
                cmd = Some(AppCommand::ToggleCommandPalette);
                ui.close();
            }
        });

        ui.menu_button("Help", |ui| {
            if ui.button("Keyboard Shortcuts").clicked() {
                cmd = Some(AppCommand::ShowShortcutsDialog(true));
                ui.close();
            }
            if ui.button("About DiskPilot").clicked() {
                cmd = Some(AppCommand::ShowAboutDialog(true));
                ui.close();
            }
        });
    });

    cmd
}

/// Render the contextual toolbar underneath the menu bar.
///
/// Adapts to available logical width: on compact windows (`< 720` logical px),
/// lower-priority controls move into a `More` overflow menu so nothing clips.
pub fn render_contextual_toolbar(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut cmd = None;
    let avail_w = ui.available_width();
    let compact = avail_w < 720.0;

    ui.horizontal(|ui| {
        if !compact {
            if ui
                .small_button(if state.config.workspace.show_nav_pane {
                    "Sidebar"
                } else {
                    "+ Sidebar"
                })
                .on_hover_text("Toggle Navigation Pane (Ctrl+B)")
                .clicked()
            {
                cmd = Some(AppCommand::ToggleNavPane);
            }
            ui.separator();
        }

        match state.active_section {
            NavSection::FileExplorer => {
                if ui
                    .add_enabled(
                        !state.explorer_back_stack.is_empty(),
                        egui::Button::new("Back").small(),
                    )
                    .on_hover_text("Alt+Left")
                    .clicked()
                {
                    cmd = Some(AppCommand::ExplorerBack);
                }
                if ui
                    .add_enabled(
                        !state.explorer_forward_stack.is_empty(),
                        egui::Button::new("Fwd").small(),
                    )
                    .on_hover_text("Alt+Right")
                    .clicked()
                {
                    cmd = Some(AppCommand::ExplorerForward);
                }
                let can_up = state
                    .explorer_current_dir
                    .as_ref()
                    .zip(state.analysis_report.as_ref())
                    .is_some_and(|(cur, rep)| *cur != rep.scan.root_path && cur.parent().is_some());
                if ui
                    .add_enabled(can_up, egui::Button::new("Up").small())
                    .on_hover_text("Backspace")
                    .clicked()
                {
                    cmd = Some(AppCommand::ExplorerUp);
                }
                let tree_label = if state.config.workspace.show_explorer_tree {
                    "Tree"
                } else {
                    "+ Tree"
                };
                if ui
                    .selectable_label(state.config.workspace.show_explorer_tree, tree_label)
                    .on_hover_text("Toggle Explorer Folder Tree")
                    .clicked()
                {
                    cmd = Some(AppCommand::ExplorerToggleTree);
                }
                if !compact {
                    ui.separator();
                    if let (Some(dir), Some(rep)) =
                        (&state.explorer_current_dir, &state.analysis_report)
                    {
                        let root = &rep.scan.root_path;
                        let mut crumbs: Vec<(String, std::path::PathBuf)> = Vec::new();
                        let root_label = root
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| root.display().to_string());
                        crumbs.push((root_label, root.clone()));
                        if let Ok(rel) = dir.strip_prefix(root) {
                            let mut acc = root.clone();
                            for comp in rel.components() {
                                acc = acc.join(comp.as_os_str());
                                crumbs.push((
                                    comp.as_os_str().to_string_lossy().into_owned(),
                                    acc.clone(),
                                ));
                            }
                        } else if dir != root {
                            crumbs.push((dir.display().to_string(), dir.clone()));
                        }

                        // Keep breadcrumbs bounded on deep paths so toolbar never overflows
                        let max_crumbs = 5usize;
                        let start_idx = crumbs.len().saturating_sub(max_crumbs);
                        if start_idx > 0 {
                            ui.label(egui::RichText::new("…/").small().color(palette.muted_text));
                        }
                        for (i, (label, path)) in crumbs.iter().enumerate().skip(start_idx) {
                            if i > start_idx {
                                ui.label(
                                    egui::RichText::new("/").small().color(palette.muted_text),
                                );
                            }
                            let is_current = path == dir;
                            if ui
                                .selectable_label(is_current, egui::RichText::new(label).small())
                                .on_hover_text(path.display().to_string())
                                .clicked()
                                && !is_current
                            {
                                cmd = Some(AppCommand::ExplorerNavigateTo(path.clone()));
                            }
                        }
                    } else if let Some(dir) = &state.explorer_current_dir {
                        ui.monospace(dir.display().to_string());
                    } else {
                        ui.label(
                            egui::RichText::new("No indexed scan loaded")
                                .small()
                                .color(palette.muted_text),
                        );
                    }
                }
            }
            NavSection::DiskAnalyzer => {
                let is_scanning = state.active_scan.is_some();
                if ui
                    .add_enabled(
                        !is_scanning,
                        egui::Button::new(if compact {
                            "Folder..."
                        } else {
                            "Choose Folder..."
                        })
                        .small(),
                    )
                    .on_hover_text("Open Folder (Ctrl+O)")
                    .clicked()
                {
                    cmd = Some(AppCommand::BrowseScanRoot);
                }
                if !compact {
                    ui.label(egui::RichText::new("Depth:").small());
                    ui.add_enabled(
                        !is_scanning,
                        egui::TextEdit::singleline(&mut state.max_scan_depth_input)
                            .desired_width(44.0)
                            .hint_text("All"),
                    );
                }
                if is_scanning {
                    if ui.small_button("Cancel").clicked() {
                        cmd = Some(AppCommand::CancelScan);
                    }
                } else if ui
                    .add_enabled(
                        state.selected_scan_root.is_some(),
                        egui::Button::new("Start Scan").small(),
                    )
                    .clicked()
                {
                    cmd = Some(AppCommand::StartScan);
                }
            }
            NavSection::Disks => {
                if ui
                    .small_button(if compact {
                        "Refresh"
                    } else {
                        "Refresh Volumes"
                    })
                    .on_hover_text("Refresh Volumes (F5)")
                    .clicked()
                {
                    cmd = Some(AppCommand::RefreshVolumes);
                }
            }
            NavSection::DuplicateFinder => {
                if let Some(scan_id) = state.selected_scan_id {
                    if state.active_duplicate_scan.is_some() {
                        if ui.small_button("Cancel").clicked() {
                            cmd = Some(AppCommand::CancelDuplicateDetection);
                        }
                    } else if ui.small_button("Find Duplicates").clicked() {
                        cmd = Some(AppCommand::StartDuplicateDetection(scan_id));
                    }
                }
            }
            NavSection::FileDiscovery => {
                if let Some(scan_id) = state.selected_scan_id
                    && ui
                        .add_enabled(
                            state.active_analysis.is_none(),
                            egui::Button::new("Refresh").small(),
                        )
                        .clicked()
                {
                    cmd = Some(AppCommand::RunDiscovery(scan_id));
                }
            }
            NavSection::CleanupCenter => {
                if !state.cleanup_selected_paths.is_empty() && ui.small_button("Preview").clicked()
                {
                    cmd = Some(AppCommand::GenerateCleanupPreview);
                }
            }
            NavSection::QuarantineHistory => {
                if ui.small_button("Refresh").clicked() {
                    cmd = Some(AppCommand::RefreshCleanupData);
                }
            }
            NavSection::Dashboard => {
                if ui
                    .small_button(if compact {
                        "Refresh"
                    } else {
                        "Refresh Volumes"
                    })
                    .on_hover_text("Refresh Volumes (F5)")
                    .clicked()
                {
                    cmd = Some(AppCommand::RefreshVolumes);
                }
                if ui
                    .small_button(if compact { "Open..." } else { "Open Folder..." })
                    .on_hover_text("Open Folder (Ctrl+O)")
                    .clicked()
                {
                    cmd = Some(AppCommand::BrowseScanRoot);
                }
            }
            NavSection::Settings => {
                if ui.small_button("Save Settings").clicked() {
                    cmd = Some(AppCommand::SaveConfig);
                }
            }
        }

        // Right-aligned search & overflow / panel toggles
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if compact {
                ui.menu_button("More", |ui| {
                    if ui
                        .button(if state.config.workspace.show_nav_pane {
                            "Hide Sidebar  (Ctrl+B)"
                        } else {
                            "Show Sidebar  (Ctrl+B)"
                        })
                        .clicked()
                    {
                        cmd = Some(AppCommand::ToggleNavPane);
                        ui.close();
                    }
                    if ui
                        .button(if state.config.workspace.show_inspector {
                            "Hide Inspector"
                        } else {
                            "Show Inspector"
                        })
                        .clicked()
                    {
                        cmd = Some(AppCommand::ToggleInspector);
                        ui.close();
                    }
                    if ui.button("Command Palette  (Ctrl+K)").clicked() {
                        cmd = Some(AppCommand::ToggleCommandPalette);
                        ui.close();
                    }
                });
            } else {
                if ui
                    .small_button(if state.config.workspace.show_inspector {
                        "Inspector"
                    } else {
                        "+ Inspector"
                    })
                    .on_hover_text("Toggle Details Inspector")
                    .clicked()
                {
                    cmd = Some(AppCommand::ToggleInspector);
                }
                if ui
                    .small_button("Cmd (Ctrl+K)")
                    .on_hover_text("Open Command Palette")
                    .clicked()
                {
                    cmd = Some(AppCommand::ToggleCommandPalette);
                }
            }

            if ui.small_button("Search").clicked() {
                let q = state.global_search_buf.trim().to_owned();
                if !q.is_empty() {
                    cmd = Some(AppCommand::GlobalSearch(q));
                } else {
                    cmd = Some(AppCommand::Navigate(NavSection::FileExplorer));
                }
            }
            let search_w = if avail_w >= 860.0 {
                200.0
            } else if avail_w >= 680.0 {
                150.0
            } else {
                105.0
            };
            let resp = ui.add(
                egui::TextEdit::singleline(&mut state.global_search_buf)
                    .desired_width(search_w)
                    .hint_text("Search (Ctrl+F)..."),
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let q = state.global_search_buf.trim().to_owned();
                if !q.is_empty() {
                    cmd = Some(AppCommand::GlobalSearch(q));
                }
            }
        });
    });

    cmd
}

/// Render the bottom status bar displaying real task, scan, selection, and DB state.
pub fn render_status_bar(ui: &mut egui::Ui, state: &AppState, palette: &Palette) {
    ui.horizontal(|ui| {
        if let Some(scan) = &state.last_scan_progress
            && state.active_scan.is_some()
        {
            ui.spinner();
            ui.label(
                egui::RichText::new(format!(
                    "Scanning: {} files, {} dirs ({})",
                    scan.files_processed,
                    scan.directories_processed,
                    ByteSize(scan.total_bytes)
                ))
                .small()
                .color(palette.accent),
            );
        } else if let Some(dup) = &state.last_duplicate_progress
            && state.active_duplicate_scan.is_some()
        {
            ui.spinner();
            ui.label(
                egui::RichText::new(format!(
                    "Hashing duplicates: {}/{}",
                    dup.files_hashed, dup.candidate_files
                ))
                .small()
                .color(palette.accent),
            );
        } else if state.active_cleanup.is_some() {
            ui.spinner();
            ui.label(
                egui::RichText::new("Cleanup batch running...")
                    .small()
                    .color(palette.accent),
            );
        } else if state.active_analysis.is_some() {
            ui.spinner();
            ui.label(
                egui::RichText::new("Analyzing indexed scan...")
                    .small()
                    .color(palette.accent),
            );
        } else {
            ui.label(
                egui::RichText::new("Ready")
                    .small()
                    .color(palette.text_secondary),
            );
        }

        if let Some(report) = &state.analysis_report {
            ui.separator();
            ui.label(
                egui::RichText::new(format!(
                    "{} indexed files ({})",
                    report.statistics.total_files,
                    ByteSize(report.statistics.total_indexed_bytes)
                ))
                .small()
                .color(palette.muted_text),
            );
        }

        let selected_count = state.explorer_selected_paths.len();
        if selected_count > 0 {
            ui.separator();
            ui.label(
                egui::RichText::new(format!("{selected_count} selected"))
                    .small()
                    .color(palette.accent),
            );
        }

        if !state.cleanup_selected_paths.is_empty() {
            ui.separator();
            ui.label(
                egui::RichText::new(format!(
                    "{} queued for cleanup review",
                    state.cleanup_selected_paths.len()
                ))
                .small()
                .color(palette.warning),
            );
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let db_text = match state.db_schema_version {
                Some(v) => format!("SQLite v{v}  •  Offline-first"),
                None => "DB Unavailable  •  Offline-first".to_owned(),
            };
            ui.label(
                egui::RichText::new(db_text)
                    .small()
                    .color(palette.muted_text),
            );
        });
    });
}

/// Render the `Ctrl+K` Command Palette modal when open.
pub fn render_command_palette(
    ctx: &egui::Context,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    if !state.command_palette_open {
        return None;
    }

    let mut result = None;
    let all_cmds = available_palette_commands(state);
    let filtered = filter_palette_commands(&all_cmds, &state.command_palette_query);
    if state.command_palette_selected >= filtered.len() && !filtered.is_empty() {
        state.command_palette_selected = filtered.len() - 1;
    }

    // Keyboard navigation inside command palette
    let mut execute_selected = false;
    ctx.input(|i| {
        if i.key_pressed(egui::Key::Escape) {
            state.command_palette_open = false;
        } else if i.key_pressed(egui::Key::ArrowDown) && !filtered.is_empty() {
            state.command_palette_selected = (state.command_palette_selected + 1) % filtered.len();
        } else if i.key_pressed(egui::Key::ArrowUp) && !filtered.is_empty() {
            state.command_palette_selected = state
                .command_palette_selected
                .checked_sub(1)
                .unwrap_or(filtered.len() - 1);
        } else if i.key_pressed(egui::Key::Enter) && !filtered.is_empty() {
            execute_selected = true;
        }
    });

    if execute_selected {
        let chosen = filtered[state.command_palette_selected].command.clone();
        state.command_palette_open = false;
        return Some(chosen);
    }

    egui::Window::new("Command Palette")
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 60.0))
        .fixed_size(egui::vec2(520.0, 340.0))
        .show(ctx, |ui| {
            let input_resp = ui.add(
                egui::TextEdit::singleline(&mut state.command_palette_query)
                    .desired_width(ui.available_width())
                    .hint_text("Type a command or screen name (Esc to close)..."),
            );
            input_resp.request_focus();
            ui.separator();

            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    if filtered.is_empty() {
                        ui.label(
                            egui::RichText::new("No matching commands.")
                                .small()
                                .color(palette.muted_text),
                        );
                    } else {
                        for (idx, item) in filtered.iter().enumerate() {
                            let selected = idx == state.command_palette_selected;
                            let resp = ui.selectable_label(
                                selected,
                                format!("[{}]  {}", item.category, item.label),
                            );
                            if !item.shortcut.is_empty() {
                                resp.clone().on_hover_text(&item.shortcut);
                            }
                            if resp.clicked() {
                                result = Some(item.command.clone());
                                state.command_palette_open = false;
                            }
                        }
                    }
                });
        });

    result
}

/// Render Keyboard Shortcuts and About dialogs when open.
pub fn render_help_dialogs(ctx: &egui::Context, state: &mut AppState, palette: &Palette) {
    if state.show_shortcuts_dialog {
        let mut open = true;
        egui::Window::new("Keyboard Shortcuts")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Grid::new("shortcuts_help_grid")
                    .num_columns(2)
                    .spacing([20.0, 6.0])
                    .striped(true)
                    .show(ui, |ui| {
                        for (k, desc) in [
                            (shortcut_label("1 .. 9"), "Switch workspace screen"),
                            (shortcut_label("K"), "Open Command Palette"),
                            (shortcut_label("B"), "Toggle Navigation Pane"),
                            (shortcut_label("F"), "Search / Focus File Explorer"),
                            (shortcut_label("O"), "Open Folder for Scan"),
                            (shortcut_label("T"), "Cycle Theme (System / Light / Dark)"),
                            ("Alt+Left / Alt+Right".to_owned(), "Explorer Back / Forward"),
                            ("Backspace".to_owned(), "Explorer Up to Parent"),
                            ("Enter".to_owned(), "Open selected directory"),
                            ("F5".to_owned(), "Refresh Volumes"),
                            ("Esc".to_owned(), "Cancel active scan or close modal"),
                        ] {
                            ui.monospace(k);
                            ui.label(desc);
                            ui.end_row();
                        }
                    });
            });
        if !open {
            state.show_shortcuts_dialog = false;
        }
    }

    if state.show_about_dialog {
        let mut open = true;
        egui::Window::new("About DiskPilot")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(format!("DiskPilot v{}", env!("CARGO_PKG_VERSION")))
                        .size(16.0)
                        .strong(),
                );
                ui.label(
                    egui::RichText::new("Privacy-focused, offline-first desktop storage manager.")
                        .color(palette.muted_text),
                );
                ui.add_space(6.0);
                ui.label(format!(
                    "Platform: {} ({})",
                    state.platform.kind.display_name(),
                    state.platform.arch
                ));
                ui.label("100% Rust • egui/eframe • SQLite • BLAKE3");
            });
        if !open {
            state.show_about_dialog = false;
        }
    }
}
